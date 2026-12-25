//! The music for the TVs: the same decoded audio the visualizer sees, sent
//! to ffmpeg next to the video so the TV stream carries both.
//!
//! The TV window draws each frame `lead` ms ahead of what this PC is playing
//! and the TV shows it `lead` ms late, which is how the picture lines up
//! with the music. The sound follows the same rule: at stream time `t` (wall
//! clock `t0 + t`) we send the music this PC will play at `t0 + t + lead`.
//! The TV plays it `lead` later, at the same moment this PC does, so every
//! room (this PC's speakers and each TV) hears the same beat.
//!
//! Audio and video are both timed by the wall clock from the first frame, so
//! they don't drift apart. The read position is nudged (by at most 0.2%,
//! inaudible) to stay on the player's clock, and jumps when a seek or a new
//! lead moves it a long way.

use crate::tv::TvState;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// What ffmpeg is told the audio is.
pub const OUT_RATE: u32 = 48_000;

pub struct Pump {
    stop: Arc<AtomicBool>,
}

impl Drop for Pump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Listen on this PC only; ffmpeg connects to it as its audio input.
pub fn listen() -> std::io::Result<(TcpListener, u16)> {
    let l = TcpListener::bind(("127.0.0.1", 0))?;
    let port = l.local_addr()?.port();
    Ok((l, port))
}

pub fn start(app: AppHandle, listener: TcpListener) -> Pump {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let _ = std::thread::Builder::new().name("tv-audio".into()).spawn(move || {
        if let Some(sock) = accept(&listener, &s) {
            run(&app, sock, &s);
        }
        eprintln!("[tv] audio stopped");
    });
    Pump { stop }
}

fn accept(listener: &TcpListener, stop: &AtomicBool) -> Option<TcpStream> {
    listener.set_nonblocking(true).ok()?;
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(30) {
        match listener.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).ok()?;
                let _ = s.set_nodelay(true);
                return Some(s);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                eprintln!("[tv] audio: {e}");
                return None;
            }
        }
    }
    None
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// Where we read from in the player's decoded audio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cursor {
    pub gen: u64,
    /// Stream frame (at the source rate), with a fraction.
    pub src: f64,
}

/// What the TVs should be told, if anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TvCue {
    None,
    /// The music stopped here: stop the TVs on the same note.
    Pause,
    /// The music started again or jumped: the TVs pick the stream up afresh.
    Restart,
}

/// Decides, block by block, where to read and what to tell the TVs.
#[derive(Debug, Default)]
pub struct Follower {
    cur: Option<Cursor>,
    paused_since: Option<Instant>,
    told_pause: bool,
}

/// Seek or a lead change this far off (seconds): jump instead of nudging.
const JUMP_S: f64 = 0.25;
/// Silence this long counts as a pause (track changes can blink).
const PAUSE_AFTER: Duration = Duration::from_millis(300);

impl Follower {
    /// `target`: the stream frame the first sample of this block should
    /// come from. Returns the read position and step (source frames per
    /// output frame), or None for silence, and the cue for the TVs.
    pub fn plan(&mut self, gen: u64, target: f64, rate: u32, running: bool, now: Instant) -> (Option<(f64, f64)>, TvCue) {
        let step0 = rate as f64 / OUT_RATE as f64;
        let mut cue = TvCue::None;
        if !running {
            let since = *self.paused_since.get_or_insert(now);
            if !self.told_pause && self.cur.is_some() && now.duration_since(since) >= PAUSE_AFTER {
                self.told_pause = true;
                cue = TvCue::Pause;
            }
            return (None, cue);
        }
        self.paused_since = None;
        let resumed = std::mem::take(&mut self.told_pause);
        let c = match self.cur {
            Some(c) if c.gen == gen && !resumed && (c.src - target).abs() <= JUMP_S * rate as f64 => c,
            prev => {
                if prev.is_some() {
                    cue = TvCue::Restart;
                }
                Cursor { gen, src: target }
            }
        };
        // Nudge toward the player's clock: close a gap over about 5 s.
        let err = (c.src - target) / rate as f64;
        let step = step0 * (1.0 - (err / 5.0).clamp(-0.002, 0.002));
        self.cur = Some(c);
        (Some((c.src, step)), cue)
    }

    pub fn advance(&mut self, by: f64) {
        if let Some(c) = &mut self.cur {
            c.src += by;
        }
    }

    /// The audio wasn't there (the generation moved on): start over next block.
    /// (Still a jump, so the TVs hear about it then.)
    pub fn lost(&mut self) {
        if let Some(c) = &mut self.cur {
            c.gen = u64::MAX;
        }
    }
}

/// Linear resampling of interleaved stereo `pcm` (which starts at frame
/// `first`) from `src`, `n` frames at `step`, to 16-bit little-endian.
pub fn resample_s16(pcm: &[f32], first: u64, src: f64, step: f64, n: usize, out: &mut Vec<u8>) {
    let frames = pcm.len() / 2;
    let at = |i: usize, ch: usize| if i < frames { pcm[2 * i + ch] } else { 0.0 };
    for k in 0..n {
        let x = (src - first as f64 + k as f64 * step).max(0.0);
        let i = x.floor() as usize;
        let f = (x - i as f64) as f32;
        for ch in 0..2 {
            let v = at(i, ch) * (1.0 - f) + at(i + 1, ch) * f;
            out.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
        }
    }
}

fn run(app: &AppHandle, mut sock: TcpStream, stop: &AtomicBool) {
    let st = app.state::<TvState>();
    // Stream time 0 is the first video frame.
    let waiting = Instant::now();
    let t0 = loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if let Some(t) = *st.t0_ms.lock().unwrap() {
            break t;
        }
        // No word of the first frame: start the music anyway, or ffmpeg
        // holds the picture back waiting for it and the TV gets nothing.
        if waiting.elapsed() > Duration::from_secs(3) {
            eprintln!("[tv] no first-frame time from the TV window: starting the music now");
            break now_ms();
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    // A first-frame time from the future (a clock that drifted) would hold
    // the music back by that much.
    let t0 = t0.min(now_ms());
    eprintln!("[tv] audio started");
    let mut written: u64 = 0;
    let mut follow = Follower::default();
    let mut buf = Vec::new();
    let mut last_lead: Option<u32> = None;
    while !stop.load(Ordering::Relaxed) {
        let due = ((now_ms() - t0).max(0.0) / 1000.0 * OUT_RATE as f64) as u64;
        if due <= written + OUT_RATE as u64 / 200 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        // Never more than 2 s at once (after a stall), so it keeps up.
        let n = (due - written).min(2 * OUT_RATE as u64) as usize;
        let lead = st.lead_ms.load(Ordering::Relaxed);
        // A new delay (the automatic timing, or the slider) jumps the
        // music within the stream; the TVs play on through it. Restarting
        // them would make them rejoin, which moves their lag again.
        let lead_moved = last_lead.is_some_and(|l| l != lead);
        last_lead = Some(lead);
        let player = app.state::<crate::player::PlayerState>();
        let p = player.player();
        let now = p.vis_now(lead);
        let rate = now.rate.max(1);
        // `now.pos` is for the end of this block; its start lies n frames back.
        let target = now.pos as f64 - n as f64 * rate as f64 / OUT_RATE as f64;
        let (plan, cue) = follow.plan(now.gen, target, rate, now.running, Instant::now());
        match cue {
            TvCue::Pause => crate::tv::tell_tvs(app, &[("a", "pause")]),
            TvCue::Restart if lead_moved => {}
            TvCue::Restart => crate::tv::tell_tvs(app, &[("a", "restart")]),
            TvCue::None => {}
        }
        buf.clear();
        match plan {
            Some((src, step)) => {
                let first = src.max(0.0).floor() as u64;
                let need = (n as f64 * step).ceil() as usize + 2;
                match p.vis_pcm(now.gen, first, need) {
                    Some(pcm) => {
                        resample_s16(&pcm, first, src, step, n, &mut buf);
                        follow.advance(n as f64 * step);
                    }
                    None => {
                        follow.lost();
                        buf.resize(n * 4, 0);
                    }
                }
            }
            None => buf.resize(n * 4, 0),
        }
        if sock.write_all(&buf).is_err() {
            break; // ffmpeg went away
        }
        written += n as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_jumps_pauses_and_seeks() {
        let mut f = Follower::default();
        let t = Instant::now();
        // First block: anchored where asked, no cue yet.
        let (p, c) = f.plan(1, 1000.0, 48_000, true, t);
        assert_eq!(p, Some((1000.0, 1.0)));
        assert_eq!(c, TvCue::None);
        f.advance(480.0);
        // On time: keep reading where we are.
        let (p, c) = f.plan(1, 1480.0, 48_000, true, t);
        assert_eq!(p.unwrap().0, 1480.0);
        assert_eq!(c, TvCue::None);
        f.advance(480.0);
        // A little behind the clock: read slightly faster, never more than 0.2%.
        let (p, _) = f.plan(1, 1960.0 + 4800.0, 48_000, true, t);
        let (src, step) = p.unwrap();
        assert_eq!(src, 1960.0);
        assert!(step > 1.0 && step <= 1.002 + 1e-9, "{step}");
        // A seek (new generation): jump, and restart the TVs.
        let (p, c) = f.plan(2, 500.0, 44_100, true, t);
        assert_eq!(p.unwrap().0, 500.0);
        assert_eq!(c, TvCue::Restart);
        // Paused: silence; the TVs are told once it lasts.
        let (p, c) = f.plan(2, 900.0, 44_100, false, t);
        assert_eq!((p, c), (None, TvCue::None));
        let (_, c) = f.plan(2, 900.0, 44_100, false, t + Duration::from_millis(400));
        assert_eq!(c, TvCue::Pause);
        let (_, c) = f.plan(2, 900.0, 44_100, false, t + Duration::from_millis(900));
        assert_eq!(c, TvCue::None);
        // Playing again: the TVs pick the stream up afresh.
        let (p, c) = f.plan(2, 900.0, 44_100, true, t + Duration::from_secs(2));
        assert_eq!(p.unwrap().0, 900.0);
        assert_eq!(c, TvCue::Restart);
        // A seek that catches a block half-way still restarts the TVs.
        f.lost();
        assert_eq!(f.plan(3, 100.0, 44_100, true, t + Duration::from_secs(3)).1, TvCue::Restart);
        assert_eq!(f.plan(3, 100.0, 44_100, true, t + Duration::from_secs(3)).1, TvCue::None);
        // So does one with a blink of silence while the new spot loads.
        assert_eq!(f.plan(4, 700.0, 44_100, false, t + Duration::from_secs(4)).1, TvCue::None);
        assert_eq!(f.plan(4, 700.0, 44_100, true, t + Duration::from_secs(4)).1, TvCue::Restart);
    }

    #[test]
    fn resamples_to_16_bit() {
        let pcm = [0.0, 0.0, 1.0, -1.0, 0.0, 0.0];
        let mut out = Vec::new();
        // Half a frame per output frame: 0, 0.5, 1, 0.5.
        resample_s16(&pcm, 0, 0.0, 0.5, 4, &mut out);
        let v: Vec<i16> = out.chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(v, vec![0, 0, 16384, -16384, 32767, -32767, 16384, -16384]);
    }
}

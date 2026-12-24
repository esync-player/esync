//! Audio output on systems without WASAPI (macOS: CoreAudio), through cpal.
//!
//! Always shared mode: the system mixer plays the audio, so there's no
//! bit-perfect path here. The engine is told the device took the song's own
//! rate and channel count; when the device can't, this backend converts
//! (linear resampling, channels dropped or repeated), so the engine's
//! position and buffer maths stay in the song's frames.
//!
//! cpal streams can't move between threads on every system, so each open
//! stream lives on a small thread of its own and is dropped there.
//!
//! Pausing really pauses the stream (not just feeding it silence), so the
//! system sees eSync as paused: on Android that matters for audio focus.
//! A watchdog notices a stream that stopped asking for audio without saying
//! why (seen on Android after a notification sound) and reports the device
//! as lost, so the engine opens a fresh one instead of sitting silent.

use super::{Backend, DeviceError, OpenRequest, Opened};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// About this much audio is kept queued on the device side.
const BUFFER_MS: u64 = 250;

/// A running stream that hasn't asked for audio for this long has stalled.
const STALL_MS: u64 = 2_000;

/// What the stream's thread is asked to do.
enum Ctl {
    Play,
    Pause,
}

fn now_ms() -> u64 {
    use std::sync::OnceLock;
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

#[derive(Default)]
struct Shared {
    /// Interleaved samples at the device's rate and channel count.
    buf: Mutex<VecDeque<f32>>,
    space: Condvar,
    playing: AtomicBool,
    lost: Mutex<Option<String>>,
    /// When the stream last asked for audio (`now_ms`).
    last_callback: AtomicU64,
}

struct Open {
    shared: Arc<Shared>,
    /// Play/pause for the stream's thread. Dropping it stops the thread
    /// (and the stream).
    ctl: mpsc::Sender<Ctl>,
    in_rate: u32,
    in_ch: usize,
    out_rate: u32,
    out_ch: usize,
    /// Capacity in device samples.
    cap: usize,
    device_id: Option<String>,
    /// Resampler state: the last input frame and how far we are past it.
    last: Vec<f32>,
    pos: f64,
}

pub struct System {
    open: Option<Open>,
    last_default_check: Instant,
}

impl System {
    pub fn new() -> Self {
        Self { open: None, last_default_check: Instant::now() }
    }
}

impl Default for System {
    fn default() -> Self {
        Self::new()
    }
}

fn other<E: std::fmt::Display>(e: E) -> DeviceError {
    DeviceError::Other(e.to_string())
}

fn default_id() -> Option<String> {
    cpal::default_host().default_output_device().and_then(|d| d.id().ok()).map(|id| format!("{id:?}"))
}

impl Open {
    fn ratio(&self) -> f64 {
        self.out_rate as f64 / self.in_rate as f64
    }

    /// Device samples -> song frames.
    fn to_in_frames(&self, samples: usize) -> usize {
        ((samples / self.out_ch) as f64 / self.ratio()) as usize
    }

    fn check_lost(&self) -> Result<(), DeviceError> {
        if let Some(why) = self.shared.lost.lock().unwrap().clone() {
            return Err(DeviceError::Lost(why));
        }
        if self.shared.playing.load(Ordering::SeqCst) && now_ms().saturating_sub(self.shared.last_callback.load(Ordering::SeqCst)) > STALL_MS {
            return Err(DeviceError::Lost("the audio output stopped responding".into()));
        }
        Ok(())
    }

    /// One song frame mapped to the device's channels.
    fn map_frame(&self, frame: &[f32], out: &mut Vec<f32>) {
        for c in 0..self.out_ch {
            out.push(if c < self.in_ch {
                frame[c]
            } else if self.in_ch == 1 && c < 2 {
                frame[0]
            } else {
                0.0
            });
        }
    }

    fn convert(&mut self, samples: &[f32]) -> Vec<f32> {
        let ch = self.in_ch;
        let mut out = Vec::with_capacity((samples.len() as f64 * self.ratio()) as usize + 16);
        if self.in_rate == self.out_rate {
            for f in samples.chunks_exact(ch) {
                self.map_frame(f, &mut out);
            }
            return out;
        }
        // Linear interpolation between the previous frame and each new one.
        let step = self.in_rate as f64 / self.out_rate as f64;
        let mut frame = vec![0.0f32; ch];
        for next in samples.chunks_exact(ch) {
            if self.last.len() != ch {
                self.last = next.to_vec();
                continue;
            }
            while self.pos < 1.0 {
                let t = self.pos as f32;
                for c in 0..ch {
                    frame[c] = self.last[c] + (next[c] - self.last[c]) * t;
                }
                self.map_frame(&frame, &mut out);
                self.pos += step;
            }
            self.pos -= 1.0;
            self.last.copy_from_slice(next);
        }
        out
    }
}

/// Pick the device format closest to the request: the song's own rate and
/// channel count when the device can do them.
fn choose(device: &cpal::Device, req: &OpenRequest) -> Result<cpal::StreamConfig, DeviceError> {
    let default = device.default_output_config().map_err(other)?;
    let ranges: Vec<_> = device.supported_output_configs().map(|r| r.collect()).unwrap_or_default();
    let fits = |r: &cpal::SupportedStreamConfigRange, ch: u16| r.channels() == ch && r.min_sample_rate() <= req.rate && req.rate <= r.max_sample_rate();
    let channels = if ranges.iter().any(|r| r.channels() == req.channels) { req.channels } else { default.channels() };
    // iPhone and iPad list only the rate the hardware runs at now, but the
    // system converts lower ones itself, better than `convert` does.
    let system_converts = cfg!(target_os = "ios") && (8_000..default.sample_rate()).contains(&req.rate);
    let rate = if system_converts || ranges.iter().any(|r| fits(r, channels)) { req.rate } else { default.sample_rate() };
    Ok(cpal::StreamConfig { channels, sample_rate: rate, buffer_size: cpal::BufferSize::Default })
}

impl Backend for System {
    fn open(&mut self, req: &OpenRequest) -> Result<Opened, DeviceError> {
        self.close();
        super::about_to_play();
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or_else(|| DeviceError::Other("No audio output found.".into()))?;
        let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "System output".into());
        let config = choose(&device, req)?;
        let shared = Arc::new(Shared::default());
        let (ctl_tx, ctl_rx) = mpsc::channel::<Ctl>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let sh = shared.clone();
        let cfg = config;
        std::thread::Builder::new()
            .name("audio-out".into())
            .spawn(move || {
                let cb_sh = sh.clone();
                let err_sh = sh.clone();
                let stream = device.build_output_stream::<f32, _, _>(
                    cfg,
                    move |out: &mut [f32], _| {
                        cb_sh.last_callback.store(now_ms(), Ordering::Relaxed);
                        if !cb_sh.playing.load(Ordering::Relaxed) {
                            out.fill(0.0);
                            return;
                        }
                        let mut buf = cb_sh.buf.lock().unwrap();
                        for s in out.iter_mut() {
                            *s = buf.pop_front().unwrap_or(0.0);
                        }
                        drop(buf);
                        cb_sh.space.notify_all();
                    },
                    move |e| {
                        // Underruns, a route the system followed by itself and
                        // the like need nothing from us.
                        use cpal::ErrorKind as K;
                        if matches!(e.kind(), K::Xrun | K::DeviceChanged | K::RealtimeDenied) {
                            return;
                        }
                        *err_sh.lost.lock().unwrap() = Some(e.to_string());
                        err_sh.space.notify_all();
                    },
                    Some(Duration::from_secs(5)),
                );
                let stream = match stream.and_then(|s| s.play().map(|_| s)) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                sh.last_callback.store(now_ms(), Ordering::SeqCst);
                let _ = ready_tx.send(Ok(()));
                // Hold the stream until the backend closes it.
                let mut running = true;
                while let Ok(c) = ctl_rx.recv() {
                    let res = match c {
                        Ctl::Play if !running => {
                            // A paused stream only counts as stalled once it's running again.
                            sh.last_callback.store(now_ms(), Ordering::SeqCst);
                            stream.play().map(|_| running = true)
                        }
                        Ctl::Pause if running => stream.pause().map(|_| running = false),
                        _ => Ok(()),
                    };
                    if let Err(e) = res {
                        // Some systems can't pause a stream: it keeps running, playing silence.
                        if !matches!(c, Ctl::Pause) {
                            *sh.lost.lock().unwrap() = Some(e.to_string());
                            sh.space.notify_all();
                        }
                    }
                }
                drop(stream);
            })
            .map_err(other)?;
        ready_rx.recv_timeout(Duration::from_secs(10)).map_err(other)?.map_err(DeviceError::Other)?;

        let out_ch = config.channels as usize;
        let out_rate = config.sample_rate;
        let cap = (out_rate as u64 * BUFFER_MS / 1000) as usize * out_ch;
        let note = req.exclusive.then(|| "Exclusive mode is only on Windows; using the system mixer.".to_string());
        self.open = Some(Open {
            shared,
            ctl: ctl_tx,
            in_rate: req.rate.max(1),
            in_ch: req.channels.max(1) as usize,
            out_rate,
            out_ch,
            cap,
            device_id: default_id(),
            last: Vec::new(),
            pos: 0.0,
        });
        self.last_default_check = Instant::now();
        Ok(Opened {
            device: name,
            rate: req.rate,
            channels: req.channels,
            exclusive: false,
            container_bits: 32,
            valid_bits: 32,
            float: true,
            note,
        })
    }

    fn close(&mut self) {
        if let Some(o) = self.open.take() {
            o.shared.playing.store(false, Ordering::SeqCst);
        }
    }

    fn wait_writable(&mut self, timeout_ms: u32) -> Result<usize, DeviceError> {
        let o = self.open.as_ref().ok_or_else(|| DeviceError::Other("not open".into()))?;
        o.check_lost()?;
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        let mut buf = o.shared.buf.lock().unwrap();
        // Wait until at least a quarter of the buffer is free.
        while buf.len() + o.cap / 4 > o.cap {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || o.shared.lost.lock().unwrap().is_some() {
                break;
            }
            buf = o.shared.space.wait_timeout(buf, left).unwrap().0;
        }
        let free = o.cap.saturating_sub(buf.len());
        drop(buf);
        o.check_lost()?;
        Ok(o.to_in_frames(free))
    }

    fn write(&mut self, samples: &[f32]) -> Result<(), DeviceError> {
        let o = self.open.as_mut().ok_or_else(|| DeviceError::Other("not open".into()))?;
        o.check_lost()?;
        let out = o.convert(samples);
        o.shared.buf.lock().unwrap().extend(out);
        Ok(())
    }

    fn queued(&mut self) -> Result<usize, DeviceError> {
        let Some(o) = self.open.as_ref() else { return Ok(0) };
        let n = o.shared.buf.lock().unwrap().len();
        Ok(o.to_in_frames(n))
    }

    fn start(&mut self) -> Result<(), DeviceError> {
        if let Some(o) = &self.open {
            o.check_lost()?;
            if !o.shared.playing.swap(true, Ordering::SeqCst) {
                super::about_to_play();
                o.shared.last_callback.store(now_ms(), Ordering::SeqCst);
            }
            let _ = o.ctl.send(Ctl::Play);
        }
        Ok(())
    }

    /// Pause: the stream itself stops until `start`.
    fn stop(&mut self) -> Result<(), DeviceError> {
        if let Some(o) = &self.open {
            o.shared.playing.store(false, Ordering::SeqCst);
            let _ = o.ctl.send(Ctl::Pause);
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), DeviceError> {
        if let Some(o) = self.open.as_mut() {
            o.shared.playing.store(false, Ordering::SeqCst);
            o.shared.buf.lock().unwrap().clear();
            o.shared.space.notify_all();
            o.last.clear();
            o.pos = 0.0;
        }
        Ok(())
    }

    /// Follow the system's output when it changes (headphones plugged in, a
    /// new output picked in Control Center). Checked at most once a second.
    fn default_changed(&mut self) -> bool {
        let Some(o) = &self.open else { return false };
        if self.last_default_check.elapsed() < Duration::from_secs(1) {
            return false;
        }
        self.last_default_check = Instant::now();
        let now = default_id();
        now.is_some() && now != o.device_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(in_rate: u32, out_rate: u32, in_ch: usize, out_ch: usize) -> Open {
        let (tx, _rx) = mpsc::channel();
        Open { shared: Arc::default(), ctl: tx, in_rate, in_ch, out_rate, out_ch, cap: 0, device_id: None, last: Vec::new(), pos: 0.0 }
    }

    #[test]
    fn same_rate_passes_through_and_maps_channels() {
        let mut o = open(44_100, 44_100, 2, 2);
        assert_eq!(o.convert(&[0.1, 0.2, 0.3, 0.4]), vec![0.1, 0.2, 0.3, 0.4]);
        let mut mono = open(44_100, 44_100, 1, 2);
        assert_eq!(mono.convert(&[0.5, -0.5]), vec![0.5, 0.5, -0.5, -0.5]);
        let mut six = open(44_100, 44_100, 2, 4);
        assert_eq!(six.convert(&[0.1, 0.2]), vec![0.1, 0.2, 0.0, 0.0]);
    }

    #[test]
    fn resampling_keeps_length_and_shape() {
        let mut o = open(44_100, 48_000, 1, 1);
        let input: Vec<f32> = (0..44_100).map(|i| i as f32 / 44_100.0).collect();
        let out = o.convert(&input);
        assert!((out.len() as i64 - 48_000).abs() < 4, "{}", out.len());
        // A ramp stays a ramp.
        assert!(out.windows(2).all(|w| w[1] >= w[0]));
        assert!((o.to_in_frames(48_000) as i64 - 44_100).abs() <= 1);
    }
}

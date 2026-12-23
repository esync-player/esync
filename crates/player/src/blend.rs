//! Running one song into the next: which neighbours blend and how, the
//! fade shapes, and the sample-rate conversion that puts both on one stream.
//!
//! The engine (see [`crate::engine`]) holds back the last seconds of a song,
//! drops the silence after it, and mixes the rest over the start of what
//! comes next. A DJ line talks over the end of the song before it, and the
//! next song comes up under the DJ's last words. Songs that follow each
//! other on an album are never blended: albums stay gapless.

use crate::Format;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// When songs run into each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Crossfade {
    Off,
    /// While a DJ show plays.
    #[default]
    Dj,
    /// Always, apart from albums played in order.
    All,
}

/// What a queue entry is, for blending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Song,
    /// The DJ talking.
    Voice,
    /// Never blended (podcasts).
    Alone,
}

/// Longest stretch of silence after a song that is dropped, in seconds.
pub const MAX_QUIET_END: f64 = 8.0;
/// Longest stretch of silence before a song that is dropped, in seconds.
pub const MAX_QUIET_START: f64 = 3.0;
/// How long the next song plays under the DJ's last words, in seconds.
const UNDER_VOICE: f64 = 2.0;
/// How long it then takes to come up to full level.
const RISE: f64 = 1.5;
/// Level of music under the DJ's voice.
const DUCK_OUT: f32 = 0.22;
const DUCK_IN: f32 = 0.3;

/// The shape of one blend, times in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Song into song: equal-power crossfade.
    Cross { over: f64 },
    /// The DJ talks over the end of a song.
    TalkOver { over: f64 },
    /// A song starts under the end of the DJ's line.
    LiftUnder { over: f64 },
}

impl Shape {
    pub fn over(self) -> f64 {
        match self {
            Shape::Cross { over } | Shape::TalkOver { over } | Shape::LiftUnder { over } => over,
        }
    }

    /// When the incoming side is at full level and the blend is done.
    pub fn done(self) -> f64 {
        match self {
            Shape::LiftUnder { over } => over + RISE,
            _ => self.over(),
        }
    }

    /// Levels of what's ending and what's starting, `t` seconds in.
    pub fn levels(self, t: f64) -> (f32, f32) {
        let ease = |x: f64| (0.5 - 0.5 * (std::f64::consts::PI * x.clamp(0.0, 1.0)).cos()) as f32;
        match self {
            Shape::Cross { over } => {
                let a = (t / over.max(1e-6)).clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
                (a.cos() as f32, a.sin() as f32)
            }
            Shape::TalkOver { over } => {
                // Down quickly as the DJ starts, then slowly away.
                let dip = (over * 0.3).min(1.2);
                let out = if t < dip { 1.0 - (1.0 - DUCK_OUT) * ease(t / dip) } else { DUCK_OUT * (1.0 - ease((t - dip) / (over - dip).max(1e-6))) };
                (out, 1.0)
            }
            Shape::LiftUnder { over } => {
                let up = if t < over { DUCK_IN * ease(t / (over * 0.6)) } else { DUCK_IN + (1.0 - DUCK_IN) * ease((t - over) / RISE) };
                (1.0, up)
            }
        }
    }
}

/// How `from` runs into `to`, or None to play them back to back. `secs` is
/// the crossfade length, `from_len` and `to_len` their lengths in seconds.
pub fn shape(from: Sort, to: Sort, secs: f64, from_len: f64, to_len: f64) -> Option<Shape> {
    let s = match (from, to) {
        (Sort::Song, Sort::Song) => Shape::Cross { over: secs.min(from_len / 3.0).min(to_len / 3.0) },
        (Sort::Song, Sort::Voice) => Shape::TalkOver { over: secs.min(6.0).min(from_len / 3.0).min(to_len - 0.5) },
        (Sort::Voice, Sort::Song) => Shape::LiftUnder { over: UNDER_VOICE.min(from_len / 2.0).min(to_len / 3.0) },
        _ => return None,
    };
    (s.over() >= 0.2).then_some(s)
}

/// The most of a song's end any blend can use, in seconds.
pub fn longest(secs: f64) -> f64 {
    secs.max(UNDER_VOICE)
}

/// Track number at the start of a file name: "07 - Song" is 7, "1-07 Song"
/// is 7 (disc 1).
fn track_number(p: &Path) -> Option<u32> {
    let name = p.file_stem()?.to_string_lossy().into_owned();
    let lead: String = name.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ' ' | '_')).collect();
    lead.split(|c: char| !c.is_ascii_digit()).rfind(|s| !s.is_empty())?.parse().ok()
}

/// `b` comes right after `a` on the same album (same folder, next track
/// number; without numbers, the same folder is enough).
pub fn album_neighbours(a: &Path, b: &Path) -> bool {
    a.parent() == b.parent()
        && match (track_number(a), track_number(b)) {
            (Some(x), Some(y)) => y == x + 1,
            _ => true,
        }
}

/// Frames of `s` up to the end of what can be heard: the silence after a
/// song (below about -54 dB) is left out.
pub fn audible_end(s: &[f32], channels: usize, rate: u32) -> usize {
    let ch = channels.max(1);
    let frames = s.len() / ch;
    let win = (rate as usize / 20).max(1);
    let mut end = frames;
    while end > 0 {
        let from = end.saturating_sub(win);
        let part = &s[from * ch..end * ch];
        let ms = part.iter().map(|x| (x * x) as f64).sum::<f64>() / part.len() as f64;
        if ms > 4e-6 {
            break;
        }
        end = from;
    }
    end
}

/// Two full-level songs can add up past full scale: round the peaks off
/// instead of clipping them.
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    const KNEE: f32 = 0.9;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh()).copysign(x)
    }
}

// ---------------------------------------------------------------- one stream

/// Turns a song's audio into the stream's rate, in stereo.
pub struct Converter {
    channels: usize,
    rate: Option<Resampler>,
}

impl Converter {
    /// None if `from` can go into the stream as it is.
    pub fn new(from: Format, to: Format) -> Option<Self> {
        if from.rate == to.rate && from.channels == to.channels {
            return None;
        }
        Some(Self { channels: from.channels.max(1) as usize, rate: (from.rate != to.rate).then(|| Resampler::new(from.rate, to.rate)) })
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        let stereo: Vec<f32> = match self.channels {
            1 => samples.iter().flat_map(|&s| [s, s]).collect(),
            _ => samples.to_vec(),
        };
        match &mut self.rate {
            Some(r) => r.push(&stereo),
            None => stereo,
        }
    }

    /// What's left once the song has ended.
    pub fn finish(&mut self) -> Vec<f32> {
        self.rate.as_mut().map(Resampler::finish).unwrap_or_default()
    }
}

/// Stereo sample-rate conversion with a Kaiser-windowed sinc, one filter per
/// output phase.
struct Resampler {
    /// Output rate / input rate, reduced: up / down.
    up: usize,
    down: usize,
    half: usize,
    /// `up` filters of `2 * half` taps.
    taps: Vec<f32>,
    /// Input frames not finished with, starting `half - 1` before `at`.
    buf: Vec<f32>,
    /// Input frame (within `buf`) and phase of the next output frame.
    at: usize,
    phase: usize,
    taken: u64,
    made: u64,
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        let g = gcd(from, to);
        let (up, down) = ((to / g) as usize, (from / g) as usize);
        let ratio = (to as f64 / from as f64).min(1.0);
        let half = (24.0 / ratio).ceil() as usize;
        let cutoff = 0.95 * ratio;
        let beta = 9.0;
        let mut taps = Vec::with_capacity(up * 2 * half);
        for p in 0..up {
            let frac = p as f64 / up as f64;
            let start = taps.len();
            for k in 0..2 * half {
                let x = k as f64 - (half as f64 - 1.0) - frac;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * cutoff * x) };
                let w = (1.0 - (x / half as f64).powi(2)).max(0.0).sqrt();
                taps.push((sinc * bessel_i0(beta * w)) as f32);
            }
            // Every phase passes a steady level unchanged.
            let sum: f32 = taps[start..].iter().sum();
            taps[start..].iter_mut().for_each(|t| *t /= sum);
        }
        Self { up, down, half, taps, buf: vec![0.0; 2 * (half - 1)], at: half - 1, phase: 0, taken: 0, made: 0 }
    }

    fn push(&mut self, stereo: &[f32]) -> Vec<f32> {
        self.taken += stereo.len() as u64 / 2;
        self.buf.extend_from_slice(stereo);
        self.run(u64::MAX)
    }

    fn finish(&mut self) -> Vec<f32> {
        self.buf.resize(self.buf.len() + 2 * (self.half + 1), 0.0);
        let total = (self.taken * self.up as u64).div_ceil(self.down as u64);
        self.run(total)
    }

    fn run(&mut self, limit: u64) -> Vec<f32> {
        let frames = self.buf.len() / 2;
        let n = 2 * self.half;
        let mut out = Vec::with_capacity((frames * self.up / self.down + 1) * 2);
        while self.at + self.half < frames && self.made < limit {
            let taps = &self.taps[self.phase * n..(self.phase + 1) * n];
            let from = (self.at + 1 - self.half) * 2;
            let (mut l, mut r) = (0f32, 0f32);
            for (t, f) in taps.iter().zip(self.buf[from..from + 2 * n].chunks_exact(2)) {
                l += t * f[0];
                r += t * f[1];
            }
            out.push(l);
            out.push(r);
            self.made += 1;
            self.phase += self.down;
            self.at += self.phase / self.up;
            self.phase %= self.up;
        }
        // Forget input no later output needs.
        let done = (self.at + 1 - self.half).min(frames);
        self.buf.drain(..done * 2);
        self.at -= done;
        out
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-12 {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, frames: usize) -> Vec<f32> {
        (0..frames).flat_map(|i| {
            let s = (2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64).sin() as f32 * 0.5;
            [s, -s]
        }).collect()
    }

    #[test]
    fn conversion_keeps_a_tone_in_place() {
        for (from, to) in [(44_100, 48_000), (44_100, 96_000), (24_000, 44_100), (48_000, 44_100)] {
            let src = tone(from, 1000.0, from as usize);
            let mut r = Resampler::new(from, to);
            let mut out = Vec::new();
            // Uneven pieces, as decoders give them.
            for c in src.chunks(2 * 1171) {
                out.extend(r.push(c));
            }
            out.extend(r.finish());
            assert_eq!(out.len(), 2 * to as usize, "{from} to {to}: one second stays one second");
            let want = tone(to, 1000.0, to as usize);
            let worst = out[2000..out.len() - 2000].iter().zip(&want[2000..]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-3, "{from} to {to}: off by {worst}");
        }
    }

    #[test]
    fn mono_becomes_stereo() {
        let f = |rate, channels| Format { rate, channels, bits: 16 };
        assert!(Converter::new(f(44_100, 2), f(44_100, 2)).is_none());
        let mut c = Converter::new(f(44_100, 1), f(44_100, 2)).unwrap();
        assert_eq!(c.push(&[0.1, 0.2]), [0.1, 0.1, 0.2, 0.2]);
        assert!(c.finish().is_empty());
    }

    #[test]
    fn who_blends_with_whom() {
        use Sort::*;
        assert_eq!(shape(Song, Song, 6.0, 200.0, 200.0), Some(Shape::Cross { over: 6.0 }));
        assert_eq!(shape(Song, Song, 6.0, 200.0, 9.0), Some(Shape::Cross { over: 3.0 }));
        assert_eq!(shape(Song, Voice, 8.0, 200.0, 5.0), Some(Shape::TalkOver { over: 4.5 }));
        assert_eq!(shape(Voice, Song, 6.0, 8.0, 200.0), Some(Shape::LiftUnder { over: 2.0 }));
        assert_eq!(shape(Voice, Voice, 6.0, 8.0, 8.0), None);
        assert_eq!(shape(Song, Alone, 6.0, 200.0, 200.0), None);
    }

    #[test]
    fn levels_start_and_end_where_they_should() {
        for s in [Shape::Cross { over: 6.0 }, Shape::TalkOver { over: 6.0 }, Shape::LiftUnder { over: 2.0 }] {
            // No jump at either end, or anywhere between.
            assert!((s.levels(0.0).0 - 1.0).abs() < 1e-3, "{s:?}");
            assert!((s.levels(s.done()).1 - 1.0).abs() < 1e-3, "{s:?}");
            let mut last = s.levels(0.0);
            for k in 1..=1000 {
                let t = s.done() * k as f64 / 1000.0;
                let l = s.levels(t);
                assert!((l.1 - last.1).abs() < 0.01, "{s:?} at {t}");
                assert!((l.0 - last.0).abs() < 0.02, "{s:?} at {t}");
                last = l;
            }
        }
        assert!(Shape::Cross { over: 6.0 }.levels(6.0).0 < 1e-3);
        assert!(Shape::TalkOver { over: 6.0 }.levels(6.0).0 < 1e-3);
        // The DJ can be heard over the song.
        assert!(Shape::TalkOver { over: 6.0 }.levels(1.3).0 < 0.25);
    }

    #[test]
    fn albums_in_order_stay_gapless() {
        let p = Path::new;
        assert!(album_neighbours(p("A/X/03 - One.flac"), p("A/X/04 - Two.flac")));
        assert!(album_neighbours(p("A/X/1-09 One.flac"), p("A/X/1-10 Two.flac")));
        assert!(!album_neighbours(p("A/X/03 - One.flac"), p("A/X/07 - Two.flac")));
        assert!(!album_neighbours(p("A/X/03 - One.flac"), p("A/Y/04 - Two.flac")));
        assert!(album_neighbours(p("A/X/One.flac"), p("A/X/Two.flac")));
    }

    #[test]
    fn silence_after_a_song_is_found() {
        let mut s = tone(44_100, 440.0, 44_100);
        s.extend(vec![0.0; 2 * 44_100]);
        let e = audible_end(&s, 2, 44_100);
        assert!((44_000..46_400).contains(&e), "{e}");
        assert_eq!(audible_end(&[0.0; 2000], 2, 44_100), 0);
    }

    #[test]
    fn peaks_are_rounded_not_clipped() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert!(soft_limit(1.4) < 1.0 && soft_limit(1.4) > soft_limit(1.1));
        assert_eq!(soft_limit(-1.2), -soft_limit(1.2));
    }
}

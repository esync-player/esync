//! Listening to a song for the DJ's mood sets: how loud and dynamic it is,
//! its tempo, how bright it sounds, whether it leans major or minor, and
//! whether it builds from quiet to loud. Three 20-second stretches are
//! decoded (at a quarter, half and three quarters of the way through), mixed
//! to mono and brought down to about 11 kHz, so a song takes a fraction of a
//! second.

use crate::decode::Decoder;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the analysis heard. Raw measurements; the DJ compares them with the
/// rest of the library to place songs on a mood map.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Features {
    /// Average loudness, dB (RMS, full scale = 0).
    pub loudness_db: f32,
    /// Loud parts minus quiet parts, dB.
    pub dynamics_db: f32,
    /// Beats per minute (60-180), 0 if no steady beat was found.
    pub tempo: f32,
    /// How sure the tempo is, 0-1.
    pub beat_strength: f32,
    /// Onsets (notes, hits) per second.
    pub onset_rate: f32,
    /// Spectral centroid, Hz: higher sounds brighter.
    pub brightness: f32,
    /// Major (+) or minor (-), -1..1, from how the notes fit key profiles.
    pub mode: f32,
    /// The best-fitting key's tonic, 0 = C.
    pub key: u8,
    /// Late loudness minus early loudness, dB: a song that builds.
    pub build_db: f32,
}

/// Bump when the measurements change, so songs are analysed again.
pub const VERSION: u32 = 1;

const RATE: f32 = 11_025.0;
const WIN: usize = 2048;
const HOP: usize = 512;

pub fn analyze(path: &Path) -> Result<Features> {
    let mut d = Decoder::open(path)?;
    let dur = d.duration_ms().unwrap_or(0);
    let src_rate = d.format.rate as f32;
    let ch = d.format.channels.max(1) as usize;
    let step = (src_rate / RATE).round().max(1.0) as usize;
    let rate = src_rate / step as f32;
    let want = (20.0 * rate) as usize;
    let mut parts: Vec<Vec<f32>> = Vec::new();
    let starts: Vec<u64> = if dur > 90_000 { vec![dur / 4, dur / 2, dur * 3 / 4 - 20_000] } else { vec![0] };
    let mut buf = Vec::new();
    for s in starts {
        if s > 0 && d.seek(s).is_err() {
            continue;
        }
        let mut mono: Vec<f32> = Vec::with_capacity(want);
        let mut acc = (0.0f32, 0usize);
        while mono.len() < want && d.next_chunk(&mut buf)? {
            for f in buf.chunks_exact(ch) {
                acc.0 += f.iter().sum::<f32>() / ch as f32;
                acc.1 += 1;
                if acc.1 == step {
                    mono.push(acc.0 / step as f32);
                    acc = (0.0, 0);
                }
            }
        }
        if mono.len() > WIN * 4 {
            parts.push(mono);
        }
    }
    if parts.is_empty() {
        return Err(Error::Decode("too short to analyse".into()));
    }
    Ok(features(&parts, rate))
}

/// Measure decoded mono stretches at `rate` Hz.
pub fn features(parts: &[Vec<f32>], rate: f32) -> Features {
    let window: Vec<f32> = (0..WIN).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WIN as f32).cos()).collect();
    let mut frame_db: Vec<f32> = Vec::new();
    let mut part_db: Vec<f32> = Vec::new();
    let mut chroma = [0f64; 12];
    let (mut cen_sum, mut cen_w) = (0f64, 0f64);
    let mut tempo_votes: Vec<(f32, f32)> = Vec::new();
    let mut onsets = 0usize;
    let mut secs = 0f32;
    let bin_hz = rate / WIN as f32;
    for part in parts {
        let mut prev: Vec<f32> = vec![0.0; WIN / 2];
        let mut flux: Vec<f32> = Vec::new();
        let mut energy = 0f64;
        let mut n_frames = 0usize;
        let mut start = 0;
        while start + WIN <= part.len() {
            let f = &part[start..start + WIN];
            let rms = (f.iter().map(|x| x * x).sum::<f32>() / WIN as f32).sqrt();
            frame_db.push(20.0 * rms.max(1e-6).log10());
            energy += (rms * rms) as f64;
            n_frames += 1;
            let mut re: Vec<f32> = f.iter().zip(&window).map(|(a, w)| a * w).collect();
            let mut im = vec![0f32; WIN];
            fft(&mut re, &mut im);
            let mut fl = 0f32;
            for k in 1..WIN / 2 {
                let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
                let lm = (1.0 + 100.0 * mag).ln();
                fl += (lm - prev[k]).max(0.0);
                prev[k] = lm;
                let hz = k as f32 * bin_hz;
                cen_sum += (hz * mag) as f64;
                cen_w += mag as f64;
                if (55.0..=2000.0).contains(&hz) {
                    let pc = ((12.0 * (hz / 440.0).log2()).round() as i32 + 9).rem_euclid(12) as usize; // 0 = C
                    chroma[pc] += (mag * mag) as f64;
                }
            }
            flux.push(fl);
            start += HOP;
        }
        part_db.push(10.0 * ((energy / n_frames.max(1) as f64).max(1e-12)).log10() as f32);
        secs += part.len() as f32 / rate;
        // Onsets: flux peaks above a local average.
        let fps = rate / HOP as f32;
        let w = (fps * 0.5) as usize;
        for i in 1..flux.len().saturating_sub(1) {
            let lo = i.saturating_sub(w);
            let hi = (i + w).min(flux.len());
            let mean = flux[lo..hi].iter().sum::<f32>() / (hi - lo) as f32;
            if flux[i] > flux[i - 1] && flux[i] >= flux[i + 1] && flux[i] > mean * 1.5 {
                onsets += 1;
            }
        }
        if let Some(t) = tempo_of(&flux, fps) {
            tempo_votes.push(t);
        }
    }
    let mut sorted = frame_db.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |p: f32| sorted.get(((sorted.len() as f32 - 1.0) * p) as usize).copied().unwrap_or(-120.0);
    let loud: Vec<f32> = sorted.iter().copied().filter(|&x| x > -70.0).collect();
    let loudness_db = if loud.is_empty() { -70.0 } else { loud.iter().sum::<f32>() / loud.len() as f32 };
    let (tempo, beat_strength) = if tempo_votes.is_empty() {
        (0.0, 0.0)
    } else {
        // The surest stretch's tempo.
        tempo_votes.iter().copied().fold((0.0, 0.0), |a, b| if b.1 > a.1 { b } else { a })
    };
    let (key, mode) = key_of(&chroma);
    Features {
        loudness_db,
        dynamics_db: pct(0.95) - pct(0.10).max(-70.0),
        tempo,
        beat_strength,
        onset_rate: onsets as f32 / secs.max(1.0),
        brightness: if cen_w > 0.0 { (cen_sum / cen_w) as f32 } else { 0.0 },
        mode,
        key,
        build_db: if part_db.len() >= 2 { part_db[part_db.len() - 1] - part_db[0] } else { 0.0 },
    }
}

/// Tempo from an onset envelope by autocorrelation, 60-180 BPM, with a mild
/// preference for 90-140. Returns (bpm, strength 0-1).
fn tempo_of(flux: &[f32], fps: f32) -> Option<(f32, f32)> {
    if flux.len() < 64 {
        return None;
    }
    let mean = flux.iter().sum::<f32>() / flux.len() as f32;
    let x: Vec<f32> = flux.iter().map(|v| v - mean).collect();
    let r0: f32 = x.iter().map(|v| v * v).sum();
    if r0 <= 0.0 {
        return None;
    }
    let (lo, hi) = ((fps * 60.0 / 180.0) as usize, (fps * 60.0 / 60.0) as usize);
    let mut best = (0usize, 0f32, 0f32);
    for lag in lo.max(1)..=hi.min(x.len() - 1) {
        let r: f32 = x[..x.len() - lag].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum::<f32>() / r0;
        let bpm = 60.0 * fps / lag as f32;
        let prior = (-((bpm / 115.0).log2().powi(2)) / (2.0 * 0.6f32.powi(2))).exp();
        if r * prior > best.2 {
            best = (lag, r, r * prior);
        }
    }
    (best.0 > 0).then(|| (60.0 * fps / best.0 as f32, best.1.clamp(0.0, 1.0)))
}

/// Krumhansl-Kessler key profiles: the best key, and major minus minor fit.
fn key_of(chroma: &[f64; 12]) -> (u8, f32) {
    const MAJ: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MIN: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let total: f64 = chroma.iter().sum();
    if total <= 0.0 {
        return (0, 0.0);
    }
    let corr = |p: &[f64; 12], t: usize| -> f64 {
        let xs: Vec<f64> = (0..12).map(|i| chroma[(i + t) % 12]).collect();
        let (mx, my) = (xs.iter().sum::<f64>() / 12.0, p.iter().sum::<f64>() / 12.0);
        let num: f64 = (0..12).map(|i| (xs[i] - mx) * (p[i] - my)).sum();
        let den = (xs.iter().map(|x| (x - mx).powi(2)).sum::<f64>() * p.iter().map(|y| (y - my).powi(2)).sum::<f64>()).sqrt();
        if den > 0.0 { num / den } else { 0.0 }
    };
    let (mut best_maj, mut best_min) = ((0usize, f64::MIN), (0usize, f64::MIN));
    for t in 0..12 {
        let (a, b) = (corr(&MAJ, t), corr(&MIN, t));
        if a > best_maj.1 {
            best_maj = (t, a);
        }
        if b > best_min.1 {
            best_min = (t, b);
        }
    }
    let key = if best_maj.1 >= best_min.1 { best_maj.0 } else { best_min.0 };
    (key as u8, (best_maj.1 - best_min.1).clamp(-1.0, 1.0) as f32)
}

/// In-place radix-2 FFT (length must be a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f32 = 11_025.0;

    /// A chord of `notes` (Hz) struck `bpm` times a minute, for `secs`.
    fn chord(notes: &[f32], bpm: f32, secs: f32, gain: f32) -> Vec<f32> {
        let n = (secs * R) as usize;
        let beat = (60.0 / bpm * R) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / R;
                let env = (-((i % beat) as f32 / R) * 8.0).exp();
                gain * env * notes.iter().map(|f| (2.0 * std::f32::consts::PI * f * t).sin()).sum::<f32>() / notes.len() as f32
            })
            .collect()
    }

    #[test]
    fn hears_tempo_mode_and_brightness() {
        // C major (C E G) at 120 BPM vs A minor (A C E) at 90 BPM.
        let major = chord(&[261.6, 329.6, 392.0, 523.3], 120.0, 20.0, 0.5);
        let minor = chord(&[220.0, 261.6, 329.6, 440.0], 90.0, 20.0, 0.5);
        let a = features(&[major], R);
        let b = features(&[minor], R);
        assert!((a.tempo - 120.0).abs() < 4.0, "{a:?}");
        assert!((b.tempo - 90.0).abs() < 4.0, "{b:?}");
        assert!(a.mode > b.mode, "major {a:?} minor {b:?}");
        assert_eq!(a.key, 0, "{a:?}");
        assert!(a.onset_rate > 1.5 && a.onset_rate < 3.0, "{a:?}");
        // Higher notes sound brighter.
        let high = features(&[chord(&[1046.5, 1318.5, 1568.0], 120.0, 20.0, 0.5)], R);
        assert!(high.brightness > a.brightness * 1.5);
    }

    #[test]
    fn hears_a_build() {
        let quiet = chord(&[261.6, 329.6, 392.0], 100.0, 20.0, 0.05);
        let loud = chord(&[261.6, 329.6, 392.0], 100.0, 20.0, 0.8);
        let f = features(&[quiet.clone(), loud.clone()], R);
        assert!(f.build_db > 15.0, "{f:?}");
        assert!(features(&[loud, quiet], R).build_db < -15.0);
    }

    #[test]
    fn fft_finds_a_tone() {
        let mut re: Vec<f32> = (0..256).map(|i| (2.0 * std::f32::consts::PI * 8.0 * i as f32 / 256.0).cos()).collect();
        let mut im = vec![0.0; 256];
        fft(&mut re, &mut im);
        let peak = (0..128).max_by(|&a, &b| re[a].hypot(im[a]).partial_cmp(&re[b].hypot(im[b])).unwrap()).unwrap();
        assert_eq!(peak, 8);
    }
}

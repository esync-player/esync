//! What the visualizer sees: decoded audio (before volume, EQ and
//! ReplayGain) indexed by its position in the decode stream, from a little
//! behind what is heard to as far ahead as has been decoded, so a frame can
//! be picked for "now" or several seconds ahead of it (a TV that lags).

use std::time::Instant;

const CAP: usize = 1 << 21; // ~47 s at 44.1 kHz, ~11 s at 192 kHz

pub struct VisRing {
    l: Vec<f32>,
    r: Vec<f32>,
    /// Stream frame just after the newest sample.
    end: u64,
    gen: u64,
    pub rate: u32,
    /// Stream frame being heard at `heard_at`, and whether it is advancing.
    heard: u64,
    heard_at: Instant,
    running: bool,
}

impl Default for VisRing {
    fn default() -> Self {
        Self { l: vec![0.0; CAP], r: vec![0.0; CAP], end: 0, gen: 0, rate: 44_100, heard: 0, heard_at: Instant::now(), running: false }
    }
}

impl VisRing {
    pub fn reset(&mut self, gen: u64) {
        self.gen = gen;
        self.end = 0;
        self.heard = 0;
        self.running = false;
    }

    /// Add interleaved frames that start at stream frame `start`.
    /// Generations only move forward; audio from an older one is ignored.
    pub fn push(&mut self, gen: u64, start: u64, rate: u32, samples: &[f32], channels: usize) {
        if gen < self.gen {
            return;
        }
        if gen > self.gen || start < self.end.saturating_sub(CAP as u64) {
            self.reset(gen);
        }
        self.rate = rate;
        // Silence written without us (padding, underruns).
        while self.end < start {
            let i = (self.end as usize) & (CAP - 1);
            self.l[i] = 0.0;
            self.r[i] = 0.0;
            self.end += 1;
        }
        let ch = channels.max(1);
        for (k, f) in samples.chunks_exact(ch).enumerate() {
            let pos = start + k as u64;
            let i = (pos as usize) & (CAP - 1);
            self.l[i] = f[0];
            self.r[i] = if ch > 1 { f[1] } else { f[0] };
            self.end = self.end.max(pos + 1);
        }
    }

    /// Forget audio from `pos` on (decoded ahead, then dropped).
    pub fn truncate(&mut self, gen: u64, pos: u64) {
        if gen == self.gen {
            self.end = self.end.min(pos);
        }
    }

    pub fn set_heard(&mut self, gen: u64, heard: u64, running: bool) {
        if gen < self.gen {
            return;
        }
        if gen > self.gen {
            self.reset(gen);
        }
        self.heard = heard;
        self.heard_at = Instant::now();
        self.running = running;
    }

    /// `n` frames ending `lead_ms` after what is being heard right now, as
    /// unsigned bytes (128 = silence), left then right. Missing audio reads
    /// as silence.
    pub fn bytes(&self, n: usize, lead_ms: u32) -> Vec<u8> {
        let mut now = self.heard;
        if self.running {
            now += (self.heard_at.elapsed().as_secs_f64() * self.rate as f64) as u64;
        }
        let end = (now + lead_ms as u64 * self.rate as u64 / 1000).min(self.end);
        let oldest = self.end.saturating_sub(CAP as u64);
        let mut out = vec![128u8; 2 * n];
        for k in 0..n {
            let Some(pos) = (end + k as u64).checked_sub(n as u64) else { continue };
            if pos < oldest || pos >= self.end {
                continue;
            }
            let i = (pos as usize) & (CAP - 1);
            out[k] = to_byte(self.l[i]);
            out[n + k] = to_byte(self.r[i]);
        }
        out
    }
}

/// Where the ring is: what is heard (plus a lead), as a stream frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisNow {
    pub gen: u64,
    /// Stream frame heard now plus the lead (may be past `end`).
    pub pos: u64,
    pub running: bool,
    pub rate: u32,
    /// Stream frame just after the newest decoded sample.
    pub end: u64,
}

impl VisRing {
    pub fn now(&self, lead_ms: u32) -> VisNow {
        let mut now = self.heard;
        if self.running {
            now += (self.heard_at.elapsed().as_secs_f64() * self.rate as f64) as u64;
        }
        VisNow { gen: self.gen, pos: now + lead_ms as u64 * self.rate as u64 / 1000, running: self.running, rate: self.rate, end: self.end }
    }

    /// `n` stereo frames from stream frame `from` (interleaved L R), or None
    /// if the generation moved on. Audio not decoded (yet, or any more)
    /// reads as silence.
    pub fn pcm(&self, gen: u64, from: u64, n: usize) -> Option<Vec<f32>> {
        if gen != self.gen {
            return None;
        }
        let oldest = self.end.saturating_sub(CAP as u64);
        let mut out = vec![0.0f32; 2 * n];
        for k in 0..n {
            let pos = from + k as u64;
            if pos < oldest || pos >= self.end {
                continue;
            }
            let i = (pos as usize) & (CAP - 1);
            out[2 * k] = self.l[i];
            out[2 * k + 1] = self.r[i];
        }
        Some(out)
    }
}

fn to_byte(s: f32) -> u8 {
    (s * 127.0 + 128.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_heard_with_lead_and_silence_for_gaps() {
        let mut v = VisRing::default();
        let ramp: Vec<f32> = (0..2000).flat_map(|i| [i as f32 / 2000.0, -(i as f32) / 2000.0]).collect();
        v.push(1, 0, 1000, &ramp, 2);
        v.set_heard(1, 1000, false);
        let b = v.bytes(4, 0);
        assert_eq!(&b[..4], &[to_byte(996.0 / 2000.0), to_byte(997.0 / 2000.0), to_byte(998.0 / 2000.0), to_byte(999.0 / 2000.0)]);
        assert_eq!(b[7], to_byte(-999.0 / 2000.0));
        // 500 ms ahead at 1 kHz = frame 1500.
        assert_eq!(v.bytes(1, 500)[0], to_byte(1499.0 / 2000.0));
        // Beyond what was written: clamped to the newest audio.
        assert_eq!(v.bytes(1, 5000)[0], to_byte(1999.0 / 2000.0));
        // A gap reads as silence.
        v.push(1, 3000, 1000, &[0.5, 0.5], 2);
        v.set_heard(1, 2500, false);
        assert_eq!(v.bytes(1, 0)[0], 128);
        // New generation (seek) starts clean.
        v.set_heard(2, 0, false);
        assert_eq!(v.bytes(2, 0), vec![128; 4]);
    }

    #[test]
    fn pcm_reads_by_position_and_knows_its_generation() {
        let mut v = VisRing::default();
        v.push(3, 0, 1000, &[0.1, 0.2, 0.3, 0.4, 0.5, 0.6], 2);
        v.set_heard(3, 1, false);
        let n = v.now(1000);
        assert_eq!((n.gen, n.pos, n.end, n.running), (3, 1001, 3, false));
        assert_eq!(v.pcm(3, 1, 3).unwrap(), vec![0.3, 0.4, 0.5, 0.6, 0.0, 0.0]);
        assert!(v.pcm(2, 0, 1).is_none());
    }
}

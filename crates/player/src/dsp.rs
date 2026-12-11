//! Equalizer, ReplayGain and volume.

use serde::{Deserialize, Serialize};

/// Centre frequencies of the 10 bands (the classic Winamp layout).
pub const EQ_BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqSettings {
    pub enabled: bool,
    /// Preamp in dB.
    pub preamp: f32,
    /// Gain per band in dB, -12..=12.
    pub bands: [f32; 10],
}

impl Default for EqSettings {
    fn default() -> Self {
        Self { enabled: false, preamp: 0.0, bands: [0.0; 10] }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    /// RBJ cookbook peaking filter.
    fn peaking(rate: f32, freq: f32, gain_db: f32, q: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * freq / rate;
        let alpha = w0.sin() / (2.0 * q);
        let cos = w0.cos();
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

/// Per-channel filter state (transposed direct form II).
#[derive(Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

pub struct Equalizer {
    rate: u32,
    channels: usize,
    filters: Vec<Biquad>,
    state: Vec<State>,
    preamp: f32,
    settings: EqSettings,
}

impl Equalizer {
    pub fn new(settings: EqSettings) -> Self {
        let mut e = Self { rate: 0, channels: 0, filters: Vec::new(), state: Vec::new(), preamp: 1.0, settings };
        e.configure(44_100, 2);
        e
    }

    pub fn set(&mut self, settings: EqSettings) {
        if settings != self.settings {
            self.settings = settings;
            let (r, c) = (self.rate, self.channels);
            self.rate = 0;
            self.configure(r, c);
        }
    }

    pub fn enabled(&self) -> bool {
        self.settings.enabled
    }

    fn configure(&mut self, rate: u32, channels: usize) {
        if rate == self.rate && channels == self.channels {
            return;
        }
        self.rate = rate;
        self.channels = channels;
        self.preamp = db_to_gain(self.settings.preamp);
        self.filters = EQ_BANDS
            .iter()
            .zip(self.settings.bands)
            .filter(|(f, g)| g.abs() > 0.01 && **f < rate as f32 * 0.45)
            .map(|(&f, g)| Biquad::peaking(rate as f32, f, g.clamp(-12.0, 12.0), 1.41))
            .collect();
        self.state = vec![State::default(); self.filters.len() * channels];
    }

    pub fn process(&mut self, rate: u32, channels: usize, samples: &mut [f32]) {
        if !self.settings.enabled {
            return;
        }
        self.configure(rate, channels);
        let nf = self.filters.len();
        for frame in samples.chunks_exact_mut(channels) {
            for (c, s) in frame.iter_mut().enumerate() {
                let mut x = *s * self.preamp;
                for (i, f) in self.filters.iter().enumerate() {
                    let st = &mut self.state[c * nf + i];
                    let y = f.b0 * x + st.z1;
                    st.z1 = f.b1 * x - f.a1 * y + st.z2;
                    st.z2 = f.b2 * x - f.a2 * y;
                    x = y;
                }
                *s = x;
            }
        }
    }
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Linear gain for a track: ReplayGain (with its peak, so a quiet track
/// isn't pushed into clipping) times the preamp for untagged tracks.
pub fn replay_gain(mode: ReplayGainMode, rg: &crate::decode::ReplayGain, untagged_db: f32) -> f32 {
    let (gain, peak) = match mode {
        ReplayGainMode::Off => return 1.0,
        ReplayGainMode::Track => (rg.track_gain.or(rg.album_gain), rg.track_peak.or(rg.album_peak)),
        ReplayGainMode::Album => (rg.album_gain.or(rg.track_gain), rg.album_peak.or(rg.track_peak)),
    };
    match gain {
        Some(db) => {
            let g = db_to_gain(db);
            match peak {
                Some(p) if p > 0.0 => g.min(1.0 / p),
                _ => g,
            }
        }
        None => db_to_gain(untagged_db),
    }
}

/// Volume slider (0..=1) to gain, on a curve that sounds even across the range.
pub fn volume_gain(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    v * v * v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms_of_sine(eq: &mut Equalizer, freq: f32) -> f32 {
        let rate = 44_100;
        let mut s: Vec<f32> = (0..rate * 2).map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.25).collect();
        eq.process(rate as u32, 1, &mut s);
        let tail = &s[rate..];
        (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt()
    }

    #[test]
    fn flat_eq_changes_nothing_and_a_band_boosts_its_frequency() {
        let mut flat = Equalizer::new(EqSettings { enabled: true, ..Default::default() });
        let base = rms_of_sine(&mut flat, 1000.0);
        assert!((base - 0.25 / 2f32.sqrt()).abs() < 1e-3);

        let mut bands = [0.0; 10];
        bands[5] = 6.0; // 1 kHz
        let mut eq = Equalizer::new(EqSettings { enabled: true, preamp: 0.0, bands });
        let boosted = rms_of_sine(&mut eq, 1000.0);
        let ratio_db = 20.0 * (boosted / base).log10();
        assert!((ratio_db - 6.0).abs() < 0.3, "{ratio_db}");
        let far = rms_of_sine(&mut eq, 60.0);
        assert!((20.0 * (far / base).log10()).abs() < 0.3);
    }

    #[test]
    fn replay_gain_respects_peak() {
        let rg = crate::decode::ReplayGain { track_gain: Some(6.0), track_peak: Some(0.8), ..Default::default() };
        assert!((replay_gain(ReplayGainMode::Track, &rg, 0.0) - 1.25).abs() < 1e-4);
        assert_eq!(replay_gain(ReplayGainMode::Off, &rg, 0.0), 1.0);
        let none = crate::decode::ReplayGain::default();
        assert!((replay_gain(ReplayGainMode::Album, &none, -6.0) - 0.501).abs() < 1e-3);
    }
}

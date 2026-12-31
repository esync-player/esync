//! Listening to a song the way a person would describe it: a model turns ten
//! stretches of ten seconds, spread over the whole song, into numbers that
//! sit close to the numbers of words like "sultry, slow late-night groove".
//!
//! The model is vibe-embed v1.2 (Apache-2.0). It takes plain 32 kHz sound and
//! runs on ONNX Runtime, which comes with the DJ's voice program.

use crate::decode::Decoder;
use crate::{Error, Result};
use ort::{session::Session, value::Tensor};
use std::path::Path;

const RATE: u32 = 32_000;
const STRETCH: usize = 10 * RATE as usize;
const STRETCHES: u64 = 10;
/// A last stretch shorter than this is left out.
const SHORTEST: usize = 2 * RATE as usize;

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Decode(format!("listening: {e}"))
}

pub struct Listener {
    session: Session,
}

impl Listener {
    /// `engine` is the ONNX Runtime library, `model` the model file. The
    /// first engine loaded is the one used until the app closes.
    pub fn load(engine: &Path, model: &Path, threads: usize) -> Result<Listener> {
        use std::sync::OnceLock;
        static ENV: OnceLock<std::result::Result<ort::environment::Environment, String>> = OnceLock::new();
        let env = ENV.get_or_init(|| ort::init_from(engine).map_err(|e| e.to_string())?.build().map_err(|e| e.to_string())).as_ref().map_err(failed)?;
        let session = Session::builder(env).map_err(failed)?.with_intra_threads(threads.max(1)).map_err(failed)?.commit_from_file(model).map_err(failed)?;
        Ok(Listener { session })
    }

    /// The numbers for one stretch of 32 kHz mono sound.
    fn hear(&mut self, wave: Vec<f32>) -> Result<Vec<f32>> {
        let n = wave.len();
        let x = Tensor::from_array(([1usize, n], wave)).map_err(failed)?;
        let out = self.session.run(ort::inputs!["audio_32k" => x]).map_err(failed)?;
        let (_, v) = out[0].try_extract_tensor::<f32>().map_err(failed)?;
        Ok(unit(v.to_vec()))
    }

    /// The numbers for a whole song.
    pub fn song(&mut self, path: &Path) -> Result<Vec<f32>> {
        let mut sum: Vec<f32> = Vec::new();
        for w in stretches(path)? {
            let v = self.hear(w)?;
            if sum.is_empty() {
                sum = v;
            } else {
                sum.iter_mut().zip(v).for_each(|(a, b)| *a += b);
            }
        }
        if sum.is_empty() {
            return Err(Error::Decode("too short to listen to".into()));
        }
        Ok(unit(sum))
    }
}

fn unit(mut v: Vec<f32>) -> Vec<f32> {
    let len = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    v.iter_mut().for_each(|x| *x /= len);
    v
}

/// The stretches of a song to listen to, as 32 kHz mono.
fn stretches(path: &Path) -> Result<Vec<Vec<f32>>> {
    let mut d = Decoder::open(path)?;
    let dur = d.duration_ms().unwrap_or(0);
    let (rate, ch) = (d.format.rate, d.format.channels.max(1) as usize);
    let mut buf: Vec<f32> = Vec::new();
    // Up to `secs` of mono sound from here, at the song's own rate.
    let mut take = |d: &mut Decoder, secs: usize| -> Result<Vec<f32>> {
        let want = secs * rate as usize;
        let mut mono: Vec<f32> = Vec::with_capacity(want + 8192);
        while mono.len() < want && d.next_chunk(&mut buf)? {
            mono.extend(buf.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
        }
        mono.truncate(want);
        Ok(mono)
    };
    let mut out = Vec::new();
    if dur >= 110_000 {
        // From 5% in to 95%, evenly.
        let (from, to) = (dur / 20, dur - dur / 20 - 10_000);
        for k in 0..STRETCHES {
            if d.seek(from + (to - from) * k / (STRETCHES - 1)).is_err() {
                continue;
            }
            out.push(resample(&take(&mut d, 10)?, rate));
        }
    } else {
        let all = resample(&take(&mut d, 110)?, rate);
        out.extend(all.chunks(STRETCH).map(<[f32]>::to_vec));
    }
    let long: Vec<Vec<f32>> = out.into_iter().filter(|w| w.len() >= SHORTEST).collect();
    Ok(long)
}

/// To 32 kHz, with a windowed sinc 16 zero crossings wide on each side.
fn resample(x: &[f32], rate: u32) -> Vec<f32> {
    if rate == RATE || x.is_empty() {
        return x.to_vec();
    }
    let g = gcd(rate, RATE);
    // Output sample n sits at input position n * step / phases.
    let (step, phases) = ((rate / g) as usize, (RATE / g) as usize);
    let cut = (RATE as f64 / rate as f64).min(1.0) * 0.97;
    let half = (16.0 / cut).ceil() as isize;
    let table: Vec<Vec<f32>> = (0..phases)
        .map(|p| {
            let frac = p as f64 / phases as f64;
            let mut t: Vec<f64> = (-half + 1..=half)
                .map(|k| {
                    let d = k as f64 - frac;
                    let w = 0.5 + 0.5 * (std::f64::consts::PI * d / (half as f64 + 1.0)).cos();
                    let y = std::f64::consts::PI * d * cut;
                    w * if y.abs() < 1e-9 { 1.0 } else { y.sin() / y }
                })
                .collect();
            let sum: f64 = t.iter().sum();
            t.iter_mut().for_each(|v| *v /= sum);
            t.into_iter().map(|v| v as f32).collect()
        })
        .collect();
    let n = x.len() * phases / step;
    (0..n)
        .map(|i| {
            let at = i * step;
            let (base, t) = ((at / phases) as isize - half + 1, &table[at % phases]);
            if base >= 0 && base as usize + t.len() <= x.len() {
                x[base as usize..base as usize + t.len()].iter().zip(t).map(|(a, b)| a * b).sum()
            } else {
                t.iter().enumerate().map(|(k, b)| usize::try_from(base + k as isize).ok().and_then(|j| x.get(j)).map_or(0.0, |a| a * b)).sum()
            }
        })
        .collect()
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: u32, secs: f64) -> Vec<f32> {
        (0..(rate as f64 * secs) as usize).map(|i| (0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64).sin()) as f32).collect()
    }

    #[test]
    fn resampling_keeps_the_tone_and_drops_what_wont_fit() {
        for rate in [44_100, 48_000, 96_000, 22_050] {
            let y = resample(&sine(1000.0, rate, 1.0), rate);
            let want = sine(1000.0, RATE, 1.0);
            assert!(y.len().abs_diff(want.len()) <= 1, "{rate}: {}", y.len());
            let worst = (500..y.len() - 500).map(|i| (y[i] - want[i]).abs()).fold(0.0, f32::max);
            assert!(worst < 0.01, "{rate}: {worst}");
        }
        let y = resample(&sine(20_000.0, 48_000, 1.0), 48_000);
        assert!(y[500..y.len() - 500].iter().all(|v| v.abs() < 0.01));
    }

    /// Against the model's own reference. LISTEN_ENGINE is ONNX Runtime,
    /// LISTEN_MODEL the model and LISTEN_REF its 512 numbers, one a line, for
    /// a sweep from 220 Hz.
    #[test]
    #[ignore]
    fn the_real_model_hears_the_reference() {
        let var = |k: &str| std::env::var(k).unwrap();
        let mut l = Listener::load(Path::new(&var("LISTEN_ENGINE")), Path::new(&var("LISTEN_MODEL")), 1).unwrap();
        let sweep: Vec<f32> = (0..STRETCH).map(|i| i as f64 / RATE as f64).map(|t| (0.1 * (2.0 * std::f64::consts::PI * (220.0 * t + 50.0 * t * t)).sin()) as f32).collect();
        let got = l.hear(sweep).unwrap();
        let want = unit(std::fs::read_to_string(var("LISTEN_REF")).unwrap().lines().map(|x| x.parse().unwrap()).collect());
        let cos: f32 = got.iter().zip(&want).map(|(a, b)| a * b).sum();
        assert!(cos > 0.999, "{cos}");
    }
}

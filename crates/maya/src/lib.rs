//! The DJ's studio voice (Maya1, Apache-2.0).
//!
//! Maya1 is a 3B speech model that runs on llama.cpp like any other model.
//! It doesn't write audio: it writes SNAC codes (7 tokens per 85 ms frame).
//! This crate builds its prompt, reads the codes out of its reply, and turns
//! them into 24 kHz audio with the SNAC decoder (MIT), in Rust on the
//! processor, so no Python or extra runtime is needed.
//!
//! The voice is described in words ("a thick British accent, deep, husky,
//! late-night radio DJ"), and the text may carry tags like `<chuckle>` or
//! `<laugh>`.

use candle_core::{DType, Device, Tensor};
use candle_transformers::models::snac;
use std::collections::HashMap;
use std::path::Path;

/// Output sample rate.
pub const RATE: u32 = 24_000;

/// The default studio voice.
pub const DEFAULT_DESCRIPTION: &str =
    "Male voice in his 40s with a thick British accent. Deep pitch, warm husky timbre, energetic late-night radio DJ delivery, clear diction.";

/// Tags Maya1 performs instead of reading out. Any other `<...>` is removed.
pub const TAGS: &[&str] = &["laugh", "laugh_harder", "chuckle", "giggle", "sigh", "gasp", "whisper", "exhale", "cry", "scream", "angry", "excited", "sarcastic", "curious", "sing", "snort", "groan"];

const START_OF_HUMAN: i64 = 128_259;
const BEGIN_OF_TEXT: i64 = 128_000;
const END_OF_TEXT: i64 = 128_009;
const END_OF_HUMAN: i64 = 128_260;
const START_OF_AI: i64 = 128_261;
const START_OF_SPEECH: i64 = 128_257;
/// Maya1's end of speech.
pub const END_OF_SPEECH: i64 = 128_258;
const FIRST_CODE: i64 = 128_266;
const CODEBOOK: i64 = 4096;

/// Keep only the performance tags Maya1 knows; drop any other `<...>`.
pub fn tidy_tags(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(a) = rest.find('<') {
        out.push_str(&rest[..a]);
        let Some(b) = rest[a..].find('>') else {
            rest = &rest[a + 1..];
            continue;
        };
        let tag = rest[a + 1..a + b].trim().to_lowercase();
        if TAGS.contains(&tag.as_str()) {
            out.push_str(&format!("<{tag}>"));
        }
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Remove every `<...>` tag (for voices that would read them out).
pub fn strip_tags(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(a) = rest.find('<') {
        out.push_str(&rest[..a]);
        match rest[a..].find('>') {
            Some(b) => rest = &rest[a + b + 1..],
            None => rest = "",
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ").replace(" .", ".").replace(" ,", ",")
}

/// The llama.cpp `/completion` request for one line: Maya1's prompt as
/// token ids around the text, and the settings sample 05a was made with.
pub fn request(description: &str, text: &str, seed: u64) -> serde_json::Value {
    let desc = description.replace('"', "'");
    serde_json::json!({
        "prompt": [START_OF_HUMAN, BEGIN_OF_TEXT, format!("<description=\"{desc}\"> {}", tidy_tags(text)), END_OF_TEXT, END_OF_HUMAN, START_OF_AI, START_OF_SPEECH],
        "n_predict": 3000,
        "temperature": 0.4,
        "top_p": 0.9,
        "repeat_penalty": 1.1,
        "repeat_last_n": 64,
        "seed": seed,
        "return_tokens": true,
        "cache_prompt": false,
        "special": true,
        "stop": [],
    })
}

/// The SNAC frames in Maya1's reply tokens: up to the end of speech, codes
/// only, 7 per frame. `None` if they aren't valid codes.
pub fn frames(tokens: &[i64]) -> Option<Vec<[u32; 7]>> {
    let start = tokens.iter().position(|&t| t == START_OF_SPEECH).map_or(0, |i| i + 1);
    let body = &tokens[start..];
    let end = body.iter().position(|&t| t == END_OF_SPEECH).unwrap_or(body.len());
    let codes: Vec<i64> = body[..end].iter().copied().filter(|&t| t >= FIRST_CODE).map(|t| t - FIRST_CODE).collect();
    let n = codes.len() / 7;
    if n == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for f in codes.as_chunks::<7>().0 {
        let mut fr = [0u32; 7];
        for (k, &c) in f.iter().enumerate() {
            let v = c - k as i64 * CODEBOOK;
            if !(0..CODEBOOK).contains(&v) {
                return None;
            }
            fr[k] = v as u32;
        }
        out.push(fr);
    }
    Some(out)
}

/// The SNAC 24 kHz decoder, loaded from its `pytorch_model.bin`.
pub struct Decoder {
    model: snac::Model,
    device: Device,
}

impl Decoder {
    pub fn load(weights: &Path) -> Result<Self, String> {
        let cfg = snac::Config {
            sampling_rate: RATE as usize,
            encoder_dim: 48,
            encoder_rates: vec![2, 4, 8, 8],
            decoder_dim: 1024,
            decoder_rates: vec![8, 8, 4, 2],
            attn_window_size: None,
            codebook_size: CODEBOOK as usize,
            codebook_dim: 8,
            vq_strides: vec![4, 2, 1],
            noise: true,
            depthwise: true,
        };
        let device = Device::Cpu;
        let tensors: HashMap<String, Tensor> = candle_core::pickle::read_all(weights).map_err(|e| format!("Couldn't read the voice decoder: {e}"))?.into_iter().collect();
        let vb = candle_nn::VarBuilder::from_tensors(tensors, DType::F32, &device);
        let model = snac::Model::new(&cfg, vb).map_err(|e| format!("Couldn't load the voice decoder: {e}"))?;
        Ok(Decoder { model, device })
    }

    /// Audio (24 kHz mono, -1..1) for some frames.
    pub fn decode(&self, frames: &[[u32; 7]]) -> Result<Vec<f32>, String> {
        let mk = |v: Vec<u32>| Tensor::from_vec(v.clone(), (1, v.len()), &self.device);
        let l1: Vec<u32> = frames.iter().map(|f| f[0]).collect();
        let l2: Vec<u32> = frames.iter().flat_map(|f| [f[1], f[4]]).collect();
        let l3: Vec<u32> = frames.iter().flat_map(|f| [f[2], f[3], f[5], f[6]]).collect();
        let run = || -> candle_core::Result<Vec<f32>> {
            let (a, b, c) = (mk(l1)?, mk(l2)?, mk(l3)?);
            self.model.decode(&[&a, &b, &c])?.flatten_all()?.to_vec1::<f32>()
        };
        run().map_err(|e| format!("The voice decoder failed: {e}"))
    }
}

/// A 16-bit mono WAV file.
pub fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_prompt() {
        assert_eq!(tidy_tags("Right then <Chuckle> , a <b>banger</b> <laugh>"), "Right then <chuckle> , a banger <laugh>");
        assert_eq!(strip_tags("Right then <chuckle>, a banger."), "Right then, a banger.");
        let r = request("A \"thick\" British voice.", "Hi <sigh> there", 7);
        let p = r["prompt"].as_array().unwrap();
        assert_eq!(p[0], 128_259);
        assert_eq!(p[2], "<description=\"A 'thick' British voice.\"> Hi <sigh> there");
        assert_eq!(p.last().unwrap(), 128_257);
    }

    #[test]
    fn reads_frames() {
        // Two frames of codes, then end of speech and junk.
        let mut t = vec![START_OF_SPEECH];
        for f in 0..2i64 {
            for k in 0..7i64 {
                t.push(FIRST_CODE + k * CODEBOOK + f * 10 + k);
            }
        }
        t.extend([END_OF_SPEECH, FIRST_CODE + 5, 128_009]);
        assert_eq!(frames(&t).unwrap(), vec![[0, 1, 2, 3, 4, 5, 6], [10, 11, 12, 13, 14, 15, 16]]);
        // A code out of its slot's range is bad.
        let bad = vec![FIRST_CODE + 7 * CODEBOOK; 7];
        assert!(frames(&bad).is_none());
        assert!(frames(&[END_OF_SPEECH]).is_none());
        let w = wav(&[0.0, 1.0, -1.0], RATE);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(&w[44..], &[0, 0, 0xff, 0x7f, 0x01, 0x80]);
    }

    /// With `SNAC_WEIGHTS` pointing at the decoder's pytorch_model.bin.
    #[test]
    fn decodes_with_real_weights() {
        let Ok(p) = std::env::var("SNAC_WEIGHTS") else { return };
        let d = Decoder::load(Path::new(&p)).unwrap();
        let fr: Vec<[u32; 7]> = (0..12u32).map(|i| [i, i + 1, i + 2, i + 3, i + 4, i + 5, i + 6]).collect();
        let a = d.decode(&fr).unwrap();
        assert_eq!(a.len(), 12 * 2048);
        assert!(a.iter().all(|x| x.is_finite()));
    }
}

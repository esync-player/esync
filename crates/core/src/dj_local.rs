//! The classic DJ voice inside the app, for a phone: there it can't run the
//! voice program ([`crate::dj_voice`]) the way a computer does, so the same
//! engine (sherpa-onnx v2.0.3) is loaded as a library and called directly.
//!
//! The structs below are the engine's own, from its c-api.h. They must match
//! the pinned version exactly: check them again before changing it.

use crate::dj_say::Sayer;
use crate::dj_voice as dv;
use crate::{Error, Result};
use std::ffi::{c_char, c_void, CString};
use std::path::Path;
use std::ptr::null;

/// Fenrir, the DJ's default voice.
const VOICE: &str = "am_fenrir";
/// With the heaviest British accent.
const ACCENT: f32 = 1.5;
/// And a little deeper.
const DEPTH: u8 = 1;
/// Names the clips this voice makes; change it when they'd sound different.
pub const ID: &str = "local-fenrir-1";

type Str = *const c_char;

#[repr(C)]
struct Vits {
    paths: [Str; 4],
    scales: [f32; 3],
    dict_dir: Str,
}

#[repr(C)]
struct Matcha {
    paths: [Str; 5],
    scales: [f32; 2],
    dict_dir: Str,
}

#[repr(C)]
struct Kokoro {
    model: Str,
    voices: Str,
    tokens: Str,
    data_dir: Str,
    length_scale: f32,
    dict_dir: Str,
    lexicon: Str,
    lang: Str,
}

#[repr(C)]
struct Kitten {
    paths: [Str; 4],
    length_scale: f32,
    lexicon: Str,
}

#[repr(C)]
struct Zipvoice {
    paths: [Str; 6],
    scales: [f32; 4],
}

#[repr(C)]
struct Pocket {
    paths: [Str; 7],
    cache: i32,
}

#[repr(C)]
struct Supertonic {
    paths: [Str; 7],
}

#[repr(C)]
struct Model {
    vits: Vits,
    num_threads: i32,
    debug: i32,
    provider: Str,
    matcha: Matcha,
    kokoro: Kokoro,
    kitten: Kitten,
    zipvoice: Zipvoice,
    pocket: Pocket,
    supertonic: Supertonic,
}

#[repr(C)]
struct Config {
    model: Model,
    rule_fsts: Str,
    max_num_sentences: i32,
    rule_fars: Str,
    silence_scale: f32,
}

#[repr(C)]
struct Generation {
    silence_scale: f32,
    speed: f32,
    sid: i32,
    reference_audio: *const f32,
    reference_audio_len: i32,
    reference_sample_rate: i32,
    reference_text: Str,
    num_steps: i32,
    extra: Str,
    phoneme_codepoints: *const i32,
    phoneme_codepoints_lens: *const i32,
    phoneme_codepoints_num_sentences: i32,
    tokens: *const Str,
    tokens_lens: *const i32,
    tokens_num_sentences: i32,
}

#[repr(C)]
struct Audio {
    samples: *const f32,
    n: i32,
    sample_rate: i32,
}

type Create = unsafe extern "C" fn(*const Config) -> *const c_void;
type Destroy = unsafe extern "C" fn(*const c_void);
type Generate = unsafe extern "C" fn(*const c_void, Str, *const Generation, *const c_void, *mut c_void) -> *const Audio;
type DestroyAudio = unsafe extern "C" fn(*const Audio);

/// The voice, loaded and ready. It takes some hundreds of megabytes of
/// memory, so drop it when the DJ has nothing left to say.
pub struct Voice {
    tts: *const c_void,
    generate: Generate,
    destroy_audio: DestroyAudio,
    destroy: Destroy,
    sayer: Sayer,
    // Last, so it's unloaded after everything that came from it.
    _lib: libloading::Library,
}

// The engine isn't tied to the thread that made it; `say` takes `&mut self`,
// so only one thread uses it at a time.
unsafe impl Send for Voice {}

fn path(p: &Path) -> Result<CString> {
    CString::new(p.to_string_lossy().as_bytes()).map_err(|_| Error::Other("a path has a zero byte in it".into()))
}

/// The voice model in `kokoro`: the full one, or the smaller one.
fn model(kokoro: &Path) -> Option<std::path::PathBuf> {
    ["model.onnx", "model.int8.onnx"].iter().map(|n| kokoro.join(n)).find(|p| p.is_file())
}

impl Voice {
    /// `library` is the engine ("libsherpa-onnx-c-api.so"), `kokoro` the
    /// voice's folder, and `names` how to say names (name, sounds like).
    pub fn load(library: &Path, kokoro: &Path, names: &[(String, String)], threads: i32) -> Result<Voice> {
        let model = model(kokoro).ok_or_else(|| Error::Other("The DJ's voice isn't downloaded yet.".into()))?;
        let voices = dv::accent_voices(kokoro, dv::speaker_id(VOICE), false, ACCENT)?;
        let sayer = Sayer::load(kokoro, names);
        let (model, voices, tokens) = (path(&model)?, path(&voices)?, path(&kokoro.join("tokens.txt"))?);
        // It wants a dictionary even though the words are worked out here.
        let lexicon = path(&kokoro.join("lexicon-gb-en.txt"))?;
        let cannot = |e: libloading::Error| Error::Other(format!("The DJ's voice couldn't start: {e}"));
        // SAFETY: the engine is the pinned version these types were written
        // from. All zeros is valid for every struct (null and 0 mean "not set").
        unsafe {
            let lib = libloading::Library::new(library).map_err(cannot)?;
            let create: Create = *lib.get(b"SherpaOnnxCreateOfflineTts\0").map_err(cannot)?;
            let destroy: Destroy = *lib.get(b"SherpaOnnxDestroyOfflineTts\0").map_err(cannot)?;
            let generate: Generate = *lib.get(b"SherpaOnnxOfflineTtsGenerateWithConfig\0").map_err(cannot)?;
            let destroy_audio: DestroyAudio = *lib.get(b"SherpaOnnxDestroyOfflineTtsGeneratedAudio\0").map_err(cannot)?;
            let mut c: Config = std::mem::zeroed();
            c.model.kokoro.model = model.as_ptr();
            c.model.kokoro.voices = voices.as_ptr();
            c.model.kokoro.tokens = tokens.as_ptr();
            c.model.kokoro.lexicon = lexicon.as_ptr();
            c.model.kokoro.length_scale = 1.0;
            c.model.num_threads = threads;
            c.model.provider = c"cpu".as_ptr();
            c.max_num_sentences = 1;
            c.silence_scale = 0.2;
            let tts = create(&c);
            if tts.is_null() {
                return Err(Error::Other("The DJ's voice couldn't start.".into()));
            }
            Ok(Voice { tts, generate, destroy_audio, destroy, sayer, _lib: lib })
        }
    }

    /// Speak `text` into a WAV at `out`, levelled to sit with the music.
    pub fn say(&mut self, text: &str, out: &Path) -> Result<()> {
        let lines = self.sayer.line(&dv::strip_tags(text));
        if lines.is_empty() {
            return Err(Error::Other("There's nothing to say.".into()));
        }
        let sounds: Vec<Vec<i32>> = lines.iter().map(|l| l.chars().map(|c| c as i32).collect()).collect();
        let lens: Vec<i32> = sounds.iter().map(|s| s.len() as i32).collect();
        let flat = sounds.concat();
        // SAFETY: as in `load`; the arrays outlive the call, and the audio is
        // copied before it's given back.
        let (samples, rate) = unsafe {
            let mut g: Generation = std::mem::zeroed();
            g.silence_scale = 0.2;
            g.speed = 1.0;
            g.sid = dv::speaker_id(VOICE) as i32;
            g.phoneme_codepoints = flat.as_ptr();
            g.phoneme_codepoints_lens = lens.as_ptr();
            g.phoneme_codepoints_num_sentences = lens.len() as i32;
            let a = (self.generate)(self.tts, c"".as_ptr(), &g, null(), std::ptr::null_mut());
            if a.is_null() {
                return Err(Error::Other("The DJ's voice didn't speak.".into()));
            }
            let heard = if (*a).samples.is_null() || (*a).n <= 0 { Vec::new() } else { std::slice::from_raw_parts((*a).samples, (*a).n as usize).to_vec() };
            let rate = (*a).sample_rate;
            (self.destroy_audio)(a);
            (heard, rate)
        };
        if samples.is_empty() || rate <= 0 {
            return Err(Error::Other("The DJ's voice made no sound.".into()));
        }
        let wav = dv::level_wav_at(&float_wav(&samples, rate as u32), -18.0, 0.35, 0.6, dv::depth_factor(DEPTH))?;
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let part = out.with_extension("part");
        std::fs::write(&part, wav)?;
        std::fs::rename(&part, out)?;
        Ok(())
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        // SAFETY: made by `load`, and nothing uses it after this.
        unsafe { (self.destroy)(self.tts) }
    }
}

/// Mono samples as a 32-bit float WAV.
fn float_wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let len = samples.len() as u32 * 4;
    let mut w = Vec::with_capacity(44 + len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    for v in [3u16, 1] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 4).to_le_bytes());
    for v in [4u16, 32] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&len.to_le_bytes());
    samples.iter().for_each(|s| w.extend_from_slice(&s.to_le_bytes()));
    w
}

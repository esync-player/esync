//! The DJ's voice: a small language model on the PC writes each intro from
//! the set's facts, and a local text-to-speech voice reads it.
//!
//! Everything is free and offline once downloaded:
//! * **Words:** llama.cpp's `llama-server` (portable, no install) with a
//!   7-8B instruct model in GGUF form, on the graphics card.
//! * **Voice:** sherpa-onnx's `sherpa-onnx-offline-tts` with the Kokoro
//!   model, on the CPU (about 4x faster than real time).
//!
//! If either is missing or fails, the DJ falls back to its written intros
//! (and to text on screen), so a show always plays.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The default studio voice description.
pub const DEFAULT_STUDIO_DESCRIPTION: &str =
    "Male voice in his 40s with a thick British accent. Deep pitch, warm husky timbre, energetic late-night radio DJ delivery, clear diction.";

/// Performance tags the studio voice understands instead of reading aloud.
pub const STUDIO_TAGS: &[&str] = &["laugh", "laugh_harder", "chuckle", "giggle", "sigh", "gasp", "whisper", "exhale", "cry", "scream", "angry", "excited", "sarcastic", "curious", "sing", "snort", "groan"];

/// Keep only the performance tags the studio voice knows; drop any other `<...>`.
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
        if STUDIO_TAGS.contains(&tag.as_str()) {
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

/// A download the voice needs.
#[derive(Debug, Clone, Copy)]
pub struct Part {
    pub id: &'static str,
    pub label: &'static str,
    pub url: &'static str,
    /// Expected size in bytes, to show progress and catch truncated files.
    pub size: u64,
    /// Folder under the voice root it unpacks to (or the file name, for a bare file).
    pub dest: &'static str,
}

/// The voice program for this system. Pinned, so an update upstream can't break it.
#[cfg(target_os = "linux")]
const TTS_PROGRAM: Part = Part {
    id: "tts-program",
    label: "Voice program (sherpa-onnx)",
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-linux-x64-shared.tar.bz2",
    size: 29_936_514,
    dest: "sherpa",
};
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const TTS_PROGRAM: Part = Part {
    id: "tts-program",
    label: "Voice program (sherpa-onnx)",
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-win-x64-shared-MD-Release.tar.bz2",
    size: 27_162_680,
    dest: "sherpa",
};
#[cfg(target_os = "macos")]
const TTS_PROGRAM: Part = Part {
    id: "tts-program",
    label: "Voice program (sherpa-onnx)",
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-osx-universal2-shared.tar.bz2",
    size: 46_933_788,
    dest: "sherpa",
};

/// The voice program and model.
pub const TTS_PARTS: [Part; 2] = [
    TTS_PROGRAM,
    Part {
        id: "tts-model",
        label: "Voice model (Kokoro)",
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2",
        size: 349_886_476,
        dest: "kokoro",
    },
];

/// The voice for an Android phone, where the engine is part of the app.
pub const PHONE_PART: Part = Part { id: "phone-voice", label: "Fenrir's voice (Kokoro)", ..TTS_PARTS[1] };

/// What the phone needs out of that download (the rest is for Chinese and
/// American voices).
pub const PHONE_FILES: &[&str] = &["model.onnx", "voices.bin", "tokens.txt", "lexicon-gb-en.txt", "LICENSE"];

/// Windows with an NVIDIA card: llama.cpp's CUDA build, plus the CUDA
/// runtime it needs (both unpack into the same folder).
pub const LLM_PARTS_CUDA: [Part; 2] = [
    Part {
        id: "llm-program",
        label: "AI program (llama.cpp)",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/llama-b12931-bin-win-cuda-12.4-x64.zip",
        size: 375_361_342,
        dest: "llm",
    },
    Part {
        id: "llm-cuda",
        label: "Graphics card runtime (CUDA)",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/cudart-llama-bin-win-cuda-12.4-x64.zip",
        size: 391_443_627,
        dest: "llm",
    },
];

/// Windows without an NVIDIA card: the processor-only build (slower intros).
pub const LLM_PROGRAM_CPU: Part = Part {
    id: "llm-program",
    label: "AI program (llama.cpp)",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/llama-b12931-bin-win-cpu-x64.zip",
    size: 25_569_512,
    dest: "llm",
};

/// Mac: Apple silicon builds use the Mac's graphics (Metal).
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const LLM_PROGRAM_MAC: Part = Part {
    id: "llm-program",
    label: "AI program (llama.cpp)",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/llama-b12931-bin-macos-arm64.tar.gz",
    size: 17_056_774,
    dest: "llm",
};
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
pub const LLM_PROGRAM_MAC: Part = Part {
    id: "llm-program",
    label: "AI program (llama.cpp)",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/llama-b12931-bin-macos-x64.tar.gz",
    size: 12_769_237,
    dest: "llm",
};

/// Linux: the processor-only build.
#[cfg(target_os = "linux")]
pub const LLM_PROGRAM_LINUX: Part = Part {
    id: "llm-program",
    label: "AI program (llama.cpp)",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/llama-b12931-bin-ubuntu-x64.tar.gz",
    size: 23_727_716,
    dest: "llm",
};

/// Is there an NVIDIA graphics driver on this PC? (Its CUDA driver library
/// sits in System32.)
pub fn has_nvidia() -> bool {
    cfg!(windows) && std::env::var_os("SystemRoot").map(PathBuf::from).is_some_and(|r| r.join("System32").join("nvcuda.dll").is_file())
}

/// The AI program downloads for this computer.
pub fn llm_parts() -> Vec<Part> {
    #[cfg(target_os = "macos")]
    {
        vec![LLM_PROGRAM_MAC]
    }
    #[cfg(target_os = "linux")]
    {
        vec![LLM_PROGRAM_LINUX]
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        if has_nvidia() {
            LLM_PARTS_CUDA.to_vec()
        } else {
            vec![LLM_PROGRAM_CPU]
        }
    }
}

/// The language model itself (a bare file in `models/`).
pub const LLM_MODEL: Part = Part {
    id: "llm-model",
    label: "AI model (Llama 3.1 8B)",
    url: "https://huggingface.co/bartowski/Meta-Llama-3.1-8B-Instruct-GGUF/resolve/main/Meta-Llama-3.1-8B-Instruct-Q4_K_M.gguf",
    size: 4_920_739_232,
    dest: "Meta-Llama-3.1-8B-Instruct-Q4_K_M.gguf",
};

/// The studio voice (Maya1, a 3B speech model on llama.cpp) and the SNAC
/// decoder that turns its codes into audio. Both are bare files in `models/`.
pub const STUDIO_PARTS: [Part; 2] = [
    Part {
        id: "studio-model",
        label: "Studio voice (Maya1)",
        url: "https://huggingface.co/mradermacher/maya1-GGUF/resolve/main/maya1.Q8_0.gguf",
        size: 3_516_496_480,
        dest: "maya1.Q8_0.gguf",
    },
    Part {
        id: "studio-decoder",
        label: "Studio voice decoder (SNAC)",
        url: "https://huggingface.co/hubertsiuzdak/snac_24khz/resolve/main/pytorch_model.bin",
        size: 79_488_254,
        dest: "snac_24khz.bin",
    },
];

/// The model the DJ listens to songs with (vibe-embed v1.2, Apache-2.0), a
/// bare file in `models/`. It runs on the engine inside the voice program.
pub const EAR_MODEL: Part = Part {
    id: "ear-model",
    label: "Listening model (vibe-embed)",
    url: "https://huggingface.co/Divi19/vibe-embed/resolve/85ea0ccbce16e6c89a69b2f4f04825f3f9e72f7c/mn20_as/audio_encoder_int8.onnx",
    size: 35_325_949,
    dest: "vibe-embed-v1.2-audio-int8.onnx",
};

/// The voice program alone, for listening without a voice.
pub const EAR_ENGINE: Part = TTS_PROGRAM;

/// The voice id that means the studio voice.
pub const STUDIO_VOICE: &str = "maya";

/// The studio voice needs a graphics card: an NVIDIA one on Windows, or
/// Apple silicon. Elsewhere it would take minutes a line.
pub fn studio_available() -> bool {
    has_nvidia() || cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

/// Every download, in the order setup fetches them (voice first: it's small).
pub fn all_parts() -> Vec<Part> {
    let mut v = TTS_PARTS.to_vec();
    v.extend(llm_parts());
    v.push(LLM_MODEL);
    v
}

/// The ids of the downloads the AI (intros) needs on this computer.
pub fn llm_part_ids() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = llm_parts().iter().map(|p| p.id).collect();
    v.push(LLM_MODEL.id);
    v
}

/// Kokoro voices worth offering, with their speaker ids in kokoro-multi-lang-v1_0.
pub const VOICES: [(&str, u32, &str); 15] = [
    ("am_adam", 11, "Adam (US)"),
    ("am_michael", 16, "Michael (US)"),
    ("am_onyx", 17, "Onyx (deep US)"),
    ("am_fenrir", 14, "Fenrir (deep US)"),
    ("af_heart", 3, "Heart (US, female)"),
    ("bm_george", 26, "George (British)"),
    ("bm_daniel", 24, "Daniel (British)"),
    ("bm_fable", 25, "Fable (British)"),
    ("bm_lewis", 27, "Lewis (British)"),
    ("em_alex", 29, "Alex (Spanish)"),
    ("im_nicola", 36, "Nicola (Italian)"),
    ("pm_alex", 43, "Alex (Brazilian Portuguese)"),
    ("pm_santa", 44, "Santa (Brazilian Portuguese)"),
    ("hm_omega", 33, "Omega (Indian)"),
    ("hm_psi", 34, "Psi (Indian)"),
];

pub fn speaker_id(voice: &str) -> u32 {
    VOICES.iter().find(|v| v.0 == voice).map_or(16, |v| v.1)
}

/// Where everything lives under the voice root.
#[derive(Debug, Clone)]
pub struct Layout {
    pub root: PathBuf,
}

/// The first file called `name` under `dir` (archives unpack into a
/// versioned folder, so the exact path isn't known ahead).
pub fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    walkdir::WalkDir::new(dir).max_depth(5).into_iter().flatten().find(|e| e.file_type().is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case(name)).map(|e| e.into_path())
}

impl Layout {
    pub fn tts_exe(&self) -> Option<PathBuf> {
        let name = if cfg!(windows) { "sherpa-onnx-offline-tts.exe" } else { "sherpa-onnx-offline-tts" };
        find_file(&self.root.join("sherpa"), name)
    }
    /// The Kokoro folder (the one holding model.onnx).
    pub fn kokoro_dir(&self) -> Option<PathBuf> {
        find_file(&self.root.join("kokoro"), "model.onnx").and_then(|p| p.parent().map(Path::to_path_buf))
    }
    /// The engine the listening model runs on (ONNX Runtime), out of the
    /// voice program.
    pub fn ear_engine(&self) -> Option<PathBuf> {
        let fits = |n: &str| if cfg!(windows) { n == "onnxruntime.dll" } else if cfg!(target_os = "macos") { n.starts_with("libonnxruntime.") && n.ends_with(".dylib") } else { n.starts_with("libonnxruntime.so") };
        walkdir::WalkDir::new(self.root.join("sherpa")).max_depth(5).sort_by_file_name().into_iter().flatten().find(|e| e.path().is_file() && fits(&e.file_name().to_string_lossy().to_lowercase())).map(|e| e.into_path())
    }
    pub fn llm_server(&self) -> Option<PathBuf> {
        let name = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };
        find_file(&self.root.join("llm"), name)
    }
    pub fn llm_model(&self, file: &str) -> PathBuf {
        self.root.join("models").join(file)
    }
    /// Is this download already in place?
    pub fn installed(&self, part: &Part) -> bool {
        match part.id {
            "tts-program" => self.tts_exe().is_some(),
            "tts-model" | "phone-voice" => self.kokoro_dir().is_some(),
            "llm-program" => self.llm_server().is_some(),
            "llm-cuda" => !cfg!(windows) || find_file(&self.root.join("llm"), "cudart64_12.dll").is_some(),
            _ => self.llm_model(part.dest).is_file(),
        }
    }

    pub fn clips(&self) -> PathBuf {
        self.root.join("clips")
    }
}

/// Unpack a `.tar.bz2` or `.zip` into `dest`.
pub fn unpack(archive: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    let name = archive.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if name.ends_with(".zip") {
        let mut z = zip::ZipArchive::new(std::fs::File::open(archive)?).map_err(|e| Error::Other(format!("bad zip: {e}")))?;
        z.extract(dest).map_err(|e| Error::Other(format!("couldn't unzip: {e}")))?;
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        let dec = flate2::read::GzDecoder::new(std::io::BufReader::new(std::fs::File::open(archive)?));
        tar::Archive::new(dec).unpack(dest)?;
    } else if name.ends_with(".tar.bz2") {
        let dec = bzip2::read::BzDecoder::new(std::io::BufReader::new(std::fs::File::open(archive)?));
        let mut t = tar::Archive::new(dec);
        t.unpack(dest)?;
    } else {
        return Err(Error::Other(format!("don't know how to unpack {name}")));
    }
    Ok(())
}

/// Unpack only the files with these names from a `.tar.bz2` into `dest`,
/// side by side.
pub fn unpack_only(archive: &Path, dest: &Path, names: &[&str]) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    let dec = bzip2::read::BzDecoder::new(std::io::BufReader::new(std::fs::File::open(archive)?));
    for entry in tar::Archive::new(dec).entries()? {
        let mut entry = entry?;
        let name = entry.path()?.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if entry.header().entry_type().is_file() && names.contains(&name.as_str()) {
            entry.unpack(dest.join(name))?;
        }
    }
    match names.iter().find(|n| !dest.join(n).is_file()) {
        Some(n) => Err(Error::Other(format!("the download has no {n} in it"))),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------- words

/// How the language model is told to talk.
pub const SYSTEM_PROMPT: &str = "You are a warm, laid-back radio DJ introducing the next few songs on a personal music station built only from the listener's own library. \
Speak to the listener as \"you\". Write one or two short spoken sentences, at most 35 words, plain text, no emojis, no hashtags, no quotes, no stage directions, no sound effects. \
Use only the facts given; never invent facts about artists, songs, places or dates. Mention the first song by name.";

/// A British DJ who loves the job: one bit of everyday slang per intro, and
/// still nothing that isn't in the facts. (Tested against Llama 3.1 8B: one
/// slang word reads natural; "at most one" got three.)
const BRITISH: &str = "You're a British radio DJ who genuinely loves this job and this listener's music, and it shows. Talk like a real person from the UK, warm and a bit cheeky. \
Use exactly ONE bit of everyday British slang in the whole intro, just one word or phrase, never two (for example: right then, proper, cracking, absolute belter, get stuck in, mate, banger, chuffed, sorted, cheers). \
Don't say blimey. No swearing, no catchphrases. Sound genuinely excited to play these songs. \
Don't add years, albums, chart positions, nicknames, descriptions of the sound or anything else that isn't in the facts. One or two short sentences, under 40 words.";

/// The studio voice can laugh: allow one tag, written so it performs it.
const TAGS: &str = "You may add one <chuckle> right after the most playful phrase, written exactly like that; never more than one, and none if nothing is playful.";

/// The system prompt for a voice: `british` adds the slang, `tags` lets it chuckle.
pub fn system_prompt(british: bool, tags: bool) -> String {
    let mut s = SYSTEM_PROMPT.replace(" no stage directions, no sound effects.", if tags { " no stage directions." } else { " no stage directions, no sound effects." });
    if british {
        s.push(' ');
        s.push_str(BRITISH);
    }
    if tags {
        s.push(' ');
        s.push_str(TAGS);
    }
    s
}

/// Did the AI add a fact it wasn't given? A year, a chart claim or an
/// award that isn't in the prompt means it made it up, so the written
/// intro is used instead.
pub fn adds_facts(reply: &str, prompt: &str) -> bool {
    let p = prompt.to_lowercase();
    let r = reply.to_lowercase();
    let years = r.split(|c: char| !c.is_ascii_digit()).filter(|w| w.len() == 4 && (w.starts_with("19") || w.starts_with("20")));
    for y in years {
        if !p.contains(y) {
            return true;
        }
    }
    ["number one", "number 1", "no. 1", "chart", "grammy", "platinum", "billboard", "top ten", "top 10", "hit single"].iter().any(|w| r.contains(w) && !p.contains(w))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongFacts {
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub album: String,
}

/// The message for one set's intro.
/// `recent` are intros from earlier shows, which it shouldn't echo.
pub fn intro_prompt(title: &str, why: &str, songs: &[SongFacts], previous: Option<&str>, recent: &[String]) -> String {
    let list: Vec<String> = songs
        .iter()
        .map(|s| {
            let mut x = format!("\"{}\" by {}", s.title, s.artist);
            if let Some(y) = s.year {
                x.push_str(&format!(" ({y})"));
            }
            x
        })
        .collect();
    let mut p = format!("Set: {title}.\nWhy: {why}\nSongs, in order: {}.", list.join("; "));
    if let Some(prev) = previous {
        p.push_str(&format!("\nYour last intro was: {prev}\nDon't start the same way."));
    }
    if !recent.is_empty() {
        p.push_str("\nThings you've said in recent shows; don't reuse their openings or phrases:");
        for r in recent.iter().take(8) {
            p.push_str(&format!("\n- {r}"));
        }
    }
    p
}

/// The message for the show's opening line.
pub fn opener_prompt(time_of_day: &str, month: &str, set_titles: &[String]) -> String {
    // A show for later (on the iPod) doesn't know the time of day.
    let when = if time_of_day.is_empty() { format!("It's {month}; the listener may play this at any time of day, so don't mention the time.") } else { format!("It's {time_of_day} in {month}.") };
    format!(
        "Open the show. {when} Coming up: {}. Welcome the listener in one or two sentences and say this is all from their own library. Don't name songs.",
        set_titles.join("; ")
    )
}

/// Tidy a model's reply into something a voice can read: one paragraph, no
/// quotes, emojis, stage directions or markdown, at most ~45 words.
pub fn clean_reply(text: &str) -> Option<String> {
    let mut s: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // Drop "(laughs)", "*scratch*", "[music]".
    for (open, close) in [('(', ')'), ('*', '*'), ('[', ']')] {
        while let Some(a) = s.find(open) {
            let Some(b) = s[a + 1..].find(close) else { break };
            let inner = &s[a + 1..a + 1 + b];
            // Keep a parenthesised year or "feat." note; drop stage directions.
            if open == '(' && (inner.chars().all(|c| c.is_ascii_digit()) || inner.to_lowercase().starts_with("feat")) {
                break;
            }
            s.replace_range(a..a + b + 2, "");
        }
    }
    s.retain(|c| !matches!(c, '"' | '“' | '”' | '#' | '_' | '~') && (c.is_alphanumeric() || c.is_whitespace() || c.is_ascii_punctuation() || "’‘'–—…éèáàíóúñüöäçÉ".contains(c) || (!c.is_ascii() && c.is_alphabetic())));
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_start_matches(|c: char| !c.is_alphanumeric()).trim().to_string();
    if s.split_whitespace().count() < 4 {
        return None;
    }
    // Cut at a sentence end within ~45 words.
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.len() <= 45 {
        return Some(s);
    }
    let cut = words[..45].join(" ");
    match cut.rfind(['.', '!', '?']) {
        Some(i) if i > 20 => Some(cut[..=i].to_string()),
        _ => Some(format!("{}.", cut.trim_end_matches([',', ';', ':']))),
    }
}

// ---------------------------------------------------------------- accent strength

/// Floats per voice in Kokoro v1.0's voices.bin (510 positions x 256).
const VOICE_FLOATS: usize = 510 * 256;

/// A voices.bin where voice `sid` leans further toward a British accent:
/// `voice + strength x (mean British - mean American)`, using the voices of
/// the same gender (male: bm 24-27 vs am 11-18; female: bf 20-23 vs af 0-10).
/// Written once per voice and strength next to the original; returns its path.
pub fn accent_voices(kokoro: &Path, sid: u32, female: bool, strength: f32) -> Result<PathBuf> {
    let src = kokoro.join("voices.bin");
    if strength <= 0.0 {
        return Ok(src);
    }
    let out = kokoro.join(format!("voices-accent-{sid}-{:.0}.bin", strength * 100.0));
    if out.is_file() {
        return Ok(out);
    }
    let bytes = std::fs::read(&src)?;
    let mut v: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c)).collect();
    let n_voices = v.len() / VOICE_FLOATS;
    let (brit, amer): (Vec<usize>, Vec<usize>) = if female { ((20..=23).collect(), (0..=10).collect()) } else { ((24..=27).collect(), (11..=18).collect()) };
    if (sid as usize) >= n_voices || brit.iter().chain(&amer).any(|&i| i >= n_voices) {
        return Err(Error::Other("unexpected voices.bin layout".into()));
    }
    let base = sid as usize * VOICE_FLOATS;
    for i in 0..VOICE_FLOATS {
        let mean = |ids: &[usize]| ids.iter().map(|&s| v[s * VOICE_FLOATS + i] as f64).sum::<f64>() / ids.len() as f64;
        let d = mean(&brit) - mean(&amer);
        v[base + i] = (v[base + i] as f64 + strength as f64 * d) as f32;
    }
    let tmp = out.with_extension("part");
    let mut w = Vec::with_capacity(bytes.len());
    for x in v {
        w.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::write(&tmp, w)?;
    std::fs::rename(&tmp, &out)?;
    Ok(out)
}

// ---------------------------------------------------------------- reading aloud

const ONES: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

fn under_100(n: u64) -> String {
    if n < 20 {
        ONES[n as usize].to_string()
    } else if n.is_multiple_of(10) {
        TENS[(n / 10) as usize].to_string()
    } else {
        format!("{}-{}", TENS[(n / 10) as usize], ONES[(n % 10) as usize])
    }
}

/// A whole number in words ("one hundred and five").
pub fn number_words(n: u64) -> String {
    match n {
        0..=99 => under_100(n),
        100..=999 => {
            let rest = n % 100;
            format!("{} hundred{}", ONES[(n / 100) as usize], if rest > 0 { format!(" and {}", under_100(rest)) } else { String::new() })
        }
        1000..=999_999 => {
            let rest = n % 1000;
            let tail = match rest {
                0 => String::new(),
                1..=99 => format!(" and {}", under_100(rest)),
                _ => format!(" {}", number_words(rest)),
            };
            format!("{} thousand{tail}", number_words(n / 1000))
        }
        _ => n.to_string(),
    }
}

/// A year the way a DJ says it: "nineteen ninety-five", "twenty sixteen",
/// "two thousand and five", "nineteen hundred".
pub fn year_words(y: u64) -> String {
    match y {
        2000..=2009 => format!("two thousand{}", if y > 2000 { format!(" and {}", ONES[(y - 2000) as usize]) } else { String::new() }),
        1100..=2099 => {
            let (hi, lo) = (y / 100, y % 100);
            match lo {
                0 => format!("{} hundred", under_100(hi)),
                1..=9 => format!("{} oh {}", under_100(hi), ONES[lo as usize]),
                _ => format!("{} {}", under_100(hi), under_100(lo)),
            }
        }
        _ => number_words(y),
    }
}

/// Make text safe for the voice, which silently skips digits and words it
/// has no pronunciation for: numbers and years become words ("1995" ->
/// "nineteen ninety-five", "'90s" -> "nineties"), "&" becomes "and", and a
/// contraction the voice doesn't know is spelled out ("Here's" -> "Here is").
/// `known` says whether the voice can say a (lower-case) word.
pub fn speakable(text: &str, known: &dyn Fn(&str) -> bool) -> String {
    let text = text.replace(" & ", " and ").replace("feat.", "featuring").replace("Feat.", "featuring");
    let mut out: Vec<String> = Vec::new();
    for raw in text.split_whitespace() {
        let start = raw.find(|c: char| c.is_alphanumeric() || c == '\'' || c == '’').unwrap_or(raw.len());
        let end = raw.rfind(|c: char| c.is_alphanumeric()).map_or(start, |i| i + raw[i..].chars().next().map_or(1, char::len_utf8));
        if start >= end {
            out.push(raw.to_string());
            continue;
        }
        let (pre, word, post) = (&raw[..start], &raw[start..end], &raw[end..]);
        let w = word.replace('’', "'");
        let lower = w.to_lowercase();
        let said: String = if let Some(d) = lower.strip_prefix('\'').and_then(|x| x.strip_suffix('s')).filter(|d| d.len() == 2 && d.chars().all(|c| c.is_ascii_digit())) {
            // '90s -> nineties, '00s -> two thousands
            let n: u64 = d.parse().unwrap_or(0);
            if n == 0 { "two thousands".into() } else { format!("{}ies", under_100(n).trim_end_matches('y')) }
        } else if let Some(d) = lower.strip_suffix('s').filter(|d| d.len() == 4 && d.chars().all(|c| c.is_ascii_digit())) {
            let y = year_words(d.parse().unwrap_or(0));
            if let Some(stem) = y.strip_suffix('y') { format!("{stem}ies") } else { format!("{y}s") }
        } else if let Some(d) = lower.strip_suffix("'s").filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())) {
            // "2005's" -> "two thousand and five" (the voice can't say "five's").
            let n: u64 = d.parse().unwrap_or(0);
            if d.len() == 4 && (1100..=2099).contains(&n) { year_words(n) } else { number_words(n) }
        } else if w.chars().all(|c| c.is_ascii_digit()) {
            let n: u64 = w.parse().unwrap_or(0);
            if w.len() == 4 && (1100..=2099).contains(&n) { year_words(n) } else { number_words(n) }
        } else if w.contains('\'') && !known(&lower) {
            let expand = [("n't", " not"), ("'re", " are"), ("'ve", " have"), ("'ll", " will"), ("'d", " would"), ("'m", " am"), ("'s", " is")];
            let mut e = w.clone();
            for (suf, full) in expand {
                if lower.ends_with(suf) {
                    let cut = w.len() - suf.len();
                    let base = if suf == "n't" && lower == "can't" { "can".to_string() } else if suf == "n't" && lower == "won't" { "will".to_string() } else { w[..cut].to_string() };
                    e = format!("{base}{full}");
                    break;
                }
            }
            e
        } else if !known(&lower) && known(&fold_accents(&lower)) {
            fold_accents(&w)
        } else {
            w.clone()
        };
        out.push(format!("{pre}{said}{post}"));
    }
    out.join(" ")
}

/// [`load_lexicon_words`], read once per file.
fn lexicon_words(path: &Path) -> std::sync::Arc<std::collections::HashSet<String>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<std::collections::HashSet<String>>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock().unwrap();
    c.entry(path.to_path_buf()).or_insert_with(|| Arc::new(load_lexicon_words(path))).clone()
}

/// Words the voice can say, from a Kokoro lexicon file (`word phonemes...` per line).
pub fn load_lexicon_words(path: &Path) -> std::collections::HashSet<String> {
    std::fs::read_to_string(path)
        .map(|s| s.lines().filter_map(|l| l.split_whitespace().next()).map(|w| w.to_lowercase()).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------- names

/// Names the voice's dictionary gets wrong (or doesn't know), and how
/// they're said. See [`names_lexicon`] for how a "sounds like" is written.
pub const BUILTIN_NAMES: &[(&str, &str)] = &[
    ("Bowie", "BEAU e"),
    ("Sade", "shah DAY"),
    ("Björk", "b YERK"),
    ("Sigur Rós", "SIG ur r OH s"),
    ("Beyoncé", "bee YON say"),
    ("Bon Iver", "bone e VAIR"),
    ("Portishead", "PORT is head"),
    ("Jamiroquai", "j uh MERE oh k why"),
    ("Sinéad", "shin AID"),
    ("deadmau5", "dead mouse"),
    ("Hozier", "HOE zee er"),
    ("Chvrches", "churches"),
    ("Khalid", "k uh LEED"),
    ("Ne-Yo", "knee YO"),
    ("Lorde", "lord"),
];

/// Single sounds that can be used in a "sounds like" between words.
const SOUNDS: &[(&str, &str)] = &[
    ("b", "b"), ("ch", "ʧ"), ("d", "d"), ("dh", "ð"), ("f", "f"), ("g", "ɡ"), ("h", "h"), ("j", "ʤ"), ("k", "k"), ("l", "l"),
    ("m", "m"), ("n", "n"), ("ng", "ŋ"), ("p", "p"), ("r", "ɹ"), ("s", "s"), ("sh", "ʃ"), ("t", "t"), ("th", "θ"), ("v", "v"),
    ("w", "w"), ("y", "j"), ("z", "z"), ("zh", "ʒ"),
];

/// Parts of a "sounds like": words, split on spaces and hyphens.
fn sound_parts(sounds: &str) -> Vec<&str> {
    sounds.split(|c: char| c.is_whitespace() || c == '-').filter(|p| !p.is_empty()).collect()
}

/// Phonemes for a "sounds like", from a Kokoro lexicon: each part is a
/// word the voice knows or a single sound (b, k, sh, y...). The part in
/// CAPITALS carries the stress (the first part, if none is). `Err` lists
/// the parts it doesn't know.
pub fn sounds_to_phonemes(sounds: &str, lexicon: &std::collections::HashMap<String, String>) -> std::result::Result<String, Vec<String>> {
    let parts = sound_parts(sounds);
    let caps = |p: &str| p.chars().any(char::is_alphabetic) && p.chars().all(|c| !c.is_lowercase());
    let any_caps = parts.iter().any(|p| caps(p) && p.chars().count() > 1);
    let mut out: Vec<String> = Vec::new();
    let mut missing = Vec::new();
    let mut stressed = false;
    for p in &parts {
        let mut low = p.to_lowercase();
        if low == "ee" && !lexicon.contains_key("ee") {
            low = "e".into(); // the American dictionary only knows the letter
        }
        let phon = SOUNDS.iter().find(|(s, _)| *s == low).map(|(_, ph)| ph.to_string()).or_else(|| lexicon.get(&low).cloned());
        let Some(phon) = phon else {
            missing.push(p.to_string());
            continue;
        };
        let main = if any_caps { caps(p) && p.chars().count() > 1 } else { !stressed && phon.contains('ˈ') };
        stressed |= main;
        out.push(if main {
            phon
        } else if low == "uh" {
            "ə".into() // an unstressed "uh" is the lazy vowel, as in "about"
        } else {
            phon.replace('ˈ', "ˌ")
        });
    }
    if missing.is_empty() && !out.is_empty() {
        Ok(out.join(" "))
    } else {
        Err(missing)
    }
}

/// A Kokoro lexicon as word -> phonemes.
pub fn load_lexicon(path: &Path) -> std::collections::HashMap<String, String> {
    std::fs::read_to_string(path)
        .map(|s| s.lines().filter_map(|l| l.split_once(' ')).map(|(w, p)| (w.to_lowercase(), p.trim().to_string())).collect())
        .unwrap_or_default()
}

/// The made-up word that stands in for a name in the text the voice reads.
pub(crate) fn name_key(name: &str) -> String {
    let h = blake3::hash(name.to_lowercase().as_bytes());
    let letters: String = h.as_bytes()[..8].iter().map(|b| (b'a' + b % 26) as char).collect();
    format!("zz{letters}")
}

/// A copy of `base` (a Kokoro lexicon file name) with an entry for each
/// name the voice can say, and the names to swap for their entries. Names
/// whose "sounds like" uses unknown parts are left out. Written once per
/// list next to the original; the result is cached.
pub fn names_lexicon(kokoro: &Path, base: &str, names: &[(String, String)]) -> Result<(PathBuf, Vec<(String, String)>)> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Entry = (PathBuf, Vec<(String, String)>);
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Entry>>> = OnceLock::new();
    if names.is_empty() {
        return Ok((kokoro.join(base), Vec::new()));
    }
    let mut key = String::from(base);
    for (n, s) in names {
        key.push_str(&format!("\u{0}{n}\u{1}{s}"));
    }
    let hash = &blake3::hash(key.as_bytes()).to_hex()[..10];
    let out = kokoro.join(format!("{}-names-{hash}.txt", base.trim_end_matches(".txt")));
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap();
    if let Some(e) = cache.get(&out) {
        if e.0.is_file() {
            return Ok(e.clone());
        }
    }
    let lexicon = load_lexicon(&kokoro.join(base));
    let mut extra = String::new();
    let mut swaps = Vec::new();
    for (name, sounds) in names {
        if name.trim().is_empty() {
            continue;
        }
        if let Ok(ph) = sounds_to_phonemes(sounds, &lexicon) {
            let k = name_key(name.trim());
            extra.push_str(&format!("{k} {ph}\n{k}'s {ph} z\n"));
            swaps.push((name.trim().to_string(), k));
        }
    }
    if !out.is_file() {
        let mut text = std::fs::read_to_string(kokoro.join(base))?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&extra);
        let tmp = out.with_extension("part");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &out)?;
    }
    // Longest first, so "Sigur Rós" wins over a shorter name inside it.
    swaps.sort_by_key(|(n, _)| std::cmp::Reverse(n.chars().count()));
    let e = (out.clone(), swaps);
    cache.insert(out, e.clone());
    Ok(e)
}

/// The names list to use: the built-in names, with the person's own
/// entries replacing them (or adding to them).
pub fn merged_names(own: &[(String, String)]) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = BUILTIN_NAMES.iter().filter(|(n, _)| !own.iter().any(|(o, _)| o.trim().eq_ignore_ascii_case(n))).map(|(n, s)| (n.to_string(), s.to_string())).collect();
    v.extend(own.iter().filter(|(n, s)| !n.trim().is_empty() && !s.trim().is_empty()).cloned());
    v
}

/// Swap each name in `text` (any case, whole words) for its stand-in word.
pub fn swap_names(text: &str, swaps: &[(String, String)]) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for (name, key) in swaps {
        // Accents don't matter: "Bjork" in a tag is still Björk.
        let pat: Vec<char> = fold_accents(name).chars().flat_map(char::to_lowercase).collect();
        let n = name.chars().count();
        if pat.len() != n {
            continue; // lowercasing changed its length; leave it be
        }
        let mut i = 0;
        while i + n <= chars.len() {
            let hit = chars[i..i + n].iter().zip(&pat).all(|(c, p)| fold_accents(&c.to_string()).to_lowercase() == p.to_string());
            let before = i == 0 || !chars[i - 1].is_alphanumeric();
            let after = i + n == chars.len() || !chars[i + n].is_alphanumeric();
            if hit && before && after {
                chars.splice(i..i + n, key.chars());
                i += key.len();
            } else {
                i += 1;
            }
        }
    }
    chars.into_iter().collect()
}

/// The voice's command line reaches it in the Windows code page, not
/// UTF-8, so pass plain ASCII: accents stripped, curly quotes and dashes
/// made plain, anything else dropped.
pub fn plain_ascii(text: &str) -> String {
    fold_accents(text)
        .chars()
        .filter_map(|c| match c {
            '‘' | '’' | '′' => Some("'".to_string()),
            '“' | '”' => Some("\"".to_string()),
            '–' | '—' => Some(",".to_string()),
            '…' => Some("...".to_string()),
            'ß' => Some("ss".to_string()),
            'æ' => Some("ae".to_string()),
            'œ' => Some("oe".to_string()),
            c if c.is_ascii() => Some(c.to_string()),
            c if c.is_whitespace() => Some(" ".to_string()),
            _ => None,
        })
        .collect()
}

/// Strip accents from Latin letters (Mötley -> Motley), for words the voice
/// doesn't know with them.
fn fold_accents(w: &str) -> String {
    w.chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'A',
            'Ç' => 'C',
            'È' | 'É' | 'Ê' | 'Ë' => 'E',
            'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
            'Ñ' => 'N',
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => 'O',
            'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
            'Ý' => 'Y',
            c => c,
        })
        .collect()
}

// ---------------------------------------------------------------- voice

/// Arguments for sherpa-onnx-offline-tts.
/// British voices (bf_*, bm_*) read with British pronunciation; the rest
/// with American.
pub fn lexicon_for(voice: &str) -> &'static str {
    if voice.starts_with("bf_") || voice.starts_with("bm_") {
        "lexicon-gb-en.txt"
    } else {
        "lexicon-us-en.txt"
    }
}

/// English voices (American or British) can be given a heavier British accent.
pub fn takes_accent(voice: &str) -> bool {
    ["am_", "af_", "bm_", "bf_"].iter().any(|p| voice.starts_with(p))
}

pub fn tts_args(kokoro: &Path, speaker: u32, speed: f32, out: &Path, text: &str) -> Vec<String> {
    tts_args_with(kokoro, speaker, "lexicon-us-en.txt", speed, out, text)
}

pub fn tts_args_with(kokoro: &Path, speaker: u32, lexicon: &str, speed: f32, out: &Path, text: &str) -> Vec<String> {
    let f = |n: &str| kokoro.join(n).display().to_string();
    let mut v = vec![
        format!("--kokoro-model={}", f("model.onnx")),
        format!("--kokoro-voices={}", f("voices.bin")),
        format!("--kokoro-tokens={}", f("tokens.txt")),
        format!("--kokoro-lexicon={},{}", f(lexicon), f("lexicon-zh.txt")),
        "--num-threads=4".into(),
        format!("--sid={speaker}"),
        format!("--output-filename={}", out.display()),
    ];
    if (speed - 1.0).abs() > 0.01 {
        v.push(format!("--kokoro-length-scale={:.2}", 1.0 / speed.clamp(0.5, 2.0)));
    }
    v.push(text.to_string());
    v
}

/// Speak `text` into a WAV file, then level it so it sits with the music.
/// How much deeper to make a voice: 0 = as recorded, 1 = a little, 2 = deeper and slower.
/// Done by playing the clip back slower (pitch and pace drop together).
pub fn depth_factor(depth: u8) -> f64 {
    match depth {
        0 => 1.0,
        1 => 0.94,
        _ => 0.89,
    }
}

/// Speak `text` into a WAV file, then level it so it sits with the music.
/// `depth` lowers the voice (see [`depth_factor`]).
pub fn speak_deep(exe: &Path, kokoro: &Path, voice: &str, depth: u8, text: &str, out: &Path) -> Result<()> {
    speak_with(exe, kokoro, voice, depth_factor(depth), 0.0, &[], text, out)
}

/// [`speak_deep`] with a heavier British accent (`accent` 0 = as recorded,
/// 0.5, 1.0, 1.5 = heaviest). Works on English voices: an American voice
/// with an accent reads with British pronunciation and leans British.
/// `names` says how to pronounce names (see [`names_lexicon`]).
#[allow(clippy::too_many_arguments)]
pub fn speak_styled(exe: &Path, kokoro: &Path, voice: &str, depth: u8, accent: f32, names: &[(String, String)], text: &str, out: &Path) -> Result<()> {
    speak_with(exe, kokoro, voice, depth_factor(depth), accent, names, text, out)
}

pub fn speak(exe: &Path, kokoro: &Path, voice: &str, text: &str, out: &Path) -> Result<()> {
    speak_with(exe, kokoro, voice, 1.0, 0.0, &[], text, out)
}

#[allow(clippy::too_many_arguments)]
fn speak_with(exe: &Path, kokoro: &Path, voice: &str, factor: f64, accent: f32, names: &[(String, String)], text: &str, out: &Path) -> Result<()> {
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let raw = out.with_extension("raw.wav");
    let accent = if takes_accent(voice) { accent } else { 0.0 };
    let lexicon = if accent > 0.0 { "lexicon-gb-en.txt" } else { lexicon_for(voice) };
    let (lexicon_path, swaps) = names_lexicon(kokoro, lexicon, names)?;
    let words = lexicon_words(&kokoro.join(lexicon));
    let text = swap_names(text, &swaps);
    let text = speakable(&text, &|w| words.contains(w) || w.starts_with("zz"));
    let text = plain_ascii(&text);
    let voices = if accent > 0.0 { accent_voices(kokoro, speaker_id(voice), voice.starts_with("bf_") || voice.starts_with("af_"), accent)? } else { kokoro.join("voices.bin") };
    let mut args = tts_args_with(kokoro, speaker_id(voice), lexicon, 1.0, &raw, &text);
    for a in &mut args {
        if a.starts_with("--kokoro-voices=") {
            *a = format!("--kokoro-voices={}", voices.display());
        } else if a.starts_with("--kokoro-lexicon=") {
            *a = format!("--kokoro-lexicon={},{}", lexicon_path.display(), kokoro.join("lexicon-zh.txt").display());
        }
    }
    let mut cmd = Command::new(exe);
    cmd.args(args);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir); // its DLLs sit next to it
        // Mac: its libraries are in ../lib.
        #[cfg(target_os = "macos")]
        if let Some(lib) = dir.parent().map(|p| p.join("lib")) {
            cmd.env("DYLD_LIBRARY_PATH", lib);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let o = cmd.output()?;
    if !o.status.success() || !raw.exists() {
        return Err(Error::Other(format!("the voice didn't speak: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or(""))));
    }
    let wav = std::fs::read(&raw)?;
    let _ = std::fs::remove_file(&raw);
    std::fs::write(out, level_wav_at(&wav, -18.0, 0.35, 0.6, factor)?)?;
    Ok(())
}

/// Read a mono/stereo WAV (16-bit PCM or 32-bit float), bring its loudness
/// to about `target_db` RMS (never past -1 dBFS peak), add `lead`/`tail`
/// seconds of silence, and write it back as 16-bit PCM.
pub fn level_wav(bytes: &[u8], target_db: f64, lead: f64, tail: f64) -> Result<Vec<u8>> {
    level_wav_at(bytes, target_db, lead, tail, 1.0)
}

/// [`level_wav`], also marking the result to play at `factor` × its speed
/// (below 1 makes the voice deeper and slower).
pub fn level_wav_at(bytes: &[u8], target_db: f64, lead: f64, tail: f64, factor: f64) -> Result<Vec<u8>> {
    let bad = || Error::Other("unreadable WAV from the voice".into());
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(bad());
    }
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let len = u32::from_le_bytes(bytes[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &bytes[i + 8..(i + 8 + len).min(bytes.len())];
        if id == b"fmt " {
            fmt = Some(body);
        } else if id == b"data" {
            data = Some(body);
        }
        i += 8 + len + (len & 1);
    }
    let (fmt, data) = (fmt.ok_or_else(bad)?, data.ok_or_else(bad)?);
    if fmt.len() < 16 {
        return Err(bad());
    }
    let format = u16::from_le_bytes([fmt[0], fmt[1]]);
    let channels = u16::from_le_bytes([fmt[2], fmt[3]]).max(1) as usize;
    let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
    let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
    let samples: Vec<f64> = match (format, bits) {
        (1, 16) => data.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0).collect(),
        (3, 32) | (0xFFFE, 32) => data.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c) as f64).collect(),
        _ => return Err(Error::Other(format!("unsupported WAV format {format}/{bits}"))),
    };
    let rms = (samples.iter().map(|x| x * x).sum::<f64>() / samples.len().max(1) as f64).sqrt();
    let peak = samples.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let mut gain = if rms > 1e-6 { 10f64.powf(target_db / 20.0) / rms } else { 1.0 };
    if peak * gain > 0.89 {
        gain = 0.89 / peak.max(1e-9);
    }
    // A mono voice is written as stereo (the same on both sides), so every
    // player puts it in the middle, not in one speaker.
    let (copies, channels) = if channels == 1 { (2, 2) } else { (1, channels) };
    let pad = |secs: f64| vec![0i16; (secs * rate as f64) as usize * channels];
    let mut out: Vec<i16> = pad(lead);
    out.extend(samples.iter().flat_map(|x| std::iter::repeat_n((x * gain * 32767.0).round().clamp(-32768.0, 32767.0) as i16, copies)));
    out.extend(pad(tail));
    let mut w = Vec::with_capacity(44 + out.len() * 2);
    let data_len = (out.len() * 2) as u32;
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&(channels as u16).to_le_bytes());
    let out_rate = ((rate as f64) * factor.clamp(0.7, 1.3)).round() as u32;
    w.extend_from_slice(&out_rate.to_le_bytes());
    w.extend_from_slice(&(out_rate * channels as u32 * 2).to_le_bytes());
    w.extend_from_slice(&((channels * 2) as u16).to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in out {
        w.extend_from_slice(&s.to_le_bytes());
    }
    Ok(w)
}

/// A stable file name for a clip of `text` in `voice`, so the same line
/// isn't rendered twice. `label` makes it readable in the player
/// ("DJ - Three from 1995 [3f2a…].wav").
pub fn clip_name(voice: &str, text: &str, label: &str) -> String {
    // "v2": clips are stereo now; older mono ones are made again.
    let hash = &blake3::hash(format!("v2\u{0}{voice}\u{0}{text}").as_bytes()).to_hex()[..10];
    let label = crate::fatname::sanitize_component(label.trim());
    let label: String = label.chars().take(60).collect();
    format!("DJ - {label} [{hash}].wav")
}

#[cfg(test)]
mod tests {
    #[test]
    fn slang_prompt_and_fact_check() {
        let plain = system_prompt(false, false);
        assert_eq!(plain, SYSTEM_PROMPT);
        let b = system_prompt(true, true);
        assert!(b.contains("exactly ONE bit of everyday British slang") && b.contains("<chuckle>") && !b.contains("no sound effects"));
        let prompt = "Set: Back to 1997. Songs: \"Paranoid Android\" by Radiohead (1997).";
        assert!(!adds_facts("Right then, back to 1997 with Paranoid Android.", prompt));
        assert!(adds_facts("Lolita from 1989, a proper banger.", prompt));
        assert!(adds_facts("A UK number one, this.", prompt));
        assert!(!adds_facts("Cracking stuff, mate.", prompt));
    }

    use super::*;

    #[test]
    fn names_become_phonemes_and_swap_in() {
        let lex: std::collections::HashMap<String, String> =
            [("beau", "b ˈ O"), ("ee", "ˈ i"), ("shah", "ʃ ˈ ɑ"), ("day", "d ˈ A"), ("yerk", "j ˈ ɜ ɹ k")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(sounds_to_phonemes("BEAU ee", &lex).unwrap(), "b ˈ O ˌ i");
        assert_eq!(sounds_to_phonemes("shah DAY", &lex).unwrap(), "ʃ ˌ ɑ d ˈ A");
        assert_eq!(sounds_to_phonemes("b YERK", &lex).unwrap(), "b j ˈ ɜ ɹ k");
        assert_eq!(sounds_to_phonemes("beau-ee", &lex).unwrap(), "b ˈ O ˌ i");
        assert_eq!(sounds_to_phonemes("blorp ee", &lex), Err(vec!["blorp".to_string()]));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("lexicon-us-en.txt"), "beau b ˈ O\ne ˈ i\nshah ʃ ˈ ɑ\nday d ˈ A\n").unwrap();
        let names = merged_names(&[("Sade".into(), "SHAH day".into()), ("Nobody".into(), "blorp".into())]);
        assert!(names.iter().any(|(n, s)| n == "Sade" && s == "SHAH day") && names.iter().filter(|(n, _)| n == "Sade").count() == 1);
        let (path, swaps) = names_lexicon(dir.path(), "lexicon-us-en.txt", &names).unwrap();
        let lexicon = std::fs::read_to_string(&path).unwrap();
        let bowie = &swaps.iter().find(|(n, _)| n == "Bowie").unwrap().1;
        assert!(lexicon.starts_with("beau ") && lexicon.contains(&format!("{bowie} b ˈ O ˌ i\n")) && lexicon.contains(&format!("{bowie}'s b ˈ O ˌ i z\n")));
        assert!(!swaps.iter().any(|(n, _)| n == "Nobody" || n == "Björk"), "unknown sounds are left out");
        let sade2 = swap_names("SADE and Sadé", &swaps);
        assert!(!sade2.contains("ade"), "{sade2}");
        let said = swap_names("A little David Bowie, then BOWIE's Sade. Bowies and Sadeness stay.", &swaps);
        let sade = &swaps.iter().find(|(n, _)| n == "Sade").unwrap().1;
        assert_eq!(said, format!("A little David {bowie}, then {bowie}'s {sade}. Bowies and Sadeness stay."));
        assert_eq!(speakable("Mötley Crüe", &|w| ["motley", "crue"].contains(&w)), "Motley Crue");
        assert_eq!(plain_ascii("Here’s Sigur Rós — “live”… 東京"), "Here's Sigur Ros , \"live\"... ");
    }

    #[test]
    fn cleans_replies() {
        assert_eq!(clean_reply("\"Here's Operand, from 2016.\" *scratch* 🎶 Enjoy!").as_deref(), Some("Here's Operand, from 2016. Enjoy!"));
        assert_eq!(clean_reply("(laughs) Up next, Glory Box (1995) by Portishead.").as_deref(), Some("Up next, Glory Box (1995) by Portishead."));
        assert_eq!(clean_reply("Okay!"), None);
        let long = "word ".repeat(30) + "end. " + &"more ".repeat(30);
        let c = clean_reply(&long).unwrap();
        assert!(c.ends_with("end."), "{c}");
    }

    #[test]
    fn prompts_carry_facts() {
        let songs = vec![
            SongFacts { title: "Subhuman".into(), artist: "Garbage".into(), year: Some(1995), album: "".into() },
            SongFacts { title: "Glory Box".into(), artist: "Portishead".into(), year: None, album: "".into() },
        ];
        let p = intro_prompt("Three from 1995", "All of these were released in 1995.", &songs, Some("Back to 1995."), &["Straight from your five-star shelf.".to_string()]);
        assert!(p.contains("\"Subhuman\" by Garbage (1995); \"Glory Box\" by Portishead"));
        assert!(p.contains("Don't start the same way") && p.contains("- Straight from your five-star shelf."));
    }

    #[test]
    fn levels_wav() {
        // 0.1 s of a quiet 16-bit tone at 24 kHz.
        let rate = 24_000u32;
        let pcm: Vec<i16> = (0..2400).map(|n| ((n as f64 * 0.1).sin() * 1000.0) as i16).collect();
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + pcm.len() as u32 * 2).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * 2).to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(pcm.len() as u32 * 2).to_le_bytes());
        for s in &pcm {
            w.extend_from_slice(&s.to_le_bytes());
        }
        let out = level_wav(&w, -18.0, 0.5, 0.5).unwrap();
        let data: Vec<i16> = out[44..].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        // Mono in, stereo out: both sides the same.
        assert_eq!(u16::from_le_bytes([out[22], out[23]]), 2);
        assert_eq!(data.len(), 2 * (2400 + 24_000));
        assert!(data.as_chunks::<2>().0.iter().all(|f| f[0] == f[1]));
        let peak = data.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 1000 && peak < 32767, "{peak}");
        assert!(data[..24_000].iter().all(|&s| s == 0));
        let deeper = level_wav_at(&w, -18.0, 0.0, 0.0, depth_factor(2)).unwrap();
        assert_eq!(u32::from_le_bytes(deeper[24..28].try_into().unwrap()), 21_360);
    }

    #[test]
    fn unpacks_tar_bz2_and_finds_files() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src/sherpa-onnx-v9/bin");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("sherpa-onnx-offline-tts"), b"x").unwrap();
        std::fs::write(src.join("sherpa-onnx-offline-tts.exe"), b"x").unwrap();
        let archive = d.path().join("a.tar.bz2");
        {
            let enc = bzip2::write::BzEncoder::new(std::fs::File::create(&archive).unwrap(), bzip2::Compression::fast());
            let mut t = tar::Builder::new(enc);
            t.append_dir_all("sherpa-onnx-v9", d.path().join("src/sherpa-onnx-v9")).unwrap();
            t.into_inner().unwrap().finish().unwrap();
        }
        let l = Layout { root: d.path().join("voice") };
        unpack(&archive, &l.root.join("sherpa")).unwrap();
        assert!(l.tts_exe().is_some());
        assert!(l.installed(&TTS_PARTS[0]));
        assert!(!l.installed(&TTS_PARTS[1]));
        // Just the files asked for, and an error when one isn't there.
        let some = d.path().join("some");
        unpack_only(&archive, &some, &["sherpa-onnx-offline-tts"]).unwrap();
        assert_eq!(std::fs::read_dir(&some).unwrap().count(), 1);
        assert!(unpack_only(&archive, &some, &["model.onnx"]).is_err());
        assert!(clip_name("am_michael", "hi", "Three from 1995").starts_with("DJ - Three from 1995 ["));
    }

    #[test]
    fn accent_moves_only_the_chosen_voice() {
        let d = tempfile::tempdir().unwrap();
        // 30 voices: voice s is filled with the value s, except British males (24-27) at 100.
        let mut b = Vec::new();
        for s in 0..30usize {
            let x = if (24..=27).contains(&s) { 100.0f32 } else { s as f32 };
            for _ in 0..VOICE_FLOATS {
                b.extend_from_slice(&x.to_le_bytes());
            }
        }
        std::fs::write(d.path().join("voices.bin"), &b).unwrap();
        let p = accent_voices(d.path(), 25, false, 0.5).unwrap();
        let v: Vec<f32> = std::fs::read(&p).unwrap().as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c)).collect();
        // American males 11-18 average 14.5; British 100; so +0.5 x 85.5.
        assert!((v[25 * VOICE_FLOATS] - (100.0 + 42.75)).abs() < 1e-3);
        assert_eq!(v[24 * VOICE_FLOATS], 100.0);
        assert_eq!(v[3 * VOICE_FLOATS + 7], 3.0);
        assert_eq!(accent_voices(d.path(), 25, false, 0.0).unwrap(), d.path().join("voices.bin"));
    }

    #[test]
    fn reads_numbers_and_contractions() {
        let known = |w: &str| ["we're", "you've", "can't"].contains(&w);
        assert_eq!(speakable("Here's Operand, from 2016.", &known), "Here is Operand, from twenty sixteen.");
        assert_eq!(speakable("Back to 1995 & the '90s, we're in 2005's best.", &known), "Back to nineteen ninety-five and the nineties, we're in two thousand and five best.");
        assert_eq!(speakable("Three from 1908; track 12 of 101.", &known), "Three from nineteen oh eight; track twelve of one hundred and one.");
        assert_eq!(speakable("The 1980s, and 2000.", &known), "The nineteen eighties, and two thousand.");
        assert_eq!(speakable("Simon & Garfunkel feat. You", &known), "Simon and Garfunkel featuring You");
        assert_eq!(number_words(2500), "two thousand five hundred");
    }

    #[test]
    fn tts_args_use_speed_and_voice() {
        let a = tts_args(Path::new("K"), speaker_id("af_heart"), 1.0, Path::new("o.wav"), "hi");
        assert!(a.contains(&"--sid=3".to_string()));
        assert!(a.iter().any(|x| x.starts_with("--kokoro-model=") && x.ends_with("model.onnx")));
        assert_eq!(a.last().unwrap(), "hi");
        assert_eq!(lexicon_for("bm_fable"), "lexicon-gb-en.txt");
        assert_eq!(lexicon_for("am_adam"), "lexicon-us-en.txt");
        assert!(takes_accent("am_fenrir") && takes_accent("bm_fable") && !takes_accent("im_nicola"));
    }
}

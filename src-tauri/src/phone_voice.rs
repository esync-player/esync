//! The DJ's classic voice (Fenrir, with his British accent) on an Android
//! phone, instead of the phone's own text-to-speech. The engine comes in the
//! app (scripts/get-android-voice.sh puts it there); the voice itself is a
//! one-time download. When it isn't there, or fails, the phone's own voice
//! speaks, so the DJ never goes quiet.

use crate::{err, CmdResult};
use rbsync_core::dj_local::Voice;
use rbsync_core::dj_voice::{self as dv, Layout, Part};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Found by name among the app's own libraries.
const ENGINE: &str = "libsherpa-onnx-c-api.so";
/// Give the memory back this long after the last line.
const IDLE: Duration = Duration::from_secs(45);
/// Phones with less memory than this (in KB) would have to close other apps
/// for it, or eSync itself.
const LEAST_MEMORY_KB: u64 = 5_000_000;
/// After this many lines that never finished, the voice stays off.
const MOST_CRASHES: u32 = 2;

struct Loaded {
    voice: Voice,
    names: Vec<(String, String)>,
    used: Instant,
}

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

/// What the DJ page shows about it.
#[derive(Serialize)]
pub struct PhoneVoice {
    /// "" when this phone can run it, else why not.
    cannot: String,
    /// Bytes to download.
    size: u64,
    installed: bool,
    /// It stopped the app twice, so the phone's own voice took over.
    failed: bool,
}

pub fn part() -> Part {
    dv::PHONE_PART
}

fn memory_kb() -> u64 {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    info.lines().find_map(|l| l.strip_prefix("MemTotal:")).and_then(|l| l.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn cannot() -> &'static str {
    if cfg!(not(target_arch = "aarch64")) {
        "This phone's processor is too old for it."
    } else if memory_kb() < LEAST_MEMORY_KB {
        "It needs a phone with 6 GB of memory or more."
    } else {
        ""
    }
}

pub fn status(l: &Layout) -> PhoneVoice {
    PhoneVoice { cannot: cannot().into(), size: part().size, installed: l.installed(&part()), failed: crashes(l) >= MOST_CRASHES }
}

/// Fenrir can speak on this phone.
pub fn ready(l: &Layout) -> bool {
    cannot().is_empty() && l.installed(&part()) && crashes(l) < MOST_CRASHES
}

/// Counts lines that were started and never finished: a crash inside the
/// engine takes the whole app with it, and must not do so every time.
fn mark(l: &Layout) -> PathBuf {
    l.root.join("phone-voice-busy")
}

fn crashes(l: &Layout) -> u32 {
    std::fs::read_to_string(mark(l)).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

/// Try again after it was turned off for crashing.
pub fn forgive(l: &Layout) {
    let _ = std::fs::remove_file(mark(l));
}

/// Speak `text` into `out`. Waits its turn; if another thread spoke the same
/// line meanwhile, that one is used.
pub fn say(l: &Layout, names: &[(String, String)], text: &str, out: &Path) -> CmdResult<()> {
    let mut slot = LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if out.is_file() {
        return Ok(());
    }
    let before = crashes(l);
    if before >= MOST_CRASHES {
        return Err("The DJ's voice was turned off because it stopped eSync.".into());
    }
    let _ = std::fs::write(mark(l), (before + 1).to_string());
    let done = speak(&mut slot, l, names, text, out);
    // It came back, whether or not it spoke, so it didn't crash.
    forgive(l);
    done
}

fn speak(slot: &mut Option<Loaded>, l: &Layout, names: &[(String, String)], text: &str, out: &Path) -> CmdResult<()> {
    if slot.as_ref().is_some_and(|v| v.names != names) {
        *slot = None;
    }
    if slot.is_none() {
        let kokoro = l.kokoro_dir().ok_or("The DJ's voice isn't downloaded yet.")?;
        let start = Instant::now();
        // The engine's threads take this one's priority: behind the music's.
        // SAFETY: only changes this thread's own priority.
        let was = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 5) };
        let voice = Voice::load(Path::new(ENGINE), &kokoro, names, 4);
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, was) };
        *slot = Some(Loaded { voice: voice.map_err(err)?, names: names.to_vec(), used: Instant::now() });
        crate::android::log(&format!("the DJ's voice loaded in {:.1} s", start.elapsed().as_secs_f32()));
        std::thread::spawn(unload_when_idle);
    }
    let v = slot.as_mut().expect("loaded");
    let start = Instant::now();
    let r = v.voice.say(text, out).map_err(err);
    v.used = Instant::now();
    crate::android::log(&format!("the DJ spoke {} letters in {:.1} s", text.len(), start.elapsed().as_secs_f32()));
    r
}

fn unload_when_idle() {
    loop {
        std::thread::sleep(Duration::from_secs(10));
        let mut slot = LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match slot.as_ref() {
            Some(v) if v.used.elapsed() < IDLE => {}
            _ => {
                *slot = None;
                return;
            }
        }
    }
}

/// Unpack the download. The folder only gets its name once everything is in
/// it, so a cut-off one never counts as installed.
pub fn unpack(l: &Layout, archive: &Path) -> CmdResult<()> {
    let (tmp, dest) = (l.root.join("kokoro.part"), l.root.join(part().dest));
    let _ = std::fs::remove_dir_all(&tmp);
    dv::unpack_only(archive, &tmp, dv::PHONE_FILES).map_err(err)?;
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&tmp, &dest).map_err(err)
}

/// Take the download off the phone again.
pub fn remove(l: &Layout) -> CmdResult<()> {
    let mut slot = LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    *slot = None;
    forgive(l);
    let _ = std::fs::remove_dir_all(l.root.join("downloads"));
    match std::fs::remove_dir_all(l.root.join(part().dest)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
        _ => Ok(()),
    }
}

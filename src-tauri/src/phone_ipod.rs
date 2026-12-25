//! Copying music to a Rockbox iPod plugged into the phone (Android). The
//! rules are in `rbsync_core::phone_ipod`; this connects them to Android's
//! file access (`Ipod.kt`), the phone's library and the page.

use crate::player::{abs, library_root};
use crate::{err, CmdResult};
use rbsync_core::phone_ipod::{self as core, Phase, Progress, Report, Res, WantedPlaylist};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

static RUNNING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
/// How the copy is going, and how the last one ended, for a page that was
/// closed and opened again meanwhile.
static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);
static LAST: Mutex<Option<Done>> = Mutex::new(None);

#[derive(Serialize, Clone)]
pub struct Done {
    report: Report,
    /// Rockbox adds the new songs to its database by itself.
    auto_database: bool,
}

#[derive(Serialize)]
pub struct State {
    phase: Phase,
    /// `ipod6g` and the like.
    target: Option<String>,
    free_bytes: Option<u64>,
    /// What went wrong when picking the iPod, to show.
    error: String,
    running: bool,
    progress: Option<Progress>,
    last: Option<Done>,
}

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

struct Phone {
    app: AppHandle,
    root: PathBuf,
}

impl core::Source for Phone {
    fn fetch(&self, rel: &str) -> Res<PathBuf> {
        if !rbsync_core::pathmap::is_safe_rel(rel) {
            return Err("that isn't a song in the library".into());
        }
        let path = abs(&self.root, rel);
        if crate::drive::enabled(&self.app) {
            crate::drive::fetch_whole(&self.app, rel, &path, &|| self.cancelled())?;
        }
        if path.is_file() { Ok(path) } else { Err("the song isn't on the phone any more".into()) }
    }
    fn done(&self, _: &str) {
        // Songs fetched for the iPod don't pile up on the phone.
        if crate::drive::enabled(&self.app) {
            crate::drive::trim_cache(&self.app);
        }
    }
    fn cover(&self, rel: &str) -> Option<Vec<u8>> {
        use rbsync_core::art;
        crate::drive::ensure_art(&self.app, rel);
        let path = abs(&self.root, rel);
        let dir = path.parent().map(Path::to_path_buf)?;
        let src = art::find_source(&dir, std::slice::from_ref(&path))?;
        art::render(&src, art::ArtOptions::default()).ok()
    }
    fn cancelled(&self) -> bool {
        CANCEL.load(Ordering::SeqCst)
    }
}

type Look = (Phase, Option<String>, Option<u64>, String);

#[cfg(target_os = "android")]
fn look() -> Res<Look> {
    let (seen, error) = usb::seen()?;
    Ok(match core::phase(&seen) {
        Phase::Ready => (Phase::Ready, core::rockbox_target(&usb::Usb), core::Drive::free_bytes(&usb::Usb), error),
        p => (p, None, None, error),
    })
}

#[cfg(not(target_os = "android"))]
fn look() -> Res<Look> {
    Ok((Phase::Unplugged, None, None, String::new()))
}

/// What's on the USB port, and whether eSync can use it.
#[tauri::command]
pub async fn phone_ipod_state() -> CmdResult<State> {
    tauri::async_runtime::spawn_blocking(|| {
        let running = RUNNING.load(Ordering::SeqCst);
        // While copying: "ready", without getting in the copy's way.
        let (phase, target, free_bytes, error) = if running { (Phase::Ready, None, None, String::new()) } else { look()? };
        let progress = PROGRESS.lock().unwrap().clone().filter(|_| running);
        let last = LAST.lock().unwrap().clone();
        Ok(State { phase, target, free_bytes, error, running, progress, last })
    })
    .await
    .map_err(err)?
}

/// Copy songs (library paths) and playlists to the iPod, in the background.
#[tauri::command]
pub async fn phone_ipod_copy(app: AppHandle, rels: Vec<String>, playlists: Vec<WantedPlaylist>) -> CmdResult<()> {
    if cfg!(not(target_os = "android")) {
        return Err("This is for Android phones.".into());
    }
    let root = library_root(&app)?;
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("eSync is already copying to the iPod.".into());
    }
    CANCEL.store(false, Ordering::SeqCst);
    *LAST.lock().unwrap() = None;
    *PROGRESS.lock().unwrap() = None;
    std::thread::spawn(move || {
        let phone = Phone { app: app.clone(), root };
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| copy(&phone, &rels, &playlists))).unwrap_or_else(|_| Done {
            report: Report { stopped: Some("Something went wrong in eSync.".into()), ..Default::default() },
            auto_database: true,
        });
        *LAST.lock().unwrap() = Some(done.clone());
        RUNNING.store(false, Ordering::SeqCst);
        #[cfg(target_os = "android")]
        usb::copying("stop", "", 0, 0);
        let _ = app.emit("phone-ipod-done", done);
    });
    Ok(())
}

#[tauri::command]
pub fn phone_ipod_cancel() {
    cancel();
}

fn copy(phone: &Phone, rels: &[String], playlists: &[WantedPlaylist]) -> Done {
    let mut last = (usize::MAX, Instant::now());
    let mut on = |p: Progress| {
        let new_song = p.done != last.0;
        if !new_song && last.1.elapsed() < Duration::from_millis(400) {
            return;
        }
        last = (p.done, Instant::now());
        #[cfg(target_os = "android")]
        if new_song {
            usb::copying("song", &p.current, p.done, p.total);
        }
        *PROGRESS.lock().unwrap() = Some(p.clone());
        let _ = phone.app.emit("phone-ipod-progress", p);
    };
    #[cfg(target_os = "android")]
    {
        usb::copying("start", "", 0, 0);
        let report = core::run(&usb::Usb, phone, rels, playlists, &mut on);
        Done { report, auto_database: core::updates_database(&usb::Usb) }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (rels, playlists, &mut on);
        Done { report: Report::default(), auto_database: true }
    }
}

/// The iPod through Android's file access.
#[cfg(target_os = "android")]
mod usb {
    use super::core::{Drive, Item, Res, Seen};
    use crate::android::kotlin;
    use std::fs::File;
    use std::os::fd::{AsRawFd, FromRawFd};

    pub struct Usb;

    pub fn seen() -> Res<(Seen, String)> {
        let json = kotlin("ipodState", "()Ljava/lang/String;", |_| Ok(vec![]))?;
        let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        let error = v["error"].as_str().unwrap_or_default().to_string();
        Ok((serde_json::from_value(v).map_err(|e| e.to_string())?, error))
    }

    pub fn copying(what: &str, song: &str, done: usize, total: usize) {
        let r = kotlin("ipodCopying", "(Ljava/lang/String;Ljava/lang/String;II)Ljava/lang/String;", |env| {
            Ok(vec![env.new_string(what)?.into(), env.new_string(song)?.into(), (done as i32).into(), (total as i32).into()])
        });
        if let Err(e) = r {
            crate::android::log(&format!("ipod: {e}"));
        }
    }

    fn two(name: &str, a: &str, b: &str) -> Res<String> {
        kotlin(name, "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", |env| Ok(vec![env.new_string(a)?.into(), env.new_string(b)?.into()]))
    }

    fn one(name: &str, a: &str) -> Res<String> {
        kotlin(name, "(Ljava/lang/String;)Ljava/lang/String;", |env| Ok(vec![env.new_string(a)?.into()]))
    }

    fn make(parent: &str, name: &str, dir: bool) -> Res<()> {
        kotlin("ipodMake", "(Ljava/lang/String;Ljava/lang/String;Z)Ljava/lang/String;", |env| {
            Ok(vec![env.new_string(parent)?.into(), env.new_string(name)?.into(), dir.into()])
        })
        .map(drop)
    }

    fn open(rel: &str, write: bool) -> Res<File> {
        let n = kotlin("ipodOpen", "(Ljava/lang/String;Z)Ljava/lang/String;", |env| Ok(vec![env.new_string(rel)?.into(), write.into()]))?;
        let fd: i32 = n.parse().map_err(|_| "The iPod wouldn't open a file.".to_string())?;
        // Kotlin detached it, so it's ours to close.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    impl Drive for Usb {
        fn list(&self, dir: &str) -> Res<Option<Vec<Item>>> {
            let json = one("ipodList", dir)?;
            if json.is_empty() {
                return Ok(None);
            }
            serde_json::from_str(&json).map(Some).map_err(|e| e.to_string())
        }
        fn mkdir(&self, parent: &str, name: &str) -> Res<()> {
            make(parent, name, true)
        }
        fn create(&self, parent: &str, name: &str) -> Res<File> {
            make(parent, name, false)?;
            open(&if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") }, true)
        }
        fn open(&self, rel: &str) -> Res<File> {
            open(rel, false)
        }
        fn rename(&self, rel: &str, name: &str) -> Res<()> {
            two("ipodRename", rel, name).map(drop)
        }
        fn delete(&self, rel: &str) -> Res<()> {
            one("ipodDelete", rel).map(drop)
        }
        fn free_bytes(&self) -> Option<u64> {
            let f = open(".rockbox/rockbox-info.txt", false).ok()?;
            let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
            (unsafe { libc::fstatvfs(f.as_raw_fd(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
        }
    }
}

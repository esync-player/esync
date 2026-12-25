#![cfg_attr(desktop, allow(dead_code))]
//! Cloud music for eSync on the phone: the music library streams from the
//! cloud copy of the PC's music folder (Google Drive, Dropbox, OneDrive or a
//! WebDAV server, see `remote`), and songs can be downloaded to the
//! phone to play offline (like a streaming app's downloads).
//!
//! - The phone keeps a mirror folder (`drive-music` in its data folder)
//!   laid out like the PC's library. A song is played from there; one that
//!   isn't there yet is downloaded into it while it plays (the player reads
//!   the part already downloaded). Songs the listener downloads stay;
//!   streamed songs are a cache, trimmed to the cache size.
//! - The PC and the phone share their library database through a `.esync`
//!   folder inside the music folder: the PC leaves `pc-library.db` there
//!   (song details, ratings, plays, listening history, sound analysis), the
//!   phone leaves `phone-library.db`, and each merges the other's (see
//!   `LibraryDb::merge_from` and `share.rs`).

use crate::player::{abs, library_db, load_ratings, rel_of, PlayerState};
use crate::{err, load_settings, CmdResult};
use rbsync_core::library::{LibraryDb, Track};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::remote::{self, Backend, Entry, FolderChoice, Index, Kind};
#[cfg(not(target_os = "ios"))]
#[allow(unused_imports)]
pub use crate::remote::gdrive::{needs_token, set_token};
pub use crate::remote::SHARE_DIR;
pub const PC_DB: &str = "pc-library.db";
pub const PHONE_DB: &str = "phone-library.db";

/// The name of this device's own file for the PC. An iPhone and an iPad each
/// have one, so they don't overwrite each other's (or the Android phone's).
fn my_db_name(s: &DriveSettings) -> String {
    if s.device.is_empty() { PHONE_DB.to_string() } else { format!("phone-library-{}.db", s.device) }
}

// ------------------------------------------------------------------ settings

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DriveSettings {
    pub enabled: bool,
    /// The Drive folder that holds the music (the PC's library folder).
    pub root_id: String,
    pub root_name: String,
    /// Space for streamed songs, in GB. Downloaded songs don't count.
    pub cache_gb: u32,
    /// Unix time of the last sync with Drive.
    pub last_sync: i64,
    /// When the PC's shared library last changed, as last brought in.
    #[serde(default)]
    pub pc_db_mtime: i64,
    /// iPhone and iPad: a random name for this device (see `my_db_name`).
    #[serde(default)]
    pub device: String,
}

impl Default for DriveSettings {
    fn default() -> Self {
        Self { enabled: false, root_id: String::new(), root_name: String::new(), cache_gb: 10, last_sync: 0, pc_db_mtime: 0, device: String::new() }
    }
}

fn data_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    crate::dirs::data(app).map_err(err)
}

fn settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("drive.json"))
}

pub fn load(app: &AppHandle) -> DriveSettings {
    settings_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(app: &AppHandle, s: &DriveSettings) -> CmdResult<()> {
    let p = settings_path(app)?;
    std::fs::create_dir_all(p.parent().expect("has parent")).map_err(err)?;
    std::fs::write(p, serde_json::to_string_pretty(s).map_err(err)?).map_err(err)
}

pub fn enabled(app: &AppHandle) -> bool {
    load(app).enabled
}

/// Where the phone keeps its copy of the library.
/// Whether the last full check of Drive was less than `secs` ago.
pub fn synced_within(app: &AppHandle, secs: i64) -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    now - load(app).last_sync < secs
}

pub fn mirror_root(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(data_dir(app)?.join("drive-music"))
}

// --------------------------------------------------------------------- index

static INDEX: Mutex<Option<Arc<Index>>> = Mutex::new(None);

fn index_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(data_dir(app)?.join("drive-index.json"))
}

fn index(app: &AppHandle) -> Arc<Index> {
    let mut g = INDEX.lock().unwrap();
    if g.is_none() {
        let loaded = index_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        *g = Some(Arc::new(loaded));
    }
    g.clone().expect("set above")
}

/// Song details from the path alone, for songs the PC hasn't described:
/// `Artist/Album/01 - Title.flac`.
fn track_from_path(rel: &str, e: &Entry) -> Track {
    let parts: Vec<&str> = rel.split('/').collect();
    let file = parts.last().copied().unwrap_or(rel);
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let (num, title) = match stem.split_once(" - ").or_else(|| stem.split_once(' ')) {
        Some((n, t)) if n.chars().all(|c| c.is_ascii_digit() || c == '-') && !n.is_empty() => (n.rsplit('-').next().and_then(|x| x.parse().ok()), t.trim().to_string()),
        _ => (None, stem.to_string()),
    };
    let album = if parts.len() >= 2 { parts[parts.len() - 2] } else { "" };
    let artist = if parts.len() >= 3 { parts[parts.len() - 3] } else { "" };
    Track {
        rel: rel.to_string(),
        title,
        artist: artist.to_string(),
        album: album.to_string(),
        album_artist: artist.to_string(),
        track: num,
        codec: ext.to_uppercase(),
        size: e.size,
        mtime: e.mtime,
        added: e.mtime,
        ..Default::default()
    }
}

// ------------------------------------------------------------------ download

/// A download in progress, which the player can read while it grows.
struct Dl {
    total: u64,
    state: Mutex<(u64, Option<Result<(), String>>)>,
    cv: Condvar,
}

static ACTIVE: Mutex<Option<HashMap<String, Arc<Dl>>>> = Mutex::new(None);

fn part_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".part");
    PathBuf::from(p)
}

/// Start downloading a song into the mirror (or join the download already
/// running). Returns the download.
fn start_download(b: Arc<dyn Backend>, path: &Path, e: &Entry) -> std::io::Result<Arc<Dl>> {
    let key = path.to_string_lossy().into_owned();
    let mut active = ACTIVE.lock().unwrap();
    let map = active.get_or_insert_with(HashMap::new);
    if let Some(d) = map.get(&key) {
        return Ok(d.clone());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = part_path(path);
    let mut file = std::fs::File::create(&part)?;
    let dl = Arc::new(Dl { total: e.size, state: Mutex::new((0, None)), cv: Condvar::new() });
    map.insert(key.clone(), dl.clone());
    drop(active);
    let (d2, id, path) = (dl.clone(), e.id.clone(), path.to_path_buf());
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        dlog(&format!("drive: downloading {name} ({} KB)", d2.total / 1024));
        let res = (|| -> Result<(), String> {
            let mut body = b.open(&id, None)?;
            let mut buf = vec![0u8; 256 * 1024];
            let mut got = 0u64;
            let mut retries = 0;
            let reconnect = |got: u64, retries: &mut u64| -> Result<remote::Stream, String> {
                loop {
                    if *retries >= 5 {
                        return Err("Couldn't resume the download after 5 tries.".into());
                    }
                    *retries += 1;
                    std::thread::sleep(Duration::from_secs(*retries));
                    match b.open(&id, Some(got)) {
                        Ok(r) => return Ok(r),
                        Err(e) => dlog(&format!("drive: {name} couldn't pick up again (try {retries}/5): {e}")),
                    }
                }
            };
            loop {
                let n = match body.read(&mut buf) {
                    Ok(n) => n,
                    // The connection went quiet or dropped (the phone slept,
                    // Wi-Fi changed): carry on from where it got to.
                    Err(e) if retries < 5 && (d2.total == 0 || got < d2.total) => {
                        dlog(&format!("drive: {name} stalled at {} KB ({e}), picking up again", got / 1024));
                        body = reconnect(got, &mut retries)?;
                        continue;
                    }
                    Err(e) => return Err(format!("The download stopped: {e}")),
                };
                if n == 0 {
                    if d2.total > 0 && got < d2.total {
                        if retries < 5 {
                            dlog(&format!("drive: {name} ended early at {} / {} KB, picking up again", got / 1024, d2.total / 1024));
                            body = reconnect(got, &mut retries)?;
                            continue;
                        }
                        return Err("The download ended before the whole song arrived.".into());
                    }
                    break;
                }
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                got += n as u64;
                let mut st = d2.state.lock().unwrap();
                st.0 += n as u64;
                d2.cv.notify_all();
            }
            if d2.total > 0 && got != d2.total {
                return Err("The download ended before the whole song arrived.".into());
            }
            file.flush().map_err(|e| e.to_string())?;
            drop(file);
            std::fs::rename(&part, &path).map_err(|e| e.to_string())
        })();
        let secs = started.elapsed().as_secs_f64();
        match &res {
            Ok(()) => dlog(&format!("drive: {name} done in {secs:.1} s ({:.0} KB/s)", d2.total as f64 / 1024.0 / secs.max(0.001))),
            Err(e) => dlog(&format!("drive: {name} failed after {secs:.1} s: {e}")),
        }
        if res.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        ACTIVE.lock().unwrap().get_or_insert_with(HashMap::new).remove(&key);
        let mut st = d2.state.lock().unwrap();
        st.1 = Some(res);
        d2.cv.notify_all();
    });
    Ok(dl)
}

/// A line in the phone's log (logcat, tag "eSync"), for following streams.
fn dlog(msg: &str) {
    #[cfg(target_os = "android")]
    crate::android::log(msg);
    #[cfg(not(target_os = "android"))]
    eprintln!("{msg}");
}

/// Wait for a download to finish.
fn finish(dl: &Dl) -> Result<(), String> {
    let mut st = dl.state.lock().unwrap();
    loop {
        if let Some(r) = &st.1 {
            return r.clone();
        }
        st = dl.cv.wait(st).unwrap();
    }
}

/// The player reads a song while it downloads. A jump far past what has
/// arrived (seeking ahead) reads straight from Drive at that point instead
/// of waiting for the download to get there.
struct Growing {
    file: std::fs::File,
    dl: Arc<Dl>,
    pos: u64,
    id: String,
    b: Arc<dyn Backend>,
    /// A ranged read from Drive: where it is now, and the stream.
    side: Option<(u64, Box<dyn Read + Send + Sync>)>,
}

/// How far past the download a read must be to fetch that part separately.
const JUMP_AHEAD: u64 = 1 << 20;

impl Growing {
    fn read_side(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.side.as_ref().is_none_or(|(at, _)| *at != self.pos) {
            let r = self.b.open(&self.id, Some(self.pos)).map_err(std::io::Error::other)?;
            self.side = Some((self.pos, r));
        }
        let (at, r) = self.side.as_mut().expect("opened above");
        let n = r.read(buf)?;
        *at += n as u64;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Read for Growing {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        {
            let st = self.dl.state.lock().unwrap();
            let far = st.1.is_none() && self.pos > st.0 + JUMP_AHEAD && self.pos < self.dl.total;
            drop(st);
            if far {
                if self.side.as_ref().is_none_or(|(at, _)| *at != self.pos) {
                    dlog(&format!("drive: ranged read at {} KB (download at {} KB)", self.pos / 1024, self.dl.state.lock().unwrap().0 / 1024));
                }
                return self.read_side(buf);
            }
        }
        self.side = None;
        let mut st = self.dl.state.lock().unwrap();
        loop {
            if self.pos < st.0 {
                let n = ((st.0 - self.pos) as usize).min(buf.len());
                drop(st);
                self.file.seek(SeekFrom::Start(self.pos))?;
                let got = self.file.read(&mut buf[..n])?;
                self.pos += got as u64;
                return Ok(got);
            }
            match &st.1 {
                Some(Ok(())) => return Ok(0),
                Some(Err(e)) => return Err(std::io::Error::other(e.clone())),
                None => {
                    // Only waits past the first second are worth a line.
                    let (g, t) = self.dl.cv.wait_timeout(st, Duration::from_secs(1)).unwrap();
                    if !t.timed_out() || g.1.is_some() || self.pos < g.0 {
                        st = g;
                        continue;
                    }
                    dlog(&format!("drive: player waiting at {} KB, {} KB downloaded", self.pos / 1024, g.0 / 1024));
                    st = g;
                    let (g, t) = self.dl.cv.wait_timeout(st, Duration::from_secs(45)).unwrap();
                    if t.timed_out() && g.1.is_none() && self.pos >= g.0 {
                        return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("{} stopped sending the song.", self.b.label())));
                    }
                    st = g;
                }
            }
        }
    }
}

impl Seek for Growing {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let total = self.dl.total as i64;
        let p = match to {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(n) => total + n,
            SeekFrom::Current(n) => self.pos as i64 + n,
        };
        self.pos = p.max(0) as u64;
        Ok(self.pos)
    }
}

impl rbsync_player::symphonia::core::io::MediaSource for Growing {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.dl.total)
    }
}

/// The player's opener on the phone: songs on the phone play from disk,
/// songs still on Drive play while they download.
pub fn install_opener(app: &AppHandle) {
    let app = app.clone();
    rbsync_player::decode::set_opener(Box::new(move |path: &Path| -> std::io::Result<Box<dyn rbsync_player::symphonia::core::io::MediaSource>> {
        if path.is_file() {
            // Recently played songs stay in the cache longest.
            if let Ok(f) = std::fs::File::options().write(true).open(path) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
            return Ok(Box::new(std::fs::File::open(path)?));
        }
        let not_found = || std::io::Error::new(std::io::ErrorKind::NotFound, "This song isn't on the phone or in your cloud music folder.");
        let root = mirror_root(&app).map_err(|_| not_found())?;
        let rel = rel_of(&root, &path.to_string_lossy()).ok_or_else(not_found)?;
        let idx = index(&app);
        let e = idx.songs.get(&rel).ok_or_else(not_found)?;
        let b = remote::backend(&app);
        let dl = start_download(b.clone(), path, e)?;
        let file = std::fs::File::open(part_path(path)).or_else(|_| std::fs::File::open(path))?;
        let app2 = app.clone();
        let dl2 = dl.clone();
        std::thread::spawn(move || {
            if finish(&dl2).is_ok() {
                trim_cache(&app2);
            }
        });
        Ok(Box::new(Growing { file, dl, pos: 0, id: e.id.clone(), b, side: None }))
    }));
}

/// Have all of a song on the phone at `path` (its place in the mirror),
/// downloading it if it isn't there. Gives up waiting when `cancelled`.
pub(crate) fn fetch_whole(app: &AppHandle, rel: &str, path: &Path, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if path.is_file() {
        // Recently used songs stay in the cache longest.
        if let Ok(f) = std::fs::File::options().write(true).open(path) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
        return Ok(());
    }
    let idx = index(app);
    let e = idx.songs.get(rel).ok_or("it isn't in your cloud music folder any more")?;
    let dl = start_download(remote::backend(app), path, e).map_err(|e| e.to_string())?;
    let mut st = dl.state.lock().unwrap();
    loop {
        if let Some(r) = &st.1 {
            return r.clone();
        }
        if cancelled() {
            return Err("cancelled".into()); // the download finishes into the cache
        }
        st = dl.cv.wait_timeout(st, Duration::from_millis(500)).unwrap().0;
    }
}

// ------------------------------------------------------------ downloads/pins

fn pins_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(data_dir(app)?.join("drive-downloads.json"))
}

fn pins(app: &AppHandle) -> HashSet<String> {
    pins_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_pins(app: &AppHandle, p: &HashSet<String>) -> CmdResult<()> {
    std::fs::write(pins_path(app)?, serde_json::to_string(p).map_err(err)?).map_err(err)
}

/// Songs that are on the phone (downloaded or cached).
pub fn local_rels(app: &AppHandle) -> HashSet<String> {
    let Ok(root) = mirror_root(app) else { return HashSet::new() };
    walkdir::WalkDir::new(&root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && rbsync_core::scan::is_audio(&e.file_name().to_string_lossy()))
        .filter_map(|e| rel_of(&root, &e.path().to_string_lossy()))
        .collect()
}

/// Keep streamed songs within the cache size: the least recently played go first.
/// Never evicts pinned songs, active downloads, or anything currently playing/queued.
pub(crate) fn trim_cache(app: &AppHandle) {
    let (Ok(root), s) = (mirror_root(app), load(app)) else { return };
    let mut keep = pins(app);
    if let Some(st) = app.try_state::<PlayerState>() {
        if let Some(p) = st.player().status().path.as_deref() {
            if let Some(rel) = rel_of(&root, p) {
                keep.insert(rel);
            }
        }
        for e in st.player().queue().0 {
            if let Some(rel) = rel_of(&root, &e.path) {
                keep.insert(rel);
            }
        }
    }
    let active_paths: HashSet<String> = ACTIVE.lock().unwrap().as_ref().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let keep_lower: HashSet<String> = keep.iter().map(|r| r.to_lowercase()).collect();
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = walkdir::WalkDir::new(&root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| !active_paths.contains(e.path().to_string_lossy().as_ref()))
        .filter(|e| rel_of(&root, &e.path().to_string_lossy()).is_some_and(|r| !keep_lower.contains(&r.to_lowercase()) && rbsync_core::scan::is_audio(&r)))
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path().to_path_buf())))
        .collect();
    let limit = s.cache_gb as u64 * 1_000_000_000;
    let mut used: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if used <= limit {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            used = used.saturating_sub(len);
        }
    }
}

/// Download a cloud folder's cover image into the local mirror cache if present
/// in the cloud index and not yet on disk. Best-effort and never panics.
pub fn ensure_art(app: &AppHandle, rel: &str) {
    if !enabled(app) || !rbsync_core::pathmap::is_safe_rel(rel) {
        return;
    }
    let Ok(root) = mirror_root(app) else { return };
    let folder = rel.rsplit_once('/').map_or("", |(d, _)| d);
    let idx = index(app);
    let candidate = idx.covers.get(folder).map(|(name, e)| (folder, name, e)).or_else(|| {
        if rbsync_core::art::is_disc_folder_name(folder) {
            let parent = folder.rsplit_once('/').map_or("", |(d, _)| d);
            idx.covers.get(parent).map(|(name, e)| (parent, name, e))
        } else {
            None
        }
    });
    let Some((cover_dir, name, entry)) = candidate else { return };
    if entry.size > 20_000_000 {
        return;
    }
    let target_rel = if cover_dir.is_empty() { name.clone() } else { format!("{cover_dir}/{name}") };
    if !rbsync_core::pathmap::is_safe_rel(&target_rel) {
        return;
    }
    let dst = abs(&root, &target_rel);
    if dst.is_file() {
        return;
    }
    let b = remote::backend(app);
    // Under its own name only once it's all here: half a picture would be
    // taken for the cover from then on.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let tmp = dst.with_file_name(format!(".{name}.{}.part", N.fetch_add(1, Ordering::Relaxed)));
    if download_to(&*b, &entry.id, &tmp).and_then(|()| std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

static DOWNLOADING: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone)]
struct DownloadProgress {
    done: usize,
    total: usize,
    error: Option<String>,
}

/// Download the listener's chosen songs that aren't on the phone yet, one
/// at a time, in the background.
fn download_pinned(app: &AppHandle) {
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last_err = None;
        while let (Ok(root), idx, want) = (mirror_root(&app), index(&app), pins(&app)) {
            let todo: Vec<String> = want.iter().filter(|r| !abs(&root, r).is_file() && idx.songs.contains_key(*r)).cloned().collect();
            let total = want.len();
            let _ = app.emit("drive-progress", DownloadProgress { done: total - todo.len(), total, error: last_err.clone() });
            let Some(rel) = todo.first() else { break };
            let path = abs(&root, rel);
            let res = start_download(remote::backend(&app), &path, &idx.songs[rel]).map_err(|e| e.to_string()).and_then(|d| finish(&d));
            if let Err(e) = res {
                last_err = Some(e);
                // Offline or signed out: stop for now, the next sync tries again.
                break;
            }
        }
        DOWNLOADING.store(false, Ordering::SeqCst);
        let _ = app.emit("drive-progress", DownloadProgress { done: 0, total: 0, error: last_err });
    });
}

/// Keep songs on the phone (`keep`), or let them go back to streaming.
#[tauri::command]
pub fn drive_download(app: AppHandle, st: tauri::State<'_, PlayerState>, rels: Vec<String>, keep: bool) -> CmdResult<usize> {
    let mut p = pins(&app);
    if keep {
        p.extend(rels.iter().cloned());
    } else {
        let root = mirror_root(&app)?;
        for r in &rels {
            p.remove(r);
            let _ = std::fs::remove_file(abs(&root, r));
        }
    }
    save_pins(&app, &p)?;
    let _ = st;
    if keep {
        download_pinned(&app);
    }
    Ok(p.len())
}

// ---------------------------------------------------------------------- sync

fn tmp_file(app: &AppHandle, name: &str) -> CmdResult<PathBuf> {
    let d = data_dir(app)?.join("tmp");
    std::fs::create_dir_all(&d).map_err(err)?;
    Ok(d.join(name))
}

fn download_to(b: &dyn Backend, id: &str, to: &Path) -> Result<(), String> {
    let mut r = b.open(id, None)?;
    let mut f = std::fs::File::create(to).map_err(|e| e.to_string())?;
    std::io::copy(&mut r, &mut f).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Serialize)]
pub struct DriveStatus {
    enabled: bool,
    /// The service in use ("google", "dropbox", "onedrive", "webdav").
    service: Kind,
    /// Its name, to show ("Dropbox").
    service_name: &'static str,
    /// Services this copy of eSync can sign in to.
    available: Vec<Kind>,
    /// Who is signed in (an email address or server), when known.
    who: String,
    /// A browser sign-in is under way.
    signing_in: bool,
    /// How the last browser sign-in ended, when it failed.
    sign_in_error: Option<String>,
    signed_in: bool,
    folder: String,
    songs: usize,
    on_phone: usize,
    downloads: usize,
    /// GB used by songs on the phone.
    used_gb: f64,
    cache_gb: u32,
    last_sync: i64,
    /// The PC has shared its library (ratings, plays, song details).
    pc_shared: bool,
}

#[tauri::command]
pub fn drive_status(app: AppHandle) -> DriveStatus {
    let s = load(&app);
    let idx = index(&app);
    let root = mirror_root(&app).ok();
    let used: u64 = root
        .as_ref()
        .map(|r| walkdir::WalkDir::new(r).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0);
    let a = remote::account(&app);
    let who = match a.kind {
        Kind::Webdav => remote::webdav::split(&a.url).map(|(o, _)| format!("{} at {}", a.user, o.split("://").nth(1).unwrap_or(&o))).unwrap_or_default(),
        _ => a.who.clone(),
    };
    DriveStatus {
        enabled: s.enabled,
        service: a.kind,
        service_name: a.kind.label(),
        available: [Kind::Google, Kind::Dropbox, Kind::Onedrive, Kind::Webdav].into_iter().filter(|k| k.available()).collect(),
        who,
        signing_in: remote::oauth::waiting(),
        sign_in_error: remote::oauth::result().and_then(Result::err),
        signed_in: remote::signed_in(&app),
        folder: s.root_name,
        songs: idx.songs.len(),
        on_phone: local_rels(&app).len(),
        downloads: pins(&app).len(),
        used_gb: used as f64 / 1e9,
        cache_gb: s.cache_gb,
        last_sync: s.last_sync,
        pc_shared: idx.share_files.contains_key(PC_DB),
    }
}

/// Bring the phone up to date with the cloud: the song list, the PC's ratings,
/// plays and song details, and leave the phone's own for the PC.
#[tauri::command]
pub async fn drive_sync(app: AppHandle) -> CmdResult<DriveStatus> {
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || sync_now(&a)).await.map_err(err)??;
    Ok(drive_status(app))
}

#[derive(Serialize, Clone)]
struct SyncProgress {
    songs: usize,
    step: String,
}

/// One sync at a time: the timer, the Library page and Settings can each
/// start one, and they share temporary files and the library database.
static SYNCING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn sync_now(app: &AppHandle) -> CmdResult<()> {
    let _one = SYNCING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    sync_locked(app)
}

/// Whether the listener still uses the folder a sync started with (they can
/// sign out or pick another one while it runs).
fn still_using(app: &AppHandle, s: &DriveSettings) -> bool {
    let now = load(app);
    now.enabled && now.root_id == s.root_id
}

fn sync_locked(app: &AppHandle) -> CmdResult<()> {
    let mut s = load(app);
    if !s.enabled || s.root_id.is_empty() {
        return Err("Choose your music folder in Settings first.".into());
    }
    let b = remote::backend(app);
    let a = app.clone();
    let old = index(app);
    let quick = if old.songs.is_empty() || old.kind != b.kind() { None } else { b.changes(&old)? };
    let label = b.label();
    let idx = match quick {
        Some(i) => i,
        None => b.read_index(&s.root_id, &move |n| {
            let _ = a.emit("drive-sync", SyncProgress { songs: n, step: format!("Reading your music on {label}") });
        })?,
    };
    if !still_using(app, &s) {
        return Ok(());
    }
    std::fs::write(index_path(app)?, serde_json::to_string(&idx).map_err(err)?).map_err(err)?;
    let idx = Arc::new(idx);
    *INDEX.lock().unwrap() = Some(idx.clone());

    let _ = app.emit("drive-sync", SyncProgress { songs: idx.songs.len(), step: "Bringing in your ratings and plays from the PC".into() });
    let mut db = library_db(app)?;
    // Song details: what we had, updated from the PC's copy when that
    // changed (it can be tens of MB, so only then).
    let mut pc_tracks: HashMap<String, Track> = db.load().map_err(err)?.into_iter().map(|t| (t.rel.to_lowercase(), t)).collect();
    let pc_new = idx.share_files.get(PC_DB).filter(|e| e.mtime != s.pc_db_mtime);
    if let Some(e) = pc_new {
        s.pc_db_mtime = e.mtime;
        let tmp = tmp_file(app, PC_DB)?;
        download_to(&*b, &e.id, &tmp)?;
        let pc = LibraryDb::open(&tmp).map_err(err)?;
        let changed = db.merge_from_changed(&pc).map_err(err)?;
        pc_tracks.extend(pc.load().map_err(err)?.into_iter().map(|t| (t.rel.to_lowercase(), t)));
        if !changed.is_empty() {
            let mut by_stars: HashMap<u8, Vec<String>> = HashMap::new();
            for (rel, stars) in changed {
                by_stars.entry(stars).or_default().push(rel);
            }
            for (stars, rels) in by_stars {
                let _ = app.emit("ratings-changed", serde_json::json!({ "rels": rels, "stars": stars }));
            }
        }
        drop(pc);
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(PathBuf::from(format!("{}{ext}", tmp.display())));
        }
    }
    let tracks: Vec<Track> = idx.songs.iter().map(|(rel, e)| pc_tracks.remove(&rel.to_lowercase()).map(|t| Track { rel: rel.clone(), ..t }).unwrap_or_else(|| track_from_path(rel, e))).collect();
    db.replace_index(&tracks).map_err(err)?;

    let _ = app.emit("drive-sync", SyncProgress { songs: idx.songs.len(), step: "Leaving the phone's ratings and plays for the PC".into() });
    let snap = tmp_file(app, PHONE_DB)?;
    db.snapshot_to(&snap).map_err(err)?;
    let bytes = std::fs::read(&snap).map_err(err)?;
    let _ = std::fs::remove_file(&snap);
    let share = match &idx.share_id {
        Some(id) => id.clone(),
        None => b.create_folder(&s.root_id, SHARE_DIR)?,
    };
    if cfg!(target_os = "ios") && s.device.is_empty() {
        // The settings may have changed since `s` was read: add only the name.
        let mut now = load(app);
        if now.device.is_empty() {
            now.device = remote::oauth::random_hex(4);
            save(app, &now)?;
        }
        s.device = now.device;
    }
    let mine = my_db_name(&s);
    b.upload(&share, &mine, idx.share_files.get(&mine).map(|e| e.id.as_str()), &bytes)?;
    let _ = app.emit("drive-sync", SyncProgress { songs: idx.songs.len(), step: "Bringing down the DJ's shows from the PC".into() });
    if let Err(e) = fetch_pc_shows(app, &*b, &idx) {
        dlog(&format!("drive: DJ shows from the PC: {e}"));
    }

    let st = app.state::<PlayerState>();
    *st.tracks.lock().unwrap() = db.load().map_err(err)?;
    drop(db);
    load_ratings(app, &st);
    if !still_using(app, &s) {
        return Ok(());
    }
    // Settings may have changed while this ran: only add what it learned.
    let pc_db_mtime = s.pc_db_mtime;
    s = load(app);
    s.pc_db_mtime = pc_db_mtime;
    s.last_sync = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    save(app, &s)?;
    download_pinned(app);
    Ok(())
}

/// The DJ shows the PC recorded (see `pc_shows`): the newest few, with their
/// spoken clips, so they play even offline.
fn fetch_pc_shows(app: &AppHandle, b: &dyn Backend, idx: &Index) -> CmdResult<()> {
    let dir = crate::pc_shows::local_dir(app)?;
    // Names come from files in the cloud folder: one plain file name each,
    // so nothing is written outside the shows folder.
    let plain = |n: &str| rbsync_core::pathmap::is_safe_rel(n) && !n.contains(['/', '\\']);
    for name in crate::pc_shows::wanted(app, idx.share_files.keys().map(String::as_str)) {
        if !plain(&name) {
            continue;
        }
        let path = dir.join(&name);
        if !path.is_file() {
            let tmp = dir.join(format!("{name}.partial"));
            download_to(b, &idx.share_files[&name].id, &tmp)?;
            std::fs::rename(&tmp, &path).map_err(err)?;
        }
        let show: crate::pc_shows::PcShow = serde_json::from_slice(&std::fs::read(&path).map_err(err)?).map_err(err)?;
        for c in show.clips {
            if !plain(&c.file) {
                continue;
            }
            let to = dir.join(&c.file);
            if to.is_file() {
                continue;
            }
            // Drive for desktop may not have carried it up yet: next time.
            let Some(e) = idx.share_files.get(&c.file) else { continue };
            let tmp = dir.join(format!("{}.partial", c.file));
            download_to(b, &e.id, &tmp)?;
            std::fs::rename(&tmp, &to).map_err(err)?;
        }
    }
    crate::pc_shows::tidy_local(app);
    Ok(())
}

// ------------------------------------------------------------- set up/choose

/// Folders with this name, to pick the music folder (Google Drive).
#[tauri::command]
pub async fn drive_find_folders(app: AppHandle, name: String) -> CmdResult<Vec<FolderChoice>> {
    tauri::async_runtime::spawn_blocking(move || remote::backend(&app).find_folders(&name)).await.map_err(err)?
}

/// A folder's subfolders, to browse to the music folder (`id` None = the top).
#[derive(Serialize)]
pub struct Browse {
    id: String,
    folders: Vec<BrowseFolder>,
    /// Songs directly in it (a hint that this is an album).
    songs: usize,
}

#[derive(Serialize)]
pub struct BrowseFolder {
    id: String,
    name: String,
}

#[tauri::command]
pub async fn cloud_browse(app: AppHandle, id: Option<String>) -> CmdResult<Browse> {
    tauri::async_runtime::spawn_blocking(move || -> CmdResult<Browse> {
        let b = remote::backend(&app);
        let id = id.unwrap_or_else(|| b.top());
        let items = b.list(&id)?;
        let mut folders: Vec<BrowseFolder> = items.iter().filter(|i| i.folder && !i.name.starts_with('.')).map(|i| BrowseFolder { id: i.id.clone(), name: i.name.clone() }).collect();
        folders.sort_by_key(|f| f.name.to_lowercase());
        let songs = items.iter().filter(|i| !i.folder && rbsync_core::scan::is_audio(&i.name)).count();
        Ok(Browse { id, folders, songs })
    })
    .await
    .map_err(err)?
}

/// Switch to a service. Google Drive signs in on the phone's side; Dropbox
/// and OneDrive return their sign-in page to open in the browser.
#[tauri::command]
pub fn cloud_sign_in(app: AppHandle, service: Kind) -> CmdResult<Option<String>> {
    if !service.available() {
        return Err(format!("This copy of eSync can't sign in to {} yet.", service.label()));
    }
    let a = remote::account(&app);
    if a.kind != service {
        leave_service(&app)?;
        remote::save_account(&app, &remote::Account { kind: service, ..Default::default() })?;
    }
    match service {
        Kind::Dropbox => remote::oauth::begin(&app, &remote::dropbox::PROVIDER).map(Some),
        Kind::Onedrive => remote::oauth::begin(&app, &remote::onedrive::PROVIDER).map(Some),
        // iPhone and iPad sign in to Google themselves (no Play services).
        #[cfg(target_os = "ios")]
        Kind::Google => {
            // Safari shows Google's page, then hands the answer back to eSync.
            use tauri_plugin_opener::OpenerExt;
            let url = remote::oauth::begin(&app, &remote::gdrive::IOS_PROVIDER)?;
            // Not from this (the screen's) thread: it would wait for an
            // answer that needs the screen's thread itself.
            std::thread::spawn(move || {
                if let Err(e) = app.opener().open_url(&url, None::<&str>) {
                    dlog(&format!("drive: opening Google's sign-in page: {e}"));
                }
            });
            Ok(None)
        }
        #[cfg(not(target_os = "ios"))]
        Kind::Google => Ok(None),
        Kind::Webdav => Ok(None),
    }
}

/// Sign in to a WebDAV server: check the address and password work first.
#[tauri::command]
pub async fn cloud_webdav(app: AppHandle, url: String, user: String, password: String) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || -> CmdResult<()> {
        let (origin, _) = remote::webdav::split(&url)?;
        let full = if url.trim().contains("://") { url.trim().to_string() } else { format!("https://{}", url.trim()) };
        let acc = remote::Account { kind: Kind::Webdav, url: full, user: user.trim().to_string(), password, who: origin, ..Default::default() };
        remote::webdav::WebDav::new(&acc).check()?;
        if remote::account(&app).kind != Kind::Webdav {
            leave_service(&app)?;
        }
        remote::save_account(&app, &acc)
    })
    .await
    .map_err(err)?
}

/// Sign out of the service (songs already on the phone stay).
#[tauri::command]
pub fn cloud_sign_out(app: AppHandle) -> CmdResult<()> {
    let kind = remote::account(&app).kind;
    leave_service(&app)?;
    remote::save_account(&app, &remote::Account { kind, ..Default::default() })
}

/// Stop using the current service's music folder (the phone goes back to
/// its own Music folder) and forget its song list.
fn leave_service(app: &AppHandle) -> CmdResult<()> {
    *INDEX.lock().unwrap() = Some(Arc::new(Index::default()));
    let _ = std::fs::remove_file(index_path(app)?);
    let mut s = load(app);
    if s.enabled {
        s.enabled = false;
        s.root_id.clear();
        s.root_name.clear();
        save(app, &s)?;
        let mut settings = load_settings(app);
        settings.library_root = crate::guess_library().unwrap_or_default();
        crate::save_settings_inner(app, &settings)?;
    }
    Ok(())
}

/// Use this cloud folder as the music library (or `None` to go back to the
/// phone's own Music folder).
#[tauri::command]
pub async fn drive_use_folder(app: AppHandle, id: Option<String>, name: Option<String>) -> CmdResult<()> {
    let mut s = load(&app);
    let mut settings = load_settings(&app);
    match id {
        Some(id) => {
            if s.root_id != id {
                *INDEX.lock().unwrap() = Some(Arc::new(Index::default()));
                let _ = std::fs::remove_file(index_path(&app)?);
            }
            s.enabled = true;
            // The song details may have gone since (the phone's own Music
            // folder has other songs): read the PC's copy again.
            s.pc_db_mtime = 0;
            s.root_id = id;
            s.root_name = name.unwrap_or_default();
            let root = mirror_root(&app)?;
            std::fs::create_dir_all(&root).map_err(err)?;
            #[cfg(target_os = "ios")]
            crate::ios::keep_out_of_backup(&root);
            settings.library_root = root.display().to_string();
        }
        None => {
            s.enabled = false;
            settings.library_root = crate::guess_library().unwrap_or_default();
        }
    }
    save(&app, &s)?;
    crate::save_settings_inner(&app, &settings)
}

#[tauri::command]
pub fn drive_set_cache(app: AppHandle, gb: u32) -> CmdResult<()> {
    let mut s = load(&app);
    s.cache_gb = gb.clamp(1, 500);
    save(&app, &s)?;
    trim_cache(&app);
    Ok(())
}

/// Which of these songs are on the phone, and which the listener downloaded.
#[derive(Serialize)]
pub struct OnPhone {
    on_phone: Vec<String>,
    downloads: Vec<String>,
}

#[tauri::command]
pub fn drive_on_phone(app: AppHandle) -> OnPhone {
    OnPhone { on_phone: local_rels(&app).into_iter().collect(), downloads: pins(&app).into_iter().collect() }
}

/// Every few hours while eSync runs (and when it starts), catch up with Drive.
/// Checking costs a request or two now (Drive's change list), so every 30 minutes.
pub fn start(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        loop {
            if enabled(&a) {
                if let Err(e) = sync_now(&a) {
                    eprintln!("[drive] sync: {e}");
                }
            }
            std::thread::sleep(Duration::from_secs(30 * 60));
        }
    });
    prefetch(app);
}

/// Fetch the next song in the queue ahead of time, so it starts at once
/// (and albums stay gapless): once the playing song has fully arrived, or
/// in its last 30 seconds.
fn prefetch(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(3));
        if !enabled(&app) {
            continue;
        }
        let st = app.state::<PlayerState>();
        let s = st.player().status();
        if s.state != rbsync_player::engine::PlayState::Playing {
            continue;
        }
        let (queue, cur) = st.player().queue();
        let Some(next) = cur.and_then(|c| queue.get(c + 1)) else { continue };
        let next_path = PathBuf::from(&next.path);
        if next_path.is_file() {
            continue;
        }
        let current_done = s.path.as_deref().is_some_and(|p| Path::new(p).is_file());
        let near_end = s.duration_ms.is_some_and(|d| d.saturating_sub(s.position_ms) < 30_000);
        if !current_done && !near_end {
            continue;
        }
        let Ok(root) = mirror_root(&app) else { continue };
        let Some(rel) = rel_of(&root, &next.path) else { continue };
        let idx = index(&app);
        if let Some(e) = idx.songs.get(&rel) {
            let _ = start_download(remote::backend(&app), &next_path, e);
        }
    });
}

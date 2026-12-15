#![cfg_attr(desktop, allow(dead_code))]
//! Google Drive for eSync on the phone: the music library streams from the
//! Drive copy of the PC's music folder, and songs can be downloaded to the
//! phone to play offline (like a streaming app's downloads).
//!
//! - Sign-in happens on the Android side (Google Play services); it hands
//!   eSync a short-lived access token through `set_token`, and gives a new
//!   one whenever `needs_token` says so.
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
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3";
const FOLDER: &str = "application/vnd.google-apps.folder";
/// The folder inside the music folder where the PC and the phone swap notes.
pub const SHARE_DIR: &str = ".esync";
pub const PC_DB: &str = "pc-library.db";
pub const PHONE_DB: &str = "phone-library.db";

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
}

impl Default for DriveSettings {
    fn default() -> Self {
        Self { enabled: false, root_id: String::new(), root_name: String::new(), cache_gb: 10, last_sync: 0, pc_db_mtime: 0 }
    }
}

fn data_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    crate::dirs::data(&app).map_err(err)
}

fn settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(&app).map_err(err)?.join("drive.json"))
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

// --------------------------------------------------------------------- token

struct Token {
    value: String,
    until: Instant,
}

static TOKEN: Mutex<Option<Token>> = Mutex::new(None);
static TOKEN_CV: Condvar = Condvar::new();
static NEED_TOKEN: AtomicBool = AtomicBool::new(false);

/// From the Android side: a fresh access token, good for `secs` seconds.
pub fn set_token(value: String, secs: u64) {
    let until = Instant::now() + Duration::from_secs(secs.saturating_sub(120).max(60));
    *TOKEN.lock().unwrap() = Some(Token { value, until });
    NEED_TOKEN.store(false, Ordering::SeqCst);
    TOKEN_CV.notify_all();
}

/// The Android side asks for a new token when this is true.
pub fn needs_token() -> bool {
    NEED_TOKEN.load(Ordering::SeqCst)
}

fn forget_token() {
    *TOKEN.lock().unwrap() = None;
}

fn token() -> Result<String, String> {
    let mut t = TOKEN.lock().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(tok) = t.as_ref().filter(|t| t.until > Instant::now()) {
            return Ok(tok.value.clone());
        }
        NEED_TOKEN.store(true, Ordering::SeqCst);
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("eSync isn't signed in to Google Drive. Open eSync and sign in under Settings.".into());
        }
        t = TOKEN_CV.wait_timeout(t, left).unwrap().0;
    }
}

pub fn signed_in() -> bool {
    TOKEN.lock().unwrap().as_ref().is_some_and(|t| t.until > Instant::now())
}

// ---------------------------------------------------------------------- http

fn call(method: &str, url: &str, body: Option<(&str, &[u8])>, secs: u64) -> Result<ureq::Response, String> {
    call_from(method, url, body, secs, None)
}

/// `from`: ask for the file from this byte on (HTTP Range).
fn call_from(method: &str, url: &str, body: Option<(&str, &[u8])>, secs: u64, from: Option<u64>) -> Result<ureq::Response, String> {
    for attempt in 0..2 {
        let mut req = ureq::request(method, url).timeout(Duration::from_secs(secs)).set("Authorization", &format!("Bearer {}", token()?));
        if let Some(n) = from {
            req = req.set("Range", &format!("bytes={n}-"));
        }
        let res = match body {
            Some((ctype, bytes)) => {
                req = req.set("Content-Type", ctype);
                req.send_bytes(bytes)
            }
            None => req.call(),
        };
        match res {
            Ok(r) => return Ok(r),
            // An expired token: get a new one and try once more.
            Err(ureq::Error::Status(401, _)) if attempt == 0 => forget_token(),
            Err(ureq::Error::Status(code, r)) => {
                let msg = r.into_string().ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["error"]["message"].as_str().map(str::to_string)).unwrap_or_default();
                return Err(format!("Google Drive refused ({code}). {msg}"));
            }
            Err(e) => return Err(format!("Couldn't reach Google Drive: {e}")),
        }
    }
    Err("Google Drive didn't accept eSync's sign-in. Sign in again under Settings.".into())
}

fn get_json(url: &str) -> Result<Value, String> {
    call("GET", url, None, 60)?.into_json().map_err(|e| e.to_string())
}

fn q(s: &str) -> String {
    // Drive query strings quote with single quotes.
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DFile {
    id: String,
    name: String,
    mime_type: String,
    #[serde(default)]
    parents: Vec<String>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    modified_time: Option<String>,
}

const FIELDS: &str = "nextPageToken,files(id,name,mimeType,parents,size,modifiedTime)";

fn list(query: &str) -> Result<Vec<DFile>, String> {
    let mut out = Vec::new();
    let mut page = String::new();
    loop {
        let mut url = format!("{API}/files?pageSize=1000&fields={}&q={}&supportsAllDrives=true&includeItemsFromAllDrives=true", enc(FIELDS), enc(query));
        if !page.is_empty() {
            url.push_str(&format!("&pageToken={}", enc(&page)));
        }
        let v = get_json(&url)?;
        if let Some(files) = v["files"].as_array() {
            out.extend(files.iter().filter_map(|f| serde_json::from_value::<DFile>(f.clone()).ok()));
        }
        match v["nextPageToken"].as_str() {
            Some(p) => page = p.to_string(),
            None => return Ok(out),
        }
    }
}

/// Everything directly inside any of `parents`, a few dozen folders per request.
fn children(parents: &[String]) -> Result<Vec<DFile>, String> {
    let mut out = Vec::new();
    for chunk in parents.chunks(40) {
        let ors: Vec<String> = chunk.iter().map(|id| format!("'{}' in parents", q(id))).collect();
        out.extend(list(&format!("({}) and trashed = false", ors.join(" or ")))?);
    }
    Ok(out)
}

fn unix(rfc3339: Option<&str>) -> i64 {
    // "2026-12-12T15:04:52.927Z" -> seconds; days from civil date.
    let Some(s) = rfc3339 else { return 0 };
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    let (y, m, d) = (n(0, 4), n(5, 7), n(8, 10));
    let (hh, mm, ss) = (n(11, 13), n(14, 16), n(17, 19));
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + hh * 3600 + mm * 60 + ss
}

// --------------------------------------------------------------------- index

/// A song on Drive, by its path in the library.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Index {
    songs: BTreeMap<String, Entry>,
    /// The `.esync` folder, and the files in it by name.
    share_id: Option<String>,
    share_files: BTreeMap<String, Entry>,
    /// Every folder of the library on Drive: id → path ("" = the top).
    #[serde(default)]
    folders: BTreeMap<String, String>,
    /// Where Drive's change list left off; the next sync asks only for
    /// what changed since.
    #[serde(default)]
    page_token: Option<String>,
}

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

/// Walk the music folder on Drive, a level at a time.
fn read_index(root_id: &str, progress: &dyn Fn(usize)) -> Result<Index, String> {
    let mut idx = Index::default();
    // Changes from here on are picked up by the next sync.
    idx.page_token = get_json(&format!("{API}/changes/startPageToken?supportsAllDrives=true")).ok().and_then(|v| v["startPageToken"].as_str().map(String::from));
    let mut level: Vec<(String, String)> = vec![(root_id.to_string(), String::new())];
    while !level.is_empty() {
        for (id, rel) in &level {
            idx.folders.insert(id.clone(), rel.clone());
        }
        let paths: HashMap<String, String> = level.iter().cloned().collect();
        let ids: Vec<String> = level.iter().map(|(id, _)| id.clone()).collect();
        let mut next = Vec::new();
        for f in children(&ids)? {
            let Some(parent) = f.parents.iter().find_map(|p| paths.get(p)) else { continue };
            let rel = if parent.is_empty() { f.name.clone() } else { format!("{parent}/{}", f.name) };
            let entry = || Entry { id: f.id.clone(), size: f.size.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0), mtime: unix(f.modified_time.as_deref()) };
            if f.mime_type == FOLDER {
                if parent.is_empty() && f.name == SHARE_DIR {
                    idx.share_id = Some(f.id.clone());
                    for g in children(std::slice::from_ref(&f.id))? {
                        if g.mime_type != FOLDER {
                            let e = Entry { id: g.id.clone(), size: g.size.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0), mtime: unix(g.modified_time.as_deref()) };
                            idx.share_files.insert(g.name.clone(), e);
                        }
                    }
                } else if !f.name.starts_with('.') {
                    next.push((f.id.clone(), rel));
                }
            } else if rbsync_core::scan::is_audio(&f.name) {
                idx.songs.insert(rel, entry());
            }
        }
        progress(idx.songs.len());
        level = next;
    }
    Ok(idx)
}

/// Catch up with what changed on Drive since the last sync, in a request or
/// two. Returns None when a full walk is needed instead (a folder was added,
/// moved, renamed or removed, or Drive forgot where we left off).
fn apply_changes(old: &Index) -> Result<Option<Index>, String> {
    let Some(mut token) = old.page_token.clone() else { return Ok(None) };
    if old.folders.is_empty() {
        return Ok(None);
    }
    let mut idx = old.clone();
    let by_id: HashMap<String, String> = idx.songs.iter().map(|(rel, e)| (e.id.clone(), rel.clone())).collect();
    let fields = "nextPageToken,newStartPageToken,changes(fileId,removed,file(id,name,mimeType,parents,size,modifiedTime,trashed))";
    loop {
        let url = format!(
            "{API}/changes?pageToken={}&pageSize=1000&includeRemoved=true&spaces=drive&supportsAllDrives=true&includeItemsFromAllDrives=true&fields={}",
            enc(&token),
            enc(fields)
        );
        let v = match get_json(&url) {
            Ok(v) => v,
            // An old token Drive no longer knows: walk everything again.
            Err(e) if e.contains("(404)") || e.contains("(400)") => return Ok(None),
            Err(e) => return Err(e),
        };
        for c in v["changes"].as_array().into_iter().flatten() {
            let id = c["fileId"].as_str().unwrap_or_default();
            let f = &c["file"];
            let gone = c["removed"].as_bool().unwrap_or(false) || f["trashed"].as_bool().unwrap_or(false);
            if idx.folders.contains_key(id) || f["mimeType"].as_str() == Some(FOLDER) && f["parents"].as_array().into_iter().flatten().any(|p| p.as_str().is_some_and(|p| idx.folders.contains_key(p))) {
                return Ok(None);
            }
            if let Some(rel) = by_id.get(id) {
                idx.songs.remove(rel);
            }
            idx.share_files.retain(|_, e| e.id != id);
            if gone {
                continue;
            }
            let name = f["name"].as_str().unwrap_or_default();
            let entry = Entry {
                id: id.to_string(),
                size: f["size"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
                mtime: unix(f["modifiedTime"].as_str()),
            };
            for p in f["parents"].as_array().into_iter().flatten().filter_map(|p| p.as_str()) {
                if idx.share_id.as_deref() == Some(p) {
                    idx.share_files.insert(name.to_string(), entry.clone());
                } else if let Some(parent) = idx.folders.get(p) {
                    if rbsync_core::scan::is_audio(name) {
                        let rel = if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") };
                        idx.songs.insert(rel, entry.clone());
                    }
                }
            }
        }
        if let Some(next) = v["nextPageToken"].as_str() {
            token = next.to_string();
            continue;
        }
        idx.page_token = v["newStartPageToken"].as_str().map(String::from).or(Some(token));
        return Ok(Some(idx));
    }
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
fn start_download(path: &Path, e: &Entry) -> std::io::Result<Arc<Dl>> {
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
            let r = call("GET", &format!("{API}/files/{}?alt=media&supportsAllDrives=true", enc(&id)), None, 600)?;
            let mut body = r.into_reader();
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = body.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                let mut st = d2.state.lock().unwrap();
                st.0 += n as u64;
                d2.cv.notify_all();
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
    /// A ranged read from Drive: where it is now, and the stream.
    side: Option<(u64, Box<dyn Read + Send + Sync>)>,
}

/// How far past the download a read must be to fetch that part separately.
const JUMP_AHEAD: u64 = 1 << 20;

impl Growing {
    fn read_side(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.side.as_ref().is_none_or(|(at, _)| *at != self.pos) {
            let url = format!("{API}/files/{}?alt=media&supportsAllDrives=true", enc(&self.id));
            let r = call_from("GET", &url, None, 600, Some(self.pos)).map_err(std::io::Error::other)?;
            self.side = Some((self.pos, Box::new(r.into_reader())));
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
                        return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "Google Drive stopped sending the song."));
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
        let not_found = || std::io::Error::new(std::io::ErrorKind::NotFound, "This song isn't on the phone or on Google Drive.");
        let root = mirror_root(&app).map_err(|_| not_found())?;
        let rel = rel_of(&root, &path.to_string_lossy()).ok_or_else(not_found)?;
        let idx = index(&app);
        let e = idx.songs.get(&rel).ok_or_else(not_found)?;
        let dl = start_download(path, e)?;
        let file = std::fs::File::open(part_path(path)).or_else(|_| std::fs::File::open(path))?;
        let app2 = app.clone();
        let dl2 = dl.clone();
        std::thread::spawn(move || {
            if finish(&dl2).is_ok() {
                trim_cache(&app2);
            }
        });
        Ok(Box::new(Growing { file, dl, pos: 0, id: e.id.clone(), side: None }))
    }));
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
fn trim_cache(app: &AppHandle) {
    let (Ok(root), s) = (mirror_root(app), load(app)) else { return };
    let keep = pins(app);
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = walkdir::WalkDir::new(&root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| rel_of(&root, &e.path().to_string_lossy()).is_some_and(|r| !keep.contains(&r) && rbsync_core::scan::is_audio(&r)))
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
        loop {
            let (Ok(root), idx, want) = (mirror_root(&app), index(&app), pins(&app)) else { break };
            let todo: Vec<String> = want.iter().filter(|r| !abs(&root, r).is_file() && idx.songs.contains_key(*r)).cloned().collect();
            let total = want.len();
            let _ = app.emit("drive-progress", DownloadProgress { done: total - todo.len(), total, error: last_err.clone() });
            let Some(rel) = todo.first() else { break };
            let path = abs(&root, rel);
            let res = start_download(&path, &idx.songs[rel]).map_err(|e| e.to_string()).and_then(|d| finish(&d));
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

fn download_to(id: &str, to: &Path) -> Result<(), String> {
    let r = call("GET", &format!("{API}/files/{}?alt=media&supportsAllDrives=true", enc(id)), None, 600)?;
    let mut f = std::fs::File::create(to).map_err(|e| e.to_string())?;
    std::io::copy(&mut r.into_reader(), &mut f).map_err(|e| e.to_string())?;
    Ok(())
}

fn create_folder(parent: &str, name: &str) -> Result<String, String> {
    let meta = serde_json::json!({ "name": name, "mimeType": FOLDER, "parents": [parent] }).to_string();
    let v: Value = call("POST", &format!("{API}/files?supportsAllDrives=true&fields=id"), Some(("application/json", meta.as_bytes())), 60)?.into_json().map_err(|e| e.to_string())?;
    v["id"].as_str().map(str::to_string).ok_or_else(|| "Google Drive didn't make the folder.".into())
}

/// Put a file in a Drive folder, replacing `existing` if given.
fn upload(folder: &str, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<(), String> {
    if let Some(id) = existing {
        call("PATCH", &format!("{UPLOAD}/files/{}?uploadType=media&supportsAllDrives=true", enc(id)), Some(("application/octet-stream", bytes)), 600)?;
        return Ok(());
    }
    let boundary = "esync-upload-boundary";
    let meta = serde_json::json!({ "name": name, "parents": [folder] }).to_string();
    let mut body = Vec::new();
    body.extend(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
    call("POST", &format!("{UPLOAD}/files?uploadType=multipart&supportsAllDrives=true"), Some((&format!("multipart/related; boundary={boundary}"), &body)), 600)?;
    Ok(())
}

#[derive(Serialize)]
pub struct DriveStatus {
    enabled: bool,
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
    DriveStatus {
        enabled: s.enabled,
        signed_in: signed_in(),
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

/// Bring the phone up to date with Drive: the song list, the PC's ratings,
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
    step: &'static str,
}

pub fn sync_now(app: &AppHandle) -> CmdResult<()> {
    let mut s = load(app);
    if !s.enabled || s.root_id.is_empty() {
        return Err("Choose your music folder on Google Drive in Settings first.".into());
    }
    let a = app.clone();
    let old = index(app);
    let quick = if old.songs.is_empty() { None } else { apply_changes(&old)? };
    let idx = match quick {
        Some(i) => i,
        None => read_index(&s.root_id, &move |n| {
            let _ = a.emit("drive-sync", SyncProgress { songs: n, step: "Reading your music on Google Drive" });
        })?,
    };
    std::fs::write(index_path(app)?, serde_json::to_string(&idx).map_err(err)?).map_err(err)?;
    let idx = Arc::new(idx);
    *INDEX.lock().unwrap() = Some(idx.clone());

    let _ = app.emit("drive-sync", SyncProgress { songs: idx.songs.len(), step: "Bringing in your ratings and plays from the PC" });
    let mut db = library_db(app)?;
    // Song details: what we had, updated from the PC's copy when that
    // changed (it can be tens of MB, so only then).
    let mut pc_tracks: HashMap<String, Track> = db.load().map_err(err)?.into_iter().map(|t| (t.rel.to_lowercase(), t)).collect();
    let pc_new = idx.share_files.get(PC_DB).filter(|e| e.mtime != s.pc_db_mtime);
    if let Some(e) = pc_new {
        s.pc_db_mtime = e.mtime;
        let tmp = tmp_file(app, PC_DB)?;
        download_to(&e.id, &tmp)?;
        let pc = LibraryDb::open(&tmp).map_err(err)?;
        db.merge_from(&pc).map_err(err)?;
        pc_tracks.extend(pc.load().map_err(err)?.into_iter().map(|t| (t.rel.to_lowercase(), t)));
        drop(pc);
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(PathBuf::from(format!("{}{ext}", tmp.display())));
        }
    }
    let tracks: Vec<Track> = idx.songs.iter().map(|(rel, e)| pc_tracks.remove(&rel.to_lowercase()).map(|t| Track { rel: rel.clone(), ..t }).unwrap_or_else(|| track_from_path(rel, e))).collect();
    db.replace_index(&tracks).map_err(err)?;

    let _ = app.emit("drive-sync", SyncProgress { songs: idx.songs.len(), step: "Leaving the phone's ratings and plays for the PC" });
    let snap = tmp_file(app, PHONE_DB)?;
    db.snapshot_to(&snap).map_err(err)?;
    let bytes = std::fs::read(&snap).map_err(err)?;
    let _ = std::fs::remove_file(&snap);
    let share = match &idx.share_id {
        Some(id) => id.clone(),
        None => create_folder(&s.root_id, SHARE_DIR)?,
    };
    upload(&share, PHONE_DB, idx.share_files.get(PHONE_DB).map(|e| e.id.as_str()), &bytes)?;
    let _ = app.emit("drive-sync", SyncProgress { songs: idx.songs.len(), step: "Bringing down the DJ's shows from the PC" });
    if let Err(e) = fetch_pc_shows(app, &idx) {
        dlog(&format!("drive: DJ shows from the PC: {e}"));
    }

    let st = app.state::<PlayerState>();
    *st.tracks.lock().unwrap() = db.load().map_err(err)?;
    drop(db);
    load_ratings(app, &st);
    s.last_sync = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    save(app, &s)?;
    download_pinned(app);
    Ok(())
}

/// The DJ shows the PC recorded (see `pc_shows`): the newest few, with their
/// spoken clips, so they play even offline.
fn fetch_pc_shows(app: &AppHandle, idx: &Index) -> CmdResult<()> {
    let dir = crate::pc_shows::local_dir(app)?;
    for name in crate::pc_shows::wanted(app, idx.share_files.keys().map(String::as_str)) {
        let path = dir.join(&name);
        if !path.is_file() {
            let tmp = dir.join(format!("{name}.partial"));
            download_to(&idx.share_files[&name].id, &tmp)?;
            std::fs::rename(&tmp, &path).map_err(err)?;
        }
        let show: crate::pc_shows::PcShow = serde_json::from_slice(&std::fs::read(&path).map_err(err)?).map_err(err)?;
        for c in show.clips {
            let to = dir.join(&c.file);
            if to.is_file() {
                continue;
            }
            // Drive for desktop may not have carried it up yet: next time.
            let Some(e) = idx.share_files.get(&c.file) else { continue };
            let tmp = dir.join(format!("{}.partial", c.file));
            download_to(&e.id, &tmp)?;
            std::fs::rename(&tmp, &to).map_err(err)?;
        }
    }
    crate::pc_shows::tidy_local(app);
    Ok(())
}

// ------------------------------------------------------------- set up/choose

#[derive(Serialize)]
pub struct FolderChoice {
    id: String,
    name: String,
    /// Where it is, e.g. "My Drive" or "Computers › My PC".
    place: String,
    /// Folders directly inside it (most likely first).
    subfolders: usize,
}

/// Folders on Drive with this name, to pick the music folder.
#[tauri::command]
pub async fn drive_find_folders(name: String) -> CmdResult<Vec<FolderChoice>> {
    tauri::async_runtime::spawn_blocking(move || -> CmdResult<Vec<FolderChoice>> {
        let found = list(&format!("name = '{}' and mimeType = '{FOLDER}' and trashed = false", q(name.trim())))?;
        let mut names: HashMap<String, (String, Option<String>)> = HashMap::new();
        let mut out = Vec::new();
        for f in found.into_iter().take(20) {
            let mut place = Vec::new();
            let mut parent = f.parents.first().cloned();
            for _ in 0..4 {
                let Some(p) = parent.clone() else { break };
                let entry = match names.get(&p) {
                    Some(e) => e.clone(),
                    None => {
                        let v = get_json(&format!("{API}/files/{}?fields=name,parents&supportsAllDrives=true", enc(&p))).unwrap_or(Value::Null);
                        let e = (v["name"].as_str().unwrap_or("").to_string(), v["parents"][0].as_str().map(str::to_string));
                        names.insert(p.clone(), e.clone());
                        e
                    }
                };
                if !entry.0.is_empty() {
                    place.push(entry.0.clone());
                }
                parent = entry.1;
            }
            place.reverse();
            // How many folders it holds (artists, for a music library): the
            // real library is the one with the most.
            let subfolders = list(&format!("'{}' in parents and mimeType = '{FOLDER}' and trashed = false", q(&f.id))).map(|v| v.len()).unwrap_or(0);
            out.push(FolderChoice { id: f.id, name: f.name, place: if place.is_empty() { "My Drive".into() } else { place.join(" › ") }, subfolders });
        }
        out.sort_by(|a, b| b.subfolders.cmp(&a.subfolders));
        Ok(out)
    })
    .await
    .map_err(err)?
}

/// Use this Drive folder as the music library (or `None` to go back to the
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
            s.root_id = id;
            s.root_name = name.unwrap_or_default();
            let root = mirror_root(&app)?;
            std::fs::create_dir_all(&root).map_err(err)?;
            settings.library_root = root.display().to_string();
        }
        None => {
            s.enabled = false;
            settings.library_root = "/storage/emulated/0/Music".into();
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
            let _ = start_download(&next_path, e);
        }
    });
}

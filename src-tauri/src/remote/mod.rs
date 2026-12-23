//! The cloud services the phone can play music from: Google Drive, Dropbox,
//! OneDrive, and WebDAV servers (Nextcloud, ownCloud, home NAS boxes,
//! pCloud, Koofr and others).
//!
//! `drive.rs` does the work that is the same everywhere (the song list,
//! streaming while downloading, downloads for offline, sharing ratings and
//! plays with the PC). Each service only answers a few questions: what is in
//! a folder, give me this file (from this byte on), keep this file, make
//! this folder.

pub mod dropbox;
pub mod gdrive;
pub mod oauth;
pub mod onedrive;
pub mod webdav;

use crate::CmdResult;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::AppHandle;

/// The folder inside the music folder where the PC and the phone swap notes.
pub const SHARE_DIR: &str = ".esync";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Google,
    Dropbox,
    Onedrive,
    Webdav,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Google => "Google Drive",
            Kind::Dropbox => "Dropbox",
            Kind::Onedrive => "OneDrive",
            Kind::Webdav => "your WebDAV server",
        }
    }

    /// Whether this copy of eSync can sign in to it (Dropbox and OneDrive
    /// need eSync's own app key from them, built in).
    pub fn available(self) -> bool {
        match self {
            #[cfg(target_os = "ios")]
            Kind::Google => !gdrive::IOS_CLIENT_ID.is_empty(),
            #[cfg(not(target_os = "ios"))]
            Kind::Google => true,
            Kind::Webdav => true,
            Kind::Dropbox => !dropbox::APP_KEY.is_empty(),
            Kind::Onedrive => !onedrive::CLIENT_ID.is_empty(),
        }
    }
}

// --------------------------------------------------------------- what's there

/// A file or folder in a listing.
#[derive(Debug, Clone)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub mtime: i64,
}

/// A song (or shared file) on the service, by its path in the library.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub size: u64,
    pub mtime: i64,
}

/// Everything in the music folder on the service.
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Index {
    pub songs: BTreeMap<String, Entry>,
    /// Folder cover images: folder relative path (`""` = top) -> `(file name, entry)`.
    #[serde(default)]
    pub covers: BTreeMap<String, (String, Entry)>,
    /// The `.esync` folder, and the files in it by name.
    pub share_id: Option<String>,
    pub share_files: BTreeMap<String, Entry>,
    /// Every folder of the library: id → path ("" = the top).
    #[serde(default)]
    pub folders: BTreeMap<String, String>,
    /// Where the service's change list left off; the next sync asks only
    /// for what changed since. Its meaning is up to the service.
    #[serde(default)]
    pub page_token: Option<String>,
    /// Which service this list came from.
    #[serde(default)]
    pub kind: Kind,
}

impl Index {
    /// File it under its place in the library (songs, covers, or the `.esync` files).
    pub fn add(&mut self, parent_rel: Option<&str>, parent_is_share: bool, it: &Item) {
        let e = Entry { id: it.id.clone(), size: it.size, mtime: it.mtime };
        if parent_is_share {
            if !it.folder {
                self.share_files.insert(it.name.clone(), e);
            }
            return;
        }
        let Some(parent) = parent_rel else { return };
        if it.folder {
            return;
        }
        if rbsync_core::scan::is_audio(&it.name) {
            let rel = if parent.is_empty() { it.name.clone() } else { format!("{parent}/{}", it.name) };
            self.songs.insert(rel, e);
        } else if let Some(pri) = rbsync_core::art::folder_art_priority(&it.name) {
            let replace = self
                .covers
                .get(parent)
                .is_none_or(|(cur_name, _)| pri < rbsync_core::art::folder_art_priority(cur_name).unwrap_or(usize::MAX));
            if replace {
                self.covers.insert(parent.to_string(), (it.name.clone(), e));
            }
        }
    }
}

/// A folder to offer when picking the music folder.
#[derive(Serialize, Clone)]
pub struct FolderChoice {
    pub id: String,
    pub name: String,
    /// Where it is, e.g. "My Drive" or "Computers › My PC".
    pub place: String,
    /// Folders directly inside it (most likely first).
    pub subfolders: usize,
}

pub type Stream = Box<dyn Read + Send + Sync>;

pub trait Backend: Send + Sync {
    fn kind(&self) -> Kind;

    fn label(&self) -> &'static str {
        self.kind().label()
    }

    /// The top folder to start browsing from.
    fn top(&self) -> String {
        String::new()
    }

    /// What is directly inside a folder.
    fn list(&self, folder: &str) -> Result<Vec<Item>, String>;

    /// What is directly inside each of these folders, by folder. Services
    /// that can answer for many folders at once do so.
    fn list_many(&self, folders: &[String]) -> Result<Vec<(String, Item)>, String> {
        // A few at a time: a big library has thousands of folders.
        let out = Mutex::new(Vec::new());
        let failed = Mutex::new(None);
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(f) = folders.get(i) else { break };
                    if failed.lock().unwrap().is_some() {
                        break;
                    }
                    match self.list(f) {
                        Ok(items) => out.lock().unwrap().extend(items.into_iter().map(|it| (f.clone(), it))),
                        Err(e) => *failed.lock().unwrap() = Some(e),
                    }
                });
            }
        });
        match failed.into_inner().unwrap() {
            Some(e) => Err(e),
            None => Ok(out.into_inner().unwrap()),
        }
    }

    /// Read the whole music folder.
    fn read_index(&self, root: &str, progress: &dyn Fn(usize)) -> Result<Index, String> {
        walk(self, root, progress)
    }

    /// Catch up with what changed since `old` was read, cheaply. None: read
    /// everything again instead.
    fn changes(&self, _old: &Index) -> Result<Option<Index>, String> {
        Ok(None)
    }

    /// A file's bytes, from byte `from` on when given.
    fn open(&self, id: &str, from: Option<u64>) -> Result<Stream, String>;

    /// Keep a file in a folder, replacing the one there (`existing`, if known).
    fn upload(&self, folder: &str, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<(), String>;

    /// Make a folder; returns its id.
    fn create_folder(&self, parent: &str, name: &str) -> Result<String, String>;

    /// Folders with this name anywhere (Google Drive only; others browse).
    fn find_folders(&self, _name: &str) -> Result<Vec<FolderChoice>, String> {
        Err("Browse to your music folder instead.".into())
    }
}

/// Read a music folder a level at a time (with the `.esync` folder's files).
pub fn walk<B: Backend + ?Sized>(b: &B, root: &str, progress: &dyn Fn(usize)) -> Result<Index, String> {
    let mut idx = Index { kind: b.kind(), ..Default::default() };
    let mut level: Vec<(String, String)> = vec![(root.to_string(), String::new())];
    while !level.is_empty() {
        for (id, rel) in &level {
            idx.folders.insert(id.clone(), rel.clone());
        }
        let paths: HashMap<String, String> = level.iter().cloned().collect();
        let ids: Vec<String> = level.iter().map(|(id, _)| id.clone()).collect();
        let mut next = Vec::new();
        for (parent_id, it) in b.list_many(&ids)? {
            let Some(parent) = paths.get(&parent_id) else { continue };
            if it.folder {
                if parent.is_empty() && it.name == SHARE_DIR {
                    idx.share_id = Some(it.id.clone());
                    for g in b.list(&it.id)? {
                        idx.add(None, true, &g);
                    }
                } else if !it.name.starts_with('.') {
                    let rel = if parent.is_empty() { it.name.clone() } else { format!("{parent}/{}", it.name) };
                    next.push((it.id.clone(), rel));
                }
            } else {
                idx.add(Some(parent), false, &it);
            }
        }
        progress(idx.songs.len());
        level = next;
    }
    Ok(idx)
}

// ------------------------------------------------------------------- account

/// Which service the phone uses, and how it signs in. Kept in the app's own
/// private storage on the phone.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub kind: Kind,
    /// Dropbox and OneDrive: the long-lived sign-in from their sign-in page.
    pub refresh_token: String,
    /// Who is signed in, to show.
    pub who: String,
    /// WebDAV: the server's address (the folder to start from), user name
    /// and password (an app password, for Nextcloud).
    pub url: String,
    pub user: String,
    pub password: String,
}

fn account_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(crate::err)?.join("cloud-account.json"))
}

static ACCOUNT: Mutex<Option<Account>> = Mutex::new(None);

pub fn account(app: &AppHandle) -> Account {
    let mut g = ACCOUNT.lock().unwrap();
    if g.is_none() {
        *g = Some(account_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
    }
    g.clone().expect("set above")
}

pub fn save_account(app: &AppHandle, a: &Account) -> CmdResult<()> {
    let p = account_path(app)?;
    std::fs::create_dir_all(p.parent().expect("has parent")).map_err(crate::err)?;
    std::fs::write(&p, serde_json::to_string_pretty(a).map_err(crate::err)?).map_err(crate::err)?;
    *ACCOUNT.lock().unwrap() = Some(a.clone());
    *BACKEND.lock().unwrap() = None;
    #[cfg(target_os = "ios")]
    gdrive::forget_token();
    Ok(())
}

/// Keep a new long-lived sign-in the service handed out, without starting
/// the service over.
pub fn keep_refresh_token(app: &AppHandle, a: &Account) {
    if let (Ok(p), Ok(json)) = (account_path(app), serde_json::to_string_pretty(a)) {
        let _ = std::fs::write(p, json);
    }
    *ACCOUNT.lock().unwrap() = Some(a.clone());
}

static BACKEND: Mutex<Option<Arc<dyn Backend>>> = Mutex::new(None);

/// The service in use.
pub fn backend(app: &AppHandle) -> Arc<dyn Backend> {
    let mut g = BACKEND.lock().unwrap();
    if let Some(b) = g.as_ref() {
        return b.clone();
    }
    let a = account(app);
    let b: Arc<dyn Backend> = match a.kind {
        Kind::Google => Arc::new(gdrive::Google),
        Kind::Dropbox => Arc::new(dropbox::Dropbox::new(app.clone())),
        Kind::Onedrive => Arc::new(onedrive::OneDrive::new(app.clone())),
        Kind::Webdav => Arc::new(webdav::WebDav::new(&a)),
    };
    *g = Some(b.clone());
    b
}

/// Signed in, as far as eSync can tell without asking the service.
pub fn signed_in(app: &AppHandle) -> bool {
    let a = account(app);
    match a.kind {
        #[cfg(target_os = "ios")]
        Kind::Google => !a.refresh_token.is_empty(),
        #[cfg(not(target_os = "ios"))]
        Kind::Google => gdrive::signed_in(),
        Kind::Dropbox | Kind::Onedrive => !a.refresh_token.is_empty(),
        Kind::Webdav => !a.url.is_empty(),
    }
}

// ---------------------------------------------------------------------- http

/// How a request proves who it is.
pub enum Auth {
    Bearer(String),
    Basic(String),
    None,
}

pub struct Req<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: Option<(&'a str, &'a [u8])>,
    /// Limit for the whole request, in seconds. 0 = a song download: no
    /// overall limit, but it gives up after 15 seconds without data.
    pub secs: u64,
    /// Ask for the file from this byte on (HTTP Range).
    pub from: Option<u64>,
}

impl<'a> Req<'a> {
    pub fn get(url: &'a str) -> Self {
        Req { method: "GET", url, headers: &[], body: None, secs: 60, from: None }
    }
}

/// The error text a service put in a refusal, where it gives one.
fn message_of(body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let m = v["error"]["message"].as_str().or(v["error_summary"].as_str()).or(v["error_description"].as_str()).or(v["error"].as_str()).unwrap_or("");
    if m.is_empty() && !body.trim_start().starts_with('<') {
        body.chars().take(200).collect()
    } else {
        m.to_string()
    }
}

/// For songs: no limit on the whole download, but a connection that sends
/// nothing for 15 seconds (the phone slept, the network changed) gives up,
/// so the download can pick up again from where it got to.
fn stream_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(20)).timeout_read(Duration::from_secs(15)).build())
}

/// Send a request. `auth` gives the sign-in (`fresh` = the last one was
/// refused, get a new one). Tries again once after a refused sign-in, and
/// after "too busy" answers.
pub fn send(label: &str, r: &Req, auth: &dyn Fn(bool) -> Result<Auth, String>) -> Result<ureq::Response, String> {
    let mut fresh = false;
    for attempt in 0..3 {
        let mut req = if r.secs == 0 { stream_agent().request(r.method, r.url) } else { ureq::request(r.method, r.url).timeout(Duration::from_secs(r.secs)) };
        match auth(fresh)? {
            Auth::Bearer(t) => req = req.set("Authorization", &format!("Bearer {t}")),
            Auth::Basic(b) => req = req.set("Authorization", &format!("Basic {b}")),
            Auth::None => {}
        }
        for (k, v) in r.headers {
            req = req.set(k, v);
        }
        if let Some(n) = r.from {
            req = req.set("Range", &format!("bytes={n}-"));
        }
        let res = match r.body {
            Some((ctype, bytes)) => {
                if !ctype.is_empty() {
                    req = req.set("Content-Type", ctype);
                }
                req.send_bytes(bytes)
            }
            None => req.call(),
        };
        match res {
            Ok(resp) => return Ok(resp),
            Err(ureq::Error::Status(401, _)) if !fresh => fresh = true,
            Err(ureq::Error::Status(code @ (429 | 503), resp)) if attempt < 2 => {
                let wait = resp.header("Retry-After").and_then(|s| s.parse::<u64>().ok()).unwrap_or(2).min(30);
                let _ = code;
                std::thread::sleep(Duration::from_secs(wait));
            }
            Err(ureq::Error::Status(401, _)) => return Err(format!("{label} didn't accept eSync's sign-in. Sign in again under Settings.")),
            Err(ureq::Error::Status(code, resp)) => {
                let msg = message_of(&resp.into_string().unwrap_or_default());
                return Err(format!("{label} refused ({code}). {msg}").trim_end().to_string());
            }
            Err(e) => return Err(format!("Couldn't reach {label}: {e}")),
        }
    }
    Err(format!("{label} is too busy right now. Try again in a minute."))
}

/// Read from byte `from` of an HTTP response, skipping the prefix if the server
/// ignored the `Range` header and answered with `200 OK`.
pub fn reader_from(r: ureq::Response, from: Option<u64>) -> Result<Stream, String> {
    if let Some(n) = from.filter(|&n| n > 0) {
        if r.status() == 200 {
            let mut rd = r.into_reader();
            let skipped = std::io::copy(&mut std::io::Read::take(&mut rd, n), &mut std::io::sink()).map_err(|e| e.to_string())?;
            if skipped < n {
                return Err("The server ended the stream before the requested position.".into());
            }
            return Ok(Box::new(rd));
        }
    }
    Ok(Box::new(r.into_reader()))
}

/// Percent-encode for a URL's query or path piece.
pub fn enc(s: &str) -> String {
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

/// "2026-12-12T15:04:52.927Z" -> Unix seconds.
pub fn unix(rfc3339: Option<&str>) -> i64 {
    let Some(s) = rfc3339 else { return 0 };
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    days_from_civil(n(0, 4), n(5, 7), n(8, 10)) * 86400 + n(11, 13) * 3600 + n(14, 16) * 60 + n(17, 19)
}

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// An access token from a long-lived sign-in (Dropbox, OneDrive), kept
/// until shortly before it runs out. Tracks fetch time so concurrent workers
/// hitting 401 together trigger only one refresh.
#[derive(Default)]
pub struct TokenCache(Mutex<Option<(String, std::time::Instant, std::time::Instant)>>);

impl TokenCache {
    #[cfg(target_os = "ios")]
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    /// Someone else signed in, or signed out: the next request asks again.
    #[cfg(target_os = "ios")]
    pub fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }

    pub fn get(&self, fresh: bool, refresh: impl FnOnce() -> Result<(String, u64), String>) -> Result<String, String> {
        let asked = std::time::Instant::now();
        let mut g = self.0.lock().unwrap();
        if let Some((t, fetched_at, until)) = g.as_ref() {
            if *until > std::time::Instant::now()
                && (!fresh || *fetched_at >= asked || fetched_at.elapsed() < Duration::from_secs(3))
            {
                return Ok(t.clone());
            }
        }
        let (t, secs) = refresh()?;
        let now = std::time::Instant::now();
        *g = Some((t.clone(), now, now + Duration::from_secs(secs.saturating_sub(300).max(60))));
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(unix(Some("1970-01-02T00:00:00Z")), 86400);
        assert_eq!(unix(Some("2026-12-12T15:04:52.927Z")), 1_797_087_892);
    }
}

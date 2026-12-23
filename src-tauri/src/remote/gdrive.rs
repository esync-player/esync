//! Google Drive. On Android, sign-in happens on the Android side (Google
//! Play services); it hands eSync a short-lived access token through
//! `set_token`, and gives a new one whenever `needs_token` says so. On an
//! iPhone or iPad, eSync signs in itself (see [`IOS_PROVIDER`]).

use super::{enc, send, unix, Auth, Backend, FolderChoice, Index, Item, Kind, Req, Stream};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3";
const FOLDER: &str = "application/vnd.google-apps.folder";
const LABEL: &str = "Google Drive";

// --------------------------------------------------------------------- token

/// iPhone and iPad: there are no Google Play services, so eSync signs in
/// itself (PKCE, like Dropbox), with an "iOS" OAuth client of the eSync
/// Google Cloud project. Its id isn't secret; the build passes it in.
#[cfg(target_os = "ios")]
pub const IOS_CLIENT_ID: &str = match option_env!("ESYNC_GOOGLE_IOS_CLIENT_ID") {
    Some(id) => id,
    None => "",
};

/// "123-abc.apps.googleusercontent.com" -> "com.googleusercontent.apps.123-abc:/oauth2redirect"
pub fn ios_redirect_for(client_id: &str) -> String {
    let id = client_id.trim_end_matches(".apps.googleusercontent.com");
    format!("com.googleusercontent.apps.{id}:/oauth2redirect")
}

#[cfg(target_os = "ios")]
pub static IOS_PROVIDER: super::oauth::Provider = super::oauth::Provider {
    kind: Kind::Google,
    authorize: "https://accounts.google.com/o/oauth2/v2/auth",
    token: "https://oauth2.googleapis.com/token",
    client_id: IOS_CLIENT_ID,
    extra: "&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive&access_type=offline&prompt=consent",
    token_extra: &[],
    who: |_| None,
    redirect: Some(|| ios_redirect_for(IOS_CLIENT_ID)),
};

/// iPhone and iPad: access tokens come straight from the saved sign-in,
/// whenever a request needs one.
#[cfg(target_os = "ios")]
mod ios_token {
    use crate::remote::{oauth, TokenCache};
    use std::sync::OnceLock;
    use tauri::AppHandle;

    static APP: OnceLock<AppHandle> = OnceLock::new();
    static CACHE: TokenCache = TokenCache::new();

    pub fn init(app: &AppHandle) {
        let _ = APP.set(app.clone());
    }

    pub fn get(fresh: bool) -> Result<String, String> {
        let app = APP.get().ok_or("eSync is still starting. Try again in a moment.")?;
        CACHE.get(fresh, || oauth::refresh(app, &super::IOS_PROVIDER))
    }

    pub fn forget() {
        CACHE.clear();
    }
}

#[cfg(target_os = "ios")]
pub use ios_token::{forget as forget_token, init as init_ios};

#[cfg(target_os = "ios")]
use ios_token::get as token;

/// Everywhere else the token is handed in from outside (`set_token`).
#[cfg(not(target_os = "ios"))]
pub use handed_in::{needs_token, set_token, signed_in};
#[cfg(not(target_os = "ios"))]
use handed_in::token;

#[cfg(not(target_os = "ios"))]
mod handed_in {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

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

    pub fn token(fresh: bool) -> Result<String, String> {
        let mut t = TOKEN.lock().unwrap();
        if fresh {
            *t = None;
        }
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
}

// ---------------------------------------------------------------------- http

fn call(method: &str, url: &str, body: Option<(&str, &[u8])>, secs: u64, from: Option<u64>) -> Result<ureq::Response, String> {
    send(LABEL, &Req { method, url, headers: &[], body, secs, from }, &|fresh| Ok(Auth::Bearer(token(fresh)?)))
}

fn get_json(url: &str) -> Result<Value, String> {
    call("GET", url, None, 60, None)?.into_json().map_err(|e| e.to_string())
}

fn q(s: &str) -> String {
    // Drive query strings quote with single quotes.
    s.replace('\\', "\\\\").replace('\'', "\\'")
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

impl DFile {
    fn item(&self) -> Item {
        Item {
            id: self.id.clone(),
            name: self.name.clone(),
            folder: self.mime_type == FOLDER,
            size: self.size.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0),
            mtime: unix(self.modified_time.as_deref()),
        }
    }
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

pub struct Google;

impl Backend for Google {
    fn kind(&self) -> Kind {
        Kind::Google
    }

    fn top(&self) -> String {
        "root".into()
    }

    fn list(&self, folder: &str) -> Result<Vec<Item>, String> {
        Ok(list(&format!("'{}' in parents and trashed = false", q(folder)))?.iter().map(DFile::item).collect())
    }

    /// Everything directly inside any of `folders`, a few dozen per request.
    fn list_many(&self, folders: &[String]) -> Result<Vec<(String, Item)>, String> {
        let mut out = Vec::new();
        for chunk in folders.chunks(40) {
            let ors: Vec<String> = chunk.iter().map(|id| format!("'{}' in parents", q(id))).collect();
            for f in list(&format!("({}) and trashed = false", ors.join(" or ")))? {
                if let Some(p) = f.parents.iter().find(|p| chunk.contains(p)) {
                    out.push((p.clone(), f.item()));
                }
            }
        }
        Ok(out)
    }

    fn read_index(&self, root: &str, progress: &dyn Fn(usize)) -> Result<Index, String> {
        // Changes from here on are picked up by the next sync.
        let token = get_json(&format!("{API}/changes/startPageToken?supportsAllDrives=true")).ok().and_then(|v| v["startPageToken"].as_str().map(String::from));
        let mut idx = super::walk(self, root, progress)?;
        idx.page_token = token;
        Ok(idx)
    }

    /// Catch up with Drive's change list. None when a full walk is needed
    /// instead (a folder was added, moved, renamed or removed, or Drive
    /// forgot where we left off).
    fn changes(&self, old: &Index) -> Result<Option<Index>, String> {
        let Some(mut token) = old.page_token.clone() else { return Ok(None) };
        if old.folders.is_empty() {
            return Ok(None);
        }
        if old.covers.is_empty() && !old.songs.is_empty() {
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
                idx.covers.retain(|_, (_, e)| e.id != id);
                idx.share_files.retain(|_, e| e.id != id);
                if gone {
                    continue;
                }
                let it = Item {
                    id: id.to_string(),
                    name: f["name"].as_str().unwrap_or_default().to_string(),
                    folder: false,
                    size: f["size"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
                    mtime: unix(f["modifiedTime"].as_str()),
                };
                for p in f["parents"].as_array().into_iter().flatten().filter_map(|p| p.as_str()) {
                    let share = idx.share_id.as_deref() == Some(p);
                    let parent = idx.folders.get(p).cloned();
                    idx.add(parent.as_deref(), share, &it);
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

    fn open(&self, id: &str, from: Option<u64>) -> Result<Stream, String> {
        let r = call("GET", &format!("{API}/files/{}?alt=media&supportsAllDrives=true", enc(id)), None, 0, from)?;
        super::reader_from(r, from)
    }

    fn upload(&self, folder: &str, name: &str, existing: Option<&str>, bytes: &[u8]) -> Result<(), String> {
        if let Some(id) = existing {
            call("PATCH", &format!("{UPLOAD}/files/{}?uploadType=media&supportsAllDrives=true", enc(id)), Some(("application/octet-stream", bytes)), 600, None)?;
            return Ok(());
        }
        let boundary = "esync-upload-boundary";
        let meta = serde_json::json!({ "name": name, "parents": [folder] }).to_string();
        let mut body = Vec::new();
        body.extend(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
        body.extend_from_slice(bytes);
        body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
        call("POST", &format!("{UPLOAD}/files?uploadType=multipart&supportsAllDrives=true"), Some((&format!("multipart/related; boundary={boundary}"), &body)), 600, None)?;
        Ok(())
    }

    fn create_folder(&self, parent: &str, name: &str) -> Result<String, String> {
        let meta = serde_json::json!({ "name": name, "mimeType": FOLDER, "parents": [parent] }).to_string();
        let v: Value = call("POST", &format!("{API}/files?supportsAllDrives=true&fields=id"), Some(("application/json", meta.as_bytes())), 60, None)?.into_json().map_err(|e| e.to_string())?;
        v["id"].as_str().map(str::to_string).ok_or_else(|| "Google Drive didn't make the folder.".into())
    }

    /// Folders on Drive with this name, to pick the music folder. (Drive for
    /// desktop keeps a computer's folders under "Computers", outside My
    /// Drive, so browsing from the top wouldn't find them.)
    fn find_folders(&self, name: &str) -> Result<Vec<FolderChoice>, String> {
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
        out.sort_by_key(|a| std::cmp::Reverse(a.subfolders));
        Ok(out)
    }
}


#[cfg(test)]
mod ios_redirect_tests {
    #[test]
    fn redirect_is_the_reversed_client_id() {
        assert_eq!(super::ios_redirect_for("123-abc.apps.googleusercontent.com"), "com.googleusercontent.apps.123-abc:/oauth2redirect");
    }
}

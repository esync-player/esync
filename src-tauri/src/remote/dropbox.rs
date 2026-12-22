//! Dropbox. Files are named by their path ("/Music/Artist/Album/01 - x.flac");
//! the music folder is read in one go with Dropbox's own "everything under
//! this folder" listing, and later syncs ask it only for what changed.

use super::oauth::{self, Provider};
use super::{send, unix, Auth, Backend, Index, Item, Kind, Req, Stream, TokenCache, SHARE_DIR};
use serde_json::{json, Value};
use tauri::AppHandle;

/// eSync's app key from the Dropbox App Console (public; sign-in uses PKCE,
/// so there is no secret). Empty: this build can't sign in to Dropbox.
pub const APP_KEY: &str = match option_env!("ESYNC_DROPBOX_KEY") {
    Some(k) => k,
    None => "",
};

const API: &str = "https://api.dropboxapi.com/2";
const CONTENT: &str = "https://content.dropboxapi.com/2";
const LABEL: &str = "Dropbox";

fn who(token: &str) -> Option<String> {
    let v: Value = ureq::post(&format!("{API}/users/get_current_account")).set("Authorization", &format!("Bearer {token}")).call().ok()?.into_json().ok()?;
    v["email"].as_str().or(v["name"]["display_name"].as_str()).map(String::from)
}

pub static PROVIDER: Provider = Provider {
    kind: Kind::Dropbox,
    authorize: "https://www.dropbox.com/oauth2/authorize",
    token: "https://api.dropboxapi.com/oauth2/token",
    client_id: APP_KEY,
    extra: "&token_access_type=offline&scope=account_info.read%20files.metadata.read%20files.content.read%20files.content.write",
    token_extra: &[],
    who,
    redirect: None,
};

pub struct Dropbox {
    app: AppHandle,
    token: TokenCache,
}

impl Dropbox {
    pub fn new(app: AppHandle) -> Self {
        Self { app, token: TokenCache::default() }
    }

    fn auth(&self, fresh: bool) -> Result<Auth, String> {
        Ok(Auth::Bearer(self.token.get(fresh, || oauth::refresh(&self.app, &PROVIDER))?))
    }

    fn rpc(&self, endpoint: &str, arg: &Value) -> Result<Value, String> {
        let body = arg.to_string();
        let url = format!("{API}{endpoint}");
        send(LABEL, &Req { method: "POST", url: &url, headers: &[], body: Some(("application/json", body.as_bytes())), secs: 60, from: None }, &|f| self.auth(f))?
            .into_json()
            .map_err(|e| e.to_string())
    }

    /// Every page of a listing (or of the changes since `cursor`).
    fn pages(&self, first: Result<Value, String>, each: &mut dyn FnMut(&Value)) -> Result<String, String> {
        let mut v = first?;
        loop {
            for e in v["entries"].as_array().into_iter().flatten() {
                each(e);
            }
            let cursor = v["cursor"].as_str().unwrap_or_default().to_string();
            if !v["has_more"].as_bool().unwrap_or(false) {
                return Ok(cursor);
            }
            v = self.rpc("/files/list_folder/continue", &json!({ "cursor": cursor }))?;
        }
    }
}

fn item(e: &Value) -> Item {
    Item {
        id: e["path_display"].as_str().unwrap_or_default().to_string(),
        name: e["name"].as_str().unwrap_or_default().to_string(),
        folder: e[".tag"] == "folder",
        size: e["size"].as_u64().unwrap_or(0),
        mtime: unix(e["server_modified"].as_str()),
    }
}

/// A path's place under the music folder ("" = the folder itself), or None
/// when it's somewhere else. Dropbox paths ignore case.
fn rel_under(root_lower: &str, path_lower: &str, path_display: &str) -> Option<String> {
    let rest = if root_lower.is_empty() { path_lower } else { path_lower.strip_prefix(root_lower)? };
    if rest.is_empty() {
        return Some(String::new());
    }
    rest.strip_prefix('/')?;
    // Match by '/'-separated segment count instead of byte lengths so Unicode
    // case-folding length changes (e.g. İ -> i̇) never underflow or mis-slice.
    let root_segs = if root_lower.is_empty() {
        0
    } else {
        root_lower.trim_matches('/').split('/').filter(|s| !s.is_empty()).count()
    };
    let disp_segs: Vec<&str> = path_display.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    if disp_segs.len() > root_segs {
        let candidate = disp_segs[root_segs..].join("/");
        if candidate.to_lowercase() == rest[1..] {
            return Some(candidate);
        }
    }
    Some(rest[1..].to_string())
}

impl Dropbox {
    /// File a listing entry into the index. False: something changed that
    /// needs a full read (a folder appeared, went or moved).
    fn file(&self, idx: &mut Index, root_lower: &str, e: &Value, changes: bool) -> bool {
        let lower = e["path_lower"].as_str().unwrap_or_default();
        let shown = e["path_display"].as_str().unwrap_or(lower);
        let Some(rel) = rel_under(root_lower, lower, shown) else { return true };
        let share_prefix = format!("{SHARE_DIR}/");
        let in_share = rel.to_lowercase().starts_with(&share_prefix);
        let hidden = rel.split('/').any(|p| p.starts_with('.')) && !in_share && rel != SHARE_DIR;
        match e[".tag"].as_str() {
            Some("deleted") => {
                if idx.folders.values().any(|f| f.eq_ignore_ascii_case(&rel)) {
                    return false;
                }
                let gone = rel.to_lowercase();
                idx.songs.retain(|r, _| r.to_lowercase() != gone);
                idx.covers.retain(|dir, (name, _)| {
                    let full = if dir.is_empty() { name.to_lowercase() } else { format!("{dir}/{name}").to_lowercase() };
                    full != gone
                });
                if in_share {
                    idx.share_files.retain(|n, _| gone != format!("{share_prefix}{}", n.to_lowercase()));
                }
            }
            Some("folder") => {
                if rel == SHARE_DIR {
                    idx.share_id = Some(shown.to_string());
                    if changes && !idx.folders.contains_key(shown) {
                        idx.folders.insert(shown.to_string(), rel);
                    }
                } else if !hidden && !in_share {
                    if changes && !idx.folders.values().any(|f| f == &rel) {
                        return false;
                    }
                    idx.folders.insert(shown.to_string(), rel);
                }
            }
            Some("file") => {
                let it = item(e);
                if in_share && rel.matches('/').count() == 1 {
                    idx.add(None, true, &it);
                } else if !hidden && !in_share {
                    let parent = rel.rsplit_once('/').map_or("", |x| x.0).to_string();
                    idx.add(Some(&parent), false, &it);
                }
            }
            _ => {}
        }
        true
    }
}

impl Backend for Dropbox {
    fn kind(&self) -> Kind {
        Kind::Dropbox
    }

    fn list(&self, folder: &str) -> Result<Vec<Item>, String> {
        let mut out = Vec::new();
        self.pages(self.rpc("/files/list_folder", &json!({ "path": folder, "limit": 2000 })), &mut |e| {
            if e[".tag"] != "deleted" {
                out.push(item(e));
            }
        })?;
        Ok(out)
    }

    fn read_index(&self, root: &str, progress: &dyn Fn(usize)) -> Result<Index, String> {
        let mut idx = Index { kind: Kind::Dropbox, ..Default::default() };
        idx.folders.insert(root.to_string(), String::new());
        let root_lower = root.to_lowercase();
        let mut n = 0usize;
        let first = self.rpc("/files/list_folder", &json!({ "path": root, "recursive": true, "limit": 2000 }));
        let cursor = self.pages(first, &mut |e| {
            self.file(&mut idx, &root_lower, e, false);
            n += 1;
            if n.is_multiple_of(2000) {
                progress(idx.songs.len());
            }
        })?;
        idx.page_token = Some(cursor);
        progress(idx.songs.len());
        Ok(idx)
    }

    fn changes(&self, old: &Index) -> Result<Option<Index>, String> {
        if old.covers.is_empty() && !old.songs.is_empty() {
            return Ok(None);
        }
        let Some(cursor) = old.page_token.clone() else { return Ok(None) };
        let Some(root) = old.folders.iter().find(|(_, rel)| rel.is_empty()).map(|(id, _)| id.to_lowercase()) else { return Ok(None) };
        let mut idx = old.clone();
        let mut full = false;
        let first = match self.rpc("/files/list_folder/continue", &json!({ "cursor": cursor })) {
            // Dropbox forgot where we left off ("reset"): read it all again.
            Err(e) if e.contains("(409)") => return Ok(None),
            r => r,
        };
        let cursor = self.pages(first, &mut |e| {
            if !full && !self.file(&mut idx, &root, e, true) {
                full = true;
            }
        })?;
        if full {
            return Ok(None);
        }
        idx.page_token = Some(cursor);
        Ok(Some(idx))
    }

    fn open(&self, id: &str, from: Option<u64>) -> Result<Stream, String> {
        let arg = json!({ "path": id }).to_string();
        let url = format!("{CONTENT}/files/download");
        // Header values must be plain ASCII: escape everything else.
        let arg = ascii_json(&arg);
        let r = send(LABEL, &Req { method: "POST", url: &url, headers: &[("Dropbox-API-Arg", &arg)], body: Some(("", &[])), secs: 0, from }, &|f| self.auth(f))?;
        super::reader_from(r, from)
    }

    fn upload(&self, folder: &str, name: &str, _existing: Option<&str>, bytes: &[u8]) -> Result<(), String> {
        let arg = ascii_json(&json!({ "path": format!("{folder}/{name}"), "mode": "overwrite", "mute": true }).to_string());
        let url = format!("{CONTENT}/files/upload");
        send(LABEL, &Req { method: "POST", url: &url, headers: &[("Dropbox-API-Arg", &arg)], body: Some(("application/octet-stream", bytes)), secs: 600, from: None }, &|f| self.auth(f))?;
        Ok(())
    }

    fn create_folder(&self, parent: &str, name: &str) -> Result<String, String> {
        let path = format!("{parent}/{name}");
        match self.rpc("/files/create_folder_v2", &json!({ "path": path })) {
            Ok(v) => Ok(v["metadata"]["path_display"].as_str().unwrap_or(&path).to_string()),
            // Already there.
            Err(e) if e.contains("(409)") => Ok(path),
            Err(e) => Err(e),
        }
    }
}

/// JSON with every non-ASCII character written as \uXXXX.
fn ascii_json(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut b = [0u16; 2];
            for u in c.encode_utf16(&mut b) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(rel_under("/music", "/music/a/b.flac", "/Music/A/B.flac").as_deref(), Some("A/B.flac"));
        assert_eq!(rel_under("/music", "/music", "/Music").as_deref(), Some(""));
        assert_eq!(rel_under("/music", "/musical/x", "/Musical/x"), None);
        assert_eq!(rel_under("", "/a/b", "/A/B").as_deref(), Some("A/B"));
        assert_eq!(rel_under("/music", "/music/i\u{307}stanbul/a.flac", "/Music/İstanbul/a.flac").as_deref(), Some("İstanbul/a.flac"));
        assert_eq!(rel_under("/music", "/music/a/i\u{307}b.flac", "/Music/A/İb.flac").as_deref(), Some("A/İb.flac"));
        assert_eq!(ascii_json("é"), "\\u00e9");
    }
}

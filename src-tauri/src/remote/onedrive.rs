//! OneDrive (personal, and work or school accounts that allow it), through
//! Microsoft Graph. The music folder is read with Graph's "delta" listing,
//! which returns everything under a folder in a few big pages and later
//! only what changed.

use super::oauth::{self, Provider};
use super::{enc, send, unix, Auth, Backend, Index, Item, Kind, Req, Stream, TokenCache, SHARE_DIR};
use serde_json::{json, Value};
use std::collections::HashMap;
use tauri::AppHandle;

/// eSync's application (client) ID from Microsoft Entra app registrations.
/// Public client, PKCE: no secret. Empty: this build can't sign in to OneDrive.
pub const CLIENT_ID: &str = match option_env!("ESYNC_ONEDRIVE_CLIENT") {
    Some(k) => k,
    None => "",
};

const API: &str = "https://graph.microsoft.com/v1.0";
const LABEL: &str = "OneDrive";
const SELECT: &str = "id,name,size,folder,file,lastModifiedDateTime,parentReference,deleted";

fn who(token: &str) -> Option<String> {
    let v: Value = ureq::get(&format!("{API}/me/drive?$select=owner")).set("Authorization", &format!("Bearer {token}")).call().ok()?.into_json().ok()?;
    v["owner"]["user"]["email"].as_str().or(v["owner"]["user"]["displayName"].as_str()).map(String::from)
}

pub static PROVIDER: Provider = Provider {
    kind: Kind::Onedrive,
    authorize: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
    token: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
    client_id: CLIENT_ID,
    extra: "&scope=Files.ReadWrite%20User.Read%20offline_access&prompt=select_account",
    token_extra: &[("scope", "Files.ReadWrite User.Read offline_access")],
    who,
    redirect: None,
};

pub struct OneDrive {
    app: AppHandle,
    token: TokenCache,
}

impl OneDrive {
    pub fn new(app: AppHandle) -> Self {
        Self { app, token: TokenCache::default() }
    }

    fn auth(&self, fresh: bool) -> Result<Auth, String> {
        Ok(Auth::Bearer(self.token.get(fresh, || oauth::refresh(&self.app, &PROVIDER))?))
    }

    fn get(&self, url: &str) -> Result<Value, String> {
        send(LABEL, &Req::get(url), &|f| self.auth(f))?.into_json().map_err(|e| e.to_string())
    }

    fn json(&self, method: &str, url: &str, body: &Value) -> Result<Value, String> {
        let b = body.to_string();
        send(LABEL, &Req { method, url, headers: &[], body: Some(("application/json", b.as_bytes())), secs: 60, from: None }, &|f| self.auth(f))?
            .into_json()
            .map_err(|e| e.to_string())
    }

    /// Every page from a listing address; returns the delta link, if any.
    fn pages(&self, mut url: String, each: &mut dyn FnMut(&Value)) -> Result<Option<String>, String> {
        loop {
            let v = self.get(&url)?;
            for e in v["value"].as_array().into_iter().flatten() {
                each(e);
            }
            match v["@odata.nextLink"].as_str() {
                Some(next) => url = next.to_string(),
                None => return Ok(v["@odata.deltaLink"].as_str().map(String::from)),
            }
        }
    }
}

fn item(e: &Value) -> Item {
    Item {
        id: e["id"].as_str().unwrap_or_default().to_string(),
        name: e["name"].as_str().unwrap_or_default().to_string(),
        folder: e.get("folder").is_some_and(|f| !f.is_null()),
        size: e["size"].as_u64().unwrap_or(0),
        mtime: unix(e["lastModifiedDateTime"].as_str()),
    }
}

impl Backend for OneDrive {
    fn kind(&self) -> Kind {
        Kind::Onedrive
    }

    fn top(&self) -> String {
        "root".into()
    }

    fn list(&self, folder: &str) -> Result<Vec<Item>, String> {
        let mut out = Vec::new();
        self.pages(format!("{API}/me/drive/items/{}/children?$top=1000&$select={SELECT}", enc(folder)), &mut |e| out.push(item(e)))?;
        Ok(out)
    }

    fn read_index(&self, root: &str, progress: &dyn Fn(usize)) -> Result<Index, String> {
        // Delta on a folder below the top works on personal OneDrive; work
        // accounts only allow it on the top, so they walk instead.
        let mut all: Vec<(String, Item)> = Vec::new();
        let delta = self.pages(format!("{API}/me/drive/items/{}/delta?$select={SELECT}", enc(root)), &mut |e| {
            if e.get("deleted").is_none_or(Value::is_null) {
                let parent = e["parentReference"]["id"].as_str().unwrap_or_default().to_string();
                all.push((parent, item(e)));
                if all.len().is_multiple_of(5000) {
                    progress(all.len());
                }
            }
        });
        let delta = match delta {
            Ok(d) => d,
            Err(_) => return super::walk(self, root, progress),
        };
        let mut idx = Index { kind: Kind::Onedrive, ..Default::default() };
        idx.folders.insert(root.to_string(), String::new());
        // Folders first, outside in: a folder's path is its parent's plus its name.
        let names: HashMap<&str, (&str, &str)> = all.iter().filter(|(_, it)| it.folder).map(|(p, it)| (it.id.as_str(), (p.as_str(), it.name.as_str()))).collect();
        let mut path_of: HashMap<String, Option<String>> = HashMap::new();
        path_of.insert(root.to_string(), Some(String::new()));
        fn resolve(id: &str, names: &HashMap<&str, (&str, &str)>, path_of: &mut HashMap<String, Option<String>>, depth: usize) -> Option<String> {
            if let Some(p) = path_of.get(id) {
                return p.clone();
            }
            let r = (|| {
                let (parent, name) = names.get(id)?;
                if depth > 64 || name.starts_with('.') {
                    return None;
                }
                let up = resolve(parent, names, path_of, depth + 1)?;
                Some(if up.is_empty() { name.to_string() } else { format!("{up}/{name}") })
            })();
            path_of.insert(id.to_string(), r.clone());
            r
        }
        for (parent, it) in &all {
            if it.folder {
                if it.name == SHARE_DIR && parent == root {
                    idx.share_id = Some(it.id.clone());
                } else if let Some(rel) = resolve(&it.id, &names, &mut path_of, 0) {
                    idx.folders.insert(it.id.clone(), rel);
                }
            }
        }
        for (parent, it) in &all {
            if it.folder {
                continue;
            }
            if idx.share_id.as_deref() == Some(parent.as_str()) {
                idx.add(None, true, it);
            } else if let Some(rel) = idx.folders.get(parent).cloned() {
                idx.add(Some(&rel), false, it);
            }
        }
        idx.page_token = delta;
        progress(idx.songs.len());
        Ok(idx)
    }

    fn changes(&self, old: &Index) -> Result<Option<Index>, String> {
        let Some(link) = old.page_token.clone() else { return Ok(None) };
        let mut idx = old.clone();
        let by_id: HashMap<String, String> = idx.songs.iter().map(|(rel, e)| (e.id.clone(), rel.clone())).collect();
        let mut full = false;
        let delta = self.pages(link, &mut |e| {
            if full {
                return;
            }
            let it = item(e);
            let gone = e.get("deleted").is_some_and(|d| !d.is_null());
            let parent = e["parentReference"]["id"].as_str().unwrap_or_default();
            let known_folder = idx.folders.contains_key(&it.id);
            if it.folder || known_folder {
                // The top folder itself shows up in every change list;
                // other folders that changed mean a full read.
                let top = idx.folders.get(&it.id).is_some_and(String::is_empty);
                let unchanged = known_folder && idx.folders.get(parent).is_some_and(|p| {
                    let rel = idx.folders[&it.id].clone();
                    rel == if p.is_empty() { it.name.clone() } else { format!("{p}/{}", it.name) }
                });
                let share = idx.share_id.as_deref() == Some(it.id.as_str());
                if !(top || unchanged || share) || gone {
                    full = true;
                }
                return;
            }
            if let Some(rel) = by_id.get(&it.id) {
                idx.songs.remove(rel);
            }
            idx.covers.retain(|_, (_, e)| e.id != it.id);
            idx.share_files.retain(|_, e| e.id != it.id);
            if gone {
                return;
            }
            if idx.share_id.as_deref() == Some(parent) {
                idx.add(None, true, &it);
            } else if let Some(rel) = idx.folders.get(parent).cloned() {
                idx.add(Some(&rel), false, &it);
            }
        });
        let delta = match delta {
            Ok(d) => d,
            // Microsoft forgot where we left off: read it all again.
            Err(e) if e.contains("(410)") => return Ok(None),
            Err(e) => return Err(e),
        };
        if full || (old.covers.is_empty() && !old.songs.is_empty()) {
            return Ok(None);
        }
        idx.page_token = delta.or(Some(old.page_token.clone().unwrap_or_default()));
        Ok(Some(idx))
    }

    fn open(&self, id: &str, from: Option<u64>) -> Result<Stream, String> {
        // Graph answers with a redirect to a download address that needs
        // no sign-in; the sign-in isn't sent on to it.
        let url = format!("{API}/me/drive/items/{}/content", enc(id));
        let r = send(LABEL, &Req { method: "GET", url: &url, headers: &[], body: None, secs: 0, from }, &|f| self.auth(f))?;
        super::reader_from(r, from)
    }

    fn upload(&self, folder: &str, name: &str, _existing: Option<&str>, bytes: &[u8]) -> Result<(), String> {
        let url = format!("{API}/me/drive/items/{}:/{}:/content", enc(folder), enc(name));
        if bytes.len() < 4_000_000 {
            send(LABEL, &Req { method: "PUT", url: &url, headers: &[], body: Some(("application/octet-stream", bytes)), secs: 600, from: None }, &|f| self.auth(f))?;
            return Ok(());
        }
        // Bigger files go up in pieces through an upload session.
        let s = self.json("POST", &format!("{API}/me/drive/items/{}:/{}:/createUploadSession", enc(folder), enc(name)), &json!({ "item": { "@microsoft.graph.conflictBehavior": "replace" } }))?;
        let up = s["uploadUrl"].as_str().ok_or("OneDrive didn't start the upload.")?.to_string();
        const PIECE: usize = 320 * 1024 * 20;
        let total = bytes.len();
        for (i, chunk) in bytes.chunks(PIECE).enumerate() {
            let start = i * PIECE;
            let range = format!("bytes {start}-{}/{total}", start + chunk.len() - 1);
            send(LABEL, &Req { method: "PUT", url: &up, headers: &[("Content-Range", &range)], body: Some(("application/octet-stream", chunk)), secs: 600, from: None }, &|_| Ok(Auth::None))?;
        }
        Ok(())
    }

    fn create_folder(&self, parent: &str, name: &str) -> Result<String, String> {
        if let Ok(v) = self.get(&format!("{API}/me/drive/items/{}:/{}", enc(parent), enc(name))) {
            if let Some(id) = v["id"].as_str() {
                return Ok(id.to_string());
            }
        }
        let v = self.json("POST", &format!("{API}/me/drive/items/{}/children", enc(parent)), &json!({ "name": name, "folder": {}, "@microsoft.graph.conflictBehavior": "fail" }))?;
        v["id"].as_str().map(str::to_string).ok_or_else(|| "OneDrive didn't make the folder.".into())
    }
}

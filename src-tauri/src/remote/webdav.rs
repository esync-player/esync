//! WebDAV: Nextcloud, ownCloud, home NAS boxes (Synology, QNAP, TrueNAS),
//! pCloud, Koofr, Hetzner storage boxes and many more. Sign-in is the
//! server's address, a user name and a password (on Nextcloud, an "app
//! password" from its security settings). Files are named by their path on
//! the server.

use super::oauth::percent_decode as decode;
use super::{days_from_civil, reader_from, send, Account, Auth, Backend, Index, Item, Kind, Req, Stream};
use base64::Engine;
use quick_xml::events::Event;

const LABEL: &str = "the WebDAV server";

pub struct WebDav {
    /// "https://host:port", without a slash at the end.
    origin: String,
    /// The folder the address points at: "/remote.php/dav/files/me/".
    base: String,
    basic: String,
}

/// Split an address into ("https://host:port", "/path/").
pub fn split(url: &str) -> Result<(String, String), String> {
    let url = url.trim();
    let url = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
    let (scheme, rest) = url.split_once("://").expect("added above");
    if scheme != "https" && scheme != "http" {
        return Err("The address should start with https://".into());
    }
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if host.is_empty() {
        return Err("That address has no server name in it.".into());
    }
    let mut path = path.split(['?', '#']).next().unwrap_or("/").to_string();
    if !path.ends_with('/') {
        path.push('/');
    }
    Ok((format!("{scheme}://{host}"), path))
}

impl WebDav {
    pub fn new(a: &Account) -> Self {
        let (origin, base) = split(&a.url).unwrap_or_default();
        let basic = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", a.user, a.password));
        Self { origin, base, basic }
    }

    fn url(&self, id: &str) -> String {
        format!("{}{}", self.origin, id)
    }

    fn auth(&self) -> Result<Auth, String> {
        Ok(Auth::Basic(self.basic.clone()))
    }

    fn propfind(&self, id: &str, depth: &str) -> Result<Vec<Prop>, String> {
        const BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getlastmodified/><d:getetag/></d:prop></d:propfind>"#;
        let url = self.url(id);
        let r = send(LABEL, &Req { method: "PROPFIND", url: &url, headers: &[("Depth", depth)], body: Some(("application/xml; charset=utf-8", BODY.as_bytes())), secs: 120, from: None }, &|_| self.auth())?;
        let text = r.into_string().map_err(|e| e.to_string())?;
        parse(&text).map(|v| v.into_iter().map(|mut p| {
            p.href = self.path_of(&p.href);
            p
        }).collect())
    }

    /// Hrefs come as paths, or now and then as full addresses.
    fn path_of(&self, href: &str) -> String {
        match href.split_once("://") {
            Some((_, rest)) => rest.find('/').map_or("/".to_string(), |i| rest[i..].to_string()),
            None => href.to_string(),
        }
    }

    /// Check the address and sign-in work.
    pub fn check(&self) -> Result<(), String> {
        let found = self.propfind(&self.base, "0")?;
        if found.first().is_some_and(|p| !p.folder) {
            return Err("That address is a file. Give the address of a folder.".into());
        }
        Ok(())
    }
}

#[derive(Debug, Default, Clone)]
struct Prop {
    href: String,
    folder: bool,
    size: u64,
    mtime: i64,
    etag: String,
}

fn same(a: &str, b: &str) -> bool {
    decode(a).trim_end_matches('/') == decode(b).trim_end_matches('/')
}

fn name_of(href: &str) -> String {
    let name = decode(href.trim_end_matches('/').rsplit('/').next().unwrap_or(""));
    // One name, one level: an encoded slash ("%2F") or a "." / ".." name
    // must not add folders to (or climb out of) the phone's copy.
    let name = name.replace(['/', '\\'], "_");
    if name == "." || name == ".." {
        "_".to_string()
    } else {
        name
    }
}

/// A PROPFIND answer: one entry per file or folder.
fn parse(xml: &str) -> Result<Vec<Prop>, String> {
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let mut cur: Option<Prop> = None;
    let mut field = String::new();
    let mut cur_text = String::new();
    loop {
        match r.read_event().map_err(|e| format!("The server's answer didn't make sense: {e}"))? {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_lowercase();
                match name.as_str() {
                    "response" => cur = Some(Prop::default()),
                    "collection" => {
                        if let Some(p) = cur.as_mut() {
                            p.folder = true;
                        }
                    }
                    _ => {}
                }
                field = name;
                cur_text.clear();
            }
            Event::Empty(e) => {
                if e.local_name().as_ref().eq_ignore_ascii_case(b"collection") {
                    if let Some(p) = cur.as_mut() {
                        p.folder = true;
                    }
                }
            }
            Event::Text(t) => {
                if cur.is_some() {
                    let v = t.unescape().map(|c| c.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&t).into_owned());
                    cur_text.push_str(&v);
                }
            }
            Event::CData(t) => {
                if cur.is_some() {
                    cur_text.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Event::End(e) => {
                if let Some(p) = cur.as_mut() {
                    let v = cur_text.trim();
                    match field.as_str() {
                        "href" if !v.is_empty() => p.href = v.to_string(),
                        "getcontentlength" if !v.is_empty() => p.size = v.parse().unwrap_or(0),
                        "getlastmodified" if !v.is_empty() => p.mtime = http_date(v),
                        "getetag" if !v.is_empty() => p.etag = v.trim_matches('"').to_string(),
                        _ => {}
                    }
                }
                cur_text.clear();
                if e.local_name().as_ref().eq_ignore_ascii_case(b"response") {
                    if let Some(p) = cur.take() {
                        out.push(p);
                    }
                }
                field.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// "Tue, 15 Dec 2026 13:55:42 GMT" -> Unix seconds.
fn http_date(s: &str) -> i64 {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 5 {
        return 0;
    }
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let d: i64 = parts[1].parse().unwrap_or(1);
    let m = MONTHS.iter().position(|m| parts[2].to_lowercase().starts_with(m)).map_or(1, |i| i as i64 + 1);
    let y: i64 = parts[3].parse().unwrap_or(1970);
    let t: Vec<i64> = parts[4].split(':').map(|x| x.parse().unwrap_or(0)).collect();
    days_from_civil(y, m, d) * 86400 + t.first().unwrap_or(&0) * 3600 + t.get(1).unwrap_or(&0) * 60 + t.get(2).unwrap_or(&0)
}

/// How long a full read stays good when the server can't say whether
/// anything changed.
const REREAD_SECS: i64 = 6 * 3600;

impl Backend for WebDav {
    fn kind(&self) -> Kind {
        Kind::Webdav
    }

    fn label(&self) -> &'static str {
        "your server"
    }

    fn top(&self) -> String {
        self.base.clone()
    }

    fn list(&self, folder: &str) -> Result<Vec<Item>, String> {
        Ok(self
            .propfind(folder, "1")?
            .into_iter()
            .filter(|p| !same(&p.href, folder))
            .map(|p| Item { name: name_of(&p.href), id: p.href, folder: p.folder, size: p.size, mtime: p.mtime })
            .collect())
    }

    fn read_index(&self, root: &str, progress: &dyn Fn(usize)) -> Result<Index, String> {
        // Nextcloud and ownCloud change a folder's tag whenever anything
        // inside it changes, so the next sync can tell nothing did.
        let etag = self.propfind(root, "0").ok().and_then(|v| v.into_iter().next()).map(|p| p.etag).unwrap_or_default();
        let mut idx = super::walk(self, root, progress)?;
        idx.page_token = Some(format!("{}|{etag}", super::now()));
        Ok(idx)
    }

    fn changes(&self, old: &Index) -> Result<Option<Index>, String> {
        let Some((when, etag)) = old.page_token.as_deref().and_then(|t| t.split_once('|')) else { return Ok(None) };
        let Some(root) = old.folders.iter().find(|(_, rel)| rel.is_empty()).map(|(id, _)| id.clone()) else { return Ok(None) };
        let now_tag = self.propfind(&root, "0")?.into_iter().next().map(|p| p.etag).unwrap_or_default();
        let fresh = super::now() - when.parse::<i64>().unwrap_or(0) < REREAD_SECS;
        if (!etag.is_empty() && now_tag == etag) || (etag.is_empty() && fresh) {
            return Ok(Some(old.clone()));
        }
        Ok(None)
    }

    fn open(&self, id: &str, from: Option<u64>) -> Result<Stream, String> {
        let url = self.url(id);
        let r = send(LABEL, &Req { method: "GET", url: &url, headers: &[], body: None, secs: 0, from }, &|_| self.auth())?;
        reader_from(r, from)
    }

    fn upload(&self, folder: &str, name: &str, _existing: Option<&str>, bytes: &[u8]) -> Result<(), String> {
        let url = self.url(&format!("{}/{}", folder.trim_end_matches('/'), super::enc(name)));
        send(LABEL, &Req { method: "PUT", url: &url, headers: &[], body: Some(("application/octet-stream", bytes)), secs: 600, from: None }, &|_| self.auth())?;
        Ok(())
    }

    fn create_folder(&self, parent: &str, name: &str) -> Result<String, String> {
        let id = format!("{}/{}/", parent.trim_end_matches('/'), super::enc(name));
        match send(LABEL, &Req { method: "MKCOL", url: &self.url(&id), headers: &[], body: None, secs: 60, from: None }, &|_| self.auth()) {
            Ok(_) => Ok(id),
            // 405: it's already there.
            Err(e) if e.contains("(405)") => Ok(id),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(split("cloud.example.com/remote.php/dav/files/me").unwrap(), ("https://cloud.example.com".into(), "/remote.php/dav/files/me/".into()));
        assert_eq!(split("http://nas.local:5005").unwrap(), ("http://nas.local:5005".into(), "/".into()));
        assert!(split("ftp://x").is_err());
    }

    #[test]
    fn listing() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:s="http://sabredav.org/ns">
 <d:response><d:href>/dav/Music/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:getetag>"abc"</d:getetag></d:prop></d:propstat></d:response>
 <d:response><d:href>/dav/Music/AC%2FDC%20Live/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
 <d:response><d:href>/dav/Music/01%20-%20Song.flac</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>12345</d:getcontentlength><d:getlastmodified>Tue, 15 Dec 2026 13:55:42 GMT</d:getlastmodified></d:prop></d:propstat></d:response>
 <d:response><d:href>/dav/Music/Florence%20+%20The%20Machine%20&amp;%20Friends/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
</d:multistatus>"#;
        let v = parse(xml).unwrap();
        assert_eq!(v.len(), 4);
        assert!(v[0].folder && v[0].etag == "abc");
        assert!(v[1].folder);
        assert_eq!(name_of(&v[1].href), "AC_DC Live");
        assert_eq!(name_of("/dav/x%2F..%2F..%2Fevil.mp3"), "x_.._.._evil.mp3");
        assert_eq!(name_of("/dav/../"), "_");
        assert!(!v[2].folder);
        assert_eq!(v[2].size, 12345);
        assert_eq!(name_of(&v[2].href), "01 - Song.flac");
        assert_eq!(v[2].mtime, http_date("Tue, 15 Dec 2026 13:55:42 GMT"));
        assert_eq!(v[3].href, "/dav/Music/Florence%20+%20The%20Machine%20&%20Friends/");
        assert_eq!(name_of(&v[3].href), "Florence + The Machine & Friends");
        assert!(same("/dav/Music/", "/dav/Music"));
    }

    /// Against a real server: ESYNC_DAV_TEST=http://127.0.0.1:8099/ with
    /// Music/Artist/Album/01 - Song é.flac and Music/.esync/pc-library.db.
    #[test]
    #[ignore]
    fn real_server() {
        use std::io::Read;
        let url = std::env::var("ESYNC_DAV_TEST").expect("ESYNC_DAV_TEST");
        let d = WebDav::new(&Account { kind: Kind::Webdav, url, user: "u".into(), password: "p".into(), ..Default::default() });
        d.check().unwrap();
        let top = d.list(&d.top()).unwrap();
        let music = top.iter().find(|i| i.name == "Music").expect("Music folder").id.clone();
        let idx = d.read_index(&music, &|_| {}).unwrap();
        let rel = "Artist/Album/01 - Song é.flac";
        let e = idx.songs.get(rel).unwrap_or_else(|| panic!("song missing: {:?}", idx.songs.keys().collect::<Vec<_>>()));
        assert_eq!(e.size, 300_000);
        assert!(idx.share_files.contains_key("pc-library.db"));
        let mut all = Vec::new();
        d.open(&e.id, None).unwrap().read_to_end(&mut all).unwrap();
        let mut tail = Vec::new();
        d.open(&e.id, Some(1000)).unwrap().read_to_end(&mut tail).unwrap();
        assert_eq!(&all[1000..], &tail[..]);
        let share = idx.share_id.clone().unwrap();
        d.upload(&share, "phone-library.db", None, b"phone").unwrap();
        let made = d.create_folder(&music, "New é").unwrap();
        assert!(d.list(&made).unwrap().is_empty());
        assert!(d.changes(&idx).unwrap().is_some());
        let again = d.read_index(&music, &|_| {}).unwrap();
        assert!(again.share_files.contains_key("phone-library.db"));
    }
}

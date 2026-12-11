//! Winamp Media Library playlists.
//!
//! Winamp keeps its library playlists in
//! `%APPDATA%\Winamp\Plugins\ml\playlists\` as `plfXXXX.m3u8` files. The
//! display names live in `playlists.xml` next to them (UTF-16 LE with BOM):
//!
//! ```xml
//! <playlists playlists="1">
//! <playlist filename="plf1A2B.m3u8" title="Liked Songs" id="{GUID}" songs="12" seconds="3000"/>
//! </playlists>
//! ```
//!
//! Winamp rewrites both files when it exits, so callers must make sure it is
//! not running before writing (see [`winamp_running`]).

use crate::{playlist, Error, Result};
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WinampPlaylist {
    pub title: String,
    pub filename: String,
    pub id: Option<String>,
    /// Attributes we don't interpret, kept so a rewrite is lossless.
    #[serde(skip)]
    pub extra: Vec<(String, String)>,
}

impl WinampPlaylist {
    pub fn path(&self, dir: &Path) -> PathBuf {
        dir.join(&self.filename)
    }
}

/// Default ML playlist folder for the current user, if `%APPDATA%` is set.
pub fn default_playlist_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Winamp").join("Plugins").join("ml").join("playlists"))
}

pub fn read_index(dir: &Path) -> Result<Vec<WinampPlaylist>> {
    let path = dir.join("playlists.xml");
    if !path.exists() {
        return Ok(Vec::new());
    }
    parse_index(&playlist::decode(&std::fs::read(path)?))
}

pub fn parse_index(xml: &str) -> Result<Vec<WinampPlaylist>> {
    // The declaration claims UTF-16 but we've already decoded; drop it.
    let body = match xml.find("?>") {
        Some(i) if xml.trim_start().starts_with("<?xml") => &xml[i + 2..],
        _ => xml,
    };
    let mut reader = quick_xml::Reader::from_str(body);
    let mut out = Vec::new();
    loop {
        match reader.read_event().map_err(|e| Error::Xml(e.to_string()))? {
            Event::Empty(e) | Event::Start(e) if e.name().as_ref() == b"playlist" => {
                let mut title = None;
                let mut filename = None;
                let mut id = None;
                let mut extra = Vec::new();
                for a in e.attributes().flatten() {
                    let key = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                    let val = a.unescape_value().map_err(|e| Error::Xml(e.to_string()))?.into_owned();
                    match key.as_str() {
                        "title" => title = Some(val),
                        "filename" => filename = Some(val),
                        "id" => id = Some(val),
                        _ => extra.push((key, val)),
                    }
                }
                if let (Some(title), Some(filename)) = (title, filename) {
                    out.push(WinampPlaylist { title, filename, id, extra });
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

pub fn render_index(list: &[WinampPlaylist]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n");
    s.push_str(&format!("<playlists playlists=\"{}\">\r\n", list.len()));
    for p in list {
        let mut el = BytesStart::new("playlist");
        el.push_attribute(("filename", p.filename.as_str()));
        el.push_attribute(("title", p.title.as_str()));
        if let Some(id) = &p.id {
            el.push_attribute(("id", id.as_str()));
        }
        for (k, v) in &p.extra {
            el.push_attribute((k.as_str(), v.as_str()));
        }
        let mut w = quick_xml::Writer::new(Vec::new());
        w.write_event(Event::Empty(el)).expect("writing to Vec cannot fail");
        s.push_str(&String::from_utf8_lossy(&w.into_inner()));
        s.push_str("\r\n");
    }
    s.push_str("</playlists>\r\n");
    s
}

/// Write `playlists.xml` as UTF-16 LE with BOM, as Winamp does.
pub fn write_index(dir: &Path, list: &[WinampPlaylist]) -> Result<()> {
    let text = render_index(list);
    let mut bytes = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let path = dir.join("playlists.xml");
    if path.exists() {
        std::fs::copy(&path, dir.join("playlists.xml.rbsync-bak"))?;
    }
    let tmp = dir.join("playlists.xml.rbsync-tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Register a new ML playlist (e.g. "Liked Songs" created from the iPod side).
/// Returns the new entry; the caller writes the `.m3u8` itself.
pub fn add_playlist(dir: &Path, title: &str) -> Result<WinampPlaylist> {
    let mut list = read_index(dir)?;
    if let Some(p) = list.iter().find(|p| p.title == title) {
        return Ok(p.clone());
    }
    let mut n: u32 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0)
        & 0xFFFF;
    let filename = loop {
        let f = format!("plf{n:04X}.m3u8");
        if !dir.join(&f).exists() && !list.iter().any(|p| p.filename.eq_ignore_ascii_case(&f)) {
            break f;
        }
        n = (n + 1) & 0xFFFF;
    };
    let entry = WinampPlaylist { title: title.to_string(), filename, id: Some(new_guid()), extra: Vec::new() };
    list.push(entry.clone());
    std::fs::create_dir_all(dir)?;
    write_index(dir, &list)?;
    Ok(entry)
}

fn new_guid() -> String {
    let seed = blake3::hash(
        format!("{:?}{:?}", std::time::SystemTime::now(), std::thread::current().id()).as_bytes(),
    );
    let h = seed.to_hex();
    format!(
        "{{{}-{}-{}-{}-{}}}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
    .to_uppercase()
}

/// Close Winamp gracefully (so it saves its own playlists first) and return
/// the path it was running from, so it can be reopened after the sync.
/// Returns `Ok(None)` if Winamp wasn't running.
pub fn close_winamp() -> Result<Option<PathBuf>> {
    if !winamp_running() {
        return Ok(None);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let exe = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "(Get-Process winamp -ErrorAction SilentlyContinue | Select-Object -First 1).Path"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        // Without /F, taskkill asks the window to close, like clicking X.
        let _ = std::process::Command::new("taskkill").args(["/IM", "winamp.exe"]).creation_flags(CREATE_NO_WINDOW).output();
        for _ in 0..60 {
            if !winamp_running() {
                return Ok(Some(exe.unwrap_or_else(|| PathBuf::from("winamp.exe"))));
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Err(Error::Other("Winamp didn't close. It may be showing a dialog; close it and sync again.".into()))
    }
    #[cfg(not(windows))]
    Ok(None)
}

/// Start Winamp again after a sync.
pub fn reopen_winamp(exe: &Path) {
    let _ = std::process::Command::new(exe).spawn();
}

/// Whether winamp.exe is running (Windows only; always false elsewhere).
pub fn winamp_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq winamp.exe", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            return String::from_utf8_lossy(&out.stdout).to_lowercase().contains("winamp.exe");
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<playlists playlists=\"2\">\r\n<playlist filename=\"plf1A2B.m3u8\" title=\"Liked Songs\" id=\"{X}\" songs=\"12\" seconds=\"3000\"/>\r\n<playlist filename=\"plf0001.m3u8\" title=\"Rock &amp; Roll\" songs=\"3\"/>\r\n</playlists>";

    #[test]
    fn parses_index() {
        let l = parse_index(SAMPLE).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].title, "Liked Songs");
        assert_eq!(l[1].title, "Rock & Roll");
        assert_eq!(l[0].extra, vec![("songs".into(), "12".into()), ("seconds".into(), "3000".into())]);
    }

    #[test]
    fn round_trips_utf16() {
        let dir = tempfile::tempdir().unwrap();
        let l = parse_index(SAMPLE).unwrap();
        write_index(dir.path(), &l).unwrap();
        assert_eq!(read_index(dir.path()).unwrap(), l);
        let added = add_playlist(dir.path(), "Night Drive").unwrap();
        assert!(added.filename.starts_with("plf"));
        assert_eq!(read_index(dir.path()).unwrap().len(), 3);
    }
}

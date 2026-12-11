//! M3U / M3U8 reading and writing.
//!
//! Winamp writes `.m3u` in the system ANSI code page (Windows-1252 on most
//! Western installs) and `.m3u8` as UTF-8, both with CRLF line endings and
//! `#EXTINF` lines. Rockbox writes bare paths, absolute from the device root
//! (`/Music/Artist/Album/01 Track.flac`), and reads either line ending.

use crate::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Path exactly as written in the playlist (after decoding).
    pub path: String,
    pub duration_secs: Option<i64>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// `#EXTM3U` header, `#EXTINF` lines, CRLF. What Winamp writes.
    Winamp,
    /// Bare paths, LF. What Rockbox writes.
    Rockbox,
}

/// Decode playlist bytes: UTF-8 (with or without BOM), UTF-16 with BOM, or
/// Windows-1252 as a fallback for legacy `.m3u`.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return encoding_rs::UTF_16LE.decode(bytes).0.into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

pub fn parse(text: &str) -> Playlist {
    let mut entries = Vec::new();
    let mut pending: Option<(Option<i64>, Option<String>)> = None;
    for raw in text.lines() {
        let line = raw.trim_matches(|c: char| c == '\r' || c == '\u{feff}' || c.is_whitespace());
        if line.is_empty() {
            continue;
        }
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let (dur, title) = match info.split_once(',') {
                Some((d, t)) => (d.trim().parse::<i64>().ok(), Some(t.trim().to_string())),
                None => (info.trim().parse::<i64>().ok(), None),
            };
            pending = Some((dur.filter(|d| *d >= 0), title.filter(|t| !t.is_empty())));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let path = line.strip_prefix("file:///").map(percent_decode).unwrap_or_else(|| line.to_string());
        let (duration_secs, title) = pending.take().unwrap_or((None, None));
        entries.push(Entry { path, duration_secs, title });
    }
    Playlist { entries }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn read(path: &Path) -> Result<Playlist> {
    Ok(parse(&decode(&std::fs::read(path)?)))
}

pub fn render(pl: &Playlist, style: Style) -> String {
    let nl = match style {
        Style::Winamp => "\r\n",
        Style::Rockbox => "\n",
    };
    let mut out = String::new();
    if style == Style::Winamp {
        out.push_str("#EXTM3U");
        out.push_str(nl);
    }
    for e in &pl.entries {
        if style == Style::Winamp {
            if let Some(t) = &e.title {
                out.push_str(&format!("#EXTINF:{},{}{}", e.duration_secs.unwrap_or(-1), t, nl));
            }
        }
        out.push_str(&e.path);
        out.push_str(nl);
    }
    out
}

/// Write atomically (temp file then rename). `.m3u` is written as
/// Windows-1252 when every character fits, otherwise the caller should use
/// `.m3u8`; `.m3u8` is always UTF-8 without BOM.
pub fn write(path: &Path, pl: &Playlist, style: Style) -> Result<()> {
    let text = render(pl, style);
    let is_legacy = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("m3u"));
    let bytes = if is_legacy {
        let (enc, _, lossy) = encoding_rs::WINDOWS_1252.encode(&text);
        if lossy {
            return Err(crate::Error::Other(format!(
                "{} contains characters that .m3u cannot store; save it as .m3u8 instead",
                path.display()
            )));
        }
        enc.into_owned()
    } else {
        text.into_bytes()
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("rbsync-tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_winamp_m3u8() {
        let text = "\u{feff}#EXTM3U\r\n#EXTINF:245,Boards of Canada - Roygbiv\r\nD:\\Music\\BoC\\Roygbiv.flac\r\n\r\nD:\\Music\\x.flac\r\n";
        let pl = parse(text);
        assert_eq!(pl.entries.len(), 2);
        assert_eq!(pl.entries[0].path, "D:\\Music\\BoC\\Roygbiv.flac");
        assert_eq!(pl.entries[0].duration_secs, Some(245));
        assert_eq!(pl.entries[0].title.as_deref(), Some("Boards of Canada - Roygbiv"));
        assert_eq!(pl.entries[1].title, None);
    }

    #[test]
    fn decodes_windows_1252() {
        let bytes = b"C:\\Music\\Beyonc\xe9.mp3\r\n";
        assert_eq!(parse(&decode(bytes)).entries[0].path, "C:\\Music\\Beyoncé.mp3");
    }

    #[test]
    fn file_urls() {
        let pl = parse("file:///C:/Music/A%20B.flac\n");
        assert_eq!(pl.entries[0].path, "C:/Music/A B.flac");
    }

    #[test]
    fn rockbox_round_trip() {
        let pl = parse("/Music/A/B/01 x.flac\n/Music/C.flac\n");
        assert_eq!(render(&pl, Style::Rockbox), "/Music/A/B/01 x.flac\n/Music/C.flac\n");
    }
}

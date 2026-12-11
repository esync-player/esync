//! Walk a folder tree and record size and modified time for each file.

use crate::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::UNIX_EPOCH;

pub const AUDIO_EXTS: &[&str] =
    &["flac", "mp3", "m4a", "aac", "alac", "ogg", "oga", "opus", "wav", "wv", "ape", "aiff", "aif", "mpc", "wma"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Path relative to the scanned root, `/`-separated.
    pub rel: String,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub mtime: i64,
}

pub fn is_audio(name: &str) -> bool {
    name.to_lowercase().rsplit_once('.').is_some_and(|(_, ext)| AUDIO_EXTS.contains(&ext))
}

/// Files the delta sync copies. Album art is handled separately by
/// [`crate::art`], which writes a Rockbox-friendly `cover.jpg` per folder.
pub fn is_syncable(name: &str) -> bool {
    is_audio(name)
}

/// Scan `root`, keeping files accepted by `filter`. Hidden folders (starting
/// with `.`, such as `.rockbox`) are skipped.
///
/// Any folder or file that can't be read fails the whole scan with
/// [`crate::Error::Unreadable`]. A partial scan would make the missing music
/// look deleted, and the sync would then remove it from the iPod.
pub fn scan(root: &Path, filter: impl Fn(&str) -> bool) -> Result<Vec<FileEntry>> {
    let mut out = Vec::new();
    let mut unreadable = Vec::new();
    let walker = walkdir::WalkDir::new(root).follow_links(false).into_iter().filter_entry(|e| {
        e.depth() == 0 || !e.file_name().to_str().is_some_and(|n| n.starts_with('.') || n == "$RECYCLE.BIN" || n == "System Volume Information")
    });
    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                let path = e.path().unwrap_or(root).display().to_string();
                unreadable.push(format!("{path} ({})", e.io_error().map_or_else(|| e.to_string(), |io| io.to_string())));
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if !filter(&name) || name.ends_with(".rbsync-tmp") {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(e) => {
                unreadable.push(format!("{} ({e})", entry.path().display()));
                continue;
            }
        };
        let rel = entry
            .path()
            .strip_prefix(root)
            .expect("walkdir yields children of root")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        out.push(FileEntry { rel, size: meta.len(), mtime: mtime_secs(&meta) });
    }
    if !unreadable.is_empty() {
        return Err(crate::Error::Unreadable(unreadable));
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

pub fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// FAT stores modified times in local time at 2-second resolution, so a copy
/// can differ by up to 2 s, or by whole hours after a DST/time-zone change.
pub fn mtime_matches(a: i64, b: i64) -> bool {
    let d = (a - b).abs();
    if d <= 2 {
        return true;
    }
    // Whole or half-hour offsets (time zones such as UTC+5:30) up to 14 h.
    let r = d % 1800;
    d <= 14 * 3600 && (r <= 2 || r >= 1798)
}

pub fn hash_file(path: &Path) -> Result<String> {
    let mut h = blake3::Hasher::new();
    let mut f = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(path)?);
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_audio_only() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("A/B")).unwrap();
        std::fs::create_dir_all(d.path().join(".rockbox")).unwrap();
        std::fs::write(d.path().join("A/B/01.flac"), "abc").unwrap();
        std::fs::write(d.path().join("A/B/cover.jpg"), "x").unwrap();
        std::fs::write(d.path().join("A/B/notes.txt"), "x").unwrap();
        std::fs::write(d.path().join(".rockbox/x.flac"), "x").unwrap();
        let files = scan(d.path(), is_syncable).unwrap();
        let rels: Vec<_> = files.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(rels, ["A/B/01.flac"]);
        assert_eq!(files[0].size, 3);
    }

    #[test]
    fn missing_root_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let err = scan(&d.path().join("gone"), is_syncable).unwrap_err();
        assert!(matches!(err, crate::Error::Unreadable(ref p) if p.len() == 1), "{err}");
    }

    /// A folder the scan can't read (a sleeping drive, a permission error)
    /// must fail the scan, not look like an empty folder.
    #[cfg(unix)]
    #[test]
    fn unreadable_subfolder_is_an_error() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("A")).unwrap();
        std::fs::create_dir_all(d.path().join("B")).unwrap();
        std::fs::write(d.path().join("A/1.flac"), "a").unwrap();
        std::fs::write(d.path().join("B/2.flac"), "b").unwrap();
        std::fs::set_permissions(d.path().join("B"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable_anyway = std::fs::read_dir(d.path().join("B")).is_ok(); // running as root
        let res = scan(d.path(), is_syncable);
        std::fs::set_permissions(d.path().join("B"), std::fs::Permissions::from_mode(0o755)).unwrap();
        if readable_anyway {
            return;
        }
        let err = res.unwrap_err();
        assert!(matches!(err, crate::Error::Unreadable(ref p) if p[0].contains("B")), "{err}");
    }

    #[test]
    fn fat_time_tolerance() {
        assert!(mtime_matches(100, 102));
        assert!(!mtime_matches(100, 105));
        assert!(mtime_matches(100, 100 + 3600));
        assert!(mtime_matches(100, 100 - 3600 + 1));
        assert!(!mtime_matches(100, 100 + 20 * 3600));
    }
}

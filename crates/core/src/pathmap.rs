//! Map library paths to device paths and back.

use crate::fatname::{fat_key, sanitize_rel_path};
use crate::manifest::Mapping;
use std::collections::{HashMap, HashSet};

/// Folder on the device that holds synced music.
pub const DEVICE_MUSIC_DIR: &str = "Music";
pub const DEVICE_PLAYLIST_DIR: &str = "Playlists";

/// Allocates FAT-safe, collision-free device paths for library files and
/// resolves paths in either direction.
#[derive(Debug, Default)]
pub struct PathMap {
    src_to_dev: HashMap<String, String>,
    /// fat_key(dev_rel) -> src_rel
    dev_to_src: HashMap<String, String>,
    used: HashSet<String>,
}

impl PathMap {
    pub fn from_mappings(ms: &[Mapping]) -> Self {
        let mut pm = Self::default();
        for m in ms {
            pm.insert(&m.src_rel, &m.dev_rel);
        }
        pm
    }

    pub fn insert(&mut self, src_rel: &str, dev_rel: &str) {
        let key = fat_key(dev_rel);
        self.used.insert(key.clone());
        self.dev_to_src.insert(key, src_rel.to_string());
        self.src_to_dev.insert(src_rel.to_string(), dev_rel.to_string());
    }

    /// Forget a source's device path (e.g. before re-allocating after a move).
    pub fn release(&mut self, src_rel: &str) {
        if let Some(dev) = self.src_to_dev.remove(src_rel) {
            let key = fat_key(&dev);
            self.used.remove(&key);
            self.dev_to_src.remove(&key);
        }
    }

    /// Mark a device path as taken without assigning it to any source, so
    /// [`allocate`](Self::allocate) picks another name.
    pub fn reserve(&mut self, dev_rel: &str) {
        self.used.insert(fat_key(dev_rel));
    }

    pub fn is_used(&self, dev_rel: &str) -> bool {
        self.used.contains(&fat_key(dev_rel))
    }

    pub fn dev_for(&self, src_rel: &str) -> Option<&str> {
        self.src_to_dev.get(src_rel).map(String::as_str)
    }

    pub fn src_for(&self, dev_rel: &str) -> Option<&str> {
        self.dev_to_src.get(&fat_key(dev_rel)).map(String::as_str)
    }

    /// Choose a device path for a new library file. `ext_override` replaces
    /// the extension when the profile transcodes (e.g. `Some("mp3")`).
    pub fn allocate(&mut self, src_rel: &str, ext_override: Option<&str>) -> String {
        if let Some(d) = self.src_to_dev.get(src_rel) {
            return d.clone();
        }
        let rel = sanitize_rel_path(src_rel);
        let (stem, ext) = split_ext(&rel);
        let ext = ext_override.or(ext);
        let with_ext = |s: &str| match ext {
            Some(e) => format!("{DEVICE_MUSIC_DIR}/{s}.{e}"),
            None => format!("{DEVICE_MUSIC_DIR}/{s}"),
        };
        let mut candidate = with_ext(stem);
        let mut n = 2;
        while self.is_used(&candidate) {
            candidate = with_ext(&format!("{stem} ({n})"));
            n += 1;
        }
        self.insert(src_rel, &candidate);
        candidate
    }
}

/// Split `dir/name.ext` into (`dir/name`, `Some("ext")`), looking only at the
/// last path component.
/// A library-relative path that stays inside the folder it's joined to:
/// not empty, no drive or leading slash, no "." or ".." parts.
pub fn is_safe_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with(['/', '\\'])
        && !rel.contains(':')
        && rel.split(['/', '\\']).all(|p| !p.is_empty() && p != "." && p != "..")
}

pub fn split_ext(rel: &str) -> (&str, Option<&str>) {
    let name_start = rel.rfind('/').map(|i| i + 1).unwrap_or(0);
    match rel[name_start..].rfind('.') {
        Some(i) if i > 0 => (&rel[..name_start + i], Some(&rel[name_start + i + 1..])),
        _ => (rel, None),
    }
}

/// Turn a device-relative path into the absolute form Rockbox uses in
/// playlists (`/Music/...`).
pub fn to_rockbox_abs(dev_rel: &str) -> String {
    format!("/{}", dev_rel.trim_start_matches('/'))
}

/// Normalise a path read from a Rockbox playlist to device-relative form.
/// Accepts `/Music/x`, `Music/x`, `/<HDD0>/Music/x` (what Rockbox writes on
/// the iPod Classic), `<HDD0>/Music/x` and backslashes.
pub fn from_rockbox_abs(p: &str) -> String {
    let p = p.replace('\\', "/");
    let p = p.trim_start_matches('/');
    let p = if p.starts_with('<') { p.split_once('>').map(|(_, r)| r).unwrap_or(p) } else { p };
    p.trim_start_matches('/').to_string()
}

/// The volume prefix used in an existing Rockbox playlist entry, such as
/// `/<HDD0>`, so rewritten playlists keep the device's own style.
pub fn rockbox_volume_prefix(p: &str) -> Option<String> {
    let rest = p.strip_prefix('/').unwrap_or(p);
    if !rest.starts_with('<') {
        return None;
    }
    let end = rest.find('>')?;
    Some(format!("/{}", &rest[..=end]))
}

/// Convert an absolute PC path into a library-relative key, if it lies inside
/// `library_root`. Comparison ignores case and slash direction (Windows).
pub fn pc_abs_to_rel(abs: &str, library_root: &str) -> Option<String> {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_string();
    let abs_n = norm(abs);
    let root_n = norm(library_root);
    if abs_n.len() <= root_n.len() + 1 {
        return None;
    }
    let (head, tail) = abs_n.split_at(root_n.len());
    (head.eq_ignore_ascii_case(&root_n) && tail.starts_with('/')).then(|| tail[1..].to_string())
}

/// Join a library-relative key onto the library root using the root's
/// separator style.
pub fn pc_rel_to_abs(rel: &str, library_root: &str) -> String {
    let sep = if library_root.contains('\\') { '\\' } else { '/' };
    let root = library_root.trim_end_matches(['/', '\\']);
    format!("{root}{sep}{}", rel.replace('/', &sep.to_string()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn safe_rels() {
        assert!(is_safe_rel("Band/Album/01 - Song.flac"));
        assert!(is_safe_rel("clip [ab12].wav"));
        for bad in ["", "../x.mp3", "a/../../b", "/etc/x", "\\\\server\\x", "C:\\x", "a//b", "./a"] {
            assert!(!is_safe_rel(bad), "{bad}");
        }
    }

    use super::*;

    #[test]
    fn allocates_unique_case_insensitive() {
        let mut pm = PathMap::default();
        assert_eq!(pm.allocate("A/x.flac", None), "Music/A/x.flac");
        assert_eq!(pm.allocate("a/X.flac", None), "Music/a/X (2).flac");
        assert_eq!(pm.allocate("A/x.flac", None), "Music/A/x.flac");
        assert_eq!(pm.src_for("music/a/x (2).FLAC"), Some("a/X.flac"));
    }

    #[test]
    fn transcode_extension() {
        let mut pm = PathMap::default();
        assert_eq!(pm.allocate("B/AC:DC.flac", Some("mp3")), "Music/B/AC_DC.mp3");
    }

    #[test]
    fn pc_paths() {
        assert_eq!(pc_abs_to_rel("D:\\Music\\A\\b.flac", "d:\\music"), Some("A/b.flac".into()));
        assert_eq!(pc_abs_to_rel("D:\\Musicals\\b.flac", "D:\\Music"), None);
        assert_eq!(pc_rel_to_abs("A/b.flac", "D:\\Music\\"), "D:\\Music\\A\\b.flac");
    }

    #[test]
    fn rockbox_paths() {
        assert_eq!(from_rockbox_abs("<HDD0>/Music/a.flac"), "Music/a.flac");
        assert_eq!(from_rockbox_abs("/<HDD0>/Music/KMFDM/a.flac"), "Music/KMFDM/a.flac");
        assert_eq!(rockbox_volume_prefix("/<HDD0>/Music/a.flac").as_deref(), Some("/<HDD0>"));
        assert_eq!(rockbox_volume_prefix("/Music/a.flac"), None);
        assert_eq!(from_rockbox_abs("/Music/a.flac"), "Music/a.flac");
        assert_eq!(to_rockbox_abs("Music/a.flac"), "/Music/a.flac");
    }
}

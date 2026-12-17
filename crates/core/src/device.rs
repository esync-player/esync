//! Rockbox device detection, `config.cfg` editing and tagcache management.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceInfo {
    pub root: PathBuf,
    /// From `.rockbox/rockbox-info.txt`, e.g. `ipod6g` for the iPod Classic.
    pub target: Option<String>,
    pub version: Option<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    /// Number of `database_*.tcd` files currently present.
    pub tagcache_files: usize,
    /// Which iPod it is and how eSync syncs it.
    #[serde(default)]
    pub model: Option<crate::ipod::Identity>,
}

impl DeviceInfo {
    pub fn is_ipod_classic(&self) -> bool {
        self.target.as_deref() == Some("ipod6g")
    }
}

pub fn rockbox_dir(root: &Path) -> PathBuf {
    root.join(".rockbox")
}

pub fn is_rockbox(root: &Path) -> bool {
    rockbox_dir(root).is_dir()
}

/// A Rockbox iPod (an error for anything else).
pub fn probe(root: &Path) -> Result<DeviceInfo> {
    if !is_rockbox(root) {
        return Err(Error::NotRockbox(root.display().to_string()));
    }
    probe_any(root)
}

/// Any iPod, Rockbox or Apple's software.
pub fn probe_any(root: &Path) -> Result<DeviceInfo> {
    if !crate::ipod::is_ipod(root) {
        return Err(Error::NotRockbox(root.display().to_string()));
    }
    let info = std::fs::read_to_string(rockbox_dir(root).join("rockbox-info.txt")).unwrap_or_default();
    let field = |name: &str| {
        info.lines()
            .find_map(|l| l.strip_prefix(name).map(|v| v.trim_start_matches(':').trim().to_string()))
            .filter(|v| !v.is_empty())
    };
    Ok(DeviceInfo {
        root: root.to_path_buf(),
        target: field("Target"),
        version: field("Version"),
        total_bytes: fs2::total_space(root).unwrap_or(0),
        free_bytes: fs2::available_space(root).unwrap_or(0),
        tagcache_files: tagcache_files(root).len(),
        model: Some(crate::ipod::identify(root)),
    })
}

/// Look for iPods (Rockbox or not) among mounted drive roots.
pub fn detect() -> Vec<DeviceInfo> {
    candidate_roots().into_iter().filter_map(|r| probe_any(&r).ok()).collect()
}

fn candidate_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        (b'D'..=b'Z').map(|c| PathBuf::from(format!("{}:\\", c as char))).filter(|p| p.exists()).collect()
    }
    #[cfg(not(windows))]
    {
        let mut out = Vec::new();
        for base in ["/Volumes", "/media", "/run/media", "/mnt"] {
            if let Ok(rd) = std::fs::read_dir(base) {
                for e in rd.flatten() {
                    let p = e.path();
                    out.push(p.clone());
                    // /media/<user>/<volume>
                    if let Ok(inner) = std::fs::read_dir(&p) {
                        out.extend(inner.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
                    }
                }
            }
        }
        out
    }
}

pub fn tagcache_files(root: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(rockbox_dir(root))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("database") && n.ends_with(".tcd"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Make Rockbox rebuild its database on next boot by moving the existing
/// `.tcd` files into `.rockbox/rbsync-backup/database-<ts>/`. Nothing is
/// deleted, so the old database can be restored.
pub fn invalidate_tagcache(root: &Path) -> Result<usize> {
    let files = tagcache_files(root);
    if files.is_empty() {
        return Ok(0);
    }
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let dest = rockbox_dir(root).join("rbsync-backup").join(format!("database-{ts}"));
    std::fs::create_dir_all(&dest)?;
    for f in &files {
        std::fs::rename(f, dest.join(f.file_name().expect("tcd file has a name")))?;
    }
    Ok(files.len())
}

/// `config.cfg` as an ordered list of lines so edits keep comments and order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RockboxConfig {
    lines: Vec<String>,
}

impl RockboxConfig {
    pub fn parse(text: &str) -> Self {
        Self { lines: text.lines().map(str::to_string).collect() }
    }

    pub fn load(root: &Path) -> Result<Self> {
        let p = rockbox_dir(root).join("config.cfg");
        Ok(if p.exists() { Self::parse(&std::fs::read_to_string(p)?) } else { Self::default() })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == key && !l.trim_start().starts_with('#')).then(|| v.trim())
        })
    }

    pub fn set(&mut self, key: &str, value: &str) {
        let line = format!("{key}: {value}");
        let existing = self.lines.iter_mut().find(|l| {
            !l.trim_start().starts_with('#') && l.split_once(':').is_some_and(|(k, _)| k.trim() == key)
        });
        match existing {
            Some(l) => *l = line,
            None => self.lines.push(line),
        }
    }

    pub fn render(&self) -> String {
        let mut s = self.lines.join("\n");
        s.push('\n');
        s
    }

    /// Save, keeping a timestamped backup of the previous file.
    pub fn save(&self, root: &Path) -> Result<Option<PathBuf>> {
        let dir = rockbox_dir(root);
        let p = dir.join("config.cfg");
        let backup = if p.exists() {
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let b = dir.join("rbsync-backup").join(format!("config-{ts}.cfg"));
            std::fs::create_dir_all(b.parent().expect("has parent"))?;
            std::fs::copy(&p, &b)?;
            Some(b)
        } else {
            None
        };
        let tmp = dir.join("config.cfg.rbsync-tmp");
        std::fs::write(&tmp, self.render())?;
        std::fs::rename(tmp, p)?;
        Ok(backup)
    }

    /// Settings recommended for a very large library on the iPod Classic:
    /// auto-update the database, cache directories, but don't load the
    /// tagcache into RAM (a 2 TB database won't fit).
    pub fn apply_large_library_defaults(&mut self) {
        self.set("tagcache_autoupdate", "on");
        self.set("dircache", "on");
        self.set("tagcache_ram", "off");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_device() {
        let d = tempfile::tempdir().unwrap();
        assert!(probe(d.path()).is_err());
        std::fs::create_dir(d.path().join(".rockbox")).unwrap();
        std::fs::write(d.path().join(".rockbox/rockbox-info.txt"), "Target: ipod6g\nVersion: 4.0\n").unwrap();
        std::fs::write(d.path().join(".rockbox/database_0.tcd"), "x").unwrap();
        std::fs::write(d.path().join(".rockbox/database_idx.tcd"), "x").unwrap();
        let info = probe(d.path()).unwrap();
        assert!(info.is_ipod_classic());
        assert_eq!(info.version.as_deref(), Some("4.0"));
        assert_eq!(info.tagcache_files, 2);
        assert_eq!(invalidate_tagcache(d.path()).unwrap(), 2);
        assert_eq!(tagcache_files(d.path()).len(), 0);
    }

    #[test]
    fn config_edit_keeps_other_lines() {
        let mut c = RockboxConfig::parse("# comment\nvolume: -20\ndircache: off\n");
        c.apply_large_library_defaults();
        assert_eq!(c.get("dircache"), Some("on"));
        assert_eq!(c.get("volume"), Some("-20"));
        assert!(c.render().starts_with("# comment\nvolume: -20\ndircache: on\n"));
    }
}

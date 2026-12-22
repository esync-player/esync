//! Two-way playlist sync between the PC (Winamp) and the device (Rockbox).
//!
//! Tracks are matched through the sync manifest, so FAT-safe renames and
//! transcoded extensions still line up. The PC is the source of truth for
//! removals (see [`MergePolicy::default`]); additions flow both ways, which is
//! how "Liked Songs" on the iPod reaches the PC.

use crate::fatname::sanitize_component;
use crate::merge::{merge, MergePolicy};
use crate::pathmap::{from_rockbox_abs, rockbox_volume_prefix, pc_abs_to_rel, pc_rel_to_abs, to_rockbox_abs, PathMap, DEVICE_PLAYLIST_DIR};
use crate::playlist::{self, Entry, Playlist, Style};
use crate::{manifest::Manifest, winamp, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Where a playlist lives on the PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PcLocation {
    /// A Winamp Media Library playlist (`plfXXXX.m3u8` + `playlists.xml`).
    Winamp { dir: PathBuf, filename: String },
    /// A plain `.m3u`/`.m3u8` file in a playlist folder.
    File { path: PathBuf },
    /// Exists only on the device so far; created on the PC at sync time.
    New,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistPair {
    pub name: String,
    pub pc: PcLocation,
    /// Absolute path of the device playlist (may not exist yet).
    pub device: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistReport {
    pub name: String,
    pub added_to_pc: Vec<String>,
    pub removed_from_pc: Vec<String>,
    pub added_to_device: Vec<String>,
    pub removed_from_device: Vec<String>,
    /// Library tracks in the playlist that have no copy on the device yet.
    pub missing_on_device: Vec<String>,
    /// PC entries outside the library folder (kept on the PC, not synced).
    pub outside_library: Vec<String>,
    /// Device entries that don't match any synced library file.
    pub unmatched_on_device: Vec<String>,
    pub pc_written: bool,
    pub device_written: bool,
}

#[derive(Debug, Clone)]
pub struct PlaylistConfig {
    pub library_root: String,
    pub device_root: PathBuf,
    /// Winamp's ML playlist folder, if Winamp integration is on.
    pub winamp_dir: Option<PathBuf>,
    /// Extra folder of `.m3u`/`.m3u8` files to sync.
    pub extra_dir: Option<PathBuf>,
    pub policy: MergePolicy,
}

pub fn device_playlist_path(device_root: &Path, name: &str) -> PathBuf {
    device_root.join(DEVICE_PLAYLIST_DIR).join(format!("{}.m3u8", sanitize_component(name)))
}

/// Pair up PC and device playlists by name (case-insensitive).
pub fn discover(cfg: &PlaylistConfig) -> Result<Vec<PlaylistPair>> {
    let mut by_name: BTreeMap<String, PlaylistPair> = BTreeMap::new();
    let add_pc = |name: String, pc: PcLocation, by_name: &mut BTreeMap<String, PlaylistPair>| {
        let device = device_playlist_path(&cfg.device_root, &name);
        by_name.entry(name.to_lowercase()).or_insert(PlaylistPair { name, pc, device });
    };
    if let Some(dir) = &cfg.winamp_dir {
        for p in winamp::read_index(dir)? {
            add_pc(p.title.clone(), PcLocation::Winamp { dir: dir.clone(), filename: p.filename }, &mut by_name);
        }
    }
    if let Some(dir) = &cfg.extra_dir {
        for path in list_playlists(dir) {
            let name = path.file_stem().map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
            add_pc(name, PcLocation::File { path }, &mut by_name);
        }
    }
    for path in list_playlists(&cfg.device_root.join(DEVICE_PLAYLIST_DIR)) {
        let name = path.file_stem().map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
        // Match against the sanitized PC name too, e.g. "AC/DC" vs "AC_DC".
        let existing = by_name.values_mut().find(|p| p.device.file_name() == path.file_name() || p.name.eq_ignore_ascii_case(&name));
        match existing {
            Some(p) => p.device = path,
            None => {
                by_name.insert(name.to_lowercase(), PlaylistPair { name, pc: PcLocation::New, device: path });
            }
        }
    }
    Ok(by_name.into_values().collect())
}

fn list_playlists(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn pc_path(pair: &PlaylistPair) -> Option<PathBuf> {
    match &pair.pc {
        PcLocation::Winamp { dir, filename } => Some(dir.join(filename)),
        PcLocation::File { path } => Some(path.clone()),
        PcLocation::New => None,
    }
}

fn read_or_empty(path: Option<&Path>) -> Result<Playlist> {
    match path {
        Some(p) if p.exists() => playlist::read(p),
        _ => Ok(Playlist::default()),
    }
}

// Keys used for merging: "lib:<src_rel>", "ext:<abs pc path>", "dev:<dev_rel>".
const LIB: &str = "lib:";
const EXT: &str = "ext:";
const DEV: &str = "dev:";

fn resolve_pc_entry(raw: &str, playlist_dir: Option<&Path>, library_root: &str) -> String {
    let is_abs = raw.starts_with('\\') || raw.starts_with('/') || raw.get(1..3).is_some_and(|s| s == ":\\" || s == ":/");
    let abs = match (is_abs, playlist_dir) {
        (false, Some(dir)) => dir.join(raw.replace('\\', std::path::MAIN_SEPARATOR_STR)).to_string_lossy().into_owned(),
        _ => raw.to_string(),
    };
    match pc_abs_to_rel(&abs, library_root) {
        Some(rel) => format!("{LIB}{rel}"),
        None => format!("{EXT}{abs}"),
    }
}

/// Library files referenced by PC playlists, so the main sync can include
/// them even if the include/exclude rules would skip them.
pub fn tracks_needed(cfg: &PlaylistConfig, pairs: &[PlaylistPair]) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    for pair in pairs {
        let path = pc_path(pair);
        let pl = read_or_empty(path.as_deref())?;
        let dir = path.as_deref().and_then(Path::parent);
        for e in &pl.entries {
            if let Some(rel) = resolve_pc_entry(&e.path, dir, &cfg.library_root).strip_prefix(LIB) {
                out.insert(rel.to_string());
            }
        }
    }
    Ok(out)
}

/// Merge one playlist pair and (unless `dry_run`) write both sides and the
/// new snapshot.
pub fn sync_pair(cfg: &PlaylistConfig, pair: &PlaylistPair, pm: &PathMap, manifest: &mut Manifest, dry_run: bool) -> Result<PlaylistReport> {
    let pc_file = pc_path(pair);
    if cfg.policy.pc_only && pc_file.is_none() {
        // The device's own playlist: one way, it's left alone.
        return Ok(PlaylistReport { name: pair.name.clone(), ..Default::default() });
    }
    let pc_pl = read_or_empty(pc_file.as_deref())?;
    let dev_pl = read_or_empty(Some(&pair.device))?;
    // Keep the device's own path style, e.g. `/<HDD0>/Music/...` on the Classic.
    let prefix = dev_pl.entries.iter().find_map(|e| rockbox_volume_prefix(&e.path)).unwrap_or_default();
    let dev_abs = |d: &str| format!("{prefix}{}", to_rockbox_abs(d));
    let pc_dir = pc_file.as_deref().and_then(Path::parent);

    // Keep each PC entry's #EXTINF so rewriting doesn't lose titles.
    let mut info: HashMap<String, Entry> = HashMap::new();
    let pc_keys: Vec<String> = pc_pl
        .entries
        .iter()
        .map(|e| {
            let k = resolve_pc_entry(&e.path, pc_dir, &cfg.library_root);
            info.entry(k.clone()).or_insert_with(|| e.clone());
            k
        })
        .collect();
    let dev_keys: Vec<String> = dev_pl
        .entries
        .iter()
        .map(|e| {
            let dev_rel = from_rockbox_abs(&e.path);
            match pm.src_for(&dev_rel) {
                Some(src) => format!("{LIB}{src}"),
                None => format!("{DEV}{dev_rel}"),
            }
        })
        .collect();

    let base = manifest.playlist_base(&pair.name)?;
    let effective_base: Option<Vec<String>> = base.as_ref().map(|b| {
        b.iter()
            .filter(|k| match k.strip_prefix(LIB) {
                Some(src) => pm.dev_for(src).is_some(),
                None => true,
            })
            .cloned()
            .collect()
    });
    let r = merge(effective_base.as_deref(), &pc_keys, &dev_keys, cfg.policy);
    let strip = |v: &[String]| v.iter().map(|k| k.split_once(':').map_or(k.as_str(), |(_, r)| r).to_string()).collect::<Vec<_>>();

    let mut report = PlaylistReport {
        name: pair.name.clone(),
        added_to_pc: strip(&r.added_to_pc.iter().filter(|k| k.starts_with(LIB)).cloned().collect::<Vec<_>>()),
        removed_from_pc: strip(&r.removed_from_pc),
        added_to_device: strip(
            &r.added_to_device
                .iter()
                .filter(|k| !k.starts_with(EXT) && k.strip_prefix(LIB).is_none_or(|src| pm.dev_for(src).is_some()))
                .cloned()
                .collect::<Vec<_>>(),
        ),
        removed_from_device: strip(&r.removed_from_device),
        ..Default::default()
    };

    // PC side: library and outside-library entries; device-only files can't
    // be represented on the PC, so they stay on the device only.
    let pc_out = Playlist {
        entries: r
            .merged
            .iter()
            .filter_map(|k| {
                if let Some(e) = info.get(k) {
                    return Some(e.clone());
                }
                k.strip_prefix(LIB).map(|rel| Entry { path: pc_rel_to_abs(rel, &cfg.library_root), duration_secs: None, title: None })
            })
            .collect(),
    };
    report.outside_library = r.merged.iter().filter_map(|k| k.strip_prefix(EXT).map(str::to_string)).collect();

    let mut dev_entries = Vec::new();
    for k in &r.merged {
        if let Some(src) = k.strip_prefix(LIB) {
            match pm.dev_for(src) {
                Some(d) => dev_entries.push(Entry { path: dev_abs(d), duration_secs: None, title: None }),
                None => report.missing_on_device.push(src.to_string()),
            }
        } else if let Some(d) = k.strip_prefix(DEV) {
            report.unmatched_on_device.push(d.to_string());
            dev_entries.push(Entry { path: dev_abs(d), duration_secs: None, title: None });
        }
    }
    let dev_out = Playlist { entries: dev_entries };

    let pc_needs_write = r.pc_changed() || pc_file.is_none();
    let dev_needs_write = playlist::render(&dev_out, Style::Rockbox) != playlist::render(&dev_pl, Style::Rockbox) || !pair.device.exists();

    if !dry_run {
        if pc_needs_write {
            let path = match pc_file {
                Some(p) => p,
                None => create_pc_playlist(cfg, &pair.name)?,
            };
            playlist::write(&path, &pc_out, Style::Winamp)?;
            report.pc_written = true;
        }
        if dev_needs_write {
            playlist::write(&pair.device, &dev_out, Style::Rockbox)?;
            report.device_written = true;
        }
        manifest.set_playlist_base(&pair.name, &r.merged)?;
    } else {
        report.pc_written = pc_needs_write;
        report.device_written = dev_needs_write;
    }
    Ok(report)
}

fn create_pc_playlist(cfg: &PlaylistConfig, name: &str) -> Result<PathBuf> {
    if let Some(dir) = &cfg.winamp_dir {
        let entry = winamp::add_playlist(dir, name)?;
        return Ok(entry.path(dir));
    }
    let dir = cfg
        .extra_dir
        .clone()
        .ok_or_else(|| crate::Error::Other(format!("no PC playlist folder configured for \"{name}\"")))?;
    Ok(dir.join(format!("{}.m3u8", sanitize_component(name))))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _tmp: tempfile::TempDir,
        cfg: PlaylistConfig,
        pm: PathMap,
        manifest: Manifest,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let winamp_dir = tmp.path().join("winamp");
        let dev = tmp.path().join("ipod");
        std::fs::create_dir_all(dev.join(".rockbox")).unwrap();
        std::fs::create_dir_all(&winamp_dir).unwrap();
        let mut pm = PathMap::default();
        for s in ["A/1.flac", "A/2.flac", "B/AC:DC.flac", "C/3.flac"] {
            pm.allocate(s, None);
        }
        let cfg = PlaylistConfig {
            library_root: "D:\\Music".into(),
            device_root: dev,
            winamp_dir: Some(winamp_dir),
            extra_dir: None,
            policy: MergePolicy::default(),
        };
        Fixture { _tmp: tmp, cfg, pm, manifest: Manifest::in_memory().unwrap() }
    }

    #[test]
    fn liked_songs_from_ipod_creates_winamp_playlist() {
        let mut f = fixture();
        std::fs::create_dir_all(f.cfg.device_root.join("Playlists")).unwrap();
        std::fs::write(f.cfg.device_root.join("Playlists/Liked Songs.m3u8"), "/Music/A/1.flac\n/Music/B/AC_DC.flac\n").unwrap();

        let pairs = discover(&f.cfg).unwrap();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].pc, PcLocation::New);
        let r = sync_pair(&f.cfg, &pairs[0], &f.pm, &mut f.manifest, false).unwrap();
        assert_eq!(r.added_to_pc, vec!["A/1.flac", "B/AC:DC.flac"]);
        assert!(r.pc_written);

        let idx = winamp::read_index(f.cfg.winamp_dir.as_ref().unwrap()).unwrap();
        assert_eq!(idx[0].title, "Liked Songs");
        let pc = playlist::read(&idx[0].path(f.cfg.winamp_dir.as_ref().unwrap())).unwrap();
        let paths: Vec<_> = pc.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["D:\\Music\\A\\1.flac", "D:\\Music\\B\\AC:DC.flac"]);
    }

    #[test]
    fn real_ipod_liked_playlist_format() {
        // As found on the iPod: name "Liked " (trailing space), UTF-8 BOM, LF,
        // no #EXTM3U, entries prefixed with /<HDD0>.
        let mut f = fixture();
        std::fs::create_dir_all(f.cfg.device_root.join("Playlists")).unwrap();
        let dev_file = f.cfg.device_root.join("Playlists/Liked .m3u8");
        std::fs::write(&dev_file, "\u{feff}/<HDD0>/Music/A/1.flac\n").unwrap();
        let pairs = discover(&f.cfg).unwrap();
        assert_eq!(pairs[0].name, "Liked");
        assert_eq!(pairs[0].device, dev_file);
        let r = sync_pair(&f.cfg, &pairs[0], &f.pm, &mut f.manifest, false).unwrap();
        assert_eq!(r.added_to_pc, vec!["A/1.flac"]);
        assert!(r.unmatched_on_device.is_empty());
        // Adding on the PC writes back in the same /<HDD0> style.
        let wd = f.cfg.winamp_dir.clone().unwrap();
        let entry = &winamp::read_index(&wd).unwrap()[0];
        std::fs::write(entry.path(&wd), "#EXTM3U\r\nD:\\Music\\A\\1.flac\r\nD:\\Music\\A\\2.flac\r\n").unwrap();
        sync_pair(&f.cfg, &discover(&f.cfg).unwrap()[0], &f.pm, &mut f.manifest, false).unwrap();
        assert_eq!(std::fs::read_to_string(&dev_file).unwrap(), "/<HDD0>/Music/A/1.flac\n/<HDD0>/Music/A/2.flac\n");
    }

    #[test]
    fn pc_is_truth_and_likes_flow_up() {
        let mut f = fixture();
        let wd = f.cfg.winamp_dir.clone().unwrap();
        let entry = winamp::add_playlist(&wd, "Liked Songs").unwrap();
        std::fs::write(entry.path(&wd), "#EXTM3U\r\n#EXTINF:100,X - One\r\nD:\\Music\\A\\1.flac\r\nD:\\Music\\A\\2.flac\r\nE:\\Elsewhere\\z.mp3\r\n").unwrap();

        // First sync pushes the PC playlist to the iPod.
        let pairs = discover(&f.cfg).unwrap();
        let r = sync_pair(&f.cfg, &pairs[0], &f.pm, &mut f.manifest, false).unwrap();
        assert_eq!(r.added_to_device, vec!["A/1.flac", "A/2.flac"]);
        assert_eq!(r.outside_library, vec!["E:\\Elsewhere\\z.mp3"]);
        let dev_text = std::fs::read_to_string(&pairs[0].device).unwrap();
        assert_eq!(dev_text, "/Music/A/1.flac\n/Music/A/2.flac\n");

        // On the iPod: remove 1.flac, like C/3.flac. On the PC: remove 2.flac.
        std::fs::write(&pairs[0].device, "/Music/A/2.flac\n/Music/C/3.flac\n").unwrap();
        std::fs::write(entry.path(&wd), "#EXTM3U\r\n#EXTINF:100,X - One\r\nD:\\Music\\A\\1.flac\r\nE:\\Elsewhere\\z.mp3\r\n").unwrap();

        let pairs = discover(&f.cfg).unwrap();
        let r = sync_pair(&f.cfg, &pairs[0], &f.pm, &mut f.manifest, false).unwrap();
        assert_eq!(r.added_to_pc, vec!["C/3.flac"]);
        assert!(r.removed_from_pc.is_empty(), "iPod removals never delete on the PC");
        assert_eq!(r.removed_from_device, vec!["A/2.flac"]);
        assert_eq!(r.added_to_device, vec!["A/1.flac"], "restored on the iPod");

        let pc = std::fs::read_to_string(entry.path(&wd)).unwrap();
        assert_eq!(pc, "#EXTM3U\r\n#EXTINF:100,X - One\r\nD:\\Music\\A\\1.flac\r\nE:\\Elsewhere\\z.mp3\r\nD:\\Music\\C\\3.flac\r\n");
        assert_eq!(std::fs::read_to_string(&pairs[0].device).unwrap(), "/Music/A/1.flac\n/Music/C/3.flac\n");

        // Nothing changed: a third sync is a no-op.
        let r = sync_pair(&f.cfg, &pairs[0], &f.pm, &mut f.manifest, true).unwrap();
        assert!(!r.pc_written && !r.device_written);
    }

    #[test]
    fn partial_ipod_does_not_report_or_delete_unticked_songs() {
        let mut f = fixture();
        f.cfg.policy.device_removals_apply_to_pc = true;
        // Only A/1.flac is on this partial iPod; A/2.flac is unticked.
        let mut partial_pm = PathMap::default();
        partial_pm.allocate("A/1.flac", None);
        let wd = f.cfg.winamp_dir.clone().unwrap();
        let entry = winamp::add_playlist(&wd, "Mix").unwrap();
        std::fs::write(entry.path(&wd), "#EXTM3U\r\nD:\\Music\\A\\1.flac\r\nD:\\Music\\A\\2.flac\r\n").unwrap();

        let pairs = discover(&f.cfg).unwrap();
        let r = sync_pair(&f.cfg, &pairs[0], &partial_pm, &mut f.manifest, false).unwrap();
        assert_eq!(r.added_to_device, vec!["A/1.flac"]);
        assert_eq!(r.missing_on_device, vec!["A/2.flac"]);
        assert_eq!(std::fs::read_to_string(&pairs[0].device).unwrap(), "/Music/A/1.flac\n");

        // Second preview/sync: unticked A/2.flac must not look newly added or get removed from PC.
        let pairs = discover(&f.cfg).unwrap();
        let r = sync_pair(&f.cfg, &pairs[0], &partial_pm, &mut f.manifest, true).unwrap();
        assert!(r.added_to_device.is_empty(), "{:?}", r.added_to_device);
        assert!(r.removed_from_pc.is_empty(), "{:?}", r.removed_from_pc);
        assert_eq!(r.missing_on_device, vec!["A/2.flac"]);
        assert!(!r.pc_written && !r.device_written);
    }
}

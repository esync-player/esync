//! Playlists on the PC, edited from the app.
//!
//! The app doesn't keep playlists of its own: it edits the same files the
//! sync already uses (Winamp's library playlists, or `.m3u8` files in the
//! playlist folder), so Winamp and the iPod see every change.
//!
//! The iPod side follows on the next sync through the normal three-way merge.
//! Renames and deletes need one extra step, because the sync pairs playlists
//! by name: without it, the iPod's copy under the old name would come back
//! to the PC as a "new" playlist. So renames and deletes are remembered in
//! [`PendingOps`] and applied to the iPod (and the sync's snapshot) at the
//! start of the next sync.

use crate::fatname::sanitize_component;
use crate::manifest::Manifest;
use crate::pathmap::{pc_abs_to_rel, pc_rel_to_abs};
use crate::playlist::{self, Entry, Playlist, Style};
use crate::playlist_sync::{device_playlist_path, PcLocation, PlaylistPair};
use crate::{winamp, Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Config {
    pub library_root: String,
    /// Winamp's ML playlist folder, if Winamp integration is on.
    pub winamp_dir: Option<PathBuf>,
    /// Folder of `.m3u`/`.m3u8` files (used for new playlists when Winamp is off).
    pub file_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Info {
    /// Stable id for the UI: "winamp:<filename>" or "file:<path>".
    pub id: String,
    pub name: String,
    pub songs: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Item {
    /// Absolute path as the playlist has it.
    pub path: String,
    /// Library-relative path, if the song is in the library.
    pub rel: Option<String>,
}

fn locate(cfg: &Config, id: &str) -> Result<(PcLocation, String)> {
    if let Some(f) = id.strip_prefix("winamp:") {
        let dir = cfg.winamp_dir.clone().ok_or_else(|| Error::Other("Winamp playlists are turned off in Settings.".into()))?;
        let entry = winamp::read_index(&dir)?
            .into_iter()
            .find(|p| p.filename.eq_ignore_ascii_case(f))
            .ok_or_else(|| Error::Other("That playlist no longer exists in Winamp.".into()))?;
        return Ok((PcLocation::Winamp { dir, filename: entry.filename }, entry.title));
    }
    if let Some(p) = id.strip_prefix("file:") {
        let path = PathBuf::from(p);
        if !path.exists() {
            return Err(Error::Other("That playlist file no longer exists.".into()));
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
        return Ok((PcLocation::File { path }, name));
    }
    Err(Error::Other(format!("unknown playlist id {id}")))
}

fn file_of(loc: &PcLocation) -> PathBuf {
    match loc {
        PcLocation::Winamp { dir, filename } => dir.join(filename),
        PcLocation::File { path } => path.clone(),
        PcLocation::New => unreachable!("PC playlists always have a file"),
    }
}

fn read_items(path: &Path, library_root: &str) -> Result<Vec<Item>> {
    let pl = if path.exists() { playlist::read(path)? } else { Playlist::default() };
    let dir = path.parent();
    Ok(pl
        .entries
        .into_iter()
        .map(|e| {
            let raw = e.path;
            let is_abs = raw.starts_with('\\') || raw.starts_with('/') || raw.get(1..3).is_some_and(|s| s == ":\\" || s == ":/");
            let abs = match (is_abs, dir) {
                (false, Some(d)) => d.join(raw.replace('\\', std::path::MAIN_SEPARATOR_STR)).to_string_lossy().into_owned(),
                _ => raw,
            };
            let rel = pc_abs_to_rel(&abs, library_root);
            Item { path: abs, rel }
        })
        .collect())
}

fn list_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8")))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Every PC playlist, Winamp's first, by name.
pub fn list(cfg: &Config) -> Result<Vec<Info>> {
    let mut out = Vec::new();
    if let Some(dir) = &cfg.winamp_dir {
        for p in winamp::read_index(dir)? {
            let songs = read_items(&p.path(dir), &cfg.library_root).map(|v| v.len()).unwrap_or(0);
            out.push(Info { id: format!("winamp:{}", p.filename), name: p.title, songs });
        }
    }
    if let Some(dir) = &cfg.file_dir {
        for path in list_files(dir) {
            let name = path.file_stem().map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
            if out.iter().any(|i| i.name.eq_ignore_ascii_case(&name)) {
                continue; // the sync uses the Winamp one
            }
            let songs = read_items(&path, &cfg.library_root).map(|v| v.len()).unwrap_or(0);
            out.push(Info { id: format!("file:{}", path.display()), name, songs });
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    Ok(out)
}

pub fn items(cfg: &Config, id: &str) -> Result<Vec<Item>> {
    let (loc, _) = locate(cfg, id)?;
    read_items(&file_of(&loc), &cfg.library_root)
}

/// Replace a playlist's songs. `paths` are absolute PC paths (library songs
/// and songs outside it alike), in order. `title_of` gives "Artist - Title"
/// and seconds for library songs, for Winamp's `#EXTINF` lines.
pub fn save(cfg: &Config, id: &str, paths: &[String], title_of: &dyn Fn(&str) -> Option<(String, i64)>) -> Result<()> {
    let (loc, _) = locate(cfg, id)?;
    write_entries(&file_of(&loc), cfg, paths, title_of)
}

fn write_entries(file: &Path, cfg: &Config, paths: &[String], title_of: &dyn Fn(&str) -> Option<(String, i64)>) -> Result<()> {
    let entries = paths
        .iter()
        .map(|p| {
            let info = pc_abs_to_rel(p, &cfg.library_root).and_then(|rel| title_of(&rel));
            Entry { path: p.clone(), duration_secs: info.as_ref().map(|i| i.1), title: info.map(|i| i.0) }
        })
        .collect();
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if file.exists() {
        std::fs::copy(file, file.with_extension("m3u8.rbsync-bak"))?;
    }
    playlist::write(file, &Playlist { entries }, Style::Winamp)
}

/// Point every PC playlist at songs' new places after they were moved.
/// `moves` are library-relative (from, to). Returns how many playlists changed.
pub fn follow_moves(cfg: &Config, moves: &[(String, String)]) -> Result<usize> {
    let map: std::collections::HashMap<String, &str> = moves.iter().map(|(f, t)| (f.to_lowercase(), t.as_str())).collect();
    let mut changed = 0;
    for info in list(cfg)? {
        let (loc, _) = locate(cfg, &info.id)?;
        let file = file_of(&loc);
        let mut pl = playlist::read(&file)?;
        let mut any = false;
        let current = read_items(&file, &cfg.library_root)?;
        for (e, item) in pl.entries.iter_mut().zip(current) {
            if let Some(to) = item.rel.as_ref().and_then(|r| map.get(&r.to_lowercase())) {
                e.path = pc_rel_to_abs(to, &cfg.library_root);
                any = true;
            }
        }
        if any {
            std::fs::copy(&file, file.with_extension("m3u8.rbsync-bak"))?;
            playlist::write(&file, &pl, Style::Winamp)?;
            changed += 1;
        }
    }
    Ok(changed)
}

/// Absolute PC paths for library songs.
pub fn abs_paths(cfg: &Config, rels: &[String]) -> Vec<String> {
    rels.iter().map(|r| pc_rel_to_abs(r, &cfg.library_root)).collect()
}

fn name_taken(cfg: &Config, name: &str, except: Option<&str>) -> Result<bool> {
    Ok(list(cfg)?.iter().any(|i| i.name.eq_ignore_ascii_case(name) && Some(i.id.as_str()) != except))
}

fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Other("Give the playlist a name.".into()));
    }
    Ok(name.to_string())
}

/// Make a new playlist (in Winamp if it's on, else the playlist folder).
pub fn create(cfg: &Config, name: &str, paths: &[String], title_of: &dyn Fn(&str) -> Option<(String, i64)>) -> Result<Info> {
    let name = check_name(name)?;
    if name_taken(cfg, &name, None)? {
        return Err(Error::Other(format!("There's already a playlist called \"{name}\".")));
    }
    let (id, file) = if let Some(dir) = &cfg.winamp_dir {
        let e = winamp::add_playlist(dir, &name)?;
        (format!("winamp:{}", e.filename), e.path(dir))
    } else if let Some(dir) = &cfg.file_dir {
        let f = dir.join(format!("{}.m3u8", sanitize_component(&name)));
        (format!("file:{}", f.display()), f)
    } else {
        return Err(Error::Other("Choose a playlist folder in Settings first.".into()));
    };
    write_entries(&file, cfg, paths, title_of)?;
    Ok(Info { id, name, songs: paths.len() })
}

/// Rename a playlist. Returns its (possibly new) id.
pub fn rename(cfg: &Config, id: &str, new_name: &str, ops: &mut PendingOps) -> Result<String> {
    let new_name = check_name(new_name)?;
    let (loc, old) = locate(cfg, id)?;
    if old == new_name {
        return Ok(id.to_string());
    }
    if name_taken(cfg, &new_name, Some(id))? {
        return Err(Error::Other(format!("There's already a playlist called \"{new_name}\".")));
    }
    let new_id = match loc {
        PcLocation::Winamp { dir, filename } => {
            let mut list = winamp::read_index(&dir)?;
            for p in &mut list {
                if p.filename == filename {
                    p.title = new_name.clone();
                }
            }
            winamp::write_index(&dir, &list)?;
            id.to_string()
        }
        PcLocation::File { path } => {
            let to = path.with_file_name(format!("{}.m3u8", sanitize_component(&new_name)));
            if to.exists() && !to.to_string_lossy().eq_ignore_ascii_case(&path.to_string_lossy()) {
                return Err(Error::Other(format!("A file called {} is already there.", to.display())));
            }
            std::fs::rename(&path, &to)?;
            format!("file:{}", to.display())
        }
        PcLocation::New => unreachable!(),
    };
    ops.renamed(&old, &new_name);
    Ok(new_id)
}

/// Delete a playlist. The file is kept as `<name>.rbsync-deleted` so it can
/// be recovered by hand.
pub fn delete(cfg: &Config, id: &str, ops: &mut PendingOps) -> Result<()> {
    let (loc, name) = locate(cfg, id)?;
    let file = file_of(&loc);
    if let PcLocation::Winamp { dir, filename } = &loc {
        let list: Vec<_> = winamp::read_index(dir)?.into_iter().filter(|p| &p.filename != filename).collect();
        winamp::write_index(dir, &list)?;
    }
    if file.exists() {
        let mut keep = file.clone().into_os_string();
        keep.push(".rbsync-deleted");
        std::fs::rename(&file, keep)?;
    }
    ops.deleted(&name);
    Ok(())
}

/// Renames and deletes made in the app that the iPod hasn't had yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingOps {
    /// (old name, new name), oldest first.
    pub renames: Vec<(String, String)>,
    pub deletes: Vec<String>,
}

impl PendingOps {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.renames.is_empty() && self.deletes.is_empty()
    }

    /// Add newer renames and deletes to the ones still waiting, so they add up
    /// to what the iPod needs: a playlist renamed and then deleted is just
    /// deleted, under the name the iPod knows it by.
    pub fn append(&mut self, newer: &PendingOps) {
        for name in &newer.deletes {
            self.deleted(name);
        }
        for (old, new) in &newer.renames {
            self.renamed(old, new);
        }
    }

    fn renamed(&mut self, old: &str, new: &str) {
        // A -> B then B -> C is A -> C.
        if let Some(r) = self.renames.iter_mut().find(|r| r.1.eq_ignore_ascii_case(old)) {
            r.1 = new.to_string();
        } else {
            self.renames.push((old.to_string(), new.to_string()));
        }
        self.renames.retain(|(a, b)| !a.eq_ignore_ascii_case(b));
        // A playlist re-created under a deleted name is a new playlist.
        self.deletes.retain(|d| !d.eq_ignore_ascii_case(new));
    }

    fn deleted(&mut self, name: &str) {
        // Deleting a renamed playlist deletes it under its iPod (old) name.
        let original = match self.renames.iter().position(|r| r.1.eq_ignore_ascii_case(name)) {
            Some(i) => self.renames.remove(i).0,
            None => name.to_string(),
        };
        if !self.deletes.iter().any(|d| d.eq_ignore_ascii_case(&original)) {
            self.deletes.push(original);
        }
    }

    /// Adjust discovered pairs as if the ops were already on the iPod, for a
    /// preview: deleted playlists disappear, renamed ones keep their iPod copy.
    pub fn adjust_pairs(&self, pairs: Vec<PlaylistPair>) -> Vec<PlaylistPair> {
        let mut out: Vec<PlaylistPair> = Vec::new();
        let mut moved: Vec<(String, PathBuf)> = Vec::new();
        for p in pairs {
            let device_only = matches!(p.pc, PcLocation::New);
            if device_only && self.deletes.iter().any(|d| d.eq_ignore_ascii_case(&p.name)) {
                continue;
            }
            if device_only {
                if let Some((_, new)) = self.renames.iter().find(|r| r.0.eq_ignore_ascii_case(&p.name)) {
                    moved.push((new.clone(), p.device));
                    continue;
                }
            }
            out.push(p);
        }
        for (new, dev) in moved {
            if let Some(p) = out.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&new)) {
                if !p.device.exists() {
                    p.device = dev;
                }
            }
        }
        out
    }

    /// Carry the ops out on the iPod and in the sync's snapshot. Called with
    /// the device connected, before the playlists are synced.
    pub fn apply(&self, device_root: &Path, manifest: &mut Manifest) -> Result<()> {
        for d in &self.deletes {
            let f = device_playlist_path(device_root, d);
            if f.exists() {
                std::fs::remove_file(&f)?;
            }
            manifest.delete_playlist_base(d)?;
        }
        for (old, new) in &self.renames {
            let from = device_playlist_path(device_root, old);
            let to = device_playlist_path(device_root, new);
            if from.exists() && !to.exists() {
                std::fs::rename(&from, &to)?;
            }
            if let Some(base) = manifest.playlist_base(old)? {
                manifest.set_playlist_base(new, &base)?;
                manifest.delete_playlist_base(old)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::MergePolicy;
    use crate::pathmap::PathMap;
    use crate::playlist_sync::{discover, sync_pair, PlaylistConfig};

    struct Fx {
        _tmp: tempfile::TempDir,
        cfg: Config,
        dev: PathBuf,
        manifest: Manifest,
        pm: PathMap,
    }

    fn fx() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let wd = tmp.path().join("winamp");
        let dev = tmp.path().join("ipod");
        std::fs::create_dir_all(dev.join(".rockbox")).unwrap();
        std::fs::create_dir_all(&wd).unwrap();
        let mut pm = PathMap::default();
        for s in ["A/1.flac", "A/2.flac", "B/3.flac"] {
            pm.allocate(s, None);
        }
        let manifest = Manifest::open(&tmp.path().join("m.db")).unwrap();
        let cfg = Config { library_root: "D:\\Music".into(), winamp_dir: Some(wd), file_dir: None };
        Fx { _tmp: tmp, cfg, dev, manifest, pm }
    }

    fn pcfg(f: &Fx) -> PlaylistConfig {
        PlaylistConfig {
            library_root: f.cfg.library_root.clone(),
            device_root: f.dev.clone(),
            winamp_dir: f.cfg.winamp_dir.clone(),
            extra_dir: None,
            policy: MergePolicy::default(),
        }
    }

    fn sync_all(f: &mut Fx, ops: &PendingOps) {
        ops.apply(&f.dev, &mut f.manifest).unwrap();
        let pc = pcfg(f);
        for p in discover(&pc).unwrap() {
            sync_pair(&pc, &p, &f.pm, &mut f.manifest, false).unwrap();
        }
    }

    fn titles(rel: &str) -> Option<(String, i64)> {
        Some((format!("T {rel}"), 100))
    }

    #[test]
    fn create_edit_and_read_back() {
        let f = fx();
        let paths = abs_paths(&f.cfg, &["A/1.flac".into(), "B/3.flac".into()]);
        let info = create(&f.cfg, "Road trip", &paths, &titles).unwrap();
        assert!(create(&f.cfg, "road TRIP", &[], &titles).is_err());
        let got = items(&f.cfg, &info.id).unwrap();
        assert_eq!(got.iter().map(|i| i.rel.clone().unwrap()).collect::<Vec<_>>(), ["A/1.flac", "B/3.flac"]);
        assert_eq!(got[0].path, "D:\\Music\\A\\1.flac");
        let mut reorder: Vec<String> = got.iter().rev().map(|i| i.path.clone()).collect();
        reorder.push("C:\\Other\\x.mp3".into());
        save(&f.cfg, &info.id, &reorder, &titles).unwrap();
        let got = items(&f.cfg, &info.id).unwrap();
        assert_eq!(got.iter().map(|i| i.rel.clone()).collect::<Vec<_>>(), [Some("B/3.flac".into()), Some("A/1.flac".into()), None]);
        let text = std::fs::read_to_string(f.cfg.winamp_dir.as_ref().unwrap().join(info.id.strip_prefix("winamp:").unwrap())).unwrap();
        assert!(text.contains("#EXTINF:100,T B/3.flac"), "{text}");
        assert_eq!(list(&f.cfg).unwrap(), vec![Info { id: info.id.clone(), name: "Road trip".into(), songs: 3 }]);
    }

    #[test]
    fn rename_follows_to_ipod_without_duplicating() {
        let mut f = fx();
        let paths = abs_paths(&f.cfg, &["A/1.flac".into()]);
        let info = create(&f.cfg, "Old", &paths, &titles).unwrap();
        sync_all(&mut f, &PendingOps::default());
        assert!(device_playlist_path(&f.dev, "Old").exists());

        let mut ops = PendingOps::default();
        rename(&f.cfg, &info.id, "Mid", &mut ops).unwrap();
        rename(&f.cfg, &info.id, "New", &mut ops).unwrap();
        assert_eq!(ops.renames, vec![("Old".to_string(), "New".to_string())]);

        // Preview before syncing: one playlist, no "Old" coming back.
        let pairs = ops.adjust_pairs(discover(&pcfg(&f)).unwrap());
        assert_eq!(pairs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["New"]);

        sync_all(&mut f, &ops);
        assert!(!device_playlist_path(&f.dev, "Old").exists());
        assert!(device_playlist_path(&f.dev, "New").exists());
        assert_eq!(list(&f.cfg).unwrap().iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["New"]);
    }

    #[test]
    fn delete_stays_deleted() {
        let mut f = fx();
        let info = create(&f.cfg, "Gone", &abs_paths(&f.cfg, &["A/2.flac".into()]), &titles).unwrap();
        sync_all(&mut f, &PendingOps::default());
        let mut ops = PendingOps::default();
        delete(&f.cfg, &info.id, &mut ops).unwrap();
        assert!(ops.adjust_pairs(discover(&pcfg(&f)).unwrap()).is_empty());
        sync_all(&mut f, &ops);
        assert!(!device_playlist_path(&f.dev, "Gone").exists());
        assert!(list(&f.cfg).unwrap().is_empty());
        // The file is kept aside for recovery.
        let wd = f.cfg.winamp_dir.clone().unwrap();
        assert!(std::fs::read_dir(wd).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".rbsync-deleted")));
    }

    #[test]
    fn playlists_follow_moved_songs() {
        let f = fx();
        let info = create(&f.cfg, "P", &abs_paths(&f.cfg, &["A/1.flac".into(), "B/3.flac".into()]), &titles).unwrap();
        assert_eq!(follow_moves(&f.cfg, &[("a/1.FLAC".into(), "New/01 One.flac".into())]).unwrap(), 1);
        let got: Vec<_> = items(&f.cfg, &info.id).unwrap().into_iter().map(|i| i.path).collect();
        assert_eq!(got, ["D:\\Music\\New\\01 One.flac", "D:\\Music\\B\\3.flac"]);
        assert_eq!(follow_moves(&f.cfg, &[("X/y.flac".into(), "Z.flac".into())]).unwrap(), 0);
    }

    #[test]
    fn ops_bookkeeping() {
        let mut ops = PendingOps::default();
        ops.renamed("A", "B");
        ops.deleted("B");
        assert_eq!(ops, PendingOps { renames: vec![], deletes: vec!["A".into()] });
        ops.renamed("X", "A");
        assert!(ops.deletes.is_empty());
    }

    #[test]
    fn changes_made_one_at_a_time_add_up() {
        let one = |f: &dyn Fn(&mut PendingOps)| {
            let mut o = PendingOps::default();
            f(&mut o);
            o
        };
        let mut waiting = PendingOps::default();
        waiting.append(&one(&|o| o.renamed("A", "B")));
        waiting.append(&one(&|o| o.renamed("B", "C")));
        assert_eq!(waiting, PendingOps { renames: vec![("A".into(), "C".into())], deletes: vec![] });
        // Renamed, then deleted: gone from the iPod, not back as "C".
        waiting.append(&one(&|o| o.deleted("C")));
        assert_eq!(waiting, PendingOps { renames: vec![], deletes: vec!["A".into()] });
    }
}

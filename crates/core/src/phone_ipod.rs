//! Copying music from a phone to a Rockbox iPod.
//!
//! The computer stays in charge of the iPod: the phone only ever adds. It
//! never deletes or replaces a song, and a playlist that's already on the
//! iPod only gets songs added to its end. Songs land under the names the
//! computer's sync would give them, so the next sync there recognises them.
//!
//! Android doesn't give apps a normal folder for a USB drive, so everything
//! goes through [`Drive`]; `src-tauri/src/phone_ipod.rs` has Android's.

use crate::art::COVER_NAME;
use crate::fatname::{fat_key, path_len_ok, sanitize_component, FAT32_MAX_FILE};
use crate::pathmap::{from_rockbox_abs, rockbox_volume_prefix, split_ext, to_rockbox_abs, PathMap, DEVICE_PLAYLIST_DIR};
use crate::playlist::{self, Entry, Playlist, Style};
use crate::scan::is_audio;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;

pub type Res<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Item {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub dir: bool,
}

/// The iPod's disk. Paths are relative to its top, with `/`; "" is the top.
pub trait Drive {
    /// What's in a folder. `None` when there's no such folder.
    fn list(&self, dir: &str) -> Res<Option<Vec<Item>>>;
    /// Make one folder inside `parent`, which exists.
    fn mkdir(&self, parent: &str, name: &str) -> Res<()>;
    /// Make a new, empty file and open it for writing.
    fn create(&self, parent: &str, name: &str) -> Res<std::fs::File>;
    fn open(&self, rel: &str) -> Res<std::fs::File>;
    /// Rename within the same folder. Fails if `name` is taken.
    fn rename(&self, rel: &str, name: &str) -> Res<()>;
    fn delete(&self, rel: &str) -> Res<()>;
    fn free_bytes(&self) -> Option<u64>;
}

/// A playlist to put on the iPod: its name and songs (library paths).
#[derive(Debug, Clone, Deserialize)]
pub struct WantedPlaylist {
    pub name: String,
    pub rels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub copied: usize,
    pub already: usize,
    pub bytes: u64,
    /// Songs that didn't make it, and why.
    pub failed: Vec<(String, String)>,
    /// Playlists made or added to.
    pub playlists: usize,
    pub cancelled: bool,
    /// Why it stopped early (unplugged, full).
    pub stopped: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current: String,
    pub bytes: u64,
}

/// Where songs come from.
pub trait Source: Sync {
    /// The song as a file on the phone, downloading it first if need be.
    fn fetch(&self, rel: &str) -> Res<PathBuf>;
    /// It has been copied, or won't be needed after all.
    fn done(&self, _rel: &str) {}
    /// A cover for a song's album folder, as a small JPEG.
    fn cover(&self, rel: &str) -> Option<Vec<u8>>;
    fn cancelled(&self) -> bool;
}

/// Unfinished files. The computer's sync clears these out too.
const TMP: &str = "esync-phone.rbsync-tmp";
/// A playlist's old version, while the new one takes its place.
/// Left free, so Rockbox has room for its database.
pub const SPACE_MARGIN: u64 = 200 * 1024 * 1024;

const GONE: &str = "The iPod was disconnected.";
const FULL: &str = "The iPod is full.";

/// Folder listings seen so far, kept up to date as things are added.
struct Disk<'a> {
    d: &'a dyn Drive,
    seen: HashMap<String, Vec<Item>>,
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

fn split(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

impl<'a> Disk<'a> {
    fn new(d: &'a dyn Drive) -> Self {
        Self { d, seen: HashMap::new() }
    }

    /// Still plugged in, and still the iPod?
    fn alive(&self) -> bool {
        is_rockbox(self.d)
    }

    fn list(&mut self, dir: &str) -> Res<Option<&Vec<Item>>> {
        let key = fat_key(dir);
        if !self.seen.contains_key(&key) {
            match self.d.list(dir)? {
                Some(items) => self.seen.insert(key.clone(), items),
                None => return Ok(None),
            };
        }
        Ok(self.seen.get(&key))
    }

    /// The name something already has in `dir`, whatever its capitals.
    fn find(&mut self, dir: &str, name: &str) -> Res<Option<Item>> {
        let k = fat_key(name);
        Ok(self.list(dir)?.and_then(|v| v.iter().find(|i| fat_key(&i.name) == k).cloned()))
    }

    /// A folder, made if it isn't there. Returns it spelled the iPod's way.
    fn ensure_dir(&mut self, dir: &str) -> Res<String> {
        let mut at = String::new();
        for part in dir.split('/').filter(|p| !p.is_empty()) {
            let name = match self.find(&at, part)? {
                Some(i) if i.dir => i.name,
                Some(_) => return Err(format!("There's a file named \"{part}\" on the iPod where a folder should go.")),
                None => {
                    if self.list(&at)?.is_none() {
                        return Err(GONE.into());
                    }
                    self.d.mkdir(&at, part)?;
                    self.added(&at, Item { name: part.into(), size: 0, dir: true });
                    self.seen.insert(fat_key(&join(&at, part)), Vec::new());
                    part.to_string()
                }
            };
            at = join(&at, &name);
        }
        Ok(at)
    }

    fn added(&mut self, dir: &str, item: Item) {
        if let Some(v) = self.seen.get_mut(&fat_key(dir)) {
            v.push(item);
        }
    }

    /// Write a file under a temporary name, check it, then name it. With
    /// `replace`, a file of that name steps aside at the very end and is
    /// deleted once the new one is in place. `on` gets each chunk's size and
    /// says whether to carry on.
    fn write(&mut self, dir: &str, name: &str, replace: bool, from: &mut dyn Read, len: u64, on: &mut dyn FnMut(u64) -> bool) -> Res<bool> {
        let tmp = join(dir, TMP);
        if self.d.list(dir)?.is_some_and(|v| v.iter().any(|i| i.name.eq_ignore_ascii_case(TMP))) {
            self.d.delete(&tmp)?; // left by a copy that was cut off
        }
        let r = (|| -> Res<bool> {
            let mut out = self.d.create(dir, TMP)?;
            let mut buf = vec![0u8; 1 << 20];
            let mut n = 0u64;
            loop {
                let got = from.read(&mut buf).map_err(|e| e.to_string())?;
                if got == 0 {
                    break;
                }
                out.write_all(&buf[..got]).map_err(describe)?;
                n += got as u64;
                if !on(got as u64) {
                    return Ok(false);
                }
            }
            // On the disk, not just in the phone's memory: people unplug.
            out.sync_all().map_err(describe)?;
            let there = out.metadata().map_err(describe)?.len();
            if n != len || there != len {
                return Err(format!("only {there} of {len} bytes were copied"));
            }
            drop(out);
            if !replace {
                self.d.rename(&tmp, name)?;
                return Ok(true);
            }
            let aside = aside(name);
            if self.d.list(dir)?.is_some_and(|v| v.iter().any(|i| fat_key(&i.name) == fat_key(&aside))) {
                self.d.delete(&join(dir, &aside))?;
            }
            self.d.rename(&join(dir, name), &aside)?;
            if let Err(e) = self.d.rename(&tmp, name) {
                let _ = self.d.rename(&join(dir, &aside), name);
                return Err(e);
            }
            let _ = self.d.delete(&join(dir, &aside));
            Ok(true)
        })();
        match r {
            Ok(true) if replace => {}
            Ok(true) => self.added(dir, Item { name: name.into(), size: len, dir: false }),
            _ => {
                let _ = self.d.delete(&tmp);
            }
        }
        r
    }
}

/// What a file being replaced is called for a moment. Not `.rbsync-tmp`:
/// the computer clears those away, and this may be the only copy.
fn aside(name: &str) -> String {
    format!("{name}.esync-old")
}

fn describe(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::StorageFull { FULL.into() } else { e.to_string() }
}

pub fn is_rockbox(d: &dyn Drive) -> bool {
    matches!(d.list(".rockbox"), Ok(Some(v)) if !v.is_empty())
}

/// `ipod6g` and the like, from Rockbox's own note on the iPod.
pub fn rockbox_target(d: &dyn Drive) -> Option<String> {
    let mut s = String::new();
    d.open(".rockbox/rockbox-info.txt").ok()?.take(64 * 1024).read_to_string(&mut s).ok()?;
    s.lines().find_map(|l| l.strip_prefix("Target:")).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// Does Rockbox add new songs to its database by itself?
pub fn updates_database(d: &dyn Drive) -> bool {
    let mut s = String::new();
    let read = d.open(".rockbox/config.cfg").map(|f| f.take(1 << 20).read_to_string(&mut s));
    matches!(read, Ok(Ok(_))) && crate::device::RockboxConfig::parse(&s).get("tagcache_autoupdate") == Some("on")
}

/// The song already on the iPod for `dev`: the same name, in any format
/// (the computer may have put a smaller copy there).
fn existing(disk: &mut Disk, dev: &str) -> Res<Option<String>> {
    let (dir, name) = split(dev);
    let stem = fat_key(split_ext(name).0);
    let Some(items) = disk.list(dir)? else { return Ok(None) };
    Ok(items.iter().find(|i| !i.dir && is_audio(&i.name) && fat_key(split_ext(&i.name).0) == stem).map(|i| join(dir, &i.name)))
}

/// Copy songs and playlists. Songs are fetched one ahead, so the next one
/// downloads while this one is written.
pub fn run(drive: &dyn Drive, src: &dyn Source, rels: &[String], playlists: &[WantedPlaylist], on: &mut dyn FnMut(Progress)) -> Report {
    let mut report = Report::default();
    let mut disk = Disk::new(drive);
    if !disk.alive() {
        report.stopped = Some(GONE.into());
        return report;
    }

    // Songs asked for, then the playlists', each once.
    let mut seen = std::collections::HashSet::new();
    let wanted: Vec<&String> = rels.iter().chain(playlists.iter().flat_map(|p| &p.rels)).filter(|r| seen.insert(r.to_lowercase())).collect();
    let total = wanted.len();

    // What's there already, and where each song goes.
    let mut pm = PathMap::default();
    let mut on_ipod: HashMap<String, String> = HashMap::new();
    let mut todo: Vec<(&String, String)> = Vec::new();
    for rel in wanted {
        if src.cancelled() {
            report.cancelled = true;
            return report;
        }
        let dev = pm.allocate(rel, None);
        match existing(&mut disk, &dev) {
            Ok(Some(there)) => {
                on_ipod.insert(rel.to_lowercase(), there);
                report.already += 1;
            }
            Ok(None) if !path_len_ok(&dev) => report.failed.push((rel.clone(), "its name is too long for Rockbox".into())),
            Ok(None) => todo.push((rel, dev)),
            Err(e) => {
                report.stopped = Some(if disk.alive() { e } else { GONE.into() });
                return report;
            }
        }
    }

    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<(&String, &String, Res<PathBuf>)>(1);
        let (todo, stop) = (&todo, &stop);
        s.spawn(move || {
            for (rel, dev) in todo {
                if stop.load(std::sync::atomic::Ordering::SeqCst) || src.cancelled() {
                    break;
                }
                let got = src.fetch(rel);
                if let Err(std::sync::mpsc::SendError((rel, _, _))) = tx.send((rel, dev, got)) {
                    src.done(rel);
                    break;
                }
            }
        });
        for (rel, dev, got) in rx.iter() {
            let done = report.copied + report.already + report.failed.len();
            let current = split(rel).1.to_string();
            on(Progress { done, total, current: current.clone(), bytes: report.bytes });
            let r = got.and_then(|path| copy_song(&mut disk, src, rel, dev, &path, &mut |n| {
                report.bytes += n;
                on(Progress { done, total, current: current.clone(), bytes: report.bytes });
                !src.cancelled()
            }));
            src.done(rel);
            match r {
                Ok(Some(there)) => {
                    on_ipod.insert(rel.to_lowercase(), there);
                    report.copied += 1;
                }
                Ok(None) => report.cancelled = true,
                // A download given up on, not a song that failed.
                Err(_) if src.cancelled() => report.cancelled = true,
                Err(e) => {
                    if !disk.alive() {
                        report.stopped = Some(GONE.into());
                    } else if e == FULL {
                        report.stopped = Some(FULL.into());
                    } else {
                        report.failed.push((rel.clone(), e));
                    }
                }
            }
            if report.cancelled || report.stopped.is_some() {
                break;
            }
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        drop(rx); // a waiting download stops here
    });
    if src.cancelled() {
        report.cancelled = true;
    }
    if report.cancelled || report.stopped.as_deref() == Some(GONE) {
        return report;
    }

    for p in playlists {
        match add_playlist(&mut disk, p, &on_ipod) {
            Ok(true) => report.playlists += 1,
            Ok(false) => {}
            Err(e) => report.failed.push((format!("Playlist \"{}\"", p.name), e)),
        }
    }
    if !disk.alive() {
        report.stopped = Some(GONE.into());
    }
    report
}

/// `None` when cancelled part-way.
fn copy_song(disk: &mut Disk, src: &dyn Source, rel: &str, dev: &str, path: &std::path::Path, on: &mut dyn FnMut(u64) -> bool) -> Res<Option<String>> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    if len == 0 {
        return Err("the file is empty".into());
    }
    if len > FAT32_MAX_FILE {
        return Err("it's over 4 GB, more than the iPod's disk can hold in one file".into());
    }
    if disk.d.free_bytes().is_some_and(|free| free < len + SPACE_MARGIN) {
        return Err(FULL.into());
    }
    let (dir, name) = split(dev);
    let dir = disk.ensure_dir(dir)?;
    if !disk.write(&dir, name, false, &mut f, len, on)? {
        return Ok(None);
    }
    // The album's cover, if its folder has none. The song matters more, so
    // a cover that won't go is let be.
    if matches!(disk.find(&dir, COVER_NAME), Ok(None)) {
        if let Some(jpg) = src.cover(rel) {
            let _ = disk.write(&dir, COVER_NAME, false, &mut jpg.as_slice(), jpg.len() as u64, &mut |_| true);
        }
    }
    Ok(Some(join(&dir, name)))
}

/// Make the playlist, or add the songs it doesn't have yet to its end.
fn add_playlist(disk: &mut Disk, want: &WantedPlaylist, on_ipod: &HashMap<String, String>) -> Res<bool> {
    let songs: Vec<&String> = want.rels.iter().filter_map(|r| on_ipod.get(&r.to_lowercase())).collect();
    if songs.is_empty() {
        return Ok(false);
    }
    let dir = disk.ensure_dir(DEVICE_PLAYLIST_DIR)?;
    let stem = sanitize_component(&want.name);
    let mut old = None;
    for ext in ["m3u8", "m3u"] {
        let name = format!("{stem}.{ext}");
        // Unplugged at the very moment it was being replaced: bring it back.
        if disk.find(&dir, &name)?.is_none() {
            if let Some(i) = disk.find(&dir, &aside(&name))? {
                disk.d.rename(&join(&dir, &i.name), &name)?;
                disk.added(&dir, Item { name: name.clone(), ..i });
            }
        }
        if let Some(i) = disk.find(&dir, &name)? {
            old = Some(i.name);
            break;
        }
    }
    let mut pl = Playlist::default();
    if let Some(name) = &old {
        let mut bytes = Vec::new();
        disk.d.open(&join(&dir, name))?.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        pl = playlist::parse(&playlist::decode(&bytes));
    }
    // The iPod's own way of writing paths, e.g. `/<HDD0>/Music/...`.
    let prefix = pl.entries.iter().find_map(|e| rockbox_volume_prefix(&e.path)).unwrap_or_default();
    let mut have: std::collections::HashSet<String> = pl.entries.iter().map(|e| fat_key(&from_rockbox_abs(&e.path))).collect();
    let before = pl.entries.len();
    for s in songs {
        if have.insert(fat_key(s)) {
            pl.entries.push(Entry { path: format!("{prefix}{}", to_rockbox_abs(s)), duration_secs: None, title: None });
        }
    }
    if pl.entries.len() == before {
        return Ok(false);
    }
    let text = playlist::render(&pl, Style::Rockbox);
    let name = old.clone().unwrap_or_else(|| format!("{stem}.m3u8"));
    disk.write(&dir, &name, old.is_some(), &mut text.as_bytes(), text.len() as u64, &mut |_| true)
}

/// What Android says about what's plugged in.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Seen {
    /// Something like an iPod or a USB drive is on the cable.
    pub usb: bool,
    /// How long it has been there.
    pub usb_secs: u64,
    /// The state of each removable drive ("checking", "mounted", "unmountable").
    pub drives: Vec<String>,
    /// eSync may open it, and it answers.
    pub open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Nothing on the cable.
    Unplugged,
    /// Plugged in; Android is still looking at the disk.
    Checking,
    /// Android has the disk; the person must let eSync open it.
    Allow,
    /// Android looked and couldn't open the disk.
    Unreadable,
    /// Plugged in a good while, and still no disk.
    Stuck,
    Ready,
}

/// Android gives up on its disk check after under a minute; past this, the
/// disk isn't coming.
const GIVE_UP_SECS: u64 = 75;

pub fn phase(s: &Seen) -> Phase {
    let has = |what: &str| s.drives.iter().any(|d| d == what);
    if s.open {
        Phase::Ready
    } else if !s.usb {
        Phase::Unplugged
    } else if has("unmountable") {
        Phase::Unreadable
    } else if has("checking") {
        Phase::Checking
    } else if has("mounted") || has("mounted_ro") {
        Phase::Allow
    } else if s.usb_secs < GIVE_UP_SECS {
        Phase::Checking
    } else {
        Phase::Stuck
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A folder standing in for the iPod.
    struct Folder {
        root: PathBuf,
        free: Option<u64>,
        fail_rename_to: Option<&'static str>,
        /// Unplug after this many new files.
        unplug_after: Cell<Option<usize>>,
    }

    impl Folder {
        fn p(&self, rel: &str) -> PathBuf {
            if self.unplug_after.get() == Some(0) { self.root.join("gone").join(rel) } else { self.root.join(rel) }
        }
    }

    impl Drive for Folder {
        fn list(&self, dir: &str) -> Res<Option<Vec<Item>>> {
            let Ok(rd) = std::fs::read_dir(self.p(dir)) else { return Ok(None) };
            Ok(Some(rd.flatten().map(|e| {
                let m = e.metadata().unwrap();
                Item { name: e.file_name().to_string_lossy().into_owned(), size: m.len(), dir: m.is_dir() }
            }).collect()))
        }
        fn mkdir(&self, parent: &str, name: &str) -> Res<()> {
            std::fs::create_dir(self.p(parent).join(name)).map_err(|e| e.to_string())
        }
        fn create(&self, parent: &str, name: &str) -> Res<std::fs::File> {
            if let Some(n) = self.unplug_after.get() {
                self.unplug_after.set(Some(n.saturating_sub(1)));
            }
            std::fs::File::create_new(self.p(parent).join(name)).map_err(|e| e.to_string())
        }
        fn open(&self, rel: &str) -> Res<std::fs::File> {
            std::fs::File::open(self.p(rel)).map_err(|e| e.to_string())
        }
        fn rename(&self, rel: &str, name: &str) -> Res<()> {
            let to = self.p(split(rel).0).join(name);
            if to.exists() || self.fail_rename_to == Some(name) && rel.ends_with(TMP) {
                return Err("taken".into());
            }
            std::fs::rename(self.p(rel), to).map_err(|e| e.to_string())
        }
        fn delete(&self, rel: &str) -> Res<()> {
            std::fs::remove_file(self.p(rel)).map_err(|e| e.to_string())
        }
        fn free_bytes(&self) -> Option<u64> {
            self.free
        }
    }

    struct Lib {
        root: PathBuf,
        fetched: AtomicUsize,
        cancel_after: usize,
    }

    impl Source for Lib {
        fn fetch(&self, rel: &str) -> Res<PathBuf> {
            self.fetched.fetch_add(1, Ordering::SeqCst);
            Ok(self.root.join(rel))
        }
        fn cover(&self, _: &str) -> Option<Vec<u8>> {
            Some(b"jpg".to_vec())
        }
        fn cancelled(&self) -> bool {
            self.fetched.load(Ordering::SeqCst) >= self.cancel_after
        }
    }

    struct Fx {
        _t: tempfile::TempDir,
        ipod: Folder,
        lib: Lib,
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn fx(songs: &[&str]) -> Fx {
        let t = tempfile::tempdir().unwrap();
        let (ipod, lib) = (t.path().join("ipod"), t.path().join("lib"));
        put(&ipod.join(".rockbox/rockbox-info.txt"), "Target: ipod6g\nVersion: 4\n");
        for s in songs {
            put(&lib.join(s), &format!("audio of {s}"));
        }
        Fx {
            _t: t,
            ipod: Folder { root: ipod, free: None, fail_rename_to: None, unplug_after: Cell::new(None) },
            lib: Lib { root: lib, fetched: AtomicUsize::new(0), cancel_after: usize::MAX },
        }
    }

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    fn go(f: &Fx, rels: &[&str], pls: &[WantedPlaylist]) -> Report {
        run(&f.ipod, &f.lib, &v(rels), pls, &mut |_| {})
    }

    fn leftovers(root: &Path) -> usize {
        walkdir::WalkDir::new(root).into_iter().flatten().filter(|e| e.file_name().to_string_lossy().ends_with("rbsync-tmp") || e.file_name().to_string_lossy().ends_with("esync-old")).count()
    }

    #[test]
    fn copies_songs_with_covers_then_skips_them() {
        let f = fx(&["A/B/1.flac", "A/B/2.flac", "C/AC?DC.mp3"]);
        assert_eq!(rockbox_target(&f.ipod).as_deref(), Some("ipod6g"));
        let r = go(&f, &["A/B/1.flac", "A/B/2.flac", "C/AC?DC.mp3", "a/b/1.FLAC"], &[]);
        assert_eq!((r.copied, r.already, r.failed.len()), (3, 0, 0), "{r:?}");
        let m = f.ipod.root.join("Music");
        assert_eq!(std::fs::read_to_string(m.join("A/B/1.flac")).unwrap(), "audio of A/B/1.flac");
        assert!(m.join("C/AC_DC.mp3").is_file());
        assert!(m.join("A/B/cover.jpg").is_file());
        assert_eq!(leftovers(&f.ipod.root), 0);
        let r = go(&f, &["A/B/1.flac", "C/AC?DC.mp3"], &[]);
        assert_eq!((r.copied, r.already), (0, 2));
    }

    #[test]
    fn never_replaces_what_the_computer_put_there() {
        let f = fx(&["A/B/1.flac", "A/B/2.flac"]);
        // A smaller copy, other capitals, and a cover of its own.
        put(&f.ipod.root.join("Music/a/b/1.mp3"), "small");
        put(&f.ipod.root.join("Music/a/b/cover.jpg"), "mine");
        // The stand-in disk tells capitals apart, so only the listing helps.
        let r = go(&f, &["A/B/1.flac", "A/B/2.flac"], &[]);
        if cfg!(windows) {
            assert_eq!((r.copied, r.already), (1, 1));
        }
        assert_eq!(std::fs::read_to_string(f.ipod.root.join("Music/a/b/1.mp3")).unwrap(), "small");
        assert_eq!(std::fs::read_to_string(f.ipod.root.join("Music/a/b/cover.jpg")).unwrap(), "mine");

        let f = fx(&["A/B/1.flac"]);
        put(&f.ipod.root.join("Music/A/B/1.mp3"), "small");
        let r = go(&f, &["A/B/1.flac"], &[]);
        assert_eq!((r.copied, r.already), (0, 1));
    }

    #[test]
    fn playlists_only_grow() {
        let f = fx(&["A/1.flac", "A/2.flac"]);
        let p = f.ipod.root.join("Playlists/Road.m3u8");
        put(&p, "/<HDD0>/Music/Z/own.mp3\n/<HDD0>/Music/A/1.flac\n");
        let want = [WantedPlaylist { name: "Road".into(), rels: v(&["A/2.flac", "A/1.flac"]) }, WantedPlaylist { name: "New/One".into(), rels: v(&["A/1.flac"]) }];
        let r = go(&f, &[], &want);
        assert_eq!((r.copied, r.playlists), (2, 2), "{r:?}");
        let lines = |p: &Path| playlist::read(p).unwrap().entries.into_iter().map(|e| e.path).collect::<Vec<_>>();
        assert_eq!(lines(&p), ["/<HDD0>/Music/Z/own.mp3", "/<HDD0>/Music/A/1.flac", "/<HDD0>/Music/A/2.flac"]);
        assert_eq!(lines(&f.ipod.root.join("Playlists/New_One.m3u8")), ["/Music/A/1.flac"]);
        // Nothing new: left alone.
        assert_eq!(go(&f, &[], &want).playlists, 0);
        assert_eq!(leftovers(&f.ipod.root), 0);
    }

    #[test]
    fn a_playlist_set_aside_when_unplugged_comes_back() {
        let f = fx(&["A/B/01 - One.mp3"]);
        put(&f.ipod.root.join("Playlists/Road.m3u8.esync-old"), "/Music/Old/own.mp3\n");
        let want = WantedPlaylist { name: "Road".into(), rels: v(&["A/B/01 - One.mp3"]) };
        assert_eq!(go(&f, &[], &[want]).playlists, 1);
        let text = std::fs::read_to_string(f.ipod.root.join("Playlists/Road.m3u8")).unwrap();
        assert!(text.contains("/Music/Old/own.mp3") && text.contains("01 - One.mp3"), "{text}");
        assert_eq!(leftovers(&f.ipod.root), 0);
    }

    #[test]
    fn a_failed_playlist_write_keeps_the_old_one() {
        let mut f = fx(&["A/1.flac"]);
        let p = f.ipod.root.join("Playlists/Road.m3u8");
        put(&p, "/Music/Z/own.mp3\n");
        f.ipod.fail_rename_to = Some("Road.m3u8");
        let r = go(&f, &[], &[WantedPlaylist { name: "Road".into(), rels: v(&["A/1.flac"]) }]);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "/Music/Z/own.mp3\n");
        assert_eq!(leftovers(&f.ipod.root), 0);
    }

    #[test]
    fn stops_when_full_unplugged_or_cancelled() {
        let songs = ["A/1.mp3", "A/2.mp3", "A/3.mp3", "A/4.mp3", "A/5.mp3", "A/6.mp3"];
        let mut f = fx(&songs);
        f.ipod.free = Some(SPACE_MARGIN);
        assert_eq!(go(&f, &songs, &[]).stopped.as_deref(), Some(FULL));

        let f = fx(&songs);
        f.ipod.unplug_after.set(Some(3));
        let r = go(&f, &songs, &[WantedPlaylist { name: "P".into(), rels: v(&songs) }]);
        assert_eq!(r.stopped.as_deref(), Some(GONE));
        assert!(r.copied < songs.len() && r.playlists == 0, "{r:?}");

        let mut f = fx(&songs);
        f.lib.cancel_after = 3;
        let r = go(&f, &songs, &[]);
        assert!(r.cancelled && r.copied < songs.len(), "{r:?}");
        assert_eq!(leftovers(&f.ipod.root), 0);
    }

    #[test]
    fn a_missing_song_doesnt_stop_the_rest() {
        let f = fx(&["A/1.mp3", "A/3.mp3"]);
        let r = go(&f, &["A/1.mp3", "A/2.mp3", "A/3.mp3"], &[]);
        assert_eq!((r.copied, r.failed.len(), r.stopped), (2, 1, None));
    }

    /// The computer's next sync recognises what the phone copied.
    #[test]
    fn the_computers_sync_adopts_phone_copies() {
        use crate::plan::{build, Action, PlanOptions};
        use crate::scan::{is_syncable, scan};
        let f = fx(&["A/B/1.flac", "C/AC?DC.mp3"]);
        go(&f, &["A/B/1.flac", "C/AC?DC.mp3"], &[]);
        let lib = scan(&f.lib.root, is_syncable).unwrap();
        let mut dev = scan(&f.ipod.root.join("Music"), is_syncable).unwrap();
        for d in &mut dev {
            d.rel = format!("Music/{}", d.rel);
        }
        let plan = build(&lib, &dev, &[], &PlanOptions::default());
        assert_eq!(plan.actions.len(), 2);
        assert!(plan.actions.iter().all(|a| matches!(a, Action::Adopt { .. })), "{:?}", plan.actions);
    }

    #[test]
    fn phases() {
        let s = |usb, secs, drives: &[&str], open| phase(&Seen { usb, usb_secs: secs, drives: v(drives), open });
        assert_eq!(s(false, 0, &[], false), Phase::Unplugged);
        // A memory card in the phone isn't the iPod.
        assert_eq!(s(false, 0, &["mounted"], false), Phase::Unplugged);
        assert_eq!(s(true, 5, &[], false), Phase::Checking);
        assert_eq!(s(true, 200, &["checking"], false), Phase::Checking);
        assert_eq!(s(true, 200, &[], false), Phase::Stuck);
        assert_eq!(s(true, 20, &["unmountable"], false), Phase::Unreadable);
        assert_eq!(s(true, 20, &["mounted"], false), Phase::Allow);
        assert_eq!(s(true, 20, &["mounted"], true), Phase::Ready);
    }
}

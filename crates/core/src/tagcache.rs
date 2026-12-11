//! Rockbox database (tagcache) reader and in-place stats writer.
//!
//! Rockbox keeps its music database in `.rockbox/database_*.tcd`. The master
//! file `database_idx.tcd` is a 24-byte header followed by one fixed-size
//! entry per track: 23 little-endian `i32` slots (one per tag) and a flag
//! word. Numeric tags such as play count and rating are stored in the slot
//! itself; string tags hold an offset into `database_<tag>.tcd`, where each
//! string is `{len: i32, idx_id: i32, bytes[len]}` (NUL-terminated).
//!
//! The play counts, ratings and play times live only here (Rockbox calls them
//! "runtime data"), so throwing the files away to force a rebuild wipes them.
//! This module reads them before a rebuild and writes them back afterwards.
//! Layout taken from `apps/tagcache.c` in the Rockbox source.

use crate::pathmap::from_rockbox_abs;
use crate::{Error, Result};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const MAGIC: i32 = 0x5443_4810;
pub const TAG_COUNT: usize = 23;
const MASTER_HEADER: u64 = 24;
const ENTRY_SIZE: u64 = (TAG_COUNT as u64 + 1) * 4;

pub const TAG_FILENAME: usize = 4;
pub const TAG_PLAYCOUNT: usize = 15;
pub const TAG_RATING: usize = 16;
pub const TAG_PLAYTIME: usize = 17;
pub const TAG_LASTPLAYED: usize = 18;
pub const TAG_COMMITID: usize = 19;
pub const TAG_LASTELAPSED: usize = 21;
pub const TAG_LASTOFFSET: usize = 22;

pub const FLAG_DELETED: i32 = 0x0001;
pub const FLAG_DIRCACHE: i32 = 0x0002;
pub const FLAG_DIRTYNUM: i32 = 0x0004;

/// Names Rockbox uses for each tag slot (changelog keys).
pub const TAG_NAMES: [&str; TAG_COUNT] = [
    "artist", "album", "genre", "title", "filename", "composer", "comment", "albumartist", "grouping", "year",
    "discnumber", "tracknumber", "canonicalartist", "bitrate", "length", "playcount", "rating", "playtime",
    "lastplayed", "commitid", "mtime", "lastelapsed", "lastoffset",
];

/// The runtime statistics Rockbox keeps per track.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub playcount: i32,
    /// 0..=10.
    pub rating: i32,
    /// Total milliseconds played.
    pub playtime: i32,
    /// Rockbox play serial (a counter, not a date): higher = played later.
    pub lastplayed: i32,
}

impl Stats {
    pub fn is_empty(&self) -> bool {
        *self == Stats::default()
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    /// Index in the master file.
    pub idx: u32,
    /// Path as Rockbox stores it, e.g. `/<HDD0>/Music/A/b.flac`.
    pub path: String,
    pub stats: Stats,
    pub flag: i32,
}

impl Entry {
    /// Device-relative path (`Music/A/b.flac`).
    pub fn dev_rel(&self) -> String {
        from_rockbox_abs(&self.path)
    }
    pub fn dirty(&self) -> bool {
        self.flag & FLAG_DIRTYNUM != 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct Database {
    pub serial: i32,
    pub commitid: i32,
    pub entries: Vec<Entry>,
}

fn master_path(root: &Path) -> PathBuf {
    root.join(".rockbox").join("database_idx.tcd")
}

fn i32_at(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes(b[off..off + 4].try_into().expect("4 bytes"))
}

/// Read the database, or `Ok(None)` if it doesn't exist (yet).
pub fn read(root: &Path) -> Result<Option<Database>> {
    let mp = master_path(root);
    if !mp.exists() {
        return Ok(None);
    }
    let master = std::fs::read(&mp)?;
    let names_path = root.join(".rockbox").join(format!("database_{TAG_FILENAME}.tcd"));
    if !names_path.exists() {
        return Ok(None);
    }
    let names = std::fs::read(names_path)?;
    parse(&master, &names).map(Some)
}

pub fn parse(master: &[u8], names: &[u8]) -> Result<Database> {
    if master.len() < MASTER_HEADER as usize || i32_at(master, 0) != MAGIC {
        return Err(Error::Other("the iPod's database is from a Rockbox version this app doesn't know".into()));
    }
    if names.len() < 12 || i32_at(names, 0) != MAGIC {
        return Err(Error::Other("the iPod's database file list is damaged or from another Rockbox version".into()));
    }
    let count = i32_at(master, 8).max(0) as usize;
    let mut db = Database { serial: i32_at(master, 12), commitid: i32_at(master, 16), entries: Vec::with_capacity(count) };
    for i in 0..count {
        let base = MASTER_HEADER as usize + i * ENTRY_SIZE as usize;
        if base + ENTRY_SIZE as usize > master.len() {
            break;
        }
        let slot = |t: usize| i32_at(master, base + t * 4);
        let flag = slot(TAG_COUNT);
        if flag & (FLAG_DELETED | FLAG_DIRCACHE) != 0 {
            continue;
        }
        let off = slot(TAG_FILENAME);
        if off < 12 || off as usize + 8 > names.len() {
            continue;
        }
        let off = off as usize;
        let len = i32_at(names, off).max(0) as usize;
        let start = off + 8;
        let Some(raw) = names.get(start..start + len) else { continue };
        let raw = raw.split(|&b| b == 0).next().unwrap_or(raw);
        db.entries.push(Entry {
            idx: i as u32,
            path: String::from_utf8_lossy(raw).into_owned(),
            stats: Stats { playcount: slot(TAG_PLAYCOUNT), rating: slot(TAG_RATING), playtime: slot(TAG_PLAYTIME), lastplayed: slot(TAG_LASTPLAYED) },
            flag,
        });
    }
    Ok(db)
}

/// Changes to apply in one pass.
#[derive(Debug, Clone, Default)]
pub struct Patch {
    pub idx: u32,
    pub stats: Stats,
}

/// Write stats into the master file in place, marking each entry as having
/// runtime data (so Rockbox keeps it), and keep the play serial ahead of
/// every restored `lastplayed`. A copy of the old file is kept in
/// `.rockbox/rbsync-backup/` first. Returns how many entries were written.
pub fn write_stats(root: &Path, patches: &[Patch]) -> Result<usize> {
    if patches.is_empty() {
        return Ok(0);
    }
    let mp = master_path(root);
    backup_master(root)?;

    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&mp)?;
    let mut hdr = [0u8; MASTER_HEADER as usize];
    f.read_exact(&mut hdr)?;
    if i32_at(&hdr, 0) != MAGIC {
        return Err(Error::Other("the iPod's database is from a Rockbox version this app doesn't know".into()));
    }
    let count = i32_at(&hdr, 8).max(0) as u32;
    let mut serial = i32_at(&hdr, 12);
    let mut written = 0;
    for p in patches {
        if p.idx >= count {
            continue;
        }
        let base = MASTER_HEADER + p.idx as u64 * ENTRY_SIZE;
        let mut e = [0u8; ENTRY_SIZE as usize];
        f.seek(SeekFrom::Start(base))?;
        f.read_exact(&mut e)?;
        let set = |e: &mut [u8], t: usize, v: i32| e[t * 4..t * 4 + 4].copy_from_slice(&v.to_le_bytes());
        set(&mut e, TAG_PLAYCOUNT, p.stats.playcount);
        set(&mut e, TAG_RATING, p.stats.rating.clamp(0, 10));
        set(&mut e, TAG_PLAYTIME, p.stats.playtime);
        set(&mut e, TAG_LASTPLAYED, p.stats.lastplayed);
        let flag = i32_at(&e, TAG_COUNT * 4) | FLAG_DIRTYNUM;
        set(&mut e, TAG_COUNT, flag);
        f.seek(SeekFrom::Start(base))?;
        f.write_all(&e)?;
        serial = serial.max(p.stats.lastplayed.saturating_add(1));
        written += 1;
    }
    f.seek(SeekFrom::Start(12))?;
    f.write_all(&serial.to_le_bytes())?;
    f.sync_all()?;
    Ok(written)
}

/// Rockbox's `crc_32` (MSB-first, polynomial 0x04C11DB7, no final XOR),
/// started from 0xFFFFFFFF as `delete_entry` does.
pub fn rockbox_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= (b as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04C1_1DB7 } else { crc << 1 };
        }
    }
    crc
}

/// Tags Rockbox stores as numbers in the master index (`TAGCACHE_NUMERIC_TAGS`);
/// every other tag is an offset into `database_<tag>.tcd`.
fn is_numeric_tag(tag: usize) -> bool {
    matches!(tag, 9 | 10 | 11 | 13..=22)
}

/// Remove tracks from the database the way Rockbox's own `delete_entry`
/// does, so the database stays usable without a rebuild:
///
/// - the entry is flagged deleted, so browsing and Shuffle Radio skip it;
/// - each string tag's offset is replaced by a CRC of the string, so when
///   Rockbox's update finds the same song under a new path (a move or a
///   format change) it brings back its play count, rating and play time;
/// - strings no other track uses (always the file name) are blanked, so the
///   path can be added again later.
///
/// `dev_rels` are device-relative paths (`Music/A/1.flac`), matched without
/// regard to case. Returns how many entries were removed.
pub fn mark_deleted(root: &Path, dev_rels: &[String]) -> Result<usize> {
    if dev_rels.is_empty() {
        return Ok(0);
    }
    let Some(db) = read(root)? else { return Ok(0) };
    let wanted: std::collections::HashSet<String> = dev_rels.iter().map(|p| crate::fatname::fat_key(p)).collect();
    let targets: Vec<u32> = db.entries.iter().filter(|e| wanted.contains(&crate::fatname::fat_key(&e.dev_rel()))).map(|e| e.idx).collect();
    if targets.is_empty() {
        return Ok(0);
    }
    backup_master(root)?;
    let mp = master_path(root);
    let mut master = std::fs::read(&mp)?;
    let count = i32_at(&master, 8).max(0) as usize;
    let entry_at = |i: usize| MASTER_HEADER as usize + i * ENTRY_SIZE as usize;
    let slot = |m: &[u8], i: usize, t: usize| i32_at(m, entry_at(i) + t * 4);
    let target_set: std::collections::HashSet<u32> = targets.iter().copied().collect();

    // Offsets still used by tracks that stay, per string tag.
    let mut in_use: Vec<std::collections::HashSet<i32>> = vec![Default::default(); TAG_COUNT];
    for i in 0..count {
        if entry_at(i) + ENTRY_SIZE as usize > master.len() || target_set.contains(&(i as u32)) || slot(&master, i, TAG_COUNT) & FLAG_DELETED != 0 {
            continue;
        }
        for (t, used) in in_use.iter_mut().enumerate() {
            if !is_numeric_tag(t) {
                used.insert(slot(&master, i, t));
            }
        }
    }

    for t in (0..TAG_COUNT).filter(|&t| !is_numeric_tag(t)) {
        let tp = root.join(".rockbox").join(format!("database_{t}.tcd"));
        let Ok(mut tags) = std::fs::read(&tp) else { continue };
        let mut blanked = false;
        for &idx in &targets {
            let i = idx as usize;
            let off = slot(&master, i, t);
            if off < 12 || off as usize + 8 > tags.len() {
                continue;
            }
            let start = off as usize + 8;
            let len = i32_at(&tags, off as usize).max(0) as usize;
            let Some(data) = tags.get(start..(start + len).min(tags.len())) else { continue };
            let text = data.split(|&b| b == 0).next().unwrap_or(data);
            let crc = rockbox_crc32(text) as i32;
            master[entry_at(i) + t * 4..entry_at(i) + t * 4 + 4].copy_from_slice(&crc.to_le_bytes());
            if !in_use[t].contains(&off) && len > 0 {
                tags[start] = 0;
                blanked = true;
            }
        }
        if blanked {
            std::fs::write(&tp, &tags)?;
        }
    }
    for &idx in &targets {
        let at = entry_at(idx as usize) + TAG_COUNT * 4;
        let flag = i32_at(&master, at) | FLAG_DELETED;
        master[at..at + 4].copy_from_slice(&flag.to_le_bytes());
    }
    let mut f = std::fs::OpenOptions::new().write(true).open(&mp)?;
    f.write_all(&master)?;
    f.sync_all()?;
    Ok(targets.len())
}

/// Keep a copy of the master index in `.rockbox/rbsync-backup/` (the last 3).
fn backup_master(root: &Path) -> Result<()> {
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let backup = root.join(".rockbox").join("rbsync-backup").join(format!("database_idx-{ts}.tcd"));
    std::fs::create_dir_all(backup.parent().expect("has parent"))?;
    std::fs::copy(master_path(root), &backup)?;
    prune_backups(&backup, 3);
    Ok(())
}

fn prune_backups(latest: &Path, keep: usize) {
    let Some(dir) = latest.parent() else { return };
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut old: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("database_idx-") && n.ends_with(".tcd")))
        .collect();
    old.sort();
    let n = old.len().saturating_sub(keep);
    for p in old.into_iter().take(n) {
        let _ = std::fs::remove_file(p);
    }
}

fn quote(v: &str) -> String {
    let mut s = String::with_capacity(v.len() + 2);
    s.push('"');
    for c in v.chars() {
        match c {
            '"' | '\\' => {
                s.push('\\');
                s.push(c);
            }
            '\n' => s.push_str("\\n"),
            _ => s.push(c),
        }
    }
    s.push('"');
    s
}

/// Render Rockbox's own backup format (`database_changelog.txt`, what
/// "Export Modifications" writes and "Import Modifications" reads).
pub fn render_changelog(entries: &[(String, Stats)]) -> String {
    let mut out = String::from("## Changelog version 1\n");
    for (path, s) in entries {
        if s.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "filename={} playcount={} rating={} playtime={} lastplayed={} ",
            quote(path),
            quote(&s.playcount.to_string()),
            quote(&s.rating.to_string()),
            quote(&s.playtime.to_string()),
            quote(&s.lastplayed.to_string()),
        ));
        out.push('\n');
    }
    out
}

/// Write `database_changelog.txt` so the stats can also be brought back from
/// the iPod itself (Database > Import Modifications).
pub fn write_changelog(root: &Path, entries: &[(String, Stats)]) -> Result<()> {
    let p = root.join(".rockbox").join("database_changelog.txt");
    std::fs::write(p, render_changelog(entries))?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod testdb {
    use super::*;

    /// Build a minimal database with the given (path, stats, flag) rows.
    pub fn build(rows: &[(&str, Stats, i32)], serial: i32) -> (Vec<u8>, Vec<u8>) {
        let mut names = Vec::new();
        names.extend(MAGIC.to_le_bytes());
        names.extend(0i32.to_le_bytes());
        names.extend((rows.len() as i32).to_le_bytes());
        let mut master = Vec::new();
        master.extend(MAGIC.to_le_bytes());
        master.extend(0i32.to_le_bytes());
        master.extend((rows.len() as i32).to_le_bytes());
        master.extend(serial.to_le_bytes());
        master.extend(1i32.to_le_bytes());
        master.extend(0i32.to_le_bytes());
        for (i, (path, s, flag)) in rows.iter().enumerate() {
            let off = names.len() as i32;
            let mut data = path.as_bytes().to_vec();
            data.push(0);
            while data.len() % 4 != 0 {
                data.push(b'X');
            }
            names.extend((data.len() as i32).to_le_bytes());
            names.extend((i as i32).to_le_bytes());
            names.extend(data);
            let mut slots = [0i32; TAG_COUNT + 1];
            slots[TAG_FILENAME] = off;
            slots[TAG_PLAYCOUNT] = s.playcount;
            slots[TAG_RATING] = s.rating;
            slots[TAG_PLAYTIME] = s.playtime;
            slots[TAG_LASTPLAYED] = s.lastplayed;
            slots[TAG_COUNT] = *flag;
            for v in slots {
                master.extend(v.to_le_bytes());
            }
        }
        (master, names)
    }

    pub fn install(root: &Path, rows: &[(&str, Stats, i32)], serial: i32) {
        let (m, n) = build(rows, serial);
        std::fs::create_dir_all(root.join(".rockbox")).unwrap();
        std::fs::write(root.join(".rockbox/database_idx.tcd"), m).unwrap();
        std::fs::write(root.join(".rockbox/database_4.tcd"), n).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::testdb::*;
    use super::*;

    #[test]
    fn reads_and_writes_stats() {
        let d = tempfile::tempdir().unwrap();
        let s = Stats { playcount: 3, rating: 8, playtime: 1000, lastplayed: 41 };
        install(d.path(), &[("/<HDD0>/Music/A/1.flac", s, FLAG_DIRTYNUM), ("/<HDD0>/Music/B/2.flac", Stats::default(), 0), ("/gone.flac", s, FLAG_DELETED)], 42);
        let db = read(d.path()).unwrap().unwrap();
        assert_eq!(db.serial, 42);
        assert_eq!(db.entries.len(), 2);
        assert_eq!(db.entries[0].dev_rel(), "Music/A/1.flac");
        assert_eq!(db.entries[0].stats, s);
        assert!(!db.entries[1].dirty());

        let new = Stats { playcount: 7, rating: 10, playtime: 5, lastplayed: 99 };
        assert_eq!(write_stats(d.path(), &[Patch { idx: 1, stats: new }]).unwrap(), 1);
        let db = read(d.path()).unwrap().unwrap();
        assert_eq!(db.entries[1].stats, new);
        assert!(db.entries[1].dirty());
        assert_eq!(db.entries[0].stats, s, "other entries untouched");
        assert_eq!(db.serial, 100, "serial stays ahead of restored plays");
    }

    #[test]
    fn crc_matches_rockbox() {
        // CRC-32/MPEG-2 check value: the same algorithm as Rockbox's crc_32.
        assert_eq!(rockbox_crc32(b"123456789"), 0x0376_E6E7);
    }

    /// A string tag file with the given strings; returns (file, offsets).
    fn tag_file(strings: &[&str]) -> (Vec<u8>, Vec<i32>) {
        let mut f = Vec::new();
        f.extend(MAGIC.to_le_bytes());
        f.extend(0i32.to_le_bytes());
        f.extend((strings.len() as i32).to_le_bytes());
        let mut offs = Vec::new();
        for (i, s) in strings.iter().enumerate() {
            offs.push(f.len() as i32);
            let mut data = s.as_bytes().to_vec();
            data.push(0);
            f.extend((data.len() as i32).to_le_bytes());
            f.extend((i as i32).to_le_bytes());
            f.extend(data);
        }
        (f, offs)
    }

    #[test]
    fn deletes_like_rockbox() {
        let d = tempfile::tempdir().unwrap();
        let s = Stats { playcount: 3, rating: 8, playtime: 1000, lastplayed: 41 };
        install(d.path(), &[("/<HDD0>/Music/A/1.flac", s, FLAG_DIRTYNUM), ("/<HDD0>/Music/A/2.flac", s, 0), ("/<HDD0>/Music/B/3.flac", s, 0)], 42);
        // Artists: tracks 1 and 2 share "Band", track 3 is "Solo".
        let (artists, offs) = tag_file(&["Band", "Solo"]);
        std::fs::write(d.path().join(".rockbox/database_0.tcd"), &artists).unwrap();
        let mp = d.path().join(".rockbox/database_idx.tcd");
        let mut m = std::fs::read(&mp).unwrap();
        for (i, off) in [offs[0], offs[0], offs[1]].iter().enumerate() {
            let at = MASTER_HEADER as usize + i * ENTRY_SIZE as usize;
            m[at..at + 4].copy_from_slice(&off.to_le_bytes());
        }
        std::fs::write(&mp, &m).unwrap();
        let name_offs: Vec<usize> = (0..3).map(|i| i32_at(&m, MASTER_HEADER as usize + i * ENTRY_SIZE as usize + TAG_FILENAME * 4) as usize).collect();

        // Paths match regardless of case; unknown paths are ignored.
        let n = mark_deleted(d.path(), &["music/a/1.FLAC".into(), "Music/B/3.flac".into(), "Music/none.flac".into()]).unwrap();
        assert_eq!(n, 2);
        let db = read(d.path()).unwrap().unwrap();
        assert_eq!(db.entries.iter().map(|e| e.dev_rel()).collect::<Vec<_>>(), ["Music/A/2.flac"]);

        let m = std::fs::read(&mp).unwrap();
        let slot = |i: usize, t: usize| i32_at(&m, MASTER_HEADER as usize + i * ENTRY_SIZE as usize + t * 4);
        // Deleted entries keep their stats and carry CRCs for Rockbox to match on.
        assert_eq!(slot(0, TAG_COUNT), FLAG_DIRTYNUM | FLAG_DELETED);
        assert_eq!(slot(0, TAG_PLAYCOUNT), 3);
        assert_eq!(slot(0, 0), rockbox_crc32(b"Band") as i32);
        assert_eq!(slot(0, TAG_FILENAME), rockbox_crc32(b"/<HDD0>/Music/A/1.flac") as i32);
        assert_eq!(slot(1, 0), offs[0], "the kept track still points at its artist");
        // "Band" is still used by track 2; "Solo" and the file names are blanked.
        let artists = std::fs::read(d.path().join(".rockbox/database_0.tcd")).unwrap();
        assert_eq!(artists[offs[0] as usize + 8], b'B');
        assert_eq!(artists[offs[1] as usize + 8], 0);
        let names = std::fs::read(d.path().join(".rockbox/database_4.tcd")).unwrap();
        assert_eq!([names[name_offs[0] + 8], names[name_offs[1] + 8], names[name_offs[2] + 8]], [0, b'/', 0]);
        // Nothing left to do the second time.
        assert_eq!(mark_deleted(d.path(), &["Music/A/1.flac".into()]).unwrap(), 0);
    }

    #[test]
    fn missing_database_is_none() {
        let d = tempfile::tempdir().unwrap();
        assert!(read(d.path()).unwrap().is_none());
    }

    #[test]
    fn changelog_matches_rockbox_format() {
        let s = Stats { playcount: 2, rating: 6, playtime: 10, lastplayed: 5 };
        let t = render_changelog(&[("/Music/a \"b\".flac".into(), s), ("/x.flac".into(), Stats::default())]);
        assert_eq!(t, "## Changelog version 1\nfilename=\"/Music/a \\\"b\\\".flac\" playcount=\"2\" rating=\"6\" playtime=\"10\" lastplayed=\"5\" \n");
    }
}

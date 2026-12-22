//! Winamp Media Library database (NDE) — just enough to read and write star
//! ratings.
//!
//! The library lives in `%APPDATA%\Winamp\Plugins\ml\main.dat` with an index
//! in `main.idx`. `main.idx` starts with `NDEINDEX`, a record count, the id
//! of the first index (255, the primary one) and then `(offset, id)` pairs,
//! one per record. Each record in `main.dat` is a linked list of fields:
//!
//! ```text
//! u8 column id, u8 type, u32 size, u32 next field offset, u32 prev offset, data[size]
//! ```
//!
//! Record 0 defines the columns (`type, unique, name_len, name`), record 1
//! the indexes, and every record after that is a song. Strings are a `u16`
//! byte length followed by UTF-16LE with a BOM. Ratings are a 4-byte integer
//! 0–5 in the `rating` column, and songs never rated have no rating field.
//! A redirector field (type 2) points at where the real field moved to.
//!
//! Winamp keeps the database open and rewrites it when it exits, so only
//! write while it is closed.

use crate::{Error, Result};
use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const FIELD_HEADER: usize = 14;
const T_COLUMN: u8 = 0;
const T_REDIRECTOR: u8 = 2;
const T_STRING: u8 = 3;
const T_INTEGER: u8 = 4;
const T_DATETIME: u8 = 10;
const T_FILENAME: u8 = 12;

#[derive(Debug, Clone)]
pub struct Song {
    pub filename: String,
    /// 0–5, 0 = not rated.
    pub rating: u8,
    /// Unix time of Winamp's last update to this entry, if any.
    pub lastupd: Option<i64>,
    /// Times Winamp played it.
    pub playcount: u32,
    /// Unix time Winamp last played it.
    pub lastplay: Option<i64>,
    /// Offset of the record's first field.
    record: u32,
    /// Where the rating's 4 data bytes are, if the song has a rating field.
    rating_data: Option<u64>,
    /// Same for play count and last-played.
    playcount_data: Option<u64>,
    lastplay_data: Option<u64>,
}

/// A number field of a song that the app can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongField {
    Rating,
    PlayCount,
    LastPlay,
}

#[derive(Debug)]
pub struct Library {
    dat: PathBuf,
    pub songs: Vec<Song>,
    rating_col: u8,
    playcount_col: Option<u8>,
    lastplay_col: Option<(u8, u8)>,
}

pub fn default_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Winamp").join("Plugins").join("ml"))
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes(s.try_into().expect("4 bytes")))
}

struct Field<'a> {
    id: u8,
    ty: u8,
    /// Offset of `data` in the file.
    data_off: usize,
    data: &'a [u8],
    next: u32,
}

/// Field at `off`, following a redirector if there is one. `next` always
/// comes from the field in the chain, not the redirect target.
fn field(d: &[u8], off: usize) -> Option<Field<'_>> {
    let h = d.get(off..off + FIELD_HEADER)?;
    let (id, ty) = (h[0], h[1]);
    let size = u32_at(h, 2)? as usize;
    let next = u32_at(h, 6)?;
    let data = d.get(off + FIELD_HEADER..off + FIELD_HEADER + size)?;
    if ty == T_REDIRECTOR {
        let target = u32_at(data, 0)? as usize;
        let t = d.get(target..target + FIELD_HEADER)?;
        let tsize = u32_at(t, 2)? as usize;
        let tdata = d.get(target + FIELD_HEADER..target + FIELD_HEADER + tsize)?;
        return Some(Field { id, ty: t[1], data_off: target + FIELD_HEADER, data: tdata, next });
    }
    Some(Field { id, ty, data_off: off + FIELD_HEADER, data, next })
}

/// Fields of the record starting at `off` (with a loop guard).
fn fields(d: &[u8], off: u32) -> Vec<(usize, Field<'_>)> {
    let mut out = Vec::new();
    let mut at = off as usize;
    while at != 0 && out.len() < 256 {
        let Some(f) = field(d, at) else { break };
        let next = f.next as usize;
        out.push((at, f));
        if next <= at && next != 0 && out.iter().any(|(o, _)| *o == next) {
            break;
        }
        at = next;
    }
    out
}

fn nde_string(data: &[u8]) -> String {
    if data.len() < 2 {
        return String::new();
    }
    let len = u16::from_le_bytes([data[0], data[1]]) as usize;
    let body = &data[2..(2 + len).min(data.len())];
    if body.starts_with(&[0xFF, 0xFE]) {
        let u: Vec<u16> = body[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8_lossy(body).into_owned()
    }
}

impl Library {
    /// Open `main.dat`/`main.idx` in `ml_dir`. `Ok(None)` if there's no library.
    pub fn open(ml_dir: &Path) -> Result<Option<Self>> {
        let dat = ml_dir.join("main.dat");
        let idx = ml_dir.join("main.idx");
        if !dat.exists() || !idx.exists() {
            return Ok(None);
        }
        let d = std::fs::read(&dat)?;
        let ix = std::fs::read(&idx)?;
        Self::parse(dat, &d, &ix).map(Some)
    }

    fn parse(dat: PathBuf, d: &[u8], ix: &[u8]) -> Result<Self> {
        let bad = || Error::Other("Winamp's library database isn't in a format this app understands".into());
        if !d.starts_with(b"NDETABLE") || !ix.starts_with(b"NDEINDEX") {
            return Err(bad());
        }
        let count = u32_at(ix, 8).ok_or_else(bad)? as usize;
        let offsets: Vec<u32> = (0..count).filter_map(|i| u32_at(ix, 16 + 8 * i)).collect();
        if offsets.len() < 2 {
            return Err(bad());
        }
        // Column definitions.
        let mut cols: HashMap<String, (u8, u8)> = HashMap::new();
        for (_, f) in fields(d, offsets[0]) {
            if f.ty == T_COLUMN && f.data.len() >= 3 {
                let n = f.data[2] as usize;
                if let Some(name) = f.data.get(3..3 + n) {
                    cols.insert(String::from_utf8_lossy(name).to_ascii_lowercase(), (f.id, f.data[0]));
                }
            }
        }
        let col = |n: &str| cols.get(n).copied();
        let (fname_col, _) = col("filename").ok_or_else(bad)?;
        let (rating_col, rating_ty) = col("rating").ok_or_else(bad)?;
        if rating_ty != T_INTEGER {
            return Err(bad());
        }
        let lastupd_col = col("lastupd").map(|c| c.0);
        let playcount_col = col("playcount").filter(|c| c.1 == T_INTEGER).map(|c| c.0);
        let lastplay_def = col("lastplay").filter(|c| c.1 == T_DATETIME || c.1 == T_INTEGER);
        let lastplay_col = lastplay_def.map(|c| c.0);

        let mut songs = Vec::with_capacity(count);
        for &rec in &offsets[2..] {
            let mut song = Song { filename: String::new(), rating: 0, lastupd: None, playcount: 0, lastplay: None, record: rec, rating_data: None, playcount_data: None, lastplay_data: None };
            for (_, f) in fields(d, rec) {
                if f.id == fname_col && (f.ty == T_FILENAME || f.ty == T_STRING) {
                    song.filename = nde_string(f.data);
                } else if f.id == rating_col && f.ty == T_INTEGER && f.data.len() >= 4 {
                    song.rating = u32_at(f.data, 0).unwrap_or(0).min(5) as u8;
                    song.rating_data = Some(f.data_off as u64);
                } else if Some(f.id) == lastupd_col && (f.ty == T_DATETIME || f.ty == T_INTEGER) && f.data.len() >= 4 {
                    song.lastupd = Some(u32_at(f.data, 0).unwrap_or(0) as i64).filter(|&t| t > 0);
                } else if Some(f.id) == playcount_col && f.ty == T_INTEGER && f.data.len() >= 4 {
                    song.playcount = u32_at(f.data, 0).unwrap_or(0);
                    song.playcount_data = Some(f.data_off as u64);
                } else if Some(f.id) == lastplay_col && (f.ty == T_DATETIME || f.ty == T_INTEGER) && f.data.len() >= 4 {
                    song.lastplay = Some(u32_at(f.data, 0).unwrap_or(0) as i64).filter(|&t| t > 0);
                    song.lastplay_data = Some(f.data_off as u64);
                }
            }
            if !song.filename.is_empty() {
                songs.push(song);
            }
        }
        Ok(Self { dat, songs, rating_col, playcount_col, lastplay_col: lastplay_def })
    }

    /// Set ratings (song index into `songs`, 0–5). Keeps a copy of
    /// `main.dat` and `main.idx` in `backup_dir` first. Winamp must be closed.
    pub fn set_ratings(&mut self, changes: &[(usize, u8)], backup_dir: &Path) -> Result<usize> {
        let changes: Vec<(usize, SongField, u32)> = changes.iter().map(|&(i, s)| (i, SongField::Rating, s.min(5) as u32)).collect();
        self.set_fields(&changes, backup_dir)
    }

    /// Set number fields (song index into `songs`, field, value). Keeps a
    /// copy of `main.dat` and `main.idx` in `backup_dir` first. Winamp must
    /// be closed. Returns how many values were written.
    pub fn set_fields(&mut self, changes: &[(usize, SongField, u32)], backup_dir: &Path) -> Result<usize> {
        if changes.is_empty() {
            return Ok(0);
        }
        std::fs::create_dir_all(backup_dir)?;
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let idx = self.dat.with_file_name("main.idx");
        std::fs::copy(&self.dat, backup_dir.join(format!("main-{ts}.dat")))?;
        std::fs::copy(&idx, backup_dir.join(format!("main-{ts}.idx")))?;
        prune(backup_dir, 3);

        let d = std::fs::read(&self.dat)?;
        // Each record's last field, updated as fields are appended.
        let mut last_field: HashMap<u32, u32> = HashMap::new();
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&self.dat)?;
        let mut end = f.seek(SeekFrom::End(0))?;
        let mut done = 0;
        for &(i, field, value) in changes {
            let (col, ty) = match field {
                SongField::Rating => (Some(self.rating_col), T_INTEGER),
                SongField::PlayCount => (self.playcount_col, T_INTEGER),
                SongField::LastPlay => (self.lastplay_col.map(|c| c.0), self.lastplay_col.map_or(T_DATETIME, |c| c.1)),
            };
            let Some(col) = col else { continue };
            let Some(song) = self.songs.get_mut(i) else { continue };
            let slot = match field {
                SongField::Rating => song.rating_data,
                SongField::PlayCount => song.playcount_data,
                SongField::LastPlay => song.lastplay_data,
            };
            let at = if let Some(at) = slot {
                f.seek(SeekFrom::Start(at))?;
                f.write_all(&value.to_le_bytes())?;
                at
            } else if value > 0 {
                // Append the field and link it after the record's last field.
                let last_off = match last_field.get(&song.record) {
                    Some(&o) => o,
                    None => match fields(&d, song.record).last() {
                        Some((o, _)) => *o as u32,
                        None => continue,
                    },
                };
                let new_off = end as u32;
                last_field.insert(song.record, new_off);
                let mut buf = Vec::with_capacity(FIELD_HEADER + 4);
                buf.push(col);
                buf.push(ty);
                buf.extend(4u32.to_le_bytes());
                buf.extend(0u32.to_le_bytes());
                buf.extend(last_off.to_le_bytes());
                buf.extend(value.to_le_bytes());
                f.seek(SeekFrom::Start(end))?;
                f.write_all(&buf)?;
                f.seek(SeekFrom::Start(last_off as u64 + 6))?;
                f.write_all(&new_off.to_le_bytes())?;
                let at = end + FIELD_HEADER as u64;
                end += buf.len() as u64;
                at
            } else {
                continue;
            };
            match field {
                SongField::Rating => {
                    song.rating = value.min(5) as u8;
                    song.rating_data = Some(at);
                }
                SongField::PlayCount => {
                    song.playcount = value;
                    song.playcount_data = Some(at);
                }
                SongField::LastPlay => {
                    song.lastplay = Some(value as i64).filter(|&t| t > 0);
                    song.lastplay_data = Some(at);
                }
            }
            done += 1;
        }
        f.sync_all()?;
        Ok(done)
    }
}

fn prune(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut dats: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "dat") && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("main-")))
        .collect();
    dats.sort();
    let n = dats.len().saturating_sub(keep);
    for p in dats.into_iter().take(n) {
        let _ = std::fs::remove_file(p.with_extension("idx"));
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tiny library: columns, an empty index record, and two songs (one rated).
    pub(crate) fn build() -> (Vec<u8>, Vec<u8>) {
        let mut d = b"NDETABLE".to_vec();
        let mut offsets = Vec::new();
        let push_record = |d: &mut Vec<u8>, fs: Vec<(u8, u8, Vec<u8>)>| -> u32 {
            let start = d.len() as u32;
            let mut prev = 0u32;
            let n = fs.len();
            for (i, (id, ty, data)) in fs.into_iter().enumerate() {
                let off = d.len() as u32;
                let next = if i + 1 == n { 0 } else { off + FIELD_HEADER as u32 + data.len() as u32 };
                d.push(id);
                d.push(ty);
                d.extend((data.len() as u32).to_le_bytes());
                d.extend(next.to_le_bytes());
                d.extend(prev.to_le_bytes());
                d.extend(data);
                prev = off;
            }
            start
        };
        let colf = |id: u8, ty: u8, name: &str| {
            let mut v = vec![ty, 0, name.len() as u8];
            v.extend(name.as_bytes());
            (id, T_COLUMN, v)
        };
        let s = |t: &str| {
            let mut body = vec![0xFF, 0xFE];
            for u in t.encode_utf16() {
                body.extend(u.to_le_bytes());
            }
            let mut v = (body.len() as u16).to_le_bytes().to_vec();
            v.extend(body);
            v
        };
        offsets.push(push_record(&mut d, vec![colf(0, T_FILENAME, "filename"), colf(10, T_DATETIME, "lastupd"), colf(12, T_INTEGER, "rating"), colf(13, T_INTEGER, "playcount"), colf(14, T_DATETIME, "lastplay")]));
        offsets.push(push_record(&mut d, vec![(0, 1, vec![0, 0, 0, 0])]));
        offsets.push(push_record(&mut d, vec![(0, T_FILENAME, s("D:\\Music\\A\\1.flac")), (10, T_DATETIME, 1000u32.to_le_bytes().to_vec()), (12, T_INTEGER, 4u32.to_le_bytes().to_vec()), (13, T_INTEGER, 7u32.to_le_bytes().to_vec()), (14, T_DATETIME, 5000u32.to_le_bytes().to_vec())]));
        offsets.push(push_record(&mut d, vec![(0, T_FILENAME, s("D:\\Music\\B\\ü.flac")), (10, T_DATETIME, 2000u32.to_le_bytes().to_vec())]));
        let mut ix = b"NDEINDEX".to_vec();
        ix.extend((offsets.len() as u32).to_le_bytes());
        ix.extend(255u32.to_le_bytes());
        for (i, o) in offsets.iter().enumerate() {
            ix.extend(o.to_le_bytes());
            ix.extend((i as u32).to_le_bytes());
        }
        (d, ix)
    }

    #[test]
    fn reads_and_writes_ratings() {
        let dir = tempfile::tempdir().unwrap();
        let (d, ix) = build();
        std::fs::write(dir.path().join("main.dat"), d).unwrap();
        std::fs::write(dir.path().join("main.idx"), ix).unwrap();
        let mut lib = Library::open(dir.path()).unwrap().unwrap();
        assert_eq!(lib.songs.len(), 2);
        assert_eq!(lib.songs[0].filename, "D:\\Music\\A\\1.flac");
        assert_eq!(lib.songs[0].rating, 4);
        assert_eq!(lib.songs[0].lastupd, Some(1000));
        assert_eq!((lib.songs[0].playcount, lib.songs[0].lastplay), (7, Some(5000)));
        assert_eq!((lib.songs[1].playcount, lib.songs[1].lastplay), (0, None));
        assert_eq!(lib.songs[1].filename, "D:\\Music\\B\\ü.flac");
        assert_eq!(lib.songs[1].rating, 0);

        // Change an existing rating and add one where there was none.
        let backups = dir.path().join("bk");
        assert_eq!(lib.set_ratings(&[(0, 2), (1, 5)], &backups).unwrap(), 2);
        let lib = Library::open(dir.path()).unwrap().unwrap();
        assert_eq!(lib.songs[0].rating, 2);
        assert_eq!(lib.songs[1].rating, 5);
        assert_eq!(lib.songs[1].lastupd, Some(2000), "other fields still reachable");
        assert_eq!(std::fs::read_dir(&backups).unwrap().count(), 2);
    }

    /// Runs against a real copy of a Winamp library when RBSYNC_NDE_DIR is set.
    #[test]
    fn real_library_if_available() {
        let Some(dir) = std::env::var_os("RBSYNC_NDE_DIR") else { return };
        let lib = Library::open(Path::new(&dir)).unwrap().unwrap();
        let rated = lib.songs.iter().filter(|s| s.rating > 0).count();
        eprintln!("{} songs, {} rated", lib.songs.len(), rated);
        assert!(lib.songs.len() > 100);

        // Write to a copy: change a rated song, rate an unrated one, and check
        // nothing else moved.
        let tmp = tempfile::tempdir().unwrap();
        for f in ["main.dat", "main.idx"] {
            std::fs::copy(Path::new(&dir).join(f), tmp.path().join(f)).unwrap();
        }
        let mut copy = Library::open(tmp.path()).unwrap().unwrap();
        let rated_i = copy.songs.iter().position(|s| s.rating_data.is_some()).unwrap();
        let unrated_i = copy.songs.iter().position(|s| s.rating_data.is_none()).unwrap();
        let before: Vec<(String, u8, Option<i64>)> = copy.songs.iter().map(|s| (s.filename.clone(), s.rating, s.lastupd)).collect();
        copy.set_ratings(&[(rated_i, 1), (unrated_i, 5)], &tmp.path().join("bk")).unwrap();
        let after = Library::open(tmp.path()).unwrap().unwrap();
        assert_eq!(after.songs.len(), before.len());
        for (i, (s, b)) in after.songs.iter().zip(&before).enumerate() {
            assert_eq!(s.filename, b.0);
            assert_eq!(s.lastupd, b.2);
            let want = if i == rated_i { 1 } else if i == unrated_i { 5 } else { b.1 };
            assert_eq!(s.rating, want, "song {i}");
        }
        if let Some(out) = std::env::var_os("RBSYNC_NDE_OUT") {
            std::fs::copy(tmp.path().join("main.dat"), Path::new(&out).join("main.dat")).unwrap();
            std::fs::copy(tmp.path().join("main.idx"), Path::new(&out).join("main.idx")).unwrap();
            eprintln!("rated {} -> 1, {} -> 5", after.songs[rated_i].filename, after.songs[unrated_i].filename);
        }
    }
}

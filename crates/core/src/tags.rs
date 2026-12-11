//! Editing song info (title, artist, album, ...) in the music files.
//!
//! This is the only place the app writes into the library's audio files, so
//! it is careful:
//!
//! - Only the fields you changed are written, and only to files whose value
//!   actually differs.
//! - A file that changed on disk since the library was last scanned is
//!   skipped, so an edit never works from stale information.
//! - Each file is edited as a hidden copy next to the original. The copy is
//!   read back and checked (same length and format, new values in place)
//!   before it replaces the original, so a failed write never leaves a
//!   half-written song behind.
//! - Every edit is journaled with the old values, so it can be undone.

use crate::library::Track;
use crate::{Error, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Genre,
    Year,
    Track,
    Disc,
}

impl Field {
    pub const ALL: [Field; 8] =
        [Field::Title, Field::Artist, Field::Album, Field::AlbumArtist, Field::Genre, Field::Year, Field::Track, Field::Disc];

    fn is_number(self) -> bool {
        matches!(self, Field::Year | Field::Track | Field::Disc)
    }

    fn label(self) -> &'static str {
        match self {
            Field::Title => "title",
            Field::Artist => "artist",
            Field::Album => "album",
            Field::AlbumArtist => "album artist",
            Field::Genre => "genre",
            Field::Year => "year",
            Field::Track => "track number",
            Field::Disc => "disc number",
        }
    }

    fn parse(s: &str) -> Option<Field> {
        Field::ALL.into_iter().find(|f| f.key() == s)
    }

    fn key(self) -> &'static str {
        match self {
            Field::Title => "title",
            Field::Artist => "artist",
            Field::Album => "album",
            Field::AlbumArtist => "album_artist",
            Field::Genre => "genre",
            Field::Year => "year",
            Field::Track => "track",
            Field::Disc => "disc",
        }
    }

    /// The value as the library index has it ("" = empty).
    pub fn get(self, t: &Track) -> String {
        let n = |v: Option<u32>| v.map(|n| n.to_string()).unwrap_or_default();
        match self {
            Field::Title => t.title.clone(),
            Field::Artist => t.artist.clone(),
            Field::Album => t.album.clone(),
            Field::AlbumArtist => t.album_artist.clone(),
            Field::Genre => t.genre.clone(),
            Field::Year => n(t.year),
            Field::Track => n(t.track),
            Field::Disc => n(t.disc),
        }
    }
}

/// New values for some fields; "" clears a field.
pub type Edit = BTreeMap<Field, String>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub rel: String,
    pub field: Field,
    pub old: String,
    pub new: String,
}

/// Check an edit's values: numbers must be whole numbers.
pub fn validate(edit: &Edit) -> Result<Edit> {
    let mut out = Edit::new();
    for (&f, v) in edit {
        let v = v.trim().to_string();
        if f.is_number() && !v.is_empty() {
            match v.parse::<u32>() {
                Ok(n) if n > 0 => {}
                _ => return Err(Error::Other(format!("The {} must be a whole number, not \"{v}\".", f.label()))),
            }
        }
        out.insert(f, v);
    }
    Ok(out)
}

/// What an edit would change, song by song. Fields already at the new value
/// are left out. Titles can't be cleared (a song needs a name).
pub fn plan(tracks: &[&Track], edit: &Edit) -> Result<Vec<Change>> {
    let edit = validate(edit)?;
    let mut out = Vec::new();
    for t in tracks {
        for (&f, new) in &edit {
            if f == Field::Title && new.is_empty() {
                continue;
            }
            let old = f.get(t);
            let same = if f.is_number() { old.parse::<u32>().ok() == new.parse::<u32>().ok() } else { old == *new };
            if !same {
                out.push(Change { rel: t.rel.clone(), field: f, old, new: new.clone() });
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ApplyReport {
    /// Journal id of this edit, for undo. None if nothing was written.
    pub batch: Option<i64>,
    /// Files written.
    pub written: Vec<String>,
    /// Files left alone, with the reason.
    pub skipped: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Batch {
    pub id: i64,
    /// Unix time.
    pub at: i64,
    pub label: String,
    pub files: usize,
    pub undone: bool,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS tag_batches (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  label TEXT NOT NULL,
  undone INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS tag_changes (
  batch INTEGER NOT NULL,
  rel TEXT NOT NULL,
  field TEXT NOT NULL,
  old TEXT NOT NULL,
  new TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS tag_changes_batch ON tag_changes(batch);
";

pub fn init_journal(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn abs(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

fn file_stamp(path: &Path) -> Option<(u64, i64)> {
    let m = std::fs::metadata(path).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((m.len(), mtime))
}

/// Write `changes` into the files under `root` and journal them as one edit.
/// `index` is the library as last scanned, to spot files changed since.
pub fn apply(conn: &mut Connection, root: &Path, index: &[Track], changes: &[Change], label: &str) -> Result<ApplyReport> {
    let by_rel: std::collections::HashMap<&str, &Track> = index.iter().map(|t| (t.rel.as_str(), t)).collect();
    let mut per_file: BTreeMap<&str, Vec<&Change>> = BTreeMap::new();
    for c in changes {
        per_file.entry(c.rel.as_str()).or_default().push(c);
    }
    let mut report = ApplyReport::default();
    let mut done: Vec<&Change> = Vec::new();
    for (rel, cs) in per_file {
        let path = abs(root, rel);
        let Some(t) = by_rel.get(rel) else {
            report.skipped.push((rel.to_string(), "not in the library index; rescan first".into()));
            continue;
        };
        if file_stamp(&path) != Some((t.size, t.mtime)) {
            report.skipped.push((rel.to_string(), "changed or moved since the last scan; rescan first".into()));
            continue;
        }
        let vals: Vec<(Field, &str)> = cs.iter().map(|c| (c.field, c.new.as_str())).collect();
        match write_file(&path, &vals) {
            Ok(()) => {
                report.written.push(rel.to_string());
                done.extend(cs);
            }
            Err(e) => report.skipped.push((rel.to_string(), e.to_string())),
        }
    }
    if !done.is_empty() {
        let tx = conn.transaction()?;
        tx.execute("INSERT INTO tag_batches (at, label) VALUES (?1, ?2)", params![now(), label])?;
        let id = tx.last_insert_rowid();
        {
            let mut ins = tx.prepare("INSERT INTO tag_changes (batch, rel, field, old, new) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for c in &done {
                ins.execute(params![id, c.rel, c.field.key(), c.old, c.new])?;
            }
        }
        tx.commit()?;
        report.batch = Some(id);
    }
    Ok(report)
}

/// Record tag edits made elsewhere (already written to the files) as one
/// undoable edit.
pub fn journal(conn: &mut Connection, changes: &[Change], label: &str) -> Result<Option<i64>> {
    if changes.is_empty() {
        return Ok(None);
    }
    let tx = conn.transaction()?;
    tx.execute("INSERT INTO tag_batches (at, label) VALUES (?1, ?2)", params![now(), label])?;
    let id = tx.last_insert_rowid();
    {
        let mut ins = tx.prepare("INSERT INTO tag_changes (batch, rel, field, old, new) VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for c in changes {
            ins.execute(params![id, c.rel, c.field.key(), c.old, c.new])?;
        }
    }
    tx.commit()?;
    Ok(Some(id))
}

/// Recent edits, newest first.
pub fn history(conn: &Connection, limit: usize) -> Result<Vec<Batch>> {
    let mut st = conn.prepare(
        "SELECT b.id, b.at, b.label, b.undone, COUNT(DISTINCT c.rel) FROM tag_batches b
         LEFT JOIN tag_changes c ON c.batch = b.id GROUP BY b.id ORDER BY b.id DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit as i64], |r| {
        Ok(Batch { id: r.get(0)?, at: r.get(1)?, label: r.get(2)?, undone: r.get::<_, i64>(3)? != 0, files: r.get::<_, i64>(4)? as usize })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Put back the old values of edit `batch`. A field someone changed again
/// since (it no longer holds the edit's new value) is left as it is.
pub fn undo(conn: &mut Connection, root: &Path, index: &[Track], batch: i64) -> Result<ApplyReport> {
    let undone: Option<i64> = conn.query_row("SELECT undone FROM tag_batches WHERE id = ?1", [batch], |r| r.get(0)).ok();
    match undone {
        None => return Err(Error::Other("That edit isn't in the history any more.".into())),
        Some(1) => return Err(Error::Other("That edit was already undone.".into())),
        _ => {}
    }
    let mut st = conn.prepare("SELECT rel, field, old, new FROM tag_changes WHERE batch = ?1")?;
    let journal: Vec<Change> = st
        .query_map([batch], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
        .filter_map(|r| r.ok())
        .filter_map(|(rel, f, old, new)| Field::parse(&f).map(|field| Change { rel, field, old, new }))
        .collect();
    drop(st);
    let by_rel: std::collections::HashMap<&str, &Track> = index.iter().map(|t| (t.rel.as_str(), t)).collect();
    let mut back = Vec::new();
    let mut report = ApplyReport::default();
    for c in &journal {
        match by_rel.get(c.rel.as_str()) {
            Some(t) if c.field.get(t) == c.new || (c.field.is_number() && c.field.get(t).parse::<u32>().ok() == c.new.parse::<u32>().ok()) => {
                back.push(Change { rel: c.rel.clone(), field: c.field, old: c.new.clone(), new: c.old.clone() });
            }
            Some(_) => report.skipped.push((c.rel.clone(), format!("its {} was changed again since", c.field.label()))),
            None => report.skipped.push((c.rel.clone(), "no longer in the library".into())),
        }
    }
    let mut r = apply(conn, root, index, &back, &format!("Undo #{batch}"))?;
    // The undo itself isn't offered for undo: it's the original edit, reversed.
    if let Some(id) = r.batch.take() {
        conn.execute("DELETE FROM tag_changes WHERE batch = ?1", [id])?;
        conn.execute("DELETE FROM tag_batches WHERE id = ?1", [id])?;
    }
    if !r.written.is_empty() || back.is_empty() {
        conn.execute("UPDATE tag_batches SET undone = 1 WHERE id = ?1", [batch])?;
    }
    report.written = r.written;
    report.skipped.append(&mut r.skipped);
    Ok(report)
}

fn temp_path(path: &Path) -> PathBuf {
    // A leading dot keeps it out of library scans and syncs; keeping the
    // extension lets the tag library recognise the format.
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".~rbsync-{name}"))
}

/// Read the values the library would index for these fields.
pub fn read_values(path: &Path) -> Result<(BTreeMap<Field, String>, u64, u32)> {
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::tag::Accessor;
    let tagged = lofty::read_from_path(path).map_err(|e| Error::Other(format!("can't read tags: {e}")))?;
    let props = tagged.properties();
    let mut out = BTreeMap::new();
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        let s = |v: Option<std::borrow::Cow<'_, str>>| v.map(|c| c.trim().to_string()).unwrap_or_default();
        let n = |v: Option<u32>| v.map(|n| n.to_string()).unwrap_or_default();
        out.insert(Field::Title, s(tag.title()));
        out.insert(Field::Artist, s(tag.artist()));
        out.insert(Field::Album, s(tag.album()));
        out.insert(Field::AlbumArtist, tag.get_string(&lofty::tag::ItemKey::AlbumArtist).map(|v| v.trim().to_string()).unwrap_or_default());
        out.insert(Field::Genre, s(tag.genre()));
        out.insert(Field::Year, n(tag.year()));
        out.insert(Field::Track, n(tag.track()));
        out.insert(Field::Disc, n(tag.disk()));
    }
    Ok((out, props.duration().as_millis() as u64, props.sample_rate().unwrap_or(0)))
}

fn write_file(path: &Path, vals: &[(Field, &str)]) -> Result<()> {
    let tmp = temp_path(path);
    let r = write_via_copy(path, &tmp, vals);
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

fn write_via_copy(path: &Path, tmp: &Path, vals: &[(Field, &str)]) -> Result<()> {
    use lofty::config::WriteOptions;
    use lofty::file::TaggedFileExt;
    use lofty::tag::{Accessor, ItemKey, Tag, TagExt};

    let (_, before_ms, before_rate) = read_values(path)?;
    std::fs::copy(path, tmp)?;
    let mut tagged = lofty::read_from_path(tmp).map_err(|e| Error::Other(format!("can't read tags: {e}")))?;
    if tagged.primary_tag().is_none() {
        let tt = tagged.primary_tag_type();
        tagged.insert_tag(Tag::new(tt));
    }
    let tag = tagged.primary_tag_mut().ok_or_else(|| Error::Other("this file type can't hold song info".into()))?;
    for &(f, v) in vals {
        let v = v.trim();
        let num = v.parse::<u32>().ok();
        match (f, v.is_empty()) {
            (Field::Title, true) => tag.remove_title(),
            (Field::Title, false) => tag.set_title(v.to_string()),
            (Field::Artist, true) => tag.remove_artist(),
            (Field::Artist, false) => tag.set_artist(v.to_string()),
            (Field::Album, true) => tag.remove_album(),
            (Field::Album, false) => tag.set_album(v.to_string()),
            (Field::Genre, true) => tag.remove_genre(),
            (Field::Genre, false) => tag.set_genre(v.to_string()),
            (Field::AlbumArtist, true) => tag.remove_key(&ItemKey::AlbumArtist),
            (Field::AlbumArtist, false) => {
                tag.insert_text(ItemKey::AlbumArtist, v.to_string());
            }
            (Field::Year, _) => match num {
                Some(n) => tag.set_year(n),
                None => tag.remove_year(),
            },
            (Field::Track, _) => match num {
                Some(n) => tag.set_track(n),
                None => tag.remove_track(),
            },
            (Field::Disc, _) => match num {
                Some(n) => tag.set_disk(n),
                None => tag.remove_disk(),
            },
        }
    }
    tag.save_to_path(tmp, WriteOptions::default()).map_err(|e| Error::Other(format!("can't write tags: {e}")))?;

    // Read the copy back before it replaces the original.
    let (after, after_ms, after_rate) = read_values(tmp)?;
    if after_rate != before_rate || after_ms.abs_diff(before_ms) > 50 {
        return Err(Error::Other("the edited copy didn't check out (audio length changed), so the song was left as it was".into()));
    }
    for &(f, v) in vals {
        let got = after.get(&f).cloned().unwrap_or_default();
        let ok = if f.is_number() { got.parse::<u32>().ok() == v.trim().parse::<u32>().ok() } else { got == v.trim() };
        if !ok {
            return Err(Error::Other(format!("the {} didn't save (read back \"{got}\"), so the song was left as it was", f.label())));
        }
    }
    replace(tmp, path)
}

#[cfg(windows)]
fn replace(tmp: &Path, path: &Path) -> Result<()> {
    // rename() replaces the target in one step on Windows (MoveFileEx with
    // REPLACE_EXISTING), but fails if the song is open in another program.
    std::fs::rename(tmp, path).map_err(|e| Error::Other(format!("couldn't replace the song (is it open in another program?): {e}")))
}

#[cfg(not(windows))]
fn replace(tmp: &Path, path: &Path) -> Result<()> {
    std::fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::LibraryDb;

    const FLAC: &[u8] = include_bytes!("../testdata/tone.flac");
    const MP3: &[u8] = include_bytes!("../testdata/tone.mp3");

    fn setup() -> (tempfile::TempDir, tempfile::TempDir, LibraryDb, Vec<Track>) {
        let lib = tempfile::tempdir().unwrap();
        let dbdir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("Artist/Album")).unwrap();
        std::fs::write(lib.path().join("Artist/Album/01 One.flac"), FLAC).unwrap();
        std::fs::write(lib.path().join("Artist/Album/02 Two.mp3"), MP3).unwrap();
        let mut db = LibraryDb::open(&dbdir.path().join("lib.db")).unwrap();
        let (tracks, _) = db.refresh(lib.path(), &|_, _| {}).unwrap();
        (lib, dbdir, db, tracks)
    }

    #[test]
    fn plan_skips_unchanged_and_checks_numbers() {
        let a = Track { rel: "a".into(), title: "A".into(), genre: "Rock".into(), year: Some(1999), ..Default::default() };
        let b = Track { rel: "b".into(), title: "B".into(), genre: "Jazz".into(), ..Default::default() };
        let edit = Edit::from([(Field::Genre, "Rock".into()), (Field::Year, "1999".into()), (Field::Title, "".into())]);
        let p = plan(&[&a, &b], &edit).unwrap();
        assert_eq!(
            p,
            vec![
                Change { rel: "b".into(), field: Field::Genre, old: "Jazz".into(), new: "Rock".into() },
                Change { rel: "b".into(), field: Field::Year, old: "".into(), new: "1999".into() },
            ]
        );
        assert!(plan(&[&a], &Edit::from([(Field::Year, "nineteen".into())])).is_err());
    }

    #[test]
    fn writes_tags_safely_and_undoes() {
        let (lib, _d, mut db, tracks) = setup();
        let refs: Vec<&Track> = tracks.iter().collect();
        let art_before = crate::art::embedded_picture(&lib.path().join("Artist/Album/01 One.flac"));
        assert!(art_before.is_some(), "fixture has a cover");
        let edit = Edit::from([
            (Field::Genre, "Shoegaze".into()),
            (Field::AlbumArtist, "Various".into()),
            (Field::Year, "1991".into()),
            (Field::Album, "Loveless".into()),
        ]);
        let changes = plan(&refs, &edit).unwrap();
        let rep = apply(db.conn_mut(), lib.path(), &tracks, &changes, "Edit 2 songs").unwrap();
        assert_eq!(rep.written.len(), 2, "{:?}", rep.skipped);
        // No temp files left behind.
        let left: Vec<_> = std::fs::read_dir(lib.path().join("Artist/Album")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 2, "{left:?}");

        let tracks2 = db.reindex(lib.path(), &rep.written).unwrap();
        for t in &tracks2 {
            assert_eq!((t.genre.as_str(), t.album_artist.as_str(), t.year, t.album.as_str()), ("Shoegaze", "Various", Some(1991), "Loveless"), "{}", t.rel);
        }
        // Audio and cover untouched.
        assert_eq!(tracks2[0].duration_ms, tracks[0].duration_ms);
        assert_eq!(crate::art::embedded_picture(&lib.path().join("Artist/Album/01 One.flac")), art_before);

        let h = history(db.conn_mut(), 10).unwrap();
        assert_eq!((h.len(), h[0].files, h[0].undone), (1, 2, false));

        let rep = undo(db.conn_mut(), lib.path(), &tracks2, h[0].id).unwrap();
        assert_eq!(rep.written.len(), 2, "{:?}", rep.skipped);
        let tracks3 = db.reindex(lib.path(), &rep.written).unwrap();
        for (a, b) in tracks3.iter().zip(&tracks) {
            assert_eq!((&a.genre, &a.album_artist, a.year, &a.album), (&b.genre, &b.album_artist, b.year, &b.album));
        }
        let h = history(db.conn_mut(), 10).unwrap();
        assert_eq!(h.len(), 1);
        assert!(h[0].undone);
        assert!(undo(db.conn_mut(), lib.path(), &tracks3, h[0].id).is_err());
    }

    #[test]
    fn skips_files_changed_since_scan() {
        let (lib, _d, mut db, tracks) = setup();
        let p = lib.path().join("Artist/Album/02 Two.mp3");
        std::fs::write(&p, [MP3, b"extra"].concat()).unwrap();
        let refs: Vec<&Track> = tracks.iter().collect();
        let changes = plan(&refs, &Edit::from([(Field::Genre, "Pop".into())])).unwrap();
        let rep = apply(db.conn_mut(), lib.path(), &tracks, &changes, "x").unwrap();
        assert_eq!(rep.written, vec!["Artist/Album/01 One.flac".to_string()]);
        assert_eq!(rep.skipped.len(), 1);
    }

    #[test]
    fn undo_leaves_fields_changed_again() {
        let (lib, _d, mut db, tracks) = setup();
        let one: Vec<&Track> = tracks.iter().take(1).collect();
        let c = plan(&one, &Edit::from([(Field::Genre, "A".into())])).unwrap();
        let b1 = apply(db.conn_mut(), lib.path(), &tracks, &c, "1").unwrap().batch.unwrap();
        let t2 = db.reindex(lib.path(), &["Artist/Album/01 One.flac".to_string()]).unwrap();
        let one: Vec<&Track> = t2.iter().take(1).collect();
        let c = plan(&one, &Edit::from([(Field::Genre, "B".into())])).unwrap();
        apply(db.conn_mut(), lib.path(), &t2, &c, "2").unwrap();
        let t3 = db.reindex(lib.path(), &["Artist/Album/01 One.flac".to_string()]).unwrap();
        let rep = undo(db.conn_mut(), lib.path(), &t3, b1).unwrap();
        assert!(rep.written.is_empty());
        assert_eq!(rep.skipped.len(), 1);
        let t4 = db.reindex(lib.path(), &["Artist/Album/01 One.flac".to_string()]).unwrap();
        assert_eq!(t4[0].genre, "B");
    }
}

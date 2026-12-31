//! The music library index for the player: every audio file under the
//! library folder with its tags, kept in SQLite so the app starts instantly
//! and a rescan only reads files that changed.

use crate::scan::{self, FileEntry};
use crate::Result;
use rayon::prelude::*;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Path relative to the library root, `/`-separated.
    pub rel: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub bits: u8,
    pub channels: u8,
    /// "FLAC", "MP3", ...
    pub codec: String,
    /// Unix time the file was first seen.
    pub added: i64,
    pub size: u64,
    pub mtime: i64,
}

/// A song's recorded listens, for the DJ.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Listens {
    pub skips: Vec<i64>,
    pub last_full: Option<i64>,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct RefreshReport {
    pub total: usize,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// Songs renamed outside the app whose ratings, play counts and DJ
    /// history were found again under the new name.
    pub followed: usize,
    /// (old path, new path) of those songs, so the caller can tell the sync
    /// records too.
    #[serde(skip)]
    pub renames: Vec<(String, String)>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS plays (
  rel TEXT PRIMARY KEY COLLATE NOCASE,
  count INTEGER NOT NULL,
  last INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS listens (
  rel TEXT NOT NULL COLLATE NOCASE,
  at INTEGER NOT NULL,
  source TEXT NOT NULL,
  skipped INTEGER NOT NULL,
  PRIMARY KEY (rel, at, source)
);
CREATE TABLE IF NOT EXISTS dj_bans (
  rel TEXT PRIMARY KEY COLLATE NOCASE,
  at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sounds (
  rel TEXT PRIMARY KEY COLLATE NOCASE,
  version INTEGER NOT NULL,
  json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sleep_folders (
  folder TEXT PRIMARY KEY COLLATE NOCASE,
  is_on INTEGER NOT NULL,
  at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS ratings (
  rel TEXT PRIMARY KEY COLLATE NOCASE,
  stars INTEGER NOT NULL,
  updated INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS meta (
  k TEXT PRIMARY KEY,
  v TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS tracks (
  rel TEXT PRIMARY KEY COLLATE NOCASE,
  size INTEGER NOT NULL,
  mtime INTEGER NOT NULL,
  added INTEGER NOT NULL,
  data TEXT NOT NULL
);
";

const NOCASE_META_KEY: &str = "schema_nocase_v1";

pub struct LibraryDb {
    conn: Connection,
}

/// Folders of sleep sounds (white noise on repeat all night). Plays there
/// don't count anywhere, and tidying leaves the files where they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SleepFolders(Vec<String>);

impl SleepFolders {
    pub fn new(folders: &[String]) -> Self {
        Self(folders.iter().map(|f| format!("{}/", f.trim_matches('/').to_lowercase())).filter(|f| f != "/").collect())
    }

    /// Is this song in one of them (at any depth)?
    pub fn has(&self, rel: &str) -> bool {
        !self.0.is_empty() && {
            let rel = rel.to_lowercase();
            self.0.iter().any(|f| rel.starts_with(f))
        }
    }
}

impl LibraryDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut conn = Connection::open(path)?;
        conn.create_collation("NOCASE", |a, b| a.to_lowercase().cmp(&b.to_lowercase()))?;
        // Background jobs (the CD rip watcher, the DJ) share the database
        // with the window: wait for a moment instead of failing with
        // "database is locked".
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        migrate_nocase(&mut conn)?;
        crate::tags::init_journal(&conn)?;
        crate::organize::init_journal(&conn)?;
        Ok(Self { conn })
    }

    /// The folders of sleep sounds, as spelled when they were set.
    pub fn sleep_folder_names(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT folder FROM sleep_folders WHERE is_on = 1 ORDER BY folder")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn sleep_folders(&self) -> Result<SleepFolders> {
        Ok(SleepFolders::new(&self.sleep_folder_names()?))
    }

    /// Make `folder` a folder of sleep sounds, or an ordinary one again.
    /// Turned off is kept too, so another device doesn't turn it back on.
    pub fn set_sleep_folder(&self, folder: &str, on: bool, at: i64) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO sleep_folders (folder, is_on, at) VALUES (?1, ?2, ?3)", params![folder.trim_matches('/'), on, at])?;
        Ok(())
    }

    /// Count a play in the app's own player.
    pub fn record_play(&self, rel: &str, at: i64) -> Result<()> {
        if self.sleep_folders()?.has(rel) {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO plays (rel, count, last) VALUES (?1, 1, ?2)
             ON CONFLICT(rel) DO UPDATE SET count = count + 1, last = max(last, excluded.last)",
            params![rel, at],
        )?;
        Ok(())
    }

    /// Set play counts after a sync merged them with the iPod:
    /// (rel, count, last played or 0 to keep).
    pub fn set_play_counts(&mut self, rows: &[(String, u32, i64)]) -> Result<()> {
        let sleep = self.sleep_folders()?;
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare(
                "INSERT INTO plays (rel, count, last) VALUES (?1, ?2, ?3)
                 ON CONFLICT(rel) DO UPDATE SET count = excluded.count, last = max(last, excluded.last)",
            )?;
            for (rel, n, last) in rows.iter().filter(|r| !sleep.has(&r.0)) {
                st.execute(params![rel, n, last])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Plays in the app's own player: rel -> (count, last played). Sleep
    /// sounds have none, whatever was counted before.
    pub fn plays(&self) -> Result<HashMap<String, (u32, i64)>> {
        let sleep = self.sleep_folders()?;
        let mut st = self.conn.prepare("SELECT rel, count, last FROM plays")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)? as u32, r.get::<_, i64>(2)?))))?;
        let mut out = rows.collect::<std::result::Result<HashMap<_, _>, _>>()?;
        out.retain(|rel, _| !sleep.has(rel));
        Ok(out)
    }

    /// Star ratings (1-5), the app's own: rel -> (stars, when set).
    pub fn ratings(&self) -> Result<HashMap<String, (u8, i64)>> {
        let mut st = self.conn.prepare("SELECT rel, stars, updated FROM ratings WHERE stars > 0")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)?.clamp(0, 5) as u8, r.get::<_, i64>(2)?))))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Ratings including cleared ones (0 stars, with when they were
    /// cleared), so another device's older rating doesn't come back.
    fn ratings_and_clears(&self) -> Result<HashMap<String, (u8, i64)>> {
        let mut st = self.conn.prepare("SELECT rel, stars, updated FROM ratings")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)?.clamp(0, 5) as u8, r.get::<_, i64>(2)?))))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Set star ratings: (rel, stars, when). 0 stars removes the rating.
    pub fn set_ratings(&mut self, rows: &[(String, u8, i64)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut set = tx.prepare(
                "INSERT INTO ratings (rel, stars, updated) VALUES (?1, ?2, ?3)
                 ON CONFLICT(rel) DO UPDATE SET stars = excluded.stars, updated = excluded.updated",
            )?;
            // 0 stars is kept as a cleared rating (not shown as a rating),
            // so sharing with the phone knows it was cleared, and when.
            for (rel, stars, at) in rows {
                set.execute(params![rel, (*stars).min(5), at])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// A small setting kept with the library (e.g. that Winamp was imported).
    pub fn meta(&self, k: &str) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self.conn.query_row("SELECT v FROM meta WHERE k = ?1", [k], |r| r.get(0)).optional()?)
    }

    pub fn set_meta(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO meta (k, v) VALUES (?1, ?2)", params![k, v])?;
        Ok(())
    }

    /// Note a song played through or skipped (for the DJ). The same
    /// listen recorded twice (e.g. the iPod's log read at two syncs) counts once.
    pub fn record_listen(&self, rel: &str, at: i64, source: &str, skipped: bool) -> Result<bool> {
        let n = self.conn.execute("INSERT OR IGNORE INTO listens (rel, at, source, skipped) VALUES (?1, ?2, ?3, ?4)", params![rel, at, source, skipped])?;
        Ok(n > 0)
    }

    pub fn record_listens(&mut self, rows: &[(String, i64, bool)], source: &str) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut added = 0;
        {
            let mut st = tx.prepare("INSERT OR IGNORE INTO listens (rel, at, source, skipped) VALUES (?1, ?2, ?3, ?4)")?;
            for (rel, at, skipped) in rows {
                added += st.execute(params![rel, at, source, skipped])?;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Per song (lower-cased path): times it was skipped, and the last time
    /// it was played through, from recorded listens.
    pub fn listens(&self) -> Result<HashMap<String, Listens>> {
        let sleep = self.sleep_folders()?;
        let mut out: HashMap<String, Listens> = HashMap::new();
        let mut st = self.conn.prepare("SELECT rel, at, skipped FROM listens")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, bool>(2)?)))?;
        for row in rows {
            let (rel, at, skipped) = row?;
            if sleep.has(&rel) {
                continue;
            }
            let e = out.entry(rel.to_lowercase()).or_default();
            if skipped {
                e.skips.push(at);
            } else {
                e.last_full = e.last_full.max(Some(at));
            }
        }
        Ok(out)
    }

    /// Keep songs out of the DJ (`banned`), or let them back in.
    pub fn set_dj_ban(&mut self, rels: &[String], banned: bool, at: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        for rel in rels {
            if banned {
                tx.execute("INSERT OR REPLACE INTO dj_bans (rel, at) VALUES (?1, ?2)", params![rel, at])?;
            } else {
                tx.execute("DELETE FROM dj_bans WHERE rel = ?1", [rel])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Songs kept out of the DJ, by path as stored.
    pub fn dj_bans(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT rel FROM dj_bans ORDER BY at DESC")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Store what the DJ heard in a song (analysis `version`, JSON features;
    /// an empty object means it couldn't be analysed).
    pub fn set_sound(&self, rel: &str, version: u32, json: &str) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO sounds (rel, version, json) VALUES (?1, ?2, ?3)", params![rel, version, json])?;
        Ok(())
    }

    /// Every analysed song: lowercase rel -> (version, JSON).
    pub fn sounds(&self) -> Result<HashMap<String, (u32, String)>> {
        let mut st = self.conn.prepare("SELECT rel, version, json FROM sounds")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?.to_lowercase(), (r.get::<_, u32>(1)?, r.get::<_, String>(2)?))))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Clear a song's skips, so the DJ gives it a fresh start.
    pub fn forgive_skips(&self, rel: &str) -> Result<()> {
        self.conn.execute("DELETE FROM listens WHERE rel = ?1 AND skipped = 1", [rel])?;
        Ok(())
    }

    /// Follow songs the app moved: keep their index entry (and date added),
    /// ratings, play counts, listens, DJ bans and sound analysis under the new path.
    pub fn rename_rels(&mut self, moves: &[(String, String)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (from, to) in &crate::organize::record_steps(moves) {
            let row: Option<(i64, i64, i64, String)> = tx
                .query_row("SELECT size, mtime, added, data FROM tracks WHERE rel = ?1", [from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .ok();
            if to.starts_with(&format!("{}/", crate::organize::REMOVED_DIR)) {
                tx.execute("DELETE FROM tracks WHERE rel = ?1", [from])?;
                continue;
            }
            if let Some((size, mtime, added, data)) = row {
                let mut t: Track = serde_json::from_str(&data)?;
                t.rel = to.clone();
                tx.execute("DELETE FROM tracks WHERE rel = ?1", [from])?;
                tx.execute(
                    "INSERT OR REPLACE INTO tracks (rel, size, mtime, added, data) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![to, size, mtime, added, serde_json::to_string(&t)?],
                )?;
            }
            if from.to_lowercase() == to.to_lowercase() {
                // Only capitalization changed: refresh the stored spelling in place.
                for table in ["plays", "ratings", "listens", "dj_bans", "sounds"] {
                    tx.execute(&format!("UPDATE {table} SET rel = ?2 WHERE rel = ?1"), params![from, to])?;
                }
                continue;
            }
            // Different paths: merge with anything already recorded under `to` so no history is lost.
            let from_play: Option<(i64, i64)> = tx.query_row("SELECT count, last FROM plays WHERE rel = ?1", [from], |r| Ok((r.get(0)?, r.get(1)?))).ok();
            if let Some((fc, fl)) = from_play {
                tx.execute("DELETE FROM plays WHERE rel = ?1", [from])?;
                tx.execute(
                    "INSERT INTO plays (rel, count, last) VALUES (?1, ?2, ?3)
                     ON CONFLICT(rel) DO UPDATE SET count = count + excluded.count, last = max(last, excluded.last)",
                    params![to, fc, fl],
                )?;
            }
            let from_rat: Option<(i64, i64)> = tx.query_row("SELECT stars, updated FROM ratings WHERE rel = ?1", [from], |r| Ok((r.get(0)?, r.get(1)?))).ok();
            if let Some((fs, fu)) = from_rat {
                let to_rat: Option<(i64, i64)> = tx.query_row("SELECT stars, updated FROM ratings WHERE rel = ?1", [to], |r| Ok((r.get(0)?, r.get(1)?))).ok();
                tx.execute("DELETE FROM ratings WHERE rel = ?1", [from])?;
                if to_rat.is_none_or(|(ts, tu)| (fu, fs) >= (tu, ts)) {
                    tx.execute("INSERT OR REPLACE INTO ratings (rel, stars, updated) VALUES (?1, ?2, ?3)", params![to, fs, fu])?;
                }
            }
            tx.execute("UPDATE OR IGNORE listens SET rel = ?2 WHERE rel = ?1", params![from, to])?;
            tx.execute("DELETE FROM listens WHERE rel = ?1", [from])?;
            let from_ban: Option<i64> = tx.query_row("SELECT at FROM dj_bans WHERE rel = ?1", [from], |r| r.get(0)).ok();
            if let Some(at) = from_ban {
                tx.execute("DELETE FROM dj_bans WHERE rel = ?1", [from])?;
                tx.execute(
                    "INSERT INTO dj_bans (rel, at) VALUES (?1, ?2)
                     ON CONFLICT(rel) DO UPDATE SET at = max(at, excluded.at)",
                    params![to, at],
                )?;
            }
            tx.execute("UPDATE OR REPLACE sounds SET rel = ?2 WHERE rel = ?1", params![from, to])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Paths in `folder` (directly) that still have ratings, play counts,
    /// listens or DJ bans recorded but are no longer in the index: songs
    /// deleted or replaced outside the app.
    pub fn orphans_in(&self, folder: &str) -> Result<Vec<String>> {
        let present: HashSet<String> = {
            let mut st = self.conn.prepare("SELECT rel FROM tracks")?;
            let rows = st.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?.into_iter().map(|r| r.to_lowercase()).collect()
        };
        let want = fold(folder);
        let mut seen = HashSet::new();
        let mut out: Vec<String> = Vec::new();
        for table in ["ratings", "plays", "listens", "dj_bans"] {
            let mut st = self.conn.prepare(&format!("SELECT DISTINCT rel FROM {table}"))?;
            for rel in st.query_map([], |r| r.get::<_, String>(0))? {
                let rel = rel?;
                let key = rel.to_lowercase();
                if fold(parent_of(&rel)) == want && !present.contains(&key) && seen.insert(key) {
                    out.push(rel);
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Give a song the listening history of an older copy it replaces
    /// (ratings, play counts, listens, DJ bans), without overwriting any it
    /// already has. Several old copies of one song: the first one wins.
    pub fn carry_history(&mut self, pairs: &[(String, String)]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        for (from, to) in pairs {
            if from.to_lowercase() == to.to_lowercase() {
                continue;
            }
            for table in ["ratings", "plays", "listens", "dj_bans"] {
                n += tx.execute(&format!("UPDATE OR IGNORE {table} SET rel = ?2 WHERE rel = ?1"), params![from, to])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    /// Copy listening history from `from` onto `to` without deleting `from`'s
    /// rows (used when setting a duplicate aside so Undo still finds them).
    pub fn copy_history(&mut self, pairs: &[(String, String)]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        for (from, to) in pairs {
            if from.to_lowercase() == to.to_lowercase() {
                continue;
            }
            n += tx.execute(
                "INSERT OR IGNORE INTO ratings (rel, stars, updated) SELECT ?2, stars, updated FROM ratings WHERE rel = ?1",
                params![from, to],
            )?;
            n += tx.execute(
                "INSERT INTO plays (rel, count, last) SELECT ?2, count, last FROM plays WHERE rel = ?1
                 ON CONFLICT(rel) DO UPDATE SET count = max(count, excluded.count), last = max(last, excluded.last)",
                params![from, to],
            )?;
            n += tx.execute(
                "INSERT OR IGNORE INTO listens (rel, at, source, skipped) SELECT ?2, at, source, skipped FROM listens WHERE rel = ?1",
                params![from, to],
            )?;
            n += tx.execute(
                "INSERT OR IGNORE INTO dj_bans (rel, at) SELECT ?2, at FROM dj_bans WHERE rel = ?1",
                params![from, to],
            )?;
            n += tx.execute(
                "INSERT OR IGNORE INTO sounds (rel, version, json) SELECT ?2, version, json FROM sounds WHERE rel = ?1",
                params![from, to],
            )?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Drop songs from the index (they were moved out of the library).
    pub fn forget(&mut self, rels: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for r in rels {
            tx.execute("DELETE FROM tracks WHERE rel = ?1", [r])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Re-read the tags of `rels` now (after the app edited them), whatever
    /// their size and modified time say. Returns only the re-read tracks.
    pub fn reindex(&mut self, root: &Path, rels: &[String]) -> Result<Vec<Track>> {
        let mut changed = Vec::with_capacity(rels.len());
        let tx = self.conn.transaction()?;
        {
            let mut get = tx.prepare("SELECT added FROM tracks WHERE rel = ?1")?;
            let mut up = tx.prepare("INSERT OR REPLACE INTO tracks (rel, size, mtime, added, data) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for rel in rels {
                let path = rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
                let Ok(meta) = std::fs::metadata(&path) else { continue };
                let mtime = meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
                let added: i64 = get.query_row([rel], |r| r.get(0)).unwrap_or(mtime);
                let f = FileEntry { rel: rel.clone(), size: meta.len(), mtime };
                let t = read_track(root, &f, added);
                up.execute(params![t.rel, t.size as i64, t.mtime, t.added, serde_json::to_string(&t)?])?;
                changed.push(t);
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Replace the whole song index with `tracks` (the phone, when the
    /// songs live on Google Drive rather than on disk). Ratings, plays and
    /// history are kept.
    pub fn replace_index(&mut self, tracks: &[Track]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM tracks", [])?;
        {
            let mut up = tx.prepare("INSERT OR REPLACE INTO tracks (rel, size, mtime, added, data) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for t in tracks {
                up.execute(params![t.rel, t.size as i64, t.mtime, t.added, serde_json::to_string(t)?])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// A consistent copy of the whole database at `to` (replaced if there).
    pub fn snapshot_to(&self, to: &Path) -> Result<()> {
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p)?;
        }
        let _ = std::fs::remove_file(to);
        self.conn.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
        Ok(())
    }

    /// Something that changes whenever ratings, plays, listens, bans or the
    /// song index change, to tell whether a new snapshot is worth sharing.
    /// While the DJ is working through the library, what it has heard counts
    /// now and then, and once more when it's done.
    pub fn fingerprint(&self) -> Result<String> {
        let q = "SELECT (SELECT count(*) || ':' || ifnull(max(updated), 0) || ':' || ifnull(sum(stars), 0) FROM ratings) || '|' ||
                        (SELECT count(*) || ':' || ifnull(sum(count), 0) FROM plays) || '|' ||
                        (SELECT count(*) FROM listens) || '|' || (SELECT count(*) FROM dj_bans) || '|' ||
                        (SELECT count(*) || ':' || ifnull(max(at), 0) || ':' || ifnull(sum(is_on), 0) FROM sleep_folders) || '|' ||
                        ifnull((SELECT v FROM meta WHERE k = 'dj_taste'), '') || '|' ||
                        (SELECT ifnull(CASE WHEN sum(version < 100) > 0 THEN sum(version >= 100) / 2500 ELSE sum(version >= 100) END, 0) FROM sounds WHERE json <> '{}') || '|' ||
                        (SELECT count(*) || ':' || ifnull(max(mtime), 0) FROM tracks)";
        Ok(self.conn.query_row(q, [], |r| r.get(0))?)
    }

    /// Names songs used to have before the app moved or renamed them: old
    /// path (lower-cased) -> the path now. Only names no song has any more.
    /// Another device (the phone, an iPod whose sync hasn't moved its copies
    /// yet) can still know a song by its old name.
    pub fn moved_on(&self) -> Result<HashMap<String, String>> {
        let present: HashMap<String, String> = {
            let mut st = self.conn.prepare("SELECT rel FROM tracks")?;
            let rows = st.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|r| r.map(|r| (r.to_lowercase(), r))).collect::<std::result::Result<_, _>>()?
        };
        // Newest batch first, so each name leads straight to the latest one.
        // The songs of one batch moved together (two may have swapped names).
        let mut st = self.conn.prepare(
            "SELECT m.batch, m.src, m.dst FROM moves m JOIN move_batches b ON b.id = m.batch WHERE b.undone = 0 ORDER BY m.batch DESC, m.seq",
        )?;
        let rows: Vec<(i64, String, String)> =
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<std::result::Result<_, _>>()?;
        let mut now: HashMap<String, String> = HashMap::new();
        for batch in rows.chunk_by(|a, b| a.0 == b.0) {
            let step: Vec<(String, String)> = batch
                .iter()
                .map(|(_, src, dst)| (src.to_lowercase(), now.get(&dst.to_lowercase()).unwrap_or(dst).clone()))
                .collect();
            for (src, dst) in step {
                // A name used twice: its last song is the likelier one.
                now.entry(src).or_insert(dst);
            }
        }
        now.retain(|src, dst| {
            let there = present.get(&dst.to_lowercase());
            if let Some(rel) = there {
                *dst = rel.clone();
            }
            there.is_some() && !present.contains_key(src)
        });
        Ok(now)
    }

    /// Bring in another device's ratings, plays, listening history, DJ bans
    /// and sound analysis (eSync on the phone and on the PC share theirs):
    /// the newer rating wins, play counts keep the higher number, history
    /// and bans are joined. Returns how many ratings changed.
    pub fn merge_from(&mut self, other: &LibraryDb) -> Result<usize> {
        Ok(self.merge_from_changed(other)?.len())
    }

    /// Same as [`merge_from`](Self::merge_from), returning `(rel, stars)` for
    /// each rating that changed so the open UI can refresh immediately.
    pub fn merge_from_changed(&mut self, other: &LibraryDb) -> Result<Vec<(String, u8)>> {
        // The other side may not have heard of a rename yet: its old names
        // stand for the songs' names now.
        let moved = self.moved_on()?;
        let name_now = |rel: String| moved.get(&rel.to_lowercase()).cloned().unwrap_or(rel);
        // Paths match whatever their capitalization (the two sides may spell
        // a folder differently).
        let mine: HashMap<String, (u8, i64)> = self.ratings_and_clears()?.into_iter().map(|(r, v)| (r.to_lowercase(), v)).collect();
        // Old and new name both there: the later rating counts.
        let mut theirs: HashMap<String, (String, (u8, i64))> = HashMap::new();
        for (rel, v) in other.ratings_and_clears()? {
            let rel = name_now(rel);
            let e = theirs.entry(rel.to_lowercase()).or_insert_with(|| (rel, v));
            if v.1 > e.1 .1 {
                e.1 = v;
            }
        }
        let newer: Vec<(String, u8, i64)> = theirs
            .into_values()
            .filter(|(rel, (stars, at))| match mine.get(&rel.to_lowercase()) {
                None => *stars > 0,
                Some(&(s, m)) => *at > m && s != *stars,
            })
            .map(|(rel, (stars, at))| (rel, stars, at))
            .collect();
        let changed: Vec<(String, u8)> = newer.iter().map(|(rel, stars, _)| (rel.clone(), *stars)).collect();
        self.set_ratings(&newer)?;
        let theirs = other.taste()?;
        if theirs.at > self.taste()?.at {
            self.set_taste(&theirs)?;
        }
        // Before the plays: sleep sounds' plays don't come across. The later
        // choice counts.
        {
            let mut st = other.conn.prepare("SELECT folder, is_on, at FROM sleep_folders")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, i64>(2)?)))?;
            for r in rows {
                let (folder, on, at) = r?;
                self.conn.execute(
                    "INSERT INTO sleep_folders (folder, is_on, at) VALUES (?1, ?2, ?3)
                     ON CONFLICT(folder) DO UPDATE SET is_on = excluded.is_on, at = excluded.at WHERE excluded.at > sleep_folders.at",
                    params![folder, on, at],
                )?;
            }
        }
        let my_plays: HashMap<String, (u32, i64)> = self.plays()?.into_iter().map(|(r, v)| (r.to_lowercase(), v)).collect();
        let mut their_plays: HashMap<String, (String, (u32, i64))> = HashMap::new();
        for (rel, v) in other.plays()? {
            let rel = name_now(rel);
            let e = their_plays.entry(rel.to_lowercase()).or_insert_with(|| (rel, v));
            e.1 = (e.1 .0.max(v.0), e.1 .1.max(v.1));
        }
        let plays: Vec<(String, u32, i64)> = their_plays
            .into_values()
            .filter(|(rel, (n, last))| my_plays.get(&rel.to_lowercase()).is_none_or(|&(m, l)| *n > m || *last > l))
            .map(|(rel, (n, last))| {
                let (m, l) = my_plays.get(&rel.to_lowercase()).copied().unwrap_or((0, 0));
                (rel, n.max(m), last.max(l))
            })
            .collect();
        self.set_play_counts(&plays)?;
        let tx = self.conn.transaction()?;
        {
            let mut st = other.conn.prepare("SELECT rel, at, source, skipped FROM listens")?;
            let mut ins = tx.prepare("INSERT OR IGNORE INTO listens (rel, at, source, skipped) VALUES (?1, ?2, ?3, ?4)")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?)))?;
            for r in rows {
                let (rel, at, source, skipped) = r?;
                ins.execute(params![name_now(rel), at, source, skipped])?;
            }
            let mut st = other.conn.prepare("SELECT rel, at FROM dj_bans")?;
            let mut ins = tx.prepare("INSERT OR IGNORE INTO dj_bans (rel, at) VALUES (?1, ?2)")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            for r in rows {
                let (rel, at) = r?;
                ins.execute(params![name_now(rel), at])?;
            }
            // "{}" is a song the other side couldn't read (not on the phone,
            // say): it mustn't stand in for listening to it here, and what
            // the other side did hear replaces ours.
            let mut st = other.conn.prepare("SELECT rel, version, json FROM sounds WHERE json <> '{}'")?;
            let mut ins = tx.prepare(
                "INSERT INTO sounds (rel, version, json) VALUES (?1, ?2, ?3)
                 ON CONFLICT(rel) DO UPDATE SET version = excluded.version, json = excluded.json
                 WHERE excluded.version > sounds.version OR (excluded.version = sounds.version AND sounds.json = '{}')",
            )?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?;
            for r in rows {
                let (rel, v, json) = r?;
                ins.execute(params![name_now(rel), v, json])?;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Everything in the index (no disk access beyond the database).
    pub fn load(&self) -> Result<Vec<Track>> {
        let mut st = self.conn.prepare("SELECT data FROM tracks")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            if let Ok(t) = serde_json::from_str::<Track>(&r?) {
                out.push(t);
            }
        }
        sort_default(&mut out);
        Ok(out)
    }

    /// Rescan `root`: read tags of new and changed files, drop removed ones.
    pub fn refresh(&mut self, root: &Path, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<(Vec<Track>, RefreshReport)> {
        let files = scan::scan(root, scan::is_audio)?;
        // Keyed by lower-cased path so a folder capitalization change keeps date-added and history.
        let mut known: HashMap<String, (String, u64, i64, i64)> = HashMap::new();
        {
            let mut st = self.conn.prepare("SELECT rel, size, mtime, added FROM tracks")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))?;
            for r in rows {
                let (rel, size, mtime, added) = r?;
                known.insert(rel.to_lowercase(), (rel, size, mtime, added));
            }
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let todo: Vec<&FileEntry> = files
            .iter()
            .filter(|f| {
                known
                    .get(&f.rel.to_lowercase())
                    .is_none_or(|(stored_rel, size, mtime, _)| stored_rel != &f.rel || *size != f.size || *mtime != f.mtime)
            })
            .collect();
        let done = std::sync::atomic::AtomicUsize::new(0);
        let total = todo.len();
        let read: Vec<Track> = todo
            .par_iter()
            .map(|f| {
                let added = known.get(&f.rel.to_lowercase()).map_or(f.mtime.min(now), |k| k.3);
                let t = read_track(root, f, added);
                let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if n.is_multiple_of(200) || n == total {
                    progress(n, total);
                }
                t
            })
            .collect();

        let mut report = RefreshReport { total: files.len(), ..Default::default() };
        let tx = self.conn.transaction()?;
        {
            let mut up = tx.prepare("INSERT OR REPLACE INTO tracks (rel, size, mtime, added, data) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for t in &read {
                let key = t.rel.to_lowercase();
                if let Some((stored_rel, ..)) = known.get(&key) {
                    report.updated += 1;
                    if stored_rel != &t.rel {
                        // SQLite COLLATE NOCASE only folds ASCII; explicitly drop the old
                        // spelling so non-ASCII case changes (e.g. É -> é) don't duplicate.
                        tx.execute("DELETE FROM tracks WHERE rel = ?1", [stored_rel])?;
                        for table in ["plays", "ratings", "listens", "dj_bans", "sounds"] {
                            tx.execute(&format!("UPDATE OR REPLACE {table} SET rel = ?2 WHERE rel = ?1"), params![stored_rel, t.rel])?;
                        }
                    }
                } else {
                    report.added += 1;
                }
                up.execute(params![t.rel, t.size as i64, t.mtime, t.added, serde_json::to_string(t)?])?;
            }
            let present: HashSet<String> = files.iter().map(|f| f.rel.to_lowercase()).collect();
            let mut del = tx.prepare("DELETE FROM tracks WHERE rel = ?1")?;
            for (key, (stored_rel, ..)) in &known {
                if !present.contains(key) {
                    del.execute([stored_rel])?;
                    report.removed += 1;
                }
            }
        }
        tx.commit()?;
        report.renames = self.follow_outside_renames()?;
        report.followed = report.renames.len();
        Ok((self.load()?, report))
    }

    /// Ratings, play counts, listens, DJ bans and sound analysis are kept by file path, so a
    /// song renamed outside the app (a script, Explorer, a tag editor) loses
    /// them. Find each such song again: same folder, same title (from its
    /// tags or its file name, ignoring the track number), and only one song
    /// there that fits. Returns the (old, new) paths followed.
    pub fn follow_outside_renames(&mut self) -> Result<Vec<(String, String)>> {
        let tracks = self.load()?;
        let present: HashSet<String> = tracks.iter().map(|t| t.rel.to_lowercase()).collect();
        let mut orphans: Vec<String> = Vec::new();
        {
            let mut seen = HashSet::new();
            for table in ["ratings", "plays", "listens", "dj_bans", "sounds"] {
                let mut st = self.conn.prepare(&format!("SELECT DISTINCT rel FROM {table}"))?;
                for rel in st.query_map([], |r| r.get::<_, String>(0))? {
                    let rel = rel?;
                    let key = rel.to_lowercase();
                    if !present.contains(&key) && seen.insert(key) {
                        orphans.push(rel);
                    }
                }
            }
        }
        if orphans.is_empty() {
            return Ok(Vec::new());
        }
        // (folder, title) -> songs there with that title.
        let mut by_title: HashMap<(String, String), Vec<&str>> = HashMap::new();
        for t in &tracks {
            let folder = fold(parent_of(&t.rel));
            let mut titles = vec![fold(t.title.trim()), title_from_name(&t.rel)];
            titles.dedup();
            for title in titles.into_iter().filter(|x| !x.is_empty()) {
                let v = by_title.entry((folder.clone(), title)).or_default();
                if !v.contains(&t.rel.as_str()) {
                    v.push(&t.rel);
                }
            }
        }
        let mut pairs: Vec<(String, String)> = Vec::new();
        for o in &orphans {
            let title = title_from_name(o);
            if title.is_empty() {
                continue;
            }
            if let Some([to]) = by_title.get(&(fold(parent_of(o)), title)).map(Vec::as_slice) {
                pairs.push((o.clone(), to.to_string()));
            }
        }
        // Two old names pointing at one song: can't tell which, leave both.
        let mut hits: HashMap<String, usize> = HashMap::new();
        for (_, to) in &pairs {
            *hits.entry(to.to_lowercase()).or_default() += 1;
        }
        pairs.retain(|(_, to)| hits[&to.to_lowercase()] == 1);
        if pairs.is_empty() {
            return Ok(pairs);
        }
        let tx = self.conn.transaction()?;
        for (from, to) in &pairs {
            // Never over anything the new name already has.
            for table in ["ratings", "plays", "listens", "dj_bans", "sounds"] {
                tx.execute(&format!("UPDATE OR IGNORE {table} SET rel = ?2 WHERE rel = ?1"), params![from, to])?;
            }
        }
        tx.commit()?;
        Ok(pairs)
    }
}

/// Migrate pre-existing case-sensitive tables to `COLLATE NOCASE`, merging any
/// duplicate rows that differed only in path capitalization without losing
/// ratings, play counts, skips/listens, DJ bans or sound features.
fn migrate_nocase(conn: &mut Connection) -> Result<()> {
    use rusqlite::OptionalExtension;
    let done: Option<String> = conn
        .query_row("SELECT v FROM meta WHERE k = ?1", [NOCASE_META_KEY], |r| r.get(0))
        .optional()?;
    if done.as_deref() == Some("1") {
        return Ok(());
    }

    // Fast path for a freshly created empty database.
    let all_nocase = ["plays", "listens", "dj_bans", "sounds", "ratings", "tracks"].iter().all(|t| {
        let sql: Option<String> = conn
            .query_row("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1", [t], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        sql.is_some_and(|s| s.to_uppercase().contains("COLLATE NOCASE"))
    });
    if all_nocase {
        let count: i64 = conn.query_row(
            "SELECT (SELECT COUNT(*) FROM plays) + (SELECT COUNT(*) FROM listens) +
                    (SELECT COUNT(*) FROM dj_bans) + (SELECT COUNT(*) FROM sounds) +
                    (SELECT COUNT(*) FROM ratings) + (SELECT COUNT(*) FROM tracks)",
            [],
            |r| r.get(0),
        )?;
        if count == 0 {
            conn.execute("INSERT OR REPLACE INTO meta (k, v) VALUES (?1, '1')", [NOCASE_META_KEY])?;
            return Ok(());
        }
    }

    let mut canonical: HashMap<String, String> = HashMap::new();

    // 1. Tracks: keep newest mtime/data and earliest added date.
    let mut tracks_merged: HashMap<String, (String, i64, i64, i64, String)> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT rel, size, mtime, added, data FROM tracks")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?)))?;
        for row in rows {
            let (rel, size, mtime, added, data) = row?;
            let key = rel.to_lowercase();
            match tracks_merged.get_mut(&key) {
                Some(cur) => {
                    cur.3 = cur.3.min(added);
                    if (mtime, added) > (cur.2, cur.3) {
                        cur.0 = rel;
                        cur.1 = size;
                        cur.2 = mtime;
                        cur.4 = data;
                    }
                }
                None => {
                    tracks_merged.insert(key, (rel, size, mtime, added, data));
                }
            }
        }
    }
    for (key, (rel, _, _, added, data)) in &mut tracks_merged {
        if let Ok(mut t) = serde_json::from_str::<Track>(data) {
            if t.rel != *rel || t.added != *added {
                t.rel = rel.clone();
                t.added = *added;
                if let Ok(fixed) = serde_json::to_string(&t) {
                    *data = fixed;
                }
            }
        }
        canonical.insert(key.clone(), rel.clone());
    }

    // 2. Ratings: keep latest `updated` (ties broken by higher `stars`).
    let mut ratings_merged: HashMap<String, (String, i64, i64)> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT rel, stars, updated FROM ratings")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
        for row in rows {
            let (rel, stars, updated) = row?;
            if stars <= 0 {
                continue;
            }
            let stars = stars.min(5);
            let key = rel.to_lowercase();
            match ratings_merged.get_mut(&key) {
                Some(cur) if (updated, stars) > (cur.2, cur.1) => *cur = (rel, stars, updated),
                Some(_) => {}
                None => {
                    ratings_merged.insert(key, (rel, stars, updated));
                }
            }
        }
    }

    // 3. Plays: sum `count` across duplicate capitalizations and keep `max(last)`.
    let mut plays_merged: HashMap<String, (String, i64, i64)> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT rel, count, last FROM plays")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
        for row in rows {
            let (rel, count, last) = row?;
            let key = rel.to_lowercase();
            match plays_merged.get_mut(&key) {
                Some(cur) => {
                    if last >= cur.2 {
                        cur.0 = rel;
                        cur.2 = last;
                    }
                    cur.1 += count.max(0);
                }
                None => {
                    plays_merged.insert(key, (rel, count.max(0), last));
                }
            }
        }
    }

    // 4. Listens (plays & skips): deduplicate by (lower_rel, at, source), preserving skips.
    let mut listens_merged: HashMap<(String, i64, String), (String, i64)> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT rel, at, source, skipped FROM listens")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))?;
        for row in rows {
            let (rel, at, source, skipped) = row?;
            let key = (rel.to_lowercase(), at, source);
            match listens_merged.get_mut(&key) {
                Some(cur) => cur.1 = cur.1.max(skipped),
                None => {
                    listens_merged.insert(key, (rel, skipped));
                }
            }
        }
    }

    // 5. DJ bans: keep latest `at`.
    let mut bans_merged: HashMap<String, (String, i64)> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT rel, at FROM dj_bans")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (rel, at) = row?;
            let key = rel.to_lowercase();
            match bans_merged.get_mut(&key) {
                Some(cur) if at >= cur.1 => *cur = (rel, at),
                Some(_) => {}
                None => {
                    bans_merged.insert(key, (rel, at));
                }
            }
        }
    }

    // 6. Sound features: keep highest analysis version (preferring non-empty JSON).
    let mut sounds_merged: HashMap<String, (String, i64, String)> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT rel, version, json FROM sounds")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?;
        for row in rows {
            let (rel, version, json) = row?;
            let key = rel.to_lowercase();
            let valid = json != "{}" && !json.is_empty();
            match sounds_merged.get_mut(&key) {
                Some(cur) => {
                    let cur_valid = cur.2 != "{}" && !cur.2.is_empty();
                    if (version, valid) > (cur.1, cur_valid) {
                        *cur = (rel, version, json);
                    }
                }
                None => {
                    sounds_merged.insert(key, (rel, version, json));
                }
            }
        }
    }

    let tx = conn.transaction()?;
    tx.execute_batch(
        "DROP TABLE tracks;
         DROP TABLE ratings;
         DROP TABLE plays;
         DROP TABLE listens;
         DROP TABLE dj_bans;
         DROP TABLE sounds;",
    )?;
    tx.execute_batch(SCHEMA)?;
    {
        let mut st = tx.prepare("INSERT INTO tracks (rel, size, mtime, added, data) VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for (rel, size, mtime, added, data) in tracks_merged.values() {
            st.execute(params![rel, size, mtime, added, data])?;
        }
    }
    {
        let mut st = tx.prepare("INSERT INTO ratings (rel, stars, updated) VALUES (?1, ?2, ?3)")?;
        for (key, (rel, stars, updated)) in &ratings_merged {
            let r = canonical.entry(key.clone()).or_insert_with(|| rel.clone());
            st.execute(params![r.as_str(), stars, updated])?;
        }
    }
    {
        let mut st = tx.prepare("INSERT INTO plays (rel, count, last) VALUES (?1, ?2, ?3)")?;
        for (key, (rel, count, last)) in &plays_merged {
            let r = canonical.entry(key.clone()).or_insert_with(|| rel.clone());
            st.execute(params![r.as_str(), count, last])?;
        }
    }
    {
        let mut st = tx.prepare("INSERT INTO listens (rel, at, source, skipped) VALUES (?1, ?2, ?3, ?4)")?;
        for ((key, at, source), (rel, skipped)) in &listens_merged {
            let r = canonical.entry(key.clone()).or_insert_with(|| rel.clone());
            st.execute(params![r.as_str(), at, source, skipped])?;
        }
    }
    {
        let mut st = tx.prepare("INSERT INTO dj_bans (rel, at) VALUES (?1, ?2)")?;
        for (key, (rel, at)) in &bans_merged {
            let r = canonical.entry(key.clone()).or_insert_with(|| rel.clone());
            st.execute(params![r.as_str(), at])?;
        }
    }
    {
        let mut st = tx.prepare("INSERT INTO sounds (rel, version, json) VALUES (?1, ?2, ?3)")?;
        for (key, (rel, version, json)) in &sounds_merged {
            let r = canonical.entry(key.clone()).or_insert_with(|| rel.clone());
            st.execute(params![r.as_str(), version, json])?;
        }
    }
    tx.execute("INSERT OR REPLACE INTO meta (k, v) VALUES (?1, '1')", [NOCASE_META_KEY])?;
    tx.commit()?;
    Ok(())
}

fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(p, _)| p)
}

/// A song's title from its file name: "01 - Song.flac", "1-02 Song.flac" and
/// "01 Song.flac" all give "song".
fn title_from_name(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let rest = stem.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-');
    // Only strip a leading number if one was there and a separator follows.
    let rest = if rest.len() < stem.len() && rest.starts_with([' ', '.', '-', '_']) {
        rest.trim_start_matches([' ', '.', '-', '_'])
    } else {
        stem
    };
    fold(rest.trim())
}

/// Artist, album, disc, track: the order an album shelf is in.
pub fn sort_default(tracks: &mut [Track]) {
    fn key(t: &Track) -> (String, String, u32, u32, String) {
        let artist = if t.album_artist.is_empty() { &t.artist } else { &t.album_artist };
        (fold(strip_the(artist)), fold(&t.album), t.disc.unwrap_or(0), t.track.unwrap_or(0), t.rel.to_lowercase())
    }
    tracks.sort_by_cached_key(key);
}

fn strip_the(s: &str) -> &str {
    s.strip_prefix("The ").or_else(|| s.strip_prefix("the ")).unwrap_or(s)
}

/// Lower case without accents, for matching and sorting.
pub fn fold(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

fn read_track(root: &Path, f: &FileEntry, added: i64) -> Track {
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::tag::Accessor;
    let path = root.join(&f.rel);
    let stem = Path::new(&f.rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = Path::new(&f.rel).extension().map(|s| s.to_string_lossy().to_uppercase()).unwrap_or_default();
    let mut t = Track { rel: f.rel.clone(), title: stem, codec: ext, added, size: f.size, mtime: f.mtime, ..Default::default() };
    // Folder names as a fallback: Artist/Album/track.
    let parts: Vec<&str> = f.rel.split('/').collect();
    if parts.len() >= 3 {
        t.artist = parts[parts.len() - 3].to_string();
        t.album = parts[parts.len() - 2].to_string();
    } else if parts.len() == 2 {
        t.album = parts[0].to_string();
    }
    let Ok(tagged) = lofty::read_from_path(&path) else { return t };
    let props = tagged.properties();
    t.duration_ms = props.duration().as_millis() as u64;
    t.sample_rate = props.sample_rate().unwrap_or(0);
    t.bits = props.bit_depth().unwrap_or(0);
    t.channels = props.channels().unwrap_or(0);
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        let s = |v: Option<std::borrow::Cow<'_, str>>| v.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
        if let Some(v) = s(tag.title()) {
            t.title = v;
        }
        if let Some(v) = s(tag.artist()) {
            t.artist = v;
        }
        if let Some(v) = s(tag.album()) {
            t.album = v;
        }
        if let Some(v) = s(tag.genre()) {
            t.genre = v;
        }
        if let Some(v) = tag.get_string(&lofty::tag::ItemKey::AlbumArtist) {
            t.album_artist = v.trim().to_string();
        }
        t.year = tag.year();
        t.track = tag.track();
        t.disc = tag.disk();
    }
    t
}

#[cfg(test)]
mod tests {
    #[test]
    fn sleep_sounds_never_count_and_devices_share_the_choice() {
        let dir = tempfile::tempdir().unwrap();
        let mut pc = LibraryDb::open(&dir.path().join("pc.db")).unwrap();
        let mut phone = LibraryDb::open(&dir.path().join("phone.db")).unwrap();
        let (noise, song) = ("Sleep/Rain/01 - Rain.flac", "Sleepers/Album/01 - Song.flac");
        phone.set_play_counts(&[(noise.into(), 300, 50), (song.into(), 2, 50)]).unwrap();
        pc.set_sleep_folder("Sleep", true, 100).unwrap();

        // The phone's old counts stay out, and a folder that only starts
        // with the same letters still counts.
        pc.merge_from(&phone).unwrap();
        assert_eq!(pc.plays().unwrap(), HashMap::from([(song.to_string(), (2, 50))]));

        // The phone learns of the choice and stops counting, old plays too.
        let before = phone.fingerprint().unwrap();
        phone.merge_from(&pc).unwrap();
        assert_ne!(phone.fingerprint().unwrap(), before);
        phone.record_play(&noise.to_uppercase(), 200).unwrap();
        phone.record_listen(noise, 200, "app", true).unwrap();
        assert_eq!(phone.plays().unwrap().len(), 1);
        assert!(phone.listens().unwrap().is_empty());

        // Turned off later on the phone: the PC's older choice doesn't win.
        phone.set_sleep_folder("sleep", false, 300).unwrap();
        phone.merge_from(&pc).unwrap();
        assert!(phone.sleep_folder_names().unwrap().is_empty());
        pc.merge_from(&phone).unwrap();
        assert!(pc.sleep_folder_names().unwrap().is_empty());
        pc.record_play(noise, 400).unwrap();
        assert!(pc.plays().unwrap().contains_key(noise));
    }

    #[test]
    fn phone_and_pc_merge_ratings_plays_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut pc = LibraryDb::open(&dir.path().join("pc.db")).unwrap();
        let mut phone = LibraryDb::open(&dir.path().join("phone.db")).unwrap();
        pc.set_ratings(&[("a.flac".into(), 3, 100), ("b.flac".into(), 5, 100)]).unwrap();
        pc.set_play_counts(&[("a.flac".into(), 10, 50)]).unwrap();
        phone.set_ratings(&[("a.flac".into(), 4, 200), ("b.flac".into(), 1, 50)]).unwrap();
        phone.set_play_counts(&[("a.flac".into(), 12, 300)]).unwrap();
        phone.record_listen("a.flac", 300, "app", false).unwrap();

        // The PC's snapshot travels as a copy.
        let snap = dir.path().join("snap.db");
        phone.snapshot_to(&snap).unwrap();
        let theirs = LibraryDb::open(&snap).unwrap();
        assert_eq!(pc.merge_from(&theirs).unwrap(), 1, "only the newer rating comes across");
        let r = pc.ratings().unwrap();
        assert_eq!(r["a.flac"].0, 4);
        assert_eq!(r["b.flac"].0, 5);
        assert_eq!(pc.plays().unwrap()["a.flac"], (12, 300));
        assert_eq!(pc.listens().unwrap()["a.flac"].last_full, Some(300));
        // Nothing new the second time.
        assert_eq!(pc.merge_from(&theirs).unwrap(), 0);
        assert_eq!(pc.fingerprint().unwrap(), pc.fingerprint().unwrap());

        // Cleared on the phone later: the PC clears it too, and the PC's
        // older 5 stars don't come back to the phone.
        phone.set_ratings(&[("b.flac".into(), 0, 400)]).unwrap();
        assert!(!phone.ratings().unwrap().contains_key("b.flac"));
        let before = pc.fingerprint().unwrap();
        phone.snapshot_to(&dir.path().join("snap2.db")).unwrap();
        pc.merge_from(&LibraryDb::open(&dir.path().join("snap2.db")).unwrap()).unwrap();
        assert!(!pc.ratings().unwrap().contains_key("b.flac"));
        assert_ne!(pc.fingerprint().unwrap(), before);
        phone.set_ratings(&[("b.flac".into(), 0, 400)]).unwrap();
        let pc_snap = dir.path().join("pc-snap.db");
        let mut pc_old = LibraryDb::open(&dir.path().join("pc-old.db")).unwrap();
        pc_old.set_ratings(&[("b.flac".into(), 5, 100)]).unwrap();
        pc_old.snapshot_to(&pc_snap).unwrap();
        phone.merge_from(&LibraryDb::open(&pc_snap).unwrap()).unwrap();
        assert!(!phone.ratings().unwrap().contains_key("b.flac"));
    }

    #[test]
    fn the_phones_old_names_follow_renames() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("music");
        std::fs::create_dir_all(root.join("A")).unwrap();
        for (n, b) in [("01 x.flac", "one"), ("02 y.flac", "two!"), ("p.flac", "three"), ("q.flac", "four")] {
            std::fs::write(root.join("A").join(n), b).unwrap();
        }
        let mut pc = LibraryDb::open(&dir.path().join("pc.db")).unwrap();
        pc.refresh(&root, &|_, _| {}).unwrap();
        let mut phone = LibraryDb::open(&dir.path().join("phone.db")).unwrap();
        phone.set_ratings(&[("A/01 x.flac".into(), 5, 100), ("A/p.flac".into(), 4, 100), ("Gone/z.flac".into(), 2, 100)]).unwrap();
        phone.set_play_counts(&[("A/02 y.flac".into(), 3, 50)]).unwrap();
        // Renamed twice on the PC, and p and q swapped.
        let mut go = |pairs: &[(&str, &str)]| {
            let moves: Vec<crate::organize::Move> =
                pairs.iter().map(|(a, b)| crate::organize::Move { from: a.to_string(), to: b.to_string() }).collect();
            let index = pc.load().unwrap();
            let r = crate::organize::apply(pc.conn_mut(), &root, &index, &moves, "t").unwrap();
            let done: Vec<(String, String)> = r.moved.iter().map(|m| (m.from.clone(), m.to.clone())).collect();
            assert_eq!(done.len(), pairs.len());
            pc.rename_rels(&done).unwrap();
        };
        go(&[("A/01 x.flac", "A/1 x.flac"), ("A/02 y.flac", "A/2 y.flac"), ("A/p.flac", "A/q.flac"), ("A/q.flac", "A/p.flac")]);
        go(&[("A/1 x.flac", "A/1 - x.flac")]);
        let moved = pc.moved_on().unwrap();
        assert_eq!(moved.len(), 3, "{moved:?}");
        assert_eq!(moved["a/01 x.flac"], "A/1 - x.flac");
        assert_eq!(moved["a/1 x.flac"], "A/1 - x.flac");
        pc.merge_from(&phone).unwrap();
        let r = pc.ratings().unwrap();
        assert_eq!(r["A/1 - x.flac"].0, 5);
        assert!(!r.contains_key("A/01 x.flac"));
        assert_eq!(r["Gone/z.flac"].0, 2, "unknown names are kept as they are");
        assert_eq!(pc.plays().unwrap()["A/2 y.flac"], (3, 50));
        assert_eq!(pc.plays().unwrap().len(), 1);
    }

    use super::*;

    #[test]
    fn ratings_follow_songs_renamed_outside_the_app() {
        let lib = tempfile::tempdir().unwrap();
        let dbdir = tempfile::tempdir().unwrap();
        let dir = lib.path().join("Brooke Candy/CANDYLAND");
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["01 Lollipop.flac", "01 ATM.flac", "01 Intro.flac", "02 Intro.flac", "03 Keep.flac"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        let mut db = LibraryDb::open(&dbdir.path().join("lib.db")).unwrap();
        db.refresh(lib.path(), &|_, _| {}).unwrap();
        let a = |f: &str| format!("Brooke Candy/CANDYLAND/{f}");
        db.set_ratings(&[(a("01 Lollipop.flac"), 5, 1), (a("01 ATM.flac"), 4, 1), (a("01 Intro.flac"), 3, 1), (a("03 Keep.flac"), 2, 1)]).unwrap();
        db.record_play(&a("01 Lollipop.flac"), 100).unwrap();
        // Renamed by a script: numbered properly. Two songs called Intro.
        for (from, to) in [("01 Lollipop.flac", "03 - Lollipop.flac"), ("01 ATM.flac", "05 - ATM.flac"), ("01 Intro.flac", "01 - Intro.flac"), ("02 Intro.flac", "02 - Intro.flac")] {
            std::fs::rename(dir.join(from), dir.join(to)).unwrap();
        }
        let (_, r) = db.refresh(lib.path(), &|_, _| {}).unwrap();
        assert_eq!(r.followed, 2);
        let ratings = db.ratings().unwrap();
        assert_eq!(ratings.get(&a("03 - Lollipop.flac")).map(|x| x.0), Some(5));
        assert_eq!(ratings.get(&a("05 - ATM.flac")).map(|x| x.0), Some(4));
        assert_eq!(ratings.get(&a("03 Keep.flac")).map(|x| x.0), Some(2));
        // Ambiguous: left where it was rather than guessed.
        assert_eq!(ratings.get(&a("01 Intro.flac")).map(|x| x.0), Some(3));
        assert_eq!(db.plays().unwrap()[&a("03 - Lollipop.flac")], (1, 100));
        // Nothing more to follow the second time.
        assert_eq!(db.refresh(lib.path(), &|_, _| {}).unwrap().1.followed, 0);
    }

    #[test]
    fn titles_from_file_names() {
        assert_eq!(title_from_name("A/B/01 - Song.flac"), "song");
        assert_eq!(title_from_name("A/B/1-02 Song.flac"), "song");
        assert_eq!(title_from_name("A/B/01 Fuck the Pain Away.flac"), "fuck the pain away");
        assert_eq!(title_from_name("A/B/1999.flac"), "1999");
        assert_eq!(title_from_name("A/B/07 - 1999.flac"), "1999");
        assert_eq!(title_from_name("A/B/Song.flac"), "song");
    }

    #[test]
    fn indexes_and_rescans_only_changes() {
        let lib = tempfile::tempdir().unwrap();
        let dbdir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("Artist/Album")).unwrap();
        std::fs::write(lib.path().join("Artist/Album/01 One.flac"), b"not really flac").unwrap();
        std::fs::write(lib.path().join("Artist/Album/02 Two.mp3"), b"x").unwrap();
        let mut db = LibraryDb::open(&dbdir.path().join("lib.db")).unwrap();
        let (tracks, r) = db.refresh(lib.path(), &|_, _| {}).unwrap();
        assert_eq!((r.added, r.updated, r.removed), (2, 0, 0));
        assert_eq!(tracks[0].title, "01 One");
        assert_eq!(tracks[0].artist, "Artist");
        assert_eq!(tracks[0].album, "Album");
        assert_eq!(tracks[0].codec, "FLAC");

        let (_, r) = db.refresh(lib.path(), &|_, _| {}).unwrap();
        assert_eq!((r.added, r.updated, r.removed), (0, 0, 0));
        std::fs::remove_file(lib.path().join("Artist/Album/02 Two.mp3")).unwrap();
        let (tracks, r) = db.refresh(lib.path(), &|_, _| {}).unwrap();
        assert_eq!((r.removed, tracks.len()), (1, 1));
        assert_eq!(LibraryDb::open(&dbdir.path().join("lib.db")).unwrap().load().unwrap().len(), 1);
        db.record_play("Artist/Album/01 One.flac", 100).unwrap();
        db.record_play("Artist/Album/01 One.flac", 50).unwrap();
        assert_eq!(db.plays().unwrap()["Artist/Album/01 One.flac"], (2, 100));

        // Listens: the same one twice counts once; moves carry them along.
        assert!(db.record_listen("Artist/Album/01 One.flac", 10, "ipod", true).unwrap());
        assert!(!db.record_listen("Artist/Album/01 One.flac", 10, "ipod", true).unwrap());
        db.record_listen("Artist/Album/01 One.flac", 20, "app", false).unwrap();
        db.set_dj_ban(&["Artist/Album/01 One.flac".into()], true, 5).unwrap();
        db.rename_rels(&[("Artist/Album/01 One.flac".into(), "Artist/Album/1 One.flac".into())]).unwrap();
        let l = db.listens().unwrap();
        assert_eq!(l["artist/album/1 one.flac"], Listens { skips: vec![10], last_full: Some(20) });
        assert_eq!(db.dj_bans().unwrap(), vec!["Artist/Album/1 One.flac".to_string()]);
        db.forgive_skips("Artist/Album/1 One.flac").unwrap();
        assert!(db.listens().unwrap()["artist/album/1 one.flac"].skips.is_empty());
    }

    #[test]
    fn folding_and_sorting() {
        assert_eq!(fold("Beyoncé"), "beyonce");
        let mut v = vec![
            Track { rel: "b".into(), artist: "The Zombies".into(), album: "A".into(), ..Default::default() },
            Track { rel: "a".into(), artist: "Yes".into(), album: "B".into(), track: Some(2), ..Default::default() },
            Track { rel: "c".into(), artist: "Yes".into(), album: "B".into(), track: Some(1), ..Default::default() },
        ];
        sort_default(&mut v);
        assert_eq!(v.iter().map(|t| t.rel.as_str()).collect::<Vec<_>>(), ["c", "a", "b"]);
    }

    #[test]
    fn folder_capitalization_changes_preserve_all_history() {
        let lib = tempfile::tempdir().unwrap();
        let dbdir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("band name/first record")).unwrap();
        std::fs::write(lib.path().join("band name/first record/01 Song.flac"), b"audio").unwrap();

        let mut db = LibraryDb::open(&dbdir.path().join("lib.db")).unwrap();
        let (tracks, _) = db.refresh(lib.path(), &|_, _| {}).unwrap();
        assert_eq!(tracks.len(), 1);
        let orig_added = tracks[0].added;

        // Write history under varied folder capitalization.
        db.set_ratings(&[("BAND NAME/first record/01 Song.flac".into(), 4, 100)]).unwrap();
        db.set_ratings(&[("Band Name/First Record/01 Song.flac".into(), 5, 200)]).unwrap();
        assert_eq!(db.ratings().unwrap().len(), 1);
        assert_eq!(db.ratings().unwrap().values().next().copied(), Some((5, 200)));

        db.record_play("band name/first record/01 Song.flac", 110).unwrap();
        db.record_play("BAND NAME/FIRST RECORD/01 SONG.FLAC", 220).unwrap();
        assert_eq!(db.plays().unwrap().len(), 1);
        assert_eq!(db.plays().unwrap().values().next().copied(), Some((2, 220)));

        assert!(db.record_listen("band name/first record/01 Song.flac", 50, "app", true).unwrap());
        // Same listen under different folder case is ignored.
        assert!(!db.record_listen("BAND NAME/FIRST RECORD/01 SONG.FLAC", 50, "app", true).unwrap());
        assert!(db.record_listen("Band Name/First Record/01 Song.flac", 60, "ipod", false).unwrap());

        db.set_sound("band name/first record/01 Song.flac", 1, "{\"tempo\":120}").unwrap();
        db.set_sound("BAND NAME/FIRST RECORD/01 Song.flac", 2, "{\"tempo\":122}").unwrap();
        assert_eq!(db.sounds().unwrap().len(), 1);
        assert_eq!(db.sounds().unwrap()["band name/first record/01 song.flac"].0, 2);

        db.set_dj_ban(&["BAND NAME/FIRST RECORD/01 Song.flac".into()], true, 80).unwrap();
        assert_eq!(db.dj_bans().unwrap().len(), 1);

        // forgive_skips matches regardless of folder capitalization.
        db.forgive_skips("Band Name/FIRST RECORD/01 Song.flac").unwrap();
        let l = db.listens().unwrap();
        assert_eq!(l["band name/first record/01 song.flac"], Listens { skips: vec![], last_full: Some(60) });

        // Add another skip, then rename folder capitalization via rename_rels.
        db.record_listen("band name/first record/01 Song.flac", 70, "app", true).unwrap();
        db.rename_rels(&[("band name/first record/01 Song.flac".into(), "Band Name/First Record/01 Song.flac".into())])
            .unwrap();
        assert_eq!(db.load().unwrap()[0].rel, "Band Name/First Record/01 Song.flac");
        assert_eq!(db.ratings().unwrap().get("Band Name/First Record/01 Song.flac"), Some(&(5, 200)));
        assert_eq!(db.plays().unwrap().get("Band Name/First Record/01 Song.flac"), Some(&(2, 220)));
        assert_eq!(db.dj_bans().unwrap(), vec!["Band Name/First Record/01 Song.flac".to_string()]);
        assert_eq!(db.listens().unwrap()["band name/first record/01 song.flac"].skips, vec![70]);

        // Rename folder capitalization on disk (via a temporary name so case-insensitive FS works too) and rescan.
        let tmp = lib.path().join("band_tmp");
        std::fs::rename(lib.path().join("band name"), &tmp).unwrap();
        std::fs::create_dir_all(lib.path().join("BAND NAME")).unwrap();
        std::fs::rename(tmp.join("first record"), lib.path().join("BAND NAME/FIRST RECORD")).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);

        let (tracks, rep) = db.refresh(lib.path(), &|_, _| {}).unwrap();
        assert_eq!((tracks.len(), rep.removed), (1, 0));
        assert_eq!(tracks[0].rel, "BAND NAME/FIRST RECORD/01 Song.flac");
        assert_eq!(tracks[0].added, orig_added);
        assert_eq!(db.ratings().unwrap().get("BAND NAME/FIRST RECORD/01 Song.flac"), Some(&(5, 200)));
        assert_eq!(db.plays().unwrap().get("BAND NAME/FIRST RECORD/01 Song.flac"), Some(&(2, 220)));
        assert_eq!(db.listens().unwrap()["band name/first record/01 song.flac"], Listens { skips: vec![70], last_full: Some(60) });
    }

    #[test]
    fn migrates_case_sensitive_duplicates_without_losing_history() {
        let dbdir = tempfile::tempdir().unwrap();
        let db_path = dbdir.path().join("legacy.db");
        {
            // Build a legacy database without COLLATE NOCASE and with duplicate rows differing in folder capitalization.
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE plays (rel TEXT PRIMARY KEY, count INTEGER NOT NULL, last INTEGER NOT NULL);
                 CREATE TABLE listens (rel TEXT NOT NULL, at INTEGER NOT NULL, source TEXT NOT NULL, skipped INTEGER NOT NULL, PRIMARY KEY (rel, at, source));
                 CREATE TABLE dj_bans (rel TEXT PRIMARY KEY, at INTEGER NOT NULL);
                 CREATE TABLE sounds (rel TEXT PRIMARY KEY, version INTEGER NOT NULL, json TEXT NOT NULL);
                 CREATE TABLE ratings (rel TEXT PRIMARY KEY, stars INTEGER NOT NULL, updated INTEGER NOT NULL);
                 CREATE TABLE meta (k TEXT PRIMARY KEY, v TEXT NOT NULL);
                 CREATE TABLE tracks (rel TEXT PRIMARY KEY, size INTEGER NOT NULL, mtime INTEGER NOT NULL, added INTEGER NOT NULL, data TEXT NOT NULL);",
            )
            .unwrap();
            let t_old = Track { rel: "artist/album/01 Song.flac".into(), title: "Song".into(), added: 100, mtime: 150, size: 10, ..Default::default() };
            let t_new = Track { rel: "Artist/Album/01 Song.flac".into(), title: "Song".into(), added: 200, mtime: 300, size: 10, ..Default::default() };
            conn.execute("INSERT INTO tracks VALUES (?1, 10, 150, 100, ?2)", params![t_old.rel, serde_json::to_string(&t_old).unwrap()]).unwrap();
            conn.execute("INSERT INTO tracks VALUES (?1, 10, 300, 200, ?2)", params![t_new.rel, serde_json::to_string(&t_new).unwrap()]).unwrap();

            conn.execute("INSERT INTO ratings VALUES ('artist/album/01 Song.flac', 3, 100)", []).unwrap();
            conn.execute("INSERT INTO ratings VALUES ('Artist/Album/01 Song.flac', 5, 250)", []).unwrap();

            conn.execute("INSERT INTO plays VALUES ('artist/album/01 Song.flac', 3, 120)", []).unwrap();
            conn.execute("INSERT INTO plays VALUES ('ARTIST/ALBUM/01 SONG.FLAC', 4, 280)", []).unwrap();

            conn.execute("INSERT INTO listens VALUES ('artist/album/01 Song.flac', 10, 'app', 1)", []).unwrap();
            conn.execute("INSERT INTO listens VALUES ('Artist/Album/01 Song.flac', 10, 'app', 1)", []).unwrap();
            conn.execute("INSERT INTO listens VALUES ('ARTIST/ALBUM/01 SONG.FLAC', 20, 'ipod', 1)", []).unwrap();
            conn.execute("INSERT INTO listens VALUES ('artist/album/01 Song.flac', 30, 'app', 0)", []).unwrap();

            conn.execute("INSERT INTO dj_bans VALUES ('artist/album/01 Song.flac', 40)", []).unwrap();
            conn.execute("INSERT INTO dj_bans VALUES ('ARTIST/ALBUM/01 SONG.FLAC', 90)", []).unwrap();

            conn.execute("INSERT INTO sounds VALUES ('artist/album/01 Song.flac', 1, '{\"tempo\":100}')", []).unwrap();
            conn.execute("INSERT INTO sounds VALUES ('ARTIST/ALBUM/01 SONG.FLAC', 1, '{}')", []).unwrap();
        }

        let db = LibraryDb::open(&db_path).unwrap();
        let tracks = db.load().unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].rel, "Artist/Album/01 Song.flac");
        assert_eq!(tracks[0].added, 100);
        assert_eq!(tracks[0].mtime, 300);

        let ratings = db.ratings().unwrap();
        assert_eq!(ratings.len(), 1);
        assert_eq!(ratings.get("Artist/Album/01 Song.flac"), Some(&(5, 250)));

        let plays = db.plays().unwrap();
        assert_eq!(plays.len(), 1);
        assert_eq!(plays.get("Artist/Album/01 Song.flac"), Some(&(7, 280)));

        let listens = db.listens().unwrap();
        assert_eq!(listens.len(), 1);
        let mut skips = listens["artist/album/01 song.flac"].skips.clone();
        skips.sort();
        assert_eq!(skips, vec![10, 20]);
        assert_eq!(listens["artist/album/01 song.flac"].last_full, Some(30));

        assert_eq!(db.dj_bans().unwrap(), vec!["Artist/Album/01 Song.flac".to_string()]);
        assert_eq!(db.sounds().unwrap()["artist/album/01 song.flac"], (1, "{\"tempo\":100}".into()));
    }

    #[test]
    fn reindex_returns_only_changed_rows() {
        let lib = tempfile::tempdir().unwrap();
        let dbdir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("Artist/Album")).unwrap();
        for f in ["01 One.flac", "02 Two.flac", "03 Three.flac"] {
            std::fs::write(lib.path().join("Artist/Album").join(f), f).unwrap();
        }
        let mut db = LibraryDb::open(&dbdir.path().join("lib.db")).unwrap();
        db.refresh(lib.path(), &|_, _| {}).unwrap();

        std::fs::write(lib.path().join("Artist/Album/02 Two.flac"), b"updated contents").unwrap();
        let changed = db.reindex(lib.path(), &["Artist/Album/02 Two.flac".into()]).unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].rel, "Artist/Album/02 Two.flac");
        assert_eq!(changed[0].size, 16);
        assert_eq!(db.load().unwrap().len(), 3);
    }

    #[test]
    fn songs_the_other_side_couldnt_hear_dont_count_as_heard() {
        let dir = tempfile::tempdir().unwrap();
        let mut pc = LibraryDb::open(&dir.path().join("pc.db")).unwrap();
        let mut phone = LibraryDb::open(&dir.path().join("phone.db")).unwrap();
        pc.set_sound("A/heard on the pc.flac", 2, "{\"v\":2}").unwrap();
        pc.set_sound("A/older on the pc.flac", 1, "{\"v\":1}").unwrap();
        for rel in ["a/heard on the pc.flac", "A/older on the pc.flac", "A/new.flac"] {
            phone.set_sound(rel, 2, "{}").unwrap();
        }
        pc.merge_from_changed(&phone).unwrap();
        let s = pc.sounds().unwrap();
        assert_eq!(s["a/heard on the pc.flac"], (2, "{\"v\":2}".into()));
        assert_eq!(s["a/older on the pc.flac"], (1, "{\"v\":1}".into()));
        assert!(!s.contains_key("a/new.flac"));
        phone.merge_from_changed(&pc).unwrap();
        assert_eq!(phone.sounds().unwrap()["a/heard on the pc.flac"], (2, "{\"v\":2}".into()));
    }

    #[test]
    fn merge_from_and_copy_history_and_unicode_case() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = LibraryDb::open(&dir.path().join("a.db")).unwrap();
        let mut b = LibraryDb::open(&dir.path().join("b.db")).unwrap();

        a.set_ratings(&[("Artist/Album/01.flac".into(), 4, 100)]).unwrap();
        a.set_play_counts(&[("Artist/Album/01.flac".into(), 2, 500)]).unwrap();
        a.set_sound("Artist/Album/01.flac", 1, "{\"v\":1}").unwrap();

        b.set_ratings(&[("artist/album/01.flac".into(), 5, 200)]).unwrap();
        // Higher play count, older timestamp: must keep newer timestamp (500).
        b.set_play_counts(&[("artist/album/01.flac".into(), 5, 300)]).unwrap();
        b.set_sound("artist/album/01.flac", 2, "{\"v\":2}").unwrap();

        let changed = a.merge_from_changed(&b).unwrap();
        assert_eq!(changed, vec![("artist/album/01.flac".into(), 5)]);
        assert_eq!(a.plays().unwrap()["Artist/Album/01.flac"], (5, 500));
        assert_eq!(a.sounds().unwrap()["artist/album/01.flac"], (2, "{\"v\":2}".into()));

        // copy_history copies to kept duplicate while leaving the source intact for Undo.
        a.set_ratings(&[("Dup/01.flac".into(), 3, 50)]).unwrap();
        a.set_play_counts(&[("Dup/01.flac".into(), 4, 90)]).unwrap();
        a.copy_history(&[("Dup/01.flac".into(), "Keep/01.flac".into())]).unwrap();
        assert_eq!(a.ratings().unwrap().get("Keep/01.flac"), Some(&(3, 50)));
        assert_eq!(a.ratings().unwrap().get("Dup/01.flac"), Some(&(3, 50)));
        assert_eq!(a.plays().unwrap().get("Keep/01.flac"), Some(&(4, 90)));

        // Non-ASCII folder capitalization change does not leave duplicate tracks rows.
        let lib = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("É artist/Album")).unwrap();
        std::fs::write(lib.path().join("É artist/Album/01.flac"), b"abc").unwrap();
        a.refresh(lib.path(), &|_, _| {}).unwrap();
        a.set_ratings(&[("É artist/Album/01.flac".into(), 4, 123)]).unwrap();
        let renamed_lib = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(renamed_lib.path().join("é artist/Album")).unwrap();
        std::fs::write(renamed_lib.path().join("é artist/Album/01.flac"), b"abc").unwrap();
        let (tracks, _) = a.refresh(renamed_lib.path(), &|_, _| {}).unwrap();
        let matching: Vec<_> = tracks.iter().filter(|t| t.rel.to_lowercase().starts_with("é artist/")).collect();
        assert_eq!(matching.len(), 1, "{matching:?}");
        assert_eq!(matching[0].rel, "é artist/Album/01.flac");
        assert_eq!(a.ratings().unwrap().get("é artist/Album/01.flac"), Some(&(4, 123)));
    }
}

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
  rel TEXT PRIMARY KEY,
  count INTEGER NOT NULL,
  last INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS listens (
  rel TEXT NOT NULL,
  at INTEGER NOT NULL,
  source TEXT NOT NULL,
  skipped INTEGER NOT NULL,
  PRIMARY KEY (rel, at, source)
);
CREATE TABLE IF NOT EXISTS dj_bans (
  rel TEXT PRIMARY KEY,
  at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sounds (
  rel TEXT PRIMARY KEY,
  version INTEGER NOT NULL,
  json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS ratings (
  rel TEXT PRIMARY KEY,
  stars INTEGER NOT NULL,
  updated INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS meta (
  k TEXT PRIMARY KEY,
  v TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS tracks (
  rel TEXT PRIMARY KEY,
  size INTEGER NOT NULL,
  mtime INTEGER NOT NULL,
  added INTEGER NOT NULL,
  data TEXT NOT NULL
);
";

pub struct LibraryDb {
    conn: Connection,
}

impl LibraryDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let conn = Connection::open(path)?;
        // Background jobs (the CD rip watcher, the DJ) share the database
        // with the window: wait for a moment instead of failing with
        // "database is locked".
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        crate::tags::init_journal(&conn)?;
        crate::organize::init_journal(&conn)?;
        Ok(Self { conn })
    }

    /// Count a play in the app's own player.
    pub fn record_play(&self, rel: &str, at: i64) -> Result<()> {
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
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare(
                "INSERT INTO plays (rel, count, last) VALUES (?1, ?2, ?3)
                 ON CONFLICT(rel) DO UPDATE SET count = excluded.count, last = max(last, excluded.last)",
            )?;
            for (rel, n, last) in rows {
                st.execute(params![rel, n, last])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Plays in the app's own player: rel -> (count, last played).
    pub fn plays(&self) -> Result<HashMap<String, (u32, i64)>> {
        let mut st = self.conn.prepare("SELECT rel, count, last FROM plays")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)? as u32, r.get::<_, i64>(2)?))))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Star ratings (1-5), the app's own: rel -> (stars, when set).
    pub fn ratings(&self) -> Result<HashMap<String, (u8, i64)>> {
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
            let mut del = tx.prepare("DELETE FROM ratings WHERE rel = ?1")?;
            for (rel, stars, at) in rows {
                if *stars == 0 {
                    del.execute([rel])?;
                } else {
                    set.execute(params![rel, (*stars).min(5), at])?;
                }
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
        let mut out: HashMap<String, Listens> = HashMap::new();
        let mut st = self.conn.prepare("SELECT rel, at, skipped FROM listens")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, bool>(2)?)))?;
        for row in rows {
            let (rel, at, skipped) = row?;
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

    /// Follow songs the app moved: keep their index entry (and date added)
    /// and play counts under the new path.
    pub fn rename_rels(&mut self, moves: &[(String, String)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for (from, to) in moves {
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
                tx.execute("INSERT OR REPLACE INTO tracks (rel, size, mtime, added, data) VALUES (?1, ?2, ?3, ?4, ?5)", params![to, size, mtime, added, serde_json::to_string(&t)?])?;
            }
            tx.execute("UPDATE OR REPLACE plays SET rel = ?2 WHERE rel = ?1", params![from, to])?;
            tx.execute("UPDATE OR REPLACE ratings SET rel = ?2 WHERE rel = ?1", params![from, to])?;
            tx.execute("UPDATE OR REPLACE listens SET rel = ?2 WHERE rel = ?1", params![from, to])?;
            tx.execute("UPDATE OR REPLACE dj_bans SET rel = ?2 WHERE rel = ?1", params![from, to])?;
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
        let mut out: Vec<String> = Vec::new();
        for table in ["ratings", "plays", "listens", "dj_bans"] {
            let mut st = self.conn.prepare(&format!("SELECT DISTINCT rel FROM {table}"))?;
            for rel in st.query_map([], |r| r.get::<_, String>(0))? {
                let rel = rel?;
                if fold(parent_of(&rel)) == want && !present.contains(&rel.to_lowercase()) && !out.contains(&rel) {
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
            if from == to {
                continue;
            }
            for table in ["ratings", "plays", "listens", "dj_bans"] {
                n += tx.execute(&format!("UPDATE OR IGNORE {table} SET rel = ?2 WHERE rel = ?1"), params![from, to])?;
            }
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
    /// their size and modified time say.
    pub fn reindex(&mut self, root: &Path, rels: &[String]) -> Result<Vec<Track>> {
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
            }
        }
        tx.commit()?;
        self.load()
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
        let mut known: HashMap<String, (u64, i64, i64)> = HashMap::new();
        {
            let mut st = self.conn.prepare("SELECT rel, size, mtime, added FROM tracks")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)? as u64, r.get(2)?, r.get(3)?))))?;
            for r in rows {
                let (k, v) = r?;
                known.insert(k, v);
            }
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let todo: Vec<&FileEntry> = files
            .iter()
            .filter(|f| known.get(&f.rel).is_none_or(|&(size, mtime, _)| size != f.size || mtime != f.mtime))
            .collect();
        let done = std::sync::atomic::AtomicUsize::new(0);
        let total = todo.len();
        let read: Vec<Track> = todo
            .par_iter()
            .map(|f| {
                let added = known.get(&f.rel).map_or(f.mtime.min(now), |k| k.2);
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
                if known.contains_key(&t.rel) {
                    report.updated += 1;
                } else {
                    report.added += 1;
                }
                up.execute(params![t.rel, t.size as i64, t.mtime, t.added, serde_json::to_string(t)?])?;
            }
            let present: std::collections::HashSet<&str> = files.iter().map(|f| f.rel.as_str()).collect();
            let mut del = tx.prepare("DELETE FROM tracks WHERE rel = ?1")?;
            for k in known.keys() {
                if !present.contains(k.as_str()) {
                    del.execute([k])?;
                    report.removed += 1;
                }
            }
        }
        tx.commit()?;
        report.renames = self.follow_outside_renames()?;
        report.followed = report.renames.len();
        Ok((self.load()?, report))
    }

    /// Ratings, play counts, listens and DJ bans are kept by file path, so a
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
            for table in ["ratings", "plays", "listens", "dj_bans"] {
                let mut st = self.conn.prepare(&format!("SELECT DISTINCT rel FROM {table}"))?;
                for rel in st.query_map([], |r| r.get::<_, String>(0))? {
                    let rel = rel?;
                    if !present.contains(&rel.to_lowercase()) && seen.insert(rel.clone()) {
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
            for table in ["ratings", "plays", "listens", "dj_bans"] {
                tx.execute(&format!("UPDATE OR IGNORE {table} SET rel = ?2 WHERE rel = ?1"), params![from, to])?;
            }
        }
        tx.commit()?;
        Ok(pairs)
    }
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
}

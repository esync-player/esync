//! SQLite manifest: what was synced where, and playlist snapshots.
//!
//! One database per device profile, stored on the PC (not on the iPod).

use crate::tagcache::Stats;
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// One library file and the copy of it on the device, as of the last sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mapping {
    pub src_rel: String,
    pub dev_rel: String,
    pub src_size: u64,
    pub src_mtime: i64,
    pub dev_size: u64,
    pub dev_mtime: i64,
    pub hash: Option<String>,
    /// How the device file was produced: "copy", or a transcode profile name.
    #[serde(default = "copy_variant")]
    pub variant: String,
}

fn copy_variant() -> String {
    "copy".into()
}

pub struct Manifest {
    conn: Connection,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
-- With WAL, NORMAL can lose the last commits on a power cut but never
-- corrupts the database; the sync re-adopts any files it forgot.
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS mapping (
    src_rel   TEXT PRIMARY KEY,
    dev_rel   TEXT NOT NULL,
    dev_key   TEXT NOT NULL UNIQUE,  -- lower-cased dev_rel (FAT is case-insensitive)
    src_size  INTEGER NOT NULL,
    src_mtime INTEGER NOT NULL,
    dev_size  INTEGER NOT NULL,
    dev_mtime INTEGER NOT NULL,
    hash      TEXT,
    variant   TEXT NOT NULL DEFAULT 'copy'
);
CREATE TABLE IF NOT EXISTS playlist_base (
    name  TEXT NOT NULL,
    pos   INTEGER NOT NULL,
    track TEXT NOT NULL,
    PRIMARY KEY (name, pos)
);
CREATE TABLE IF NOT EXISTS playlist_meta (
    name      TEXT PRIMARY KEY,
    synced_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);
-- Last known Rockbox runtime stats, so a database rebuild can't lose them.
CREATE TABLE IF NOT EXISTS device_stats (
    dev_key    TEXT PRIMARY KEY,
    path       TEXT NOT NULL,
    playcount  INTEGER NOT NULL,
    rating     INTEGER NOT NULL,
    playtime   INTEGER NOT NULL,
    lastplayed INTEGER NOT NULL
);
-- Play count all sides (iPod, Winamp, the app's player) were given at the
-- last sync, per library file (lower-cased path).
CREATE TABLE IF NOT EXISTS play_base (
    src_key TEXT PRIMARY KEY,
    plays   INTEGER NOT NULL
);
-- Star rating (0-5) both sides agreed on at the last sync, per library file.
CREATE TABLE IF NOT EXISTS rating_base (
    src_rel TEXT PRIMARY KEY,
    stars   INTEGER NOT NULL
);
"#;

impl Manifest {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        // v0.1 manifests predate transcoding.
        let has_variant = conn.prepare("SELECT variant FROM mapping LIMIT 0").is_ok();
        if !has_variant {
            conn.execute_batch("ALTER TABLE mapping ADD COLUMN variant TEXT NOT NULL DEFAULT 'copy'")?;
        }
        Ok(Self { conn })
    }

    pub fn mappings(&self) -> Result<Vec<Mapping>> {
        let mut st = self.conn.prepare(
            "SELECT src_rel, dev_rel, src_size, src_mtime, dev_size, dev_mtime, hash, variant FROM mapping ORDER BY src_rel",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Mapping {
                src_rel: r.get(0)?,
                dev_rel: r.get(1)?,
                src_size: r.get::<_, i64>(2)? as u64,
                src_mtime: r.get(3)?,
                dev_size: r.get::<_, i64>(4)? as u64,
                dev_mtime: r.get(5)?,
                hash: r.get(6)?,
                variant: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// A checksum of every mapping. It changes whenever a sync records,
    /// moves or removes a file, so a preview can tell it has gone stale.
    pub fn fingerprint(&self) -> Result<String> {
        let mut h = blake3::Hasher::new();
        for m in self.mappings()? {
            h.update(serde_json::to_string(&m)?.as_bytes());
            h.update(b"\n");
        }
        Ok(h.finalize().to_hex().to_string())
    }

    /// Start a transaction; writes until [`commit`](Self::commit) land together.
    pub fn begin(&self) -> Result<()> {
        if self.conn.is_autocommit() {
            self.conn.execute_batch("BEGIN")?;
        }
        Ok(())
    }

    pub fn commit(&self) -> Result<()> {
        if !self.conn.is_autocommit() {
            self.conn.execute_batch("COMMIT")?;
        }
        Ok(())
    }

    pub fn upsert(&self, m: &Mapping) -> Result<()> {
        // Both statements or neither, inside or outside a batch transaction.
        self.conn.execute_batch("SAVEPOINT upsert")?;
        let r = self.upsert_inner(m);
        self.conn.execute_batch(if r.is_ok() { "RELEASE upsert" } else { "ROLLBACK TO upsert; RELEASE upsert" })?;
        r
    }

    fn upsert_inner(&self, m: &Mapping) -> Result<()> {
        // A different source may previously have owned this device path.
        self.conn.execute(
            "DELETE FROM mapping WHERE dev_key = ?1 AND src_rel <> ?2",
            params![crate::fatname::fat_key(&m.dev_rel), m.src_rel],
        )?;
        self.conn.execute(
            "INSERT INTO mapping (src_rel, dev_rel, dev_key, src_size, src_mtime, dev_size, dev_mtime, hash, variant)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(src_rel) DO UPDATE SET dev_rel = excluded.dev_rel, dev_key = excluded.dev_key,
               src_size = excluded.src_size, src_mtime = excluded.src_mtime, dev_size = excluded.dev_size,
               dev_mtime = excluded.dev_mtime, hash = COALESCE(excluded.hash, mapping.hash),
               variant = excluded.variant",
            params![
                m.src_rel,
                m.dev_rel,
                crate::fatname::fat_key(&m.dev_rel),
                m.src_size as i64,
                m.src_mtime,
                m.dev_size as i64,
                m.dev_mtime,
                m.hash,
                m.variant
            ],
        )?;
        Ok(())
    }

    pub fn remove(&self, src_rel: &str) -> Result<()> {
        self.conn.execute("DELETE FROM mapping WHERE src_rel = ?1", params![src_rel])?;
        Ok(())
    }

    /// A library file the app renamed from `from` to `to` (`to_size` and
    /// `to_mtime` are the renamed file's). Its play-count and rating
    /// baselines follow it. If its contents also changed (the album fixer
    /// writes track numbers, then renames), the sync could no longer tell it
    /// was moved and would delete the iPod copy and copy the song again,
    /// losing its iPod play count, so its sync record follows it too and the
    /// next sync updates the iPod copy where it is. A plain rename is left to
    /// the sync, which moves the iPod copy to the new name.
    pub fn follow_library_move(&mut self, from: &str, to: &str, to_size: u64, to_mtime: i64) -> Result<bool> {
        Ok(self.follow_library_moves(&[(from.to_string(), to.to_string(), to_size, to_mtime)])? > 0)
    }

    /// [`Self::follow_library_move`] for songs moved together (they may have
    /// swapped names): all or none of it is saved. `moves` is (from, to, the
    /// file's size and modified time now). Returns how many sync records moved.
    pub fn follow_library_moves(&mut self, moves: &[(String, String, u64, i64)]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let pairs: Vec<(String, String)> = moves.iter().map(|m| (m.0.clone(), m.1.clone())).collect();
        for (from, to) in crate::organize::record_steps(&pairs) {
            tx.execute("UPDATE OR REPLACE rating_base SET src_rel = ?2 WHERE src_rel = ?1", params![from, to])?;
            tx.execute("UPDATE OR REPLACE play_base SET src_key = ?2 WHERE src_key = ?1", params![from.to_lowercase(), to.to_lowercase()])?;
        }
        let mut moved = 0;
        for (from, to, to_size, to_mtime) in moves {
            let rec: Option<(i64, i64)> = tx
                .query_row("SELECT src_size, src_mtime FROM mapping WHERE src_rel = ?1", params![from], |r| Ok((r.get(0)?, r.get(1)?)))
                .ok();
            let taken: bool = tx.query_row("SELECT COUNT(*) FROM mapping WHERE src_rel = ?1", params![to], |r| r.get::<_, i64>(0))? > 0;
            if let Some((size, mtime)) = rec {
                if !taken && !(size as u64 == *to_size && crate::scan::mtime_matches(mtime, *to_mtime)) {
                    tx.execute("UPDATE mapping SET src_rel = ?2 WHERE src_rel = ?1", params![from, to])?;
                    moved += 1;
                }
            }
        }
        tx.commit()?;
        Ok(moved)
    }

    pub fn remove_by_dev(&self, dev_rel: &str) -> Result<()> {
        self.conn.execute("DELETE FROM mapping WHERE dev_key = ?1", params![crate::fatname::fat_key(dev_rel)])?;
        Ok(())
    }

    pub fn playlist_base(&self, name: &str) -> Result<Option<Vec<String>>> {
        let synced: Option<i64> = self
            .conn
            .query_row("SELECT synced_at FROM playlist_meta WHERE name = ?1", params![name], |r| r.get(0))
            .optional()?;
        if synced.is_none() {
            return Ok(None);
        }
        let mut st = self.conn.prepare("SELECT track FROM playlist_base WHERE name = ?1 ORDER BY pos")?;
        let rows = st.query_map(params![name], |r| r.get(0))?;
        Ok(Some(rows.collect::<std::result::Result<_, _>>()?))
    }

    pub fn set_playlist_base(&mut self, name: &str, tracks: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM playlist_base WHERE name = ?1", params![name])?;
        for (i, t) in tracks.iter().enumerate() {
            tx.execute("INSERT INTO playlist_base (name, pos, track) VALUES (?1, ?2, ?3)", params![name, i as i64, t])?;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        tx.execute(
            "INSERT INTO playlist_meta (name, synced_at) VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET synced_at = excluded.synced_at",
            params![name, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Forget a playlist's snapshot (it was deleted or renamed in the app).
    pub fn delete_playlist_base(&mut self, name: &str) -> Result<()> {
        self.conn.execute("DELETE FROM playlist_base WHERE name = ?1", params![name])?;
        self.conn.execute("DELETE FROM playlist_meta WHERE name = ?1", params![name])?;
        Ok(())
    }

    /// Saved iPod stats keyed by `fat_key(dev_rel)`: (Rockbox path, stats).
    pub fn device_stats(&self) -> Result<HashMap<String, (String, Stats)>> {
        let mut st = self.conn.prepare("SELECT dev_key, path, playcount, rating, playtime, lastplayed FROM device_stats")?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, (r.get::<_, String>(1)?, Stats { playcount: r.get(2)?, rating: r.get(3)?, playtime: r.get(4)?, lastplayed: r.get(5)? })))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Replace the saved iPod stats. Rows with no stats are not stored.
    pub fn set_device_stats(&mut self, rows: &[(String, String, Stats)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM device_stats", [])?;
        {
            let mut st = tx.prepare("INSERT OR REPLACE INTO device_stats (dev_key, path, playcount, rating, playtime, lastplayed) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
            for (key, path, s) in rows.iter().filter(|r| !r.2.is_empty()) {
                st.execute(params![key, path, s.playcount, s.rating, s.playtime, s.lastplayed])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn rating_bases(&self) -> Result<HashMap<String, u8>> {
        let mut st = self.conn.prepare("SELECT src_rel, stars FROM rating_base")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u8>(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn set_rating_bases(&mut self, rows: &[(String, u8)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare("INSERT INTO rating_base (src_rel, stars) VALUES (?1, ?2) ON CONFLICT(src_rel) DO UPDATE SET stars = excluded.stars")?;
            for (k, v) in rows {
                st.execute(params![k, v])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Combined play counts given to every side at the last sync, by
    /// lower-cased library path.
    pub fn play_bases(&self) -> Result<HashMap<String, u32>> {
        let mut st = self.conn.prepare("SELECT src_key, plays FROM play_base")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u32)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn set_play_bases(&mut self, rows: &[(String, u32)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare("INSERT INTO play_base (src_key, plays) VALUES (?1, ?2) ON CONFLICT(src_key) DO UPDATE SET plays = excluded.plays")?;
            for (k, v) in rows {
                st.execute(params![k, v])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_kv(&self, k: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT v FROM kv WHERE k = ?1", params![k], |r| r.get(0)).optional()?)
    }

    pub fn set_kv(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute("INSERT INTO kv (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v", params![k, v])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_round_trip() {
        let m = Manifest::in_memory().unwrap();
        let a = Mapping {
            src_rel: "A/b.flac".into(),
            dev_rel: "Music/A/b.flac".into(),
            src_size: 10,
            src_mtime: 5,
            dev_size: 10,
            dev_mtime: 5,
            hash: None,
            variant: "copy".into(),
        };
        m.upsert(&a).unwrap();
        assert_eq!(m.mappings().unwrap(), vec![a.clone()]);
        // Another source taking the same (case-insensitive) device path evicts the old one.
        let b = Mapping { src_rel: "a/B.flac".into(), dev_rel: "Music/a/B.flac".into(), ..a };
        m.upsert(&b).unwrap();
        assert_eq!(m.mappings().unwrap(), vec![b]);
    }

    #[test]
    fn playlist_snapshot() {
        let mut m = Manifest::in_memory().unwrap();
        assert_eq!(m.playlist_base("Liked Songs").unwrap(), None);
        m.set_playlist_base("Liked Songs", &[]).unwrap();
        assert_eq!(m.playlist_base("Liked Songs").unwrap(), Some(vec![]));
        m.set_playlist_base("Liked Songs", &["x".into(), "y".into()]).unwrap();
        assert_eq!(m.playlist_base("Liked Songs").unwrap(), Some(vec!["x".into(), "y".into()]));
    }

    #[test]
    fn library_moves_follow_only_when_contents_changed() {
        let mut m = Manifest::in_memory().unwrap();
        let base = Mapping {
            src_rel: "A/01 One.flac".into(),
            dev_rel: "Music/A/1 - One.flac".into(),
            src_size: 10,
            src_mtime: 1000,
            dev_size: 10,
            dev_mtime: 5,
            hash: None,
            variant: "copy".into(),
        };
        m.upsert(&base).unwrap();
        m.upsert(&Mapping { src_rel: "A/01 Two.flac".into(), dev_rel: "Music/A/1 - Two.flac".into(), ..base.clone() }).unwrap();
        m.set_play_bases(&[("a/01 one.flac".into(), 7)]).unwrap();
        m.set_rating_bases(&[("A/01 One.flac".into(), 4)]).unwrap();
        // Retagged, then renamed: the record follows.
        assert!(m.follow_library_move("A/01 One.flac", "A/01 - One.flac", 10, 5000).unwrap());
        // Only renamed: the sync's own move detection handles it.
        assert!(!m.follow_library_move("A/01 Two.flac", "A/02 - Two.flac", 10, 1000).unwrap());
        let srcs: Vec<String> = m.mappings().unwrap().into_iter().map(|x| x.src_rel).collect();
        assert_eq!(srcs, ["A/01 - One.flac", "A/01 Two.flac"]);
        assert_eq!(m.play_bases().unwrap().get("a/01 - one.flac"), Some(&7));
        assert_eq!(m.rating_bases().unwrap().get("A/01 - One.flac"), Some(&4));
        // Two songs swapped names: each keeps its own counts.
        m.set_play_bases(&[("a/x.flac".into(), 3), ("a/y.flac".into(), 9)]).unwrap();
        m.follow_library_moves(&[("A/x.flac".into(), "A/y.flac".into(), 1, 1), ("A/y.flac".into(), "A/x.flac".into(), 2, 2)]).unwrap();
        let plays = m.play_bases().unwrap();
        assert_eq!((plays.get("a/y.flac"), plays.get("a/x.flac")), (Some(&3), Some(&9)));
    }
}

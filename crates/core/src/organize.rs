//! Tidying the music folder: file names from tags, and setting duplicates
//! aside. Both are moves within the library drive, journaled so they can be
//! undone. Nothing is ever deleted: "removed" duplicates go to a hidden
//! `.rbsync-removed` folder in the library, which scans and syncs skip.
//!
//! Moves keep each file's modified time, so the sync sees a renamed song as
//! moved (not new) and renames it on the iPod instead of copying it again.

use crate::library::{fold, Track};
use crate::{Error, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const REMOVED_DIR: &str = ".rbsync-removed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    /// Library-relative, `/`-separated.
    pub from: String,
    pub to: String,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS move_batches (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  label TEXT NOT NULL,
  undone INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS moves (
  batch INTEGER NOT NULL,
  seq INTEGER NOT NULL,
  src TEXT NOT NULL,
  dst TEXT NOT NULL
);
";

pub fn init_journal(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

fn abs(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').filter(|p| !p.is_empty()).fold(root.to_path_buf(), |p, part| p.join(part))
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(d, _)| d)
}

/// One path component, safe on Windows and FAT: no reserved characters, no
/// trailing dots or spaces, not too long.
pub fn clean_component(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| match c {
            // The library standard: ":" becomes "-", other reserved characters "_".
            ':' => '-',
            '<' | '>' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }
    if out.chars().count() > 100 {
        out = out.chars().take(100).collect::<String>().trim_end_matches(['.', ' ']).to_string();
    }
    let upper = out.to_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem) || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        out.push('_');
    }
    if out.is_empty() {
        "Unknown".into()
    } else {
        out
    }
}

/// Where a song belongs: `Album Artist/Album/[Disc-]NN - Title.ext` (the
/// library standard, see [`crate::standard`]). The disc
/// number is only used when the album has more than one disc.
pub fn target_rel(t: &Track, multi_disc: bool) -> String {
    let artist = if !t.album_artist.is_empty() { &t.album_artist } else if !t.artist.is_empty() { &t.artist } else { "Unknown Artist" };
    let album = if t.album.is_empty() { "Unknown Album" } else { &t.album };
    let ext = Path::new(&t.rel).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let num = match (multi_disc, t.disc, t.track) {
        (true, Some(d), Some(n)) => format!("{d}-{n:02} - "),
        (_, _, Some(n)) => format!("{n:02} - "),
        _ => String::new(),
    };
    let name = clean_component(&format!("{num}{}", t.title));
    format!("{}/{}/{name}.{ext}", clean_component(artist), clean_component(album))
}

/// Renames that would put `songs` where their tags say. `all` is the whole
/// library, to avoid landing on songs that stay put.
pub fn plan_tidy(songs: &[&Track], all: &[Track]) -> Vec<Move> {
    let album_key = |t: &Track| (fold(if t.album_artist.is_empty() { &t.artist } else { &t.album_artist }), fold(&t.album));
    let mut discs: HashMap<(String, String), HashSet<u32>> = HashMap::new();
    for t in all {
        discs.entry(album_key(t)).or_default().insert(t.disc.unwrap_or(1));
    }
    let moving: HashSet<&str> = songs.iter().map(|t| t.rel.as_str()).collect();
    // Paths that stay taken: everything not being moved.
    let mut taken: HashSet<String> = all.iter().filter(|t| !moving.contains(t.rel.as_str())).map(|t| t.rel.to_lowercase()).collect();
    let mut out = Vec::new();
    for t in songs {
        let multi = discs.get(&album_key(t)).is_some_and(|d| d.len() > 1);
        let want = target_rel(t, multi);
        if want == t.rel {
            taken.insert(want.to_lowercase());
            continue;
        }
        let (stem, ext) = want.rsplit_once('.').unwrap_or((&want, ""));
        let mut to = want.clone();
        let mut n = 2;
        while taken.contains(&to.to_lowercase()) {
            to = format!("{stem} ({n}).{ext}");
            n += 1;
        }
        taken.insert(to.to_lowercase());
        if to != t.rel {
            out.push(Move { from: t.rel.clone(), to });
        }
    }
    out
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MoveReport {
    pub batch: Option<i64>,
    /// Song moves done (not counting covers and other files that followed).
    pub moved: Vec<Move>,
    pub skipped: Vec<(String, String)>,
}

fn stamp(path: &Path) -> Option<(u64, i64)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64))
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Ensure every parent folder segment of `to` has the exact capitalization
/// requested when renaming a file in-place on a case-insensitive filesystem.
fn ensure_parent_case(root: &Path, from: &str, to: &str) -> Result<()> {
    let fc: Vec<&str> = from.split('/').collect();
    let tc: Vec<&str> = to.split('/').collect();
    let mut dir = root.to_path_buf();
    for (i, want) in tc.iter().enumerate().take(tc.len().saturating_sub(1)) {
        let candidate = dir.join(want);
        if dir.is_dir() {
            let names: Vec<String> = std::fs::read_dir(&dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            if names.iter().any(|n| n == want) {
                dir.push(want);
                continue;
            }
            // Only true on a case-insensitive filesystem (NTFS/APFS/FAT32) when
            // the same directory already exists under different casing.
            if candidate.is_dir() && fc.get(i).is_some_and(|f| f.eq_ignore_ascii_case(want) || f.to_lowercase() == want.to_lowercase()) {
                if let Some(actual) = names.into_iter().find(|n| n.to_lowercase() == want.to_lowercase()) {
                    let tmp = dir.join(format!(".~rbsync-dir-{actual}"));
                    std::fs::rename(dir.join(&actual), &tmp)?;
                    if let Err(e) = std::fs::rename(&tmp, &candidate) {
                        // Don't leave the whole folder under the temporary name.
                        let _ = std::fs::rename(&tmp, dir.join(&actual));
                        return Err(e.into());
                    }
                    dir.push(want);
                    continue;
                }
            }
        }
        std::fs::create_dir_all(&candidate)?;
        dir.push(want);
    }
    Ok(())
}

/// Move one file, never over another. A case-only rename goes through a
/// temporary name, which Windows needs.
fn move_file(root: &Path, from: &str, to: &str) -> Result<()> {
    ensure_parent_case(root, from, to)?;
    let (src, dst) = (abs(root, from), abs(root, to));
    let case_only = from.to_lowercase() == to.to_lowercase();
    if dst.exists() && !case_only {
        return Err(Error::Other(format!("{to} already exists")));
    }
    if case_only {
        let fname = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if src != dst || fname != dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() {
            let tmp = src.with_file_name(format!(".~rbsync-move-{fname}"));
            std::fs::rename(&src, &tmp)?;
            if let Err(e) = std::fs::rename(&tmp, &dst) {
                let _ = std::fs::rename(&tmp, &src);
                return Err(e.into());
            }
        }
    } else {
        std::fs::rename(&src, &dst)?;
    }
    Ok(())
}

/// `moves` as steps to do one after the other in a record keyed by path, for
/// moves that happened together on disk: when a song moves to a path another
/// song leaves later in the list (two songs swapping names), the other one
/// steps aside to a temporary key first, so the two are never mixed up.
pub fn record_steps(moves: &[(String, String)]) -> Vec<(String, String)> {
    let mut taken: HashSet<String> = HashSet::new();
    let mut aside = Vec::new();
    let mut steps = Vec::new();
    for (i, (from, to)) in moves.iter().enumerate() {
        if taken.contains(&from.to_lowercase()) && !to.starts_with(REMOVED_DIR) {
            let key = format!(".~rbsync-swap/{i}");
            aside.push((from.clone(), key.clone()));
            steps.push((key, to.clone()));
        } else {
            steps.push((from.clone(), to.clone()));
        }
        if from.to_lowercase() != to.to_lowercase() {
            taken.insert(to.to_lowercase());
        }
    }
    aside.extend(steps);
    aside
}

/// Execute `moves` safely by ordering chains first and breaking swap cycles
/// through temporary sibling files. Returns `(succeeded, skipped)`.
fn run_ordered_moves(root: &Path, moves: Vec<Move>) -> (Vec<Move>, Vec<(String, String)>) {
    let (ordered, cycles) = crate::standard::order_moves(moves);
    let mut moved = Vec::new();
    let mut skipped = Vec::new();
    for m in ordered {
        match move_file(root, &m.from, &m.to) {
            Ok(()) => moved.push(m),
            Err(e) => skipped.push((m.from, e.to_string())),
        }
    }
    if !cycles.is_empty() {
        let cycle_froms: HashSet<String> = cycles.iter().map(|m| m.from.to_lowercase()).collect();
        let blocked: Option<String> = cycles
            .iter()
            .find(|m| !cycle_froms.contains(&m.to.to_lowercase()) && abs(root, &m.to).exists())
            .map(|m| m.to.clone());
        if let Some(bad_to) = blocked {
            for m in cycles {
                skipped.push((m.from, format!("{bad_to} already exists")));
            }
        } else {
            let mut parked: Vec<(Move, std::path::PathBuf, std::path::PathBuf)> = Vec::new();
            let mut park_err = None;
            for (idx, m) in cycles.iter().enumerate() {
                let src = abs(root, &m.from);
                let fname = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let tmp = src.with_file_name(format!(".~rbsync-swap-{idx}-{fname}"));
                match std::fs::rename(&src, &tmp) {
                    Ok(()) => parked.push((m.clone(), src, tmp)),
                    Err(e) => {
                        park_err = Some((m.from.clone(), e.to_string()));
                        break;
                    }
                }
            }
            if let Some((failed_from, msg)) = park_err {
                for (_, src, tmp) in parked.into_iter().rev() {
                    let _ = std::fs::rename(&tmp, &src);
                }
                for m in cycles {
                    let why = if m.from == failed_from { msg.clone() } else { "stopped because another swap step failed".into() };
                    skipped.push((m.from, why));
                }
            } else {
                let mut failed = None;
                let mut placed = 0;
                for (m, _, tmp) in &parked {
                    let dst = abs(root, &m.to);
                    let r = ensure_parent_case(root, &m.from, &m.to).and_then(|()| {
                        if dst.exists() {
                            return Err(Error::Other(format!("{} already exists", m.to)));
                        }
                        Ok(std::fs::rename(tmp, &dst)?)
                    });
                    if let Err(e) = r {
                        failed = Some((m.from.clone(), e.to_string()));
                        break;
                    }
                    placed += 1;
                }
                match failed {
                    None => moved.extend(parked.into_iter().map(|(m, _, _)| m)),
                    // One song couldn't take its new name. Its old name may
                    // already belong to another song of the swap, so put them
                    // all back rather than write one over the other.
                    Some((failed_from, msg)) => {
                        for (m, _, tmp) in &parked[..placed] {
                            let _ = std::fs::rename(abs(root, &m.to), tmp);
                        }
                        for (m, src, tmp) in parked {
                            if !src.exists() {
                                let _ = std::fs::rename(&tmp, &src);
                            }
                            let why = if m.from == failed_from { msg.clone() } else { "stopped because another swap step failed".into() };
                            skipped.push((m.from, why));
                        }
                    }
                }
            }
        }
    }
    (moved, skipped)
}

fn is_audio(rel: &str) -> bool {
    crate::scan::is_audio(rel.rsplit('/').next().unwrap_or(rel))
}

/// Do `moves` (checking each file is unchanged since `index` was scanned),
/// bring along covers and other files from folders left with no songs, drop
/// emptied folders, and journal it all as one undoable batch.
pub fn apply(conn: &mut Connection, root: &Path, index: &[Track], moves: &[Move], label: &str) -> Result<MoveReport> {
    let by_rel: HashMap<&str, &Track> = index.iter().map(|t| (t.rel.as_str(), t)).collect();
    let mut report = MoveReport::default();
    let mut valid = Vec::new();
    for m in moves {
        let ok = by_rel.get(m.from.as_str()).is_some_and(|t| stamp(&abs(root, &m.from)) == Some((t.size, t.mtime)));
        if !ok {
            report.skipped.push((m.from.clone(), "changed or moved since the last scan; rescan first".into()));
            continue;
        }
        valid.push(m.clone());
    }
    let (mut done, skipped) = run_ordered_moves(root, valid);
    report.moved = done.clone();
    report.skipped.extend(skipped);
    // Folders that lost all their songs, and where those songs went.
    let mut dest_of: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    for m in &report.moved {
        dest_of.entry(parent(&m.from).to_string()).or_default().insert(parent(&m.to).to_string());
    }
    for (dir, dests) in dest_of {
        let d = abs(root, &dir);
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let entries: Vec<_> = rd.flatten().collect();
        if entries.iter().any(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(true) || is_audio(&e.file_name().to_string_lossy())) {
            continue; // still has songs or subfolders: leave the rest alone
        }
        if dests.len() == 1 {
            let target = dests.into_iter().next().expect("one");
            for e in entries {
                let name = e.file_name().to_string_lossy().into_owned();
                let (from, to) = (if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") }, if target.is_empty() { name.clone() } else { format!("{target}/{name}") });
                if !abs(root, &to).exists() && move_file(root, &from, &to).is_ok() {
                    done.push(Move { from, to });
                }
            }
        }
        // Remove the folder (and empty parents) only if nothing is left.
        let mut p = d;
        while p != root && std::fs::remove_dir(&p).is_ok() {
            match p.parent() {
                Some(up) => p = up.to_path_buf(),
                None => break,
            }
        }
    }
    if !done.is_empty() {
        let tx = conn.transaction()?;
        tx.execute("INSERT INTO move_batches (at, label) VALUES (?1, ?2)", params![now(), label])?;
        let id = tx.last_insert_rowid();
        for (i, m) in done.iter().enumerate() {
            tx.execute("INSERT INTO moves (batch, seq, src, dst) VALUES (?1, ?2, ?3, ?4)", params![id, i as i64, m.from, m.to])?;
        }
        tx.commit()?;
        report.batch = Some(id);
    }
    Ok(report)
}

#[derive(Debug, Clone, Serialize)]
pub struct Batch {
    pub id: i64,
    pub at: i64,
    pub label: String,
    pub files: usize,
    pub undone: bool,
}

pub fn history(conn: &Connection, limit: usize) -> Result<Vec<Batch>> {
    let mut st = conn.prepare(
        "SELECT b.id, b.at, b.label, b.undone, COUNT(m.seq) FROM move_batches b LEFT JOIN moves m ON m.batch = b.id
         GROUP BY b.id ORDER BY b.id DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit as i64], |r| {
        Ok(Batch { id: r.get(0)?, at: r.get(1)?, label: r.get(2)?, undone: r.get::<_, i64>(3)? != 0, files: r.get::<_, i64>(4)? as usize })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Move everything in `batch` back, newest first. Returns the song moves
/// reversed (from = where it was, to = where it is again).
pub fn undo(conn: &mut Connection, root: &Path, batch: i64) -> Result<MoveReport> {
    let undone: Option<i64> = conn.query_row("SELECT undone FROM move_batches WHERE id = ?1", [batch], |r| r.get(0)).ok();
    match undone {
        None => return Err(Error::Other("That change isn't in the history any more.".into())),
        Some(1) => return Err(Error::Other("That change was already undone.".into())),
        _ => {}
    }
    let mut st = conn.prepare("SELECT src, dst FROM moves WHERE batch = ?1 ORDER BY seq DESC")?;
    let moves: Vec<Move> = st.query_map([batch], |r| Ok(Move { from: r.get(0)?, to: r.get(1)? }))?.filter_map(|r| r.ok()).collect();
    drop(st);
    let mut report = MoveReport::default();
    let mut reversed = Vec::new();
    for m in &moves {
        if !abs(root, &m.to).exists() {
            report.skipped.push((m.to.clone(), "isn't there any more".into()));
            continue;
        }
        reversed.push(Move { from: m.to.clone(), to: m.from.clone() });
    }
    let (done, skipped) = run_ordered_moves(root, reversed);
    report.skipped.extend(skipped);
    let mut emptied: HashSet<String> = HashSet::new();
    for m in done {
        emptied.insert(parent(&m.from).to_string());
        if is_audio(&m.to) {
            report.moved.push(m);
        }
    }
    for dir in emptied {
        let mut p = abs(root, &dir);
        while p != root && std::fs::remove_dir(&p).is_ok() {
            match p.parent() {
                Some(up) => p = up.to_path_buf(),
                None => break,
            }
        }
    }
    conn.execute("UPDATE move_batches SET undone = 1 WHERE id = ?1", [batch])?;
    Ok(report)
}

/// A set of songs that look like the same recording.
#[derive(Debug, Clone, Serialize)]
pub struct DupeGroup {
    /// Best copy first (the one to keep).
    pub songs: Vec<String>,
    /// All copies are on the same album (true duplicates, not the same song
    /// on a compilation).
    pub same_album: bool,
    /// All copies are byte-for-byte the same size and format.
    pub identical: bool,
}

fn quality(t: &Track) -> (u8, u32, u8, u64) {
    let lossless = matches!(t.codec.as_str(), "FLAC" | "WAV" | "AIFF" | "AIF" | "ALAC" | "APE" | "WV");
    (lossless as u8, t.sample_rate, t.bits, t.size)
}

/// Songs with the same artist and title and lengths within 3 seconds.
pub fn find_duplicates(tracks: &[Track]) -> Vec<DupeGroup> {
    let mut by_key: HashMap<(String, String), Vec<&Track>> = HashMap::new();
    for t in tracks {
        if t.title.is_empty() {
            continue;
        }
        let artist = if t.artist.is_empty() { &t.album_artist } else { &t.artist };
        by_key.entry((fold(artist.trim()), fold(t.title.trim()))).or_default().push(t);
    }
    let mut out = Vec::new();
    for (_, mut v) in by_key {
        if v.len() < 2 {
            continue;
        }
        v.sort_by_key(|t| t.duration_ms);
        // Split into runs of similar length.
        let mut runs: Vec<Vec<&Track>> = Vec::new();
        for t in v {
            match runs.last_mut() {
                Some(r) if t.duration_ms.abs_diff(r[0].duration_ms) <= 3000 => r.push(t),
                _ => runs.push(vec![t]),
            }
        }
        for mut r in runs.into_iter().filter(|r| r.len() > 1) {
            r.sort_by(|a, b| quality(b).cmp(&quality(a)).then(a.rel.len().cmp(&b.rel.len())).then(a.rel.cmp(&b.rel)));
            let same_album = r.iter().all(|t| fold(&t.album) == fold(&r[0].album));
            let identical = r.iter().all(|t| t.size == r[0].size && t.codec == r[0].codec);
            out.push(DupeGroup { songs: r.iter().map(|t| t.rel.clone()).collect(), same_album, identical });
        }
    }
    out.sort_by(|a, b| b.same_album.cmp(&a.same_album).then(a.songs[0].to_lowercase().cmp(&b.songs[0].to_lowercase())));
    out
}

/// Moves that set songs aside in the hidden removed-songs folder.
pub fn plan_set_aside(rels: &[String], stamp_label: &str) -> Vec<Move> {
    rels.iter().map(|r| Move { from: r.clone(), to: format!("{REMOVED_DIR}/{stamp_label}/{r}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::LibraryDb;

    fn t(rel: &str, artist: &str, album: &str, title: &str, track: Option<u32>, disc: Option<u32>) -> Track {
        Track { rel: rel.into(), artist: artist.into(), album: album.into(), title: title.into(), track, disc, ..Default::default() }
    }

    #[test]
    fn names_from_tags() {
        let a = t("x/y.FLAC", "AC/DC", "Back in Black", "Hells Bells?", Some(1), Some(1));
        assert_eq!(target_rel(&a, false), "AC_DC/Back in Black/01 - Hells Bells_.flac");
        assert_eq!(target_rel(&a, true), "AC_DC/Back in Black/1-01 - Hells Bells_.flac");
        let b = Track { album_artist: "Various Artists".into(), ..t("z.mp3", "X", "Now...", "Con", None, None) };
        assert_eq!(target_rel(&b, false), "Various Artists/Now/Con_.mp3");
        assert_eq!(clean_component("  a   b. "), "a b");
        assert_eq!(clean_component("Part 1: Intro"), "Part 1- Intro");
    }

    #[test]
    fn plan_avoids_collisions_and_detects_multi_disc() {
        let all = vec![
            t("A/old1.flac", "A", "Al", "Song", Some(1), Some(1)),
            t("A/old2.flac", "A", "Al", "Song", Some(1), Some(2)),
            t("A/Al/01 Same.flac", "A", "Al2", "Same", Some(1), None),
            t("B/x.flac", "A", "Al2", "Same", Some(1), None),
        ];
        let refs: Vec<&Track> = vec![&all[0], &all[1], &all[3]];
        let p = plan_tidy(&refs, &all);
        assert_eq!(
            p,
            vec![
                Move { from: "A/old1.flac".into(), to: "A/Al/1-01 - Song.flac".into() },
                Move { from: "A/old2.flac".into(), to: "A/Al/2-01 - Song.flac".into() },
                Move { from: "B/x.flac".into(), to: "A/Al2/01 - Same.flac".into() },
            ]
        );
    }

    #[test]
    fn moves_with_covers_and_undoes() {
        let lib = tempfile::tempdir().unwrap();
        let dbd = tempfile::tempdir().unwrap();
        let root = lib.path();
        std::fs::create_dir_all(root.join("Messy/Folder")).unwrap();
        std::fs::write(root.join("Messy/Folder/track one.flac"), b"one").unwrap();
        std::fs::write(root.join("Messy/Folder/track two.flac"), b"two").unwrap();
        std::fs::write(root.join("Messy/Folder/cover.jpg"), b"img").unwrap();
        let mut db = LibraryDb::open(&dbd.path().join("l.db")).unwrap();
        let (tracks, _) = db.refresh(root, &|_, _| {}).unwrap();
        let mtime_before = std::fs::metadata(root.join("Messy/Folder/track one.flac")).unwrap().modified().unwrap();
        let moves = vec![
            Move { from: "Messy/Folder/track one.flac".into(), to: "Artist/Album/01 One.flac".into() },
            Move { from: "Messy/Folder/track two.flac".into(), to: "Artist/Album/02 Two.flac".into() },
        ];
        let r = apply(db.conn_mut(), root, &tracks, &moves, "Tidy").unwrap();
        assert_eq!(r.moved.len(), 2, "{:?}", r.skipped);
        assert!(root.join("Artist/Album/cover.jpg").exists(), "cover followed");
        assert!(!root.join("Messy").exists(), "emptied folders removed");
        assert_eq!(std::fs::metadata(root.join("Artist/Album/01 One.flac")).unwrap().modified().unwrap(), mtime_before);

        let h = history(db.conn_mut(), 5).unwrap();
        assert_eq!((h[0].files, h[0].undone), (3, false));
        let u = undo(db.conn_mut(), root, h[0].id).unwrap();
        assert_eq!(u.moved.len(), 2);
        assert!(root.join("Messy/Folder/track one.flac").exists());
        assert!(root.join("Messy/Folder/cover.jpg").exists());
        assert!(!root.join("Artist").exists());
        assert!(undo(db.conn_mut(), root, h[0].id).is_err());
    }

    #[test]
    fn never_overwrites_and_case_only_renames_work() {
        let lib = tempfile::tempdir().unwrap();
        let dbd = tempfile::tempdir().unwrap();
        let root = lib.path();
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("a/x.flac"), b"1").unwrap();
        std::fs::write(root.join("a/y.flac"), b"2").unwrap();
        let mut db = LibraryDb::open(&dbd.path().join("l.db")).unwrap();
        let (tracks, _) = db.refresh(root, &|_, _| {}).unwrap();
        let r = apply(db.conn_mut(), root, &tracks, &[Move { from: "a/x.flac".into(), to: "a/y.flac".into() }], "x").unwrap();
        assert!(r.moved.is_empty());
        assert_eq!(std::fs::read(root.join("a/y.flac")).unwrap(), b"2");
        let r = apply(db.conn_mut(), root, &tracks, &[Move { from: "a/x.flac".into(), to: "a/X.flac".into() }], "x").unwrap();
        assert_eq!(r.moved.len(), 1, "{:?}", r.skipped);
        assert!(std::fs::read_dir(root.join("a")).unwrap().flatten().any(|e| e.file_name() == "X.flac"));
    }

    #[test]
    fn swapped_songs_keep_their_own_history() {
        let lib = tempfile::tempdir().unwrap();
        let dbd = tempfile::tempdir().unwrap();
        let root = lib.path();
        std::fs::write(root.join("x.flac"), b"one").unwrap();
        std::fs::write(root.join("y.flac"), b"three").unwrap();
        let mut db = LibraryDb::open(&dbd.path().join("l.db")).unwrap();
        let (tracks, _) = db.refresh(root, &|_, _| {}).unwrap();
        db.set_ratings(&[("x.flac".into(), 5, 100), ("y.flac".into(), 1, 200)]).unwrap();
        db.record_play("x.flac", 10).unwrap();
        db.record_play("y.flac", 20).unwrap();
        db.record_play("y.flac", 30).unwrap();
        let swap = [Move { from: "x.flac".into(), to: "y.flac".into() }, Move { from: "y.flac".into(), to: "x.flac".into() }];
        let r = apply(db.conn_mut(), root, &tracks, &swap, "swap").unwrap();
        assert_eq!(r.moved.len(), 2, "{:?}", r.skipped);
        assert_eq!(std::fs::read(root.join("y.flac")).unwrap(), b"one");
        let pairs: Vec<(String, String)> = r.moved.iter().map(|m| (m.from.clone(), m.to.clone())).collect();
        db.rename_rels(&pairs).unwrap();
        let plays = db.plays().unwrap();
        assert_eq!((plays["y.flac"], plays["x.flac"]), ((1, 10), (2, 30)));
        let ratings = db.ratings().unwrap();
        assert_eq!((ratings["y.flac"].0, ratings["x.flac"].0), (5, 1));
        let sizes: HashMap<String, u64> = db.load().unwrap().into_iter().map(|t| (t.rel, t.size)).collect();
        assert_eq!((sizes["y.flac"], sizes["x.flac"], sizes.len()), (3, 5, 2));
    }

    #[test]
    fn a_swap_that_fails_puts_every_song_back() {
        let lib = tempfile::tempdir().unwrap();
        let root = lib.path();
        std::fs::write(root.join("a.flac"), b"a").unwrap();
        std::fs::write(root.join("b.flac"), b"b").unwrap();
        std::fs::write(root.join("c.flac"), b"c").unwrap();
        let mv = |f: &str, t: &str| Move { from: f.into(), to: t.into() };
        // Two songs heading for one name can't both get there.
        let (moved, skipped) = run_ordered_moves(root, vec![mv("a.flac", "b.flac"), mv("b.flac", "a.flac"), mv("c.flac", "a.flac")]);
        assert!(moved.is_empty(), "{moved:?}");
        assert_eq!(skipped.len(), 3);
        assert_eq!(std::fs::read(root.join("a.flac")).unwrap(), b"a");
        assert_eq!(std::fs::read(root.join("b.flac")).unwrap(), b"b");
        assert_eq!(std::fs::read(root.join("c.flac")).unwrap(), b"c");
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 3, "no temporary names left");
    }

    #[test]
    fn finds_duplicates_and_picks_best() {
        let mut a = t("A/Al/01 S.mp3", "A", "Al", "Song", Some(1), None);
        a.codec = "MP3".into();
        a.duration_ms = 200_000;
        let mut b = t("A/Al/01 S.flac", "A", "Al", "song", Some(1), None);
        b.codec = "FLAC".into();
        b.duration_ms = 201_500;
        let mut c = t("Comp/x.flac", "A", "Hits", "Song", None, None);
        c.codec = "FLAC".into();
        c.duration_ms = 260_000; // a different (live) version
        let g = find_duplicates(&[a, b, c]);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].songs, ["A/Al/01 S.flac", "A/Al/01 S.mp3"]);
        assert!(g[0].same_album);
        assert_eq!(plan_set_aside(&["A/x.mp3".into()], "2026-12-01")[0].to, ".rbsync-removed/2026-12-01/A/x.mp3");
    }

    #[test]
    fn chained_shifts_and_swaps_apply_and_undo() {
        let lib = tempfile::tempdir().unwrap();
        let dbd = tempfile::tempdir().unwrap();
        let root = lib.path();
        std::fs::create_dir_all(root.join("Artist/Album")).unwrap();
        std::fs::write(root.join("Artist/Album/01.flac"), b"one").unwrap();
        std::fs::write(root.join("Artist/Album/02.flac"), b"two").unwrap();
        let mut db = LibraryDb::open(&dbd.path().join("l.db")).unwrap();
        let (tracks, _) = db.refresh(root, &|_, _| {}).unwrap();

        // Shift chain: 01 -> 02, 02 -> 03.
        let shift = vec![
            Move { from: "Artist/Album/01.flac".into(), to: "Artist/Album/02.flac".into() },
            Move { from: "Artist/Album/02.flac".into(), to: "Artist/Album/03.flac".into() },
        ];
        let r = apply(db.conn_mut(), root, &tracks, &shift, "shift").unwrap();
        assert_eq!(r.moved.len(), 2, "{:?}", r.skipped);
        assert_eq!(std::fs::read(root.join("Artist/Album/02.flac")).unwrap(), b"one");
        assert_eq!(std::fs::read(root.join("Artist/Album/03.flac")).unwrap(), b"two");
        let u = undo(db.conn_mut(), root, r.batch.unwrap()).unwrap();
        assert_eq!(u.moved.len(), 2, "{:?}", u.skipped);
        assert_eq!(std::fs::read(root.join("Artist/Album/01.flac")).unwrap(), b"one");
        assert_eq!(std::fs::read(root.join("Artist/Album/02.flac")).unwrap(), b"two");

        // Swap cycle: 01 <-> 02.
        let (tracks, _) = db.refresh(root, &|_, _| {}).unwrap();
        let swap = vec![
            Move { from: "Artist/Album/01.flac".into(), to: "Artist/Album/02.flac".into() },
            Move { from: "Artist/Album/02.flac".into(), to: "Artist/Album/01.flac".into() },
        ];
        let r = apply(db.conn_mut(), root, &tracks, &swap, "swap").unwrap();
        assert_eq!(r.moved.len(), 2, "{:?}", r.skipped);
        assert_eq!(std::fs::read(root.join("Artist/Album/01.flac")).unwrap(), b"two");
        assert_eq!(std::fs::read(root.join("Artist/Album/02.flac")).unwrap(), b"one");
        let u = undo(db.conn_mut(), root, r.batch.unwrap()).unwrap();
        assert_eq!(u.moved.len(), 2, "{:?}", u.skipped);
        assert_eq!(std::fs::read(root.join("Artist/Album/01.flac")).unwrap(), b"one");
        assert_eq!(std::fs::read(root.join("Artist/Album/02.flac")).unwrap(), b"two");
    }
}

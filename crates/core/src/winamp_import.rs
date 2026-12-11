//! Winamp as an optional neighbour, not a dependency.
//!
//! The app keeps its own ratings, play counts and playlists. Winamp's are
//! brought in once ([`import`]) and can be imported again from Settings, and
//! the app can optionally keep Winamp's ratings and play counts up to date
//! ([`export`]), one way, while Winamp is closed.

use crate::fatname::sanitize_component;
use crate::library::LibraryDb;
use crate::nde::{self, SongField};
use crate::pathmap::pc_abs_to_rel;
use crate::{winamp, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

/// What an import brought in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ImportReport {
    /// Winamp's library was found.
    pub found: bool,
    pub ratings: usize,
    pub plays: usize,
    pub playlists: usize,
    /// Playlists left alone because the app already has one by that name.
    pub playlists_kept: usize,
}

/// Bring Winamp's ratings, play counts and playlists into the app.
///
/// - Ratings: Winamp's rating is taken where the app has none, or (with
///   `overwrite`) where Winamp's was changed more recently than the app's. Winamp's "last updated" date goes
///   with it, so the iPod merge can tell which change is newer.
/// - Play counts: the higher count and the later last-played date win, so
///   nothing is counted twice and nothing is lost.
/// - Playlists: each Winamp playlist is copied into `playlist_dir` as
///   `<title>.m3u8`, unless one by that name is already there. The names
///   stay the same, so the iPod keeps pairing them.
pub fn import(db: &mut LibraryDb, ml_dir: Option<&Path>, playlist_src: Option<&Path>, playlist_dir: &Path, library_root: &str, overwrite: bool) -> Result<ImportReport> {
    let mut report = ImportReport::default();
    if let Some(lib) = ml_dir.map(nde::Library::open).transpose()?.flatten() {
        report.found = true;
        let mine: HashMap<String, (u8, i64)> = db.ratings()?.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
        let plays: HashMap<String, (u32, i64)> = db.plays()?.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
        // Library paths as the app's index spells them.
        let spelled: HashMap<String, String> = db.load()?.into_iter().map(|t| (t.rel.to_lowercase(), t.rel)).collect();
        let mut new_ratings = Vec::new();
        let mut new_plays = Vec::new();
        for song in &lib.songs {
            let Some(rel) = pc_abs_to_rel(&song.filename, library_root) else { continue };
            let lower = rel.to_lowercase();
            let rel = spelled.get(&lower).cloned().unwrap_or(rel);
            let (have, have_at) = mine.get(&lower).copied().unwrap_or((0, 0));
            // Re-importing replaces a rating only with a newer one from
            // Winamp, so it can't undo ratings changed since on the iPod or
            // in the app.
            let newer = song.lastupd.is_some_and(|t| t > have_at);
            if song.rating > 0 && song.rating != have && (have == 0 || (overwrite && newer)) {
                new_ratings.push((rel.clone(), song.rating.min(5), song.lastupd.unwrap_or(0)));
            }
            let (n, last) = plays.get(&lower).copied().unwrap_or((0, 0));
            let w_last = song.lastplay.unwrap_or(0);
            if song.playcount > n || w_last > last {
                new_plays.push((rel, song.playcount.max(n), w_last.max(last)));
            }
        }
        report.ratings = new_ratings.len();
        report.plays = new_plays.len();
        db.set_ratings(&new_ratings)?;
        db.set_play_counts(&new_plays)?;
    }
    if let Some(src) = playlist_src.filter(|d| d.join("playlists.xml").is_file()) {
        report.found = true;
        std::fs::create_dir_all(playlist_dir)?;
        let mut seen = std::collections::HashSet::new();
        for p in winamp::read_index(src)? {
            let name = sanitize_component(p.title.trim());
            if name.is_empty() || !seen.insert(name.to_lowercase()) {
                continue;
            }
            let from = p.path(src);
            if !from.is_file() {
                continue;
            }
            let to = playlist_dir.join(format!("{name}.m3u8"));
            if to.exists() {
                report.playlists_kept += 1;
                continue;
            }
            std::fs::copy(&from, &to)?;
            report.playlists += 1;
        }
    }
    Ok(report)
}

/// Write the app's ratings and play counts into Winamp's library (one way).
/// Only call while Winamp is closed: it rewrites its library when it exits.
/// Returns how many songs changed.
pub fn export(ml_dir: &Path, library_root: &str, ratings: &HashMap<String, (u8, i64)>, plays: &HashMap<String, (u32, i64)>, backup_dir: &Path) -> Result<usize> {
    let Some(mut lib) = nde::Library::open(ml_dir)? else { return Ok(0) };
    let ratings: HashMap<String, u8> = ratings.iter().map(|(k, v)| (k.to_lowercase(), v.0)).collect();
    let plays: HashMap<String, (u32, i64)> = plays.iter().map(|(k, v)| (k.to_lowercase(), *v)).collect();
    let mut fields = Vec::new();
    let mut songs = std::collections::HashSet::new();
    for (i, song) in lib.songs.iter().enumerate() {
        let Some(rel) = pc_abs_to_rel(&song.filename, library_root) else { continue };
        let lower = rel.to_lowercase();
        let stars = ratings.get(&lower).copied().unwrap_or(0);
        if stars != song.rating {
            fields.push((i, SongField::Rating, stars as u32));
            songs.insert(i);
        }
        if let Some(&(n, last)) = plays.get(&lower) {
            if n != song.playcount {
                fields.push((i, SongField::PlayCount, n));
                songs.insert(i);
            }
            if last > song.lastplay.unwrap_or(0) {
                fields.push((i, SongField::LastPlay, last as u32));
                songs.insert(i);
            }
        }
    }
    if !fields.is_empty() {
        lib.set_fields(&fields, backup_dir)?;
    }
    Ok(songs.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_once_and_exports_back() {
        let d = tempfile::tempdir().unwrap();
        let ml = d.path().join("ml");
        std::fs::create_dir_all(&ml).unwrap();
        let (dat, idx) = nde::tests::build();
        std::fs::write(ml.join("main.dat"), dat).unwrap();
        std::fs::write(ml.join("main.idx"), idx).unwrap();
        let w = nde::Library::open(&ml).unwrap().unwrap();
        let root = "D:\\Music";
        let rel0 = pc_abs_to_rel(&w.songs[0].filename, root).unwrap();

        let mut db = LibraryDb::open(&d.path().join("library.db")).unwrap();
        let r = import(&mut db, Some(&ml), None, &d.path().join("pl"), root, false).unwrap();
        assert!(r.found);
        let ratings = db.ratings().unwrap();
        let plays = db.plays().unwrap();
        for s in &w.songs {
            let rel = pc_abs_to_rel(&s.filename, root).unwrap();
            assert_eq!(ratings.get(&rel).map_or(0, |r| r.0), s.rating, "{rel}");
            if s.playcount > 0 {
                assert_eq!(plays.get(&rel).map(|p| p.0), Some(s.playcount), "{rel}");
            }
        }
        // Again: nothing new.
        let again = import(&mut db, Some(&ml), None, &d.path().join("pl"), root, false).unwrap();
        assert_eq!((again.ratings, again.plays), (0, 0));

        // Re-rated in the app since (e.g. from the iPod): importing again
        // from Settings doesn't put Winamp's older rating back.
        let rated = w.songs.iter().find(|s| s.rating > 0).expect("a rated song");
        let rel = pc_abs_to_rel(&rated.filename, root).unwrap();
        let later = rated.lastupd.unwrap_or(0) + 1;
        let other = if rated.rating == 1 { 2 } else { 1 };
        db.set_ratings(&[(rel.clone(), other, later)]).unwrap();
        assert_eq!(import(&mut db, Some(&ml), None, &d.path().join("pl"), root, true).unwrap().ratings, 0);
        assert_eq!(db.ratings().unwrap()[&rel].0, other);
        // An older rating in the app gives way to Winamp's.
        db.set_ratings(&[(rel.clone(), other, 0)]).unwrap();
        if rated.lastupd.is_some() {
            assert_eq!(import(&mut db, Some(&ml), None, &d.path().join("pl"), root, true).unwrap().ratings, 1);
            assert_eq!(db.ratings().unwrap()[&rel].0, rated.rating);
        }

        // Rated 2 in the app, then written back to Winamp.
        db.set_ratings(&[(rel0.clone(), 2, 10)]).unwrap();
        let n = export(&ml, root, &db.ratings().unwrap(), &db.plays().unwrap(), &d.path().join("bk")).unwrap();
        assert_eq!(n, 1);
        assert_eq!(nde::Library::open(&ml).unwrap().unwrap().songs[0].rating, 2);
        assert_eq!(export(&ml, root, &db.ratings().unwrap(), &db.plays().unwrap(), &d.path().join("bk")).unwrap(), 0);
    }

    #[test]
    fn copies_playlists_under_their_names() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("winamp");
        std::fs::create_dir_all(&src).unwrap();
        let a = winamp::add_playlist(&src, "Road Trip").unwrap();
        std::fs::write(a.path(&src), "#EXTM3U\r\nD:\\Music\\A\\1.flac\r\n").unwrap();
        let b = winamp::add_playlist(&src, "AC/DC: best").unwrap();
        std::fs::write(b.path(&src), "#EXTM3U\r\n").unwrap();
        let out = d.path().join("pl");
        let mut db = LibraryDb::open(&d.path().join("library.db")).unwrap();
        let r = import(&mut db, None, Some(&src), &out, "D:\\Music", false).unwrap();
        assert_eq!((r.playlists, r.playlists_kept), (2, 0));
        assert!(std::fs::read_to_string(out.join("Road Trip.m3u8")).unwrap().contains("1.flac"));
        assert!(out.join(format!("{}.m3u8", sanitize_component("AC/DC: best"))).is_file());
        let r = import(&mut db, None, Some(&src), &out, "D:\\Music", false).unwrap();
        assert_eq!((r.playlists, r.playlists_kept), (0, 2));
    }
}

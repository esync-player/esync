//! Play counts and star ratings: keep them through database rebuilds, and
//! sync them both ways between the iPod and the app's own library.
//!
//! Rockbox rates 0–10 and the app 0–5 stars, so stars = Rockbox ÷ 2 rounded
//! up, and Rockbox = stars × 2. Rockbox doesn't record when a rating changed,
//! so ratings use a three-way merge against what both sides agreed on at the
//! last sync:
//!
//! - only one side changed → that change wins;
//! - both changed → the later of (the song's last play on the iPod, from
//!   Rockbox's playback log) and (when the rating was set on the PC) wins;
//! - either date missing → the iPod wins.
//!
//! Play counts are added up across the iPod and the app's own player: each
//! sync takes what both were given last time, adds the plays each one
//! counted since, and gives both that total ([`combined_plays`]). So two
//! plays on the PC and two on the iPod after a sync at 5 make 9 everywhere,
//! and syncing again doesn't count them twice.
//!
//! Winamp isn't part of this. Its ratings and play counts are imported into
//! the app once (see `winamp_import`), and optionally written back to it.

use crate::fatname::fat_key;
use crate::manifest::Manifest;
use crate::pathmap::{from_rockbox_abs, PathMap};
use crate::tagcache::{self, Patch, Stats};
use crate::Result;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const PENDING_RESTORE: &str = "stats_pending_restore";

pub fn rockbox_to_stars(r: i32) -> u8 {
    ((r.clamp(0, 10) + 1) / 2) as u8
}

pub fn stars_to_rockbox(s: u8) -> i32 {
    s.min(5) as i32 * 2
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct StatsReport {
    /// Songs whose play counts/ratings were put back after a rebuild.
    pub restored: usize,
    pub ratings_to_ipod: usize,
    /// Ratings the iPod changed, for the app's library.
    pub ratings_to_pc: usize,
    /// Songs re-rated on both sides; decided by date.
    pub conflicts: usize,
    /// Songs whose play count changed somewhere and was shared.
    pub plays_shared: usize,
    /// New play counts for the app's own player: (library path, count, last
    /// played). The caller writes them to the app's library database.
    #[serde(skip)]
    pub app_plays: Vec<(String, u32, i64)>,
    /// New ratings for the app's library: (library path, stars, when).
    #[serde(skip)]
    pub app_ratings: Vec<(String, u8, i64)>,
    /// Plain-language notes for the UI.
    pub notes: Vec<String>,
}

pub struct StatsConfig<'a> {
    pub device_root: &'a Path,
    pub library_root: &'a str,
    /// The app's star ratings (library path -> stars, when set), or None to
    /// leave ratings alone.
    pub app_ratings: Option<HashMap<String, (u8, i64)>>,
    /// Seconds to add to the iPod's local clock to get UTC.
    pub ipod_clock_to_utc: i64,
    /// Play counts in the app's own player (library path -> count, last
    /// played), or None to leave play counts alone.
    pub app_plays: Option<HashMap<String, (u32, i64)>>,
    /// Sleep sounds, whose plays aren't counted: left as they are.
    pub sleep: crate::library::SleepFolders,
}

/// One song's combined play count: what every side was given at the last
/// sync (`base`), plus the plays each side counted since. Before the first
/// sync the sides' counts are simply added. A side that went down (a reset
/// database) adds nothing.
pub fn combined_plays(base: Option<u32>, sides: &[u32]) -> u32 {
    match base {
        Some(b) => b + sides.iter().map(|c| c.saturating_sub(b)).sum::<u32>(),
        None => sides.iter().sum(),
    }
}

fn key_for(path: &str) -> String {
    fat_key(&from_rockbox_abs(path))
}

/// Save the iPod's stats on the PC and in Rockbox's own backup file, and
/// remember to put them back once Rockbox has rebuilt its database. Call
/// right before moving the database aside.
pub fn preserve_before_rebuild(device_root: &Path, manifest: &mut Manifest) -> Result<usize> {
    let Some(db) = tagcache::read(device_root)? else { return Ok(0) };
    let mut saved = manifest.device_stats()?;
    for e in &db.entries {
        if !e.stats.is_empty() {
            saved.insert(key_for(&e.path), (e.path.clone(), e.stats));
        }
    }
    let rows: Vec<(String, String, Stats)> = saved.into_iter().map(|(k, (p, s))| (k, p, s)).collect();
    manifest.set_device_stats(&rows)?;
    let log: Vec<(String, Stats)> = rows.iter().map(|(_, p, s)| (p.clone(), *s)).collect();
    tagcache::write_changelog(device_root, &log)?;
    manifest.set_kv(PENDING_RESTORE, "1")?;
    Ok(rows.len())
}

/// What [`update_database_after_sync`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DatabaseUpdate {
    /// Tracks taken out of the database (deleted, or moved/converted away).
    pub removed: usize,
    /// Moved or converted tracks whose saved stats now follow the new path.
    pub carried: usize,
}

/// Paths a sync removed from the device, and (old, new) paths it moved.
pub fn database_changes(actions: &[crate::plan::Action]) -> (Vec<String>, Vec<(String, String)>) {
    use crate::plan::Action;
    let mut removed = Vec::new();
    let mut renamed = Vec::new();
    for a in actions {
        match a {
            Action::Delete { dst, .. } => removed.push(dst.clone()),
            Action::Move { from, to, .. } => {
                removed.push(from.clone());
                renamed.push((from.clone(), to.clone()));
            }
            Action::Replace { dst, replaces: Some(old), .. } => {
                removed.push(old.clone());
                renamed.push((old.clone(), dst.clone()));
            }
            _ => {}
        }
    }
    (removed, renamed)
}

/// Database tracks whose file isn't on the device under that exact name
/// (deleted, moved, or renamed by case). Reads each folder once. Refuses if
/// the device looks disconnected, or if more than half the tracks would go,
/// since that points at a problem rather than real deletions.
pub fn missing_on_device(device_root: &Path) -> Result<Vec<String>> {
    let Some(db) = tagcache::read(device_root)? else { return Ok(Vec::new()) };
    let mut listings: HashMap<PathBuf, Option<std::collections::HashSet<String>>> = HashMap::new();
    let mut missing = Vec::new();
    for e in &db.entries {
        let rel = e.dev_rel();
        let (dir, name) = match rel.rsplit_once('/') {
            Some((d, n)) => (device_root.join(d), n.to_string()),
            None => (device_root.to_path_buf(), rel.clone()),
        };
        let names = match listings.get(&dir) {
            Some(n) => n,
            None => {
                let n = match std::fs::read_dir(&dir) {
                    Ok(rd) => Some(rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => return Err(e.into()),
                };
                listings.entry(dir).or_insert(n)
            }
        };
        if !names.as_ref().is_some_and(|n| n.contains(&name)) {
            missing.push(rel);
        }
    }
    if !crate::device::rockbox_dir(device_root).is_dir() {
        return Err(crate::Error::Other("the iPod was disconnected while its database was being updated".into()));
    }
    if missing.len() * 2 > db.entries.len() && db.entries.len() > 20 {
        return Err(crate::Error::Other(format!(
            "{} of the {} songs in the iPod's database look missing, so the database was left alone",
            missing.len(),
            db.entries.len()
        )));
    }
    Ok(missing)
}

/// Bring the iPod's database up to date after a sync without throwing it
/// away, so play counts and ratings (which Shuffle Radio runs on) survive:
///
/// - tracks whose files are gone (deleted, moved, renamed, or left over from
///   a cancelled sync) are taken out of the database the way Rockbox does it
///   itself ([`tagcache::mark_deleted`]);
/// - Rockbox's "Auto Update" is turned on, so on the next boot it adds the
///   new and moved files and brings back the stats of moved ones;
/// - as a backup, the stats saved on the PC follow moved files to their new
///   path, and the next sync puts back anything Rockbox didn't.
///
/// Returns `None` when there's no database yet (Rockbox builds one on boot).
pub fn update_database_after_sync(device_root: &Path, manifest: &mut Manifest, actions: &[crate::plan::Action]) -> Result<Option<DatabaseUpdate>> {
    if tagcache::read(device_root)?.is_none() {
        return Ok(None);
    }
    let (_, renamed) = database_changes(actions);
    let removed = missing_on_device(device_root)?;
    let mut saved = manifest.device_stats()?;
    let mut carried = 0;
    for (from, to) in &renamed {
        if let Some((_, st)) = saved.remove(&fat_key(from)) {
            saved.insert(fat_key(to), (crate::pathmap::to_rockbox_abs(to), st));
            carried += 1;
        }
    }
    if carried > 0 {
        let rows: Vec<(String, String, Stats)> = saved.into_iter().map(|(k, (p, s))| (k, p, s)).collect();
        manifest.set_device_stats(&rows)?;
        manifest.set_kv(PENDING_RESTORE, "1")?;
    }
    let removed = tagcache::mark_deleted(device_root, &removed)?;
    let mut cfg = crate::device::RockboxConfig::load(device_root)?;
    if cfg.get("tagcache_autoupdate") != Some("on") {
        cfg.set("tagcache_autoupdate", "on");
        cfg.save(device_root)?;
    }
    Ok(Some(DatabaseUpdate { removed, carried }))
}

/// Merge stats saved before a rebuild into a freshly rebuilt entry.
/// `None` means the entry already has them (Rockbox imported its backup, or
/// nothing was lost).
fn restore_one(now: Stats, saved: Stats) -> Option<Stats> {
    let lost_counts = now.playcount < saved.playcount;
    let lost_rating = now.rating == 0 && saved.rating > 0;
    if !lost_counts && !lost_rating {
        return None;
    }
    Some(Stats {
        // Plays since the rebuild are added on top of the saved ones.
        playcount: if lost_counts { saved.playcount + now.playcount } else { now.playcount },
        playtime: if lost_counts { saved.playtime.saturating_add(now.playtime) } else { now.playtime },
        rating: if now.rating > 0 { now.rating } else { saved.rating },
        lastplayed: now.lastplayed.max(saved.lastplayed),
    })
}

/// Last time each song was played, from `.rockbox/playback*.log`
/// (`timestamp:elapsed:length:path`, timestamps in the iPod's local time).
pub fn read_play_log(device_root: &Path) -> HashMap<String, i64> {
    let mut out: HashMap<String, i64> = HashMap::new();
    let dir = device_root.join(".rockbox");
    let Ok(rd) = std::fs::read_dir(&dir) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if !(name.starts_with("playback") && name.ends_with(".log")) {
            continue;
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        for line in String::from_utf8_lossy(&bytes).lines() {
            if line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(4, ':');
            let (Some(ts), Some(_), Some(_), Some(path)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
            let Ok(ts) = ts.trim().parse::<i64>() else { continue };
            let k = key_for(path.trim_end_matches('\r'));
            let slot = out.entry(k).or_insert(ts);
            *slot = (*slot).max(ts);
        }
    }
    out
}

/// What to do with one song's rating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatingDecision {
    pub stars: u8,
    pub conflict: bool,
}

/// Three-way rating merge. `ipod_time`/`pc_time` are UTC seconds.
pub fn decide_rating(ipod: u8, pc: u8, base: Option<u8>, ipod_time: Option<i64>, pc_time: Option<i64>) -> RatingDecision {
    if ipod == pc {
        return RatingDecision { stars: ipod, conflict: false };
    }
    let (ipod_changed, pc_changed) = match base {
        Some(b) => (ipod != b, pc != b),
        // First sync: an unrated side takes the other side's rating.
        None => (ipod != 0, pc != 0),
    };
    match (ipod_changed, pc_changed) {
        (true, false) => RatingDecision { stars: ipod, conflict: false },
        (false, true) => RatingDecision { stars: pc, conflict: false },
        _ => {
            let pc_newer = matches!((ipod_time, pc_time), (Some(i), Some(w)) if w > i);
            RatingDecision { stars: if pc_newer { pc } else { ipod }, conflict: true }
        }
    }
}

/// Restore stats lost to a rebuild, then sync ratings and play counts with
/// the app's library.
pub fn sync(cfg: &StatsConfig, pm: &PathMap, manifest: &mut Manifest) -> Result<StatsReport> {
    let mut report = StatsReport::default();
    let Some(mut db) = tagcache::read(cfg.device_root)? else {
        report.notes.push("The iPod's database hasn't been built yet, so ratings will sync next time.".into());
        return Ok(report);
    };
    let mut patches: HashMap<u32, Stats> = HashMap::new();

    // 1. Put back play counts and ratings lost to a rebuild.
    if manifest.get_kv(PENDING_RESTORE)?.as_deref() == Some("1") {
        let saved = manifest.device_stats()?;
        for e in &mut db.entries {
            if let Some((_, s)) = saved.get(&key_for(&e.path)) {
                if let Some(new) = restore_one(e.stats, *s) {
                    e.stats = new;
                    patches.insert(e.idx, new);
                    report.restored += 1;
                }
            }
        }
        manifest.set_kv(PENDING_RESTORE, "0")?;
    }

    // 2. Ratings.
    let mut bases_out: Vec<(String, u8)> = Vec::new();
    // The app has no ratings at all but earlier syncs agreed on some: its
    // ratings were lost or never brought in (e.g. the Winamp import failed),
    // not removed one by one. Merging would clear every rating on the iPod.
    let bases_all = manifest.rating_bases()?;
    let app_ratings = cfg.app_ratings.as_ref().filter(|app| {
        let lost = app.is_empty() && bases_all.values().any(|&b| b > 0);
        if lost {
            report.notes.push("Star ratings weren't synced: this computer has none, but the iPod has some from earlier syncs. The iPod's ratings were left as they are.".into());
        }
        !lost
    });
    if let Some(app) = app_ratings {
        let pc: HashMap<String, (u8, i64)> = app.iter().map(|(k, v)| (k.to_lowercase(), *v)).collect();
        // Bases by lower-cased path, keeping the stored spelling to update.
        let bases: HashMap<String, (String, u8)> = bases_all.into_iter().map(|(k, v)| (k.to_lowercase(), (k, v))).collect();
        let plays = read_play_log(cfg.device_root);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        for e in &mut db.entries {
            let Some(src) = pm.src_for(&e.dev_rel()).map(str::to_string) else { continue };
            let lower = src.to_lowercase();
            let ipod = rockbox_to_stars(e.stats.rating);
            let (pc_stars, pc_time) = pc.get(&lower).map_or((0, None), |&(s, t)| (s, Some(t).filter(|&t| t > 0)));
            // No plays, no stars, nothing: a song the iPod's database has only
            // just met (copied again, or the database was rebuilt), not one
            // whose stars were taken off there. The app's rating stands.
            let base = bases.get(&lower).map(|b| b.1).filter(|_| !e.stats.is_empty());
            let ipod_time = plays.get(&key_for(&e.path)).map(|t| t + cfg.ipod_clock_to_utc);
            let d = decide_rating(ipod, pc_stars, base, ipod_time, pc_time);
            if d.conflict {
                report.conflicts += 1;
            }
            if d.stars != ipod {
                e.stats.rating = stars_to_rockbox(d.stars);
                patches.insert(e.idx, e.stats);
                report.ratings_to_ipod += 1;
            }
            if d.stars != pc_stars {
                report.app_ratings.push((src.clone(), d.stars, ipod_time.unwrap_or(now)));
                report.ratings_to_pc += 1;
            }
            if base != Some(d.stars) {
                bases_out.push((bases.get(&lower).map_or(src, |b| b.0.clone()), d.stars));
            }
        }
    }

    // 3. Play counts: both sides get the combined total.
    let mut play_bases_out: Vec<(String, u32)> = Vec::new();
    if let Some(app) = &cfg.app_plays {
        // Every song either side knows, by lower-cased library path.
        #[derive(Default)]
        struct Sides {
            rel: Option<String>,
            ipod: Option<usize>,
            app: Option<(u32, i64)>,
        }
        let mut songs: HashMap<String, Sides> = HashMap::new();
        for (ei, e) in db.entries.iter().enumerate() {
            if let Some(src) = pm.src_for(&e.dev_rel()) {
                let s = songs.entry(src.to_lowercase()).or_default();
                s.ipod = Some(ei);
                s.rel.get_or_insert_with(|| src.to_string());
            }
        }
        for (rel, &v) in app {
            let s = songs.entry(rel.to_lowercase()).or_default();
            s.app = Some(v);
            s.rel = Some(rel.clone());
        }
        let bases = manifest.play_bases()?;
        let log = read_play_log(cfg.device_root);
        for (key, side) in songs.iter().filter(|(k, _)| !cfg.sleep.has(k)) {
            let ipod = side.ipod.map(|i| db.entries[i].stats.playcount.max(0) as u32);
            let counts: Vec<u32> = [ipod, side.app.map(|a| a.0)].into_iter().flatten().collect();
            let base = bases.get(key).copied();
            let total = combined_plays(base, &counts);
            if total == 0 && base.is_none() {
                continue;
            }
            // Latest play anywhere, in UTC (the iPod's from its playback log).
            let ipod_last = side.ipod.and_then(|i| log.get(&key_for(&db.entries[i].path))).map(|t| t + cfg.ipod_clock_to_utc);
            let last = [ipod_last, side.app.map(|a| a.1).filter(|&t| t > 0)].into_iter().flatten().max();
            let mut changed = false;
            if let Some(i) = side.ipod {
                let e = &mut db.entries[i];
                if e.stats.playcount != total as i32 {
                    e.stats.playcount = total as i32;
                    patches.insert(e.idx, e.stats);
                    changed = true;
                }
            }
            if let Some(rel) = &side.rel {
                let app_last = side.app.map_or(0, |a| a.1);
                if (side.app.map(|a| a.0) != Some(total) && (side.app.is_some() || total > 0)) || last.is_some_and(|l| l > app_last) {
                    report.app_plays.push((rel.clone(), total, last.unwrap_or(0)));
                    changed = true;
                }
            }
            if changed {
                report.plays_shared += 1;
            }
            if base != Some(total) {
                play_bases_out.push((key.clone(), total));
            }
        }
    }

    // 4. Write the iPod side (the caller writes the app's).
    let patch_list: Vec<Patch> = patches.into_iter().map(|(idx, stats)| Patch { idx, stats }).collect();
    tagcache::write_stats(cfg.device_root, &patch_list)?;
    manifest.set_rating_bases(&bases_out)?;
    manifest.set_play_bases(&play_bases_out)?;

    // 5. Remember the iPod's stats as they are now.
    let mut saved = manifest.device_stats()?;
    for e in &db.entries {
        saved.insert(key_for(&e.path), (e.path.clone(), e.stats));
    }
    let rows: Vec<(String, String, Stats)> = saved.into_iter().map(|(k, (p, s))| (k, p, s)).collect();
    manifest.set_device_stats(&rows)?;
    Ok(report)
}

/// Seconds to add to the iPod's clock (local time) to get UTC, using this
/// PC's time zone.
pub fn local_clock_to_utc() -> i64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let r = GetTimeZoneInformation(&mut tz);
        // UTC = local + bias (minutes); 2 = daylight saving in effect.
        let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
        bias as i64 * 60
    }
    #[cfg(unix)]
    unsafe {
        // tm_gmtoff: seconds east of UTC, daylight saving included.
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return 0;
        }
        -(tm.tm_gmtoff as i64)
    }
    #[cfg(not(any(windows, unix)))]
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tagcache::testdb;

    #[test]
    fn star_scale() {
        assert_eq!([0, 1, 2, 3, 7, 8, 9, 10].map(rockbox_to_stars), [0, 1, 1, 2, 4, 4, 5, 5]);
        assert_eq!(stars_to_rockbox(3), 6);
    }

    #[test]
    fn rating_rules() {
        let d = |i, w, b, ti, tw| decide_rating(i, w, b, ti, tw).stars;
        // For example: 1 on the PC, changed to 5 on the iPod -> 5.
        assert_eq!(d(5, 1, Some(1), None, None), 5);
        // 4 changed to 2 on the PC -> 2 on the iPod.
        assert_eq!(d(4, 2, Some(4), None, None), 2);
        // Both changed: later date wins, else the iPod.
        assert_eq!(d(3, 5, Some(1), Some(100), Some(200)), 5);
        assert_eq!(d(3, 5, Some(1), Some(300), Some(200)), 3);
        assert_eq!(d(3, 5, Some(1), None, Some(200)), 3);
        assert!(decide_rating(3, 5, Some(1), None, None).conflict);
        // First sync: the rated side wins.
        assert_eq!(d(0, 4, None, None, None), 4);
        assert_eq!(d(4, 0, None, None, None), 4);
        // Removing a rating on one side carries over.
        assert_eq!(d(0, 4, Some(4), None, None), 0);
    }

    #[test]
    fn restore_rules() {
        let saved = Stats { playcount: 10, rating: 8, playtime: 1000, lastplayed: 50 };
        // Fresh rebuild, played once since.
        let now = Stats { playcount: 1, rating: 0, playtime: 100, lastplayed: 2 };
        assert_eq!(restore_one(now, saved), Some(Stats { playcount: 11, rating: 8, playtime: 1100, lastplayed: 50 }));
        // Rockbox already imported its backup.
        assert_eq!(restore_one(saved, saved), None);
    }

    fn rows() -> Vec<(&'static str, Stats, i32)> {
        vec![
            ("/<HDD0>/Music/A/1.flac", Stats { playcount: 4, rating: 10, playtime: 9, lastplayed: 7 }, tagcache::FLAG_DIRTYNUM),
            ("/<HDD0>/Music/B/2.flac", Stats::default(), 0),
        ]
    }

    #[test]
    fn survives_rebuild() {
        let d = tempfile::tempdir().unwrap();
        testdb::install(d.path(), &rows(), 8);
        let mut m = Manifest::in_memory().unwrap();
        assert_eq!(preserve_before_rebuild(d.path(), &mut m).unwrap(), 1);
        assert!(std::fs::read_to_string(d.path().join(".rockbox/database_changelog.txt")).unwrap().contains("playcount=\"4\""));

        // Rockbox rebuilds: everything back to zero.
        let fresh: Vec<_> = rows().into_iter().map(|(p, _, _)| (p, Stats::default(), 0)).collect();
        testdb::install(d.path(), &fresh, 0);
        let cfg = StatsConfig { device_root: d.path(), library_root: "D:\\Music", app_ratings: None, ipod_clock_to_utc: 0, app_plays: None, sleep: Default::default() };
        let r = sync(&cfg, &PathMap::default(), &mut m).unwrap();
        assert_eq!(r.restored, 1);
        let db = tagcache::read(d.path()).unwrap().unwrap();
        assert_eq!(db.entries[0].stats, rows()[0].1);
        assert!(db.serial > 7);
        // A second sync doesn't add the plays again.
        let r = sync(&cfg, &PathMap::default(), &mut m).unwrap();
        assert_eq!(r.restored, 0);
        assert_eq!(tagcache::read(d.path()).unwrap().unwrap().entries[0].stats.playcount, 4);
    }

    #[test]
    fn database_kept_through_sync() {
        use crate::plan::{Action, ReplaceReason};
        let d = tempfile::tempdir().unwrap();
        let played = Stats { playcount: 9, rating: 10, playtime: 500, lastplayed: 30 };
        testdb::install(
            d.path(),
            &[("/<HDD0>/Music/A/1.flac", played, tagcache::FLAG_DIRTYNUM), ("/<HDD0>/Music/A/2.flac", played, 0), ("/<HDD0>/Music/A/3.flac", played, 0), ("/<HDD0>/Music/A/4.flac", played, 0)],
            31,
        );
        let mut m = Manifest::in_memory().unwrap();
        let cfg = StatsConfig { device_root: d.path(), library_root: "D:\\Music", app_ratings: None, ipod_clock_to_utc: 0, app_plays: None, sleep: Default::default() };
        sync(&cfg, &PathMap::default(), &mut m).unwrap(); // saves the iPod's stats, as every sync does
        // On disk after the sync: 1 untouched, 2 deleted, 3 moved, 4 converted, 5 new.
        for f in ["Music/A/1.flac", "Music/B/3.flac", "Music/A/4.mp3", "Music/A/5.flac"] {
            std::fs::create_dir_all(d.path().join(f).parent().unwrap()).unwrap();
            std::fs::write(d.path().join(f), b"x").unwrap();
        }

        let actions = [
            Action::Delete { src: "A/2.flac".into(), dst: "Music/A/2.flac".into(), size: 1 },
            Action::Move { src: "B/3.flac".into(), from: "Music/A/3.flac".into(), to: "Music/B/3.flac".into(), variant: "copy".into() },
            Action::Replace { src: "A/4.flac".into(), dst: "Music/A/4.mp3".into(), size: 1, reason: ReplaceReason::FormatChanged, encode: None, old_size: 1, replaces: Some("Music/A/4.flac".into()) },
            Action::Copy { src: "A/5.flac".into(), dst: "Music/A/5.flac".into(), size: 1, encode: None },
        ];
        let r = update_database_after_sync(d.path(), &mut m, &actions).unwrap().unwrap();
        assert_eq!(r, DatabaseUpdate { removed: 3, carried: 2 });
        // The database is kept, with the untouched track's stats intact.
        let db = tagcache::read(d.path()).unwrap().unwrap();
        assert_eq!(db.entries.len(), 1);
        assert_eq!((db.entries[0].dev_rel().as_str(), db.entries[0].stats), ("Music/A/1.flac", played));
        assert!(std::fs::read_to_string(d.path().join(".rockbox/config.cfg")).unwrap().contains("tagcache_autoupdate: on"));

        // Rockbox adds the moved file on boot; if it didn't bring its stats
        // back itself, the next sync does.
        testdb::install(d.path(), &[("/<HDD0>/Music/A/1.flac", played, 0), ("/<HDD0>/Music/B/3.flac", Stats::default(), 0), ("/<HDD0>/Music/A/4.mp3", played, 0)], 40);
        let r = sync(&cfg, &PathMap::default(), &mut m).unwrap();
        assert_eq!(r.restored, 1);
        let db = tagcache::read(d.path()).unwrap().unwrap();
        assert_eq!(db.entries[1].stats.playcount, 9);
        assert_eq!(db.entries[2].stats.playcount, 9, "not counted twice");
    }

    #[test]
    fn refuses_when_most_files_look_missing() {
        let d = tempfile::tempdir().unwrap();
        let rows: Vec<(String, Stats, i32)> = (0..30).map(|i| (format!("/<HDD0>/Music/A/{i}.flac"), Stats::default(), 0)).collect();
        let rows: Vec<(&str, Stats, i32)> = rows.iter().map(|(p, s, f)| (p.as_str(), *s, *f)).collect();
        testdb::install(d.path(), &rows, 1);
        assert!(missing_on_device(d.path()).is_err());
        std::fs::create_dir_all(d.path().join("Music/A")).unwrap();
        for i in 0..30 {
            std::fs::write(d.path().join(format!("Music/A/{i}.flac")), b"x").unwrap();
        }
        assert!(missing_on_device(d.path()).unwrap().is_empty());
        std::fs::rename(d.path().join("Music/A/0.flac"), d.path().join("Music/A/0.FLAC")).unwrap();
        assert_eq!(missing_on_device(d.path()).unwrap(), ["Music/A/0.flac"], "a case-only rename counts");
    }

    #[test]
    fn no_database_yet() {
        let d = tempfile::tempdir().unwrap();
        let mut m = Manifest::in_memory().unwrap();
        assert_eq!(update_database_after_sync(d.path(), &mut m, &[]).unwrap(), None);
    }

    #[test]
    fn play_log_parses() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join(".rockbox")).unwrap();
        std::fs::write(d.path().join(".rockbox/playback.log"), "# Started\n100:5000:9000:/<HDD0>/Music/A/1.flac\n300:5000:9000:/<HDD0>/Music/A/1.flac\n").unwrap();
        std::fs::write(d.path().join(".rockbox/playback_0001.log"), "200:5000:9000:/<HDD0>/Music/B/x:y.flac\n").unwrap();
        let p = read_play_log(d.path());
        assert_eq!(p.get(&fat_key("Music/A/1.flac")), Some(&300));
        assert_eq!(p.get(&fat_key("Music/B/x:y.flac")), Some(&200));
    }

    #[test]
    fn combined_play_rule() {
        // 5 everywhere at the last sync; 2 more on the PC and 2 on the iPod.
        assert_eq!(combined_plays(Some(5), &[7, 7, 5]), 9);
        // Nothing new: stays put.
        assert_eq!(combined_plays(Some(5), &[5, 5]), 5);
        // A reset side doesn't take plays away.
        assert_eq!(combined_plays(Some(5), &[0, 6]), 6);
        // First sync: added up.
        assert_eq!(combined_plays(None, &[4, 7, 2]), 13);
    }

    #[test]
    fn play_counts_shared_both_ways() {
        let d = tempfile::tempdir().unwrap();
        testdb::install(
            d.path(),
            &[("/<HDD0>/Music/A/1.flac", Stats { playcount: 4, ..Default::default() }, 0), ("/<HDD0>/Music/B/u.flac", Stats { playcount: 3, ..Default::default() }, 0)],
            10,
        );
        let mut pm = PathMap::default();
        pm.insert("A/1.flac", "Music/A/1.flac");
        pm.insert("B/ü.flac", "Music/B/u.flac");
        let mut m = Manifest::in_memory().unwrap();
        let cfg = |app: HashMap<String, (u32, i64)>| StatsConfig { device_root: d.path(), library_root: "D:\\Music", app_ratings: None, ipod_clock_to_utc: 0, app_plays: Some(app), sleep: Default::default() };
        let ipod = || tagcache::read(d.path()).unwrap().unwrap().entries.iter().map(|e| e.stats.playcount).collect::<Vec<_>>();

        // First sync: iPod 4 + app 9 = 13; iPod 3 + nothing = 3.
        let r = sync(&cfg(HashMap::from([("A/1.flac".to_string(), (9, 100))])), &pm, &mut m).unwrap();
        assert_eq!(ipod(), vec![13, 3]);
        let mut app = r.app_plays.clone();
        app.sort();
        assert_eq!(app.iter().map(|(r, n, _)| (r.as_str(), *n)).collect::<Vec<_>>(), vec![("A/1.flac", 13), ("B/ü.flac", 3)]);
        assert_eq!(r.plays_shared, 2);

        // Then 2 plays on the iPod and 2 on the PC: 13 + 2 + 2 = 17 on both.
        testdb::install(d.path(), &[("/<HDD0>/Music/A/1.flac", Stats { playcount: 15, ..Default::default() }, 0), ("/<HDD0>/Music/B/u.flac", Stats { playcount: 3, ..Default::default() }, 0)], 20);
        let app_now = HashMap::from([("A/1.flac".to_string(), (15, 100)), ("B/ü.flac".to_string(), (3, 0))]);
        let r = sync(&cfg(app_now), &pm, &mut m).unwrap();
        assert_eq!(ipod(), vec![17, 3]);
        assert_eq!(r.app_plays.iter().map(|(r, n, _)| (r.as_str(), *n)).collect::<Vec<_>>(), vec![("A/1.flac", 17)]);

        // Syncing again changes nothing.
        let app_now = HashMap::from([("A/1.flac".to_string(), (17, 100)), ("B/ü.flac".to_string(), (3, 0))]);
        let r = sync(&cfg(app_now), &pm, &mut m).unwrap();
        assert_eq!((ipod(), r.plays_shared), (vec![17, 3], 0));
    }

    #[test]
    fn ratings_sync_with_the_app() {
        let d = tempfile::tempdir().unwrap();
        // A: 5 stars on the iPod. B: unrated on the iPod, 3 in the app.
        testdb::install(
            d.path(),
            &[("/<HDD0>/Music/A/1.flac", Stats { rating: 10, ..Default::default() }, 0), ("/<HDD0>/Music/B/2.flac", Stats::default(), 0)],
            10,
        );
        let mut pm = PathMap::default();
        pm.insert("A/1.flac", "Music/A/1.flac");
        pm.insert("B/2.flac", "Music/B/2.flac");
        let mut m = Manifest::in_memory().unwrap();
        let cfg = |app: HashMap<String, (u8, i64)>| StatsConfig { device_root: d.path(), library_root: "D:\\Music", app_ratings: Some(app), ipod_clock_to_utc: 0, app_plays: None, sleep: Default::default() };
        let ipod = || tagcache::read(d.path()).unwrap().unwrap().entries.iter().map(|e| rockbox_to_stars(e.stats.rating)).collect::<Vec<_>>();

        let r = sync(&cfg(HashMap::from([("b/2.FLAC".to_string(), (3, 50))])), &pm, &mut m).unwrap();
        assert_eq!(ipod(), vec![5, 3]);
        assert_eq!((r.ratings_to_ipod, r.ratings_to_pc), (1, 1));
        assert_eq!(r.app_ratings.iter().map(|(p, s, _)| (p.as_str(), *s)).collect::<Vec<_>>(), vec![("A/1.flac", 5)]);

        // Re-rated in the app: B 3 -> 1; nothing changed on the iPod.
        let app = HashMap::from([("A/1.flac".to_string(), (5, 60)), ("B/2.flac".to_string(), (1, 70))]);
        let r = sync(&cfg(app.clone()), &pm, &mut m).unwrap();
        assert_eq!(ipod(), vec![5, 1]);
        assert!(r.app_ratings.is_empty());

        // Copied to the iPod again, so its database starts from nothing: the
        // stars go back to the iPod instead of being cleared in the app.
        testdb::install(d.path(), &[("/<HDD0>/Music/A/1.flac", Stats::default(), 0), ("/<HDD0>/Music/B/2.flac", Stats { rating: 2, ..Default::default() }, 0)], 20);
        let r = sync(&cfg(app.clone()), &pm, &mut m).unwrap();
        assert_eq!(ipod(), vec![5, 1]);
        assert!(r.app_ratings.is_empty());

        // Unrated on the iPod: the app follows.
        testdb::install(d.path(), &[("/<HDD0>/Music/A/1.flac", Stats { playcount: 1, ..Default::default() }, 0), ("/<HDD0>/Music/B/2.flac", Stats { rating: 2, ..Default::default() }, 0)], 20);
        let r = sync(&cfg(app), &pm, &mut m).unwrap();
        assert_eq!(r.app_ratings.iter().map(|(p, s, _)| (p.as_str(), *s)).collect::<Vec<_>>(), vec![("A/1.flac", 0)]);

        // The app's ratings are gone altogether (lost, or never imported):
        // the iPod's are left alone instead of all being cleared.
        let r = sync(&cfg(HashMap::new()), &pm, &mut m).unwrap();
        assert_eq!(ipod(), vec![0, 1]);
        assert_eq!((r.ratings_to_ipod, r.ratings_to_pc), (0, 0));
        assert_eq!(r.notes.len(), 1);
    }
}

//! The computer's half of the phone app's Google Drive link. With "Share
//! with eSync on my phone" on, eSync keeps a copy of its library database
//! (ratings, play counts, listening history, song details) in the library
//! folder's `.esync` folder, which Google Drive for desktop carries to Drive.
//! The phone leaves its own copy next to it; eSync folds that one in here, so
//! stars and plays from either side end up on both.

use crate::player::{library_db, load_ratings, PlayerState};
use crate::{err, load_settings, CmdResult};
use rbsync_core::library::LibraryDb;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

const SHARE_DIR: &str = ".esync";
const PC_DB: &str = "pc-library.db";

/// A phone's or tablet's copy: `phone-library.db` (Android), or
/// `phone-library-<id>.db` (each iPhone and iPad has its own).
fn is_phone_db(name: &str) -> bool {
    name.strip_prefix("phone-library").and_then(|r| r.strip_suffix(".db")).is_some_and(|id| id.is_empty() || id.starts_with('-'))
}

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    /// The library's state when it was last shared.
    fingerprint: String,
    /// When each phone's copy last changed, as last brought in, by file name.
    #[serde(default)]
    phones: BTreeMap<String, i64>,
}

fn seen_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::data(app).map_err(err)?.join("phone-share.json"))
}

fn mtime(p: &Path) -> Option<i64> {
    let m = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(m.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// One round: bring the phone's ratings and plays in, then leave ours out.
pub fn share_now(app: &AppHandle) -> CmdResult<()> {
    let settings = load_settings(app);
    if !settings.share_with_phone || settings.library_root.is_empty() {
        return Ok(());
    }
    let dir = Path::new(&settings.library_root).join(SHARE_DIR);
    std::fs::create_dir_all(&dir).map_err(err)?;
    let sp = seen_path(app)?;
    let mut seen: Seen = std::fs::read(&sp).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut db = library_db(app)?;

    let names = std::fs::read_dir(&dir).map_err(err)?.filter_map(Result::ok).filter_map(|e| e.file_name().into_string().ok());
    for name in names.filter(|n| is_phone_db(n)) {
        // One phone's bad file mustn't hold up the others, or our own copy.
        if let Err(e) = bring_in(app, &mut db, &dir, &name, &mut seen) {
            eprintln!("[share] {name}: {e}");
        }
    }

    let fp = db.fingerprint().map_err(err)?;
    let out = dir.join(PC_DB);
    if fp != seen.fingerprint || !out.exists() {
        // Snapshot outside the cloud-watched folder first, then stage and swap in
        // so cloud clients never upload or lock a half-written SQLite snapshot.
        let local_tmp = crate::dirs::data(app).map_err(err)?.join("pc-library.out.tmp.db");
        let _ = std::fs::remove_file(&local_tmp);
        db.snapshot_to(&local_tmp).map_err(err)?;
        let staged = dir.join(format!("{PC_DB}.new"));
        let _ = std::fs::remove_file(&staged);
        let copy_res = std::fs::copy(&local_tmp, &staged).map_err(err);
        let _ = std::fs::remove_file(&local_tmp);
        copy_res?;
        if let Err(e) = std::fs::rename(&staged, &out) {
            // Transient Windows file lock by a sync client: fall back to copy.
            std::fs::copy(&staged, &out).map_err(|_| err(e))?;
            let _ = std::fs::remove_file(&staged);
        }
        seen.fingerprint = fp;
    }
    std::fs::write(&sp, serde_json::to_vec(&seen).map_err(err)?).map_err(err)
}

/// Fold one phone's ratings and plays in, if its copy changed.
fn bring_in(app: &AppHandle, db: &mut LibraryDb, dir: &Path, name: &str, seen: &mut Seen) -> CmdResult<()> {
    let phone = dir.join(name);
    let Some(t) = mtime(&phone) else { return Ok(()) };
    // Drive may still be writing it: wait until it has sat still a minute.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    if seen.phones.get(name) == Some(&t) || now - t <= 60 {
        return Ok(());
    }
    // Work on a copy so a half-synced file never locks Drive out.
    let tmp = crate::dirs::data(app).map_err(err)?.join("phone-library.tmp.db");
    std::fs::copy(&phone, &tmp).map_err(err)?;
    let merged = LibraryDb::open(&tmp).map_err(err).and_then(|p| db.merge_from_changed(&p).map_err(err));
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", tmp.display()));
    }
    let changed = merged?;
    seen.phones.insert(name.to_string(), t);
    if changed.is_empty() {
        return Ok(());
    }
    eprintln!("[share] brought in {} changes from {name}", changed.len());
    load_ratings(app, &app.state::<PlayerState>());
    let mut by_stars: BTreeMap<u8, Vec<String>> = BTreeMap::new();
    for (rel, stars) in changed {
        by_stars.entry(stars).or_default().push(rel);
    }
    for (stars, rels) in by_stars {
        let _ = app.emit("ratings-changed", serde_json::json!({ "rels": rels, "stars": stars }));
    }
    crate::winamp_link::export_if_wanted(app);
    Ok(())
}

/// Every 10 minutes, starting a minute after launch.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            if let Err(e) = share_now(&app) {
                eprintln!("[share] {e}");
            }
            // A show in the DJ's own voice for the phone, about once a day.
            let settings = load_settings(&app);
            if settings.share_with_phone && !settings.library_root.is_empty() {
                let dir = Path::new(&settings.library_root).join(SHARE_DIR);
                if let Err(e) = crate::pc_shows::record_if_due(&app, &dir) {
                    crate::pc_shows::note(&app, &format!("failed: {e}"));
                    eprintln!("[share] DJ show for the phone: {e}");
                }
            }
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_each_phones_file() {
        assert!(super::is_phone_db("phone-library.db"));
        assert!(super::is_phone_db("phone-library-1a2b3c4d.db"));
        assert!(!super::is_phone_db("pc-library.db"));
        assert!(!super::is_phone_db("phone-library.db.new"));
        assert!(!super::is_phone_db("phone-library (1).db"));
    }
}

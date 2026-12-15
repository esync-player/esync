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
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

const SHARE_DIR: &str = ".esync";
const PC_DB: &str = "pc-library.db";
const PHONE_DB: &str = "phone-library.db";

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    /// The library's state when it was last shared.
    fingerprint: String,
    /// When the phone's copy last changed, as last brought in.
    phone_mtime: i64,
}

fn seen_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::data(&app).map_err(err)?.join("phone-share.json"))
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

    let phone = dir.join(PHONE_DB);
    if let Some(t) = mtime(&phone) {
        // Drive may still be writing it: wait until it has sat still a minute.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        if t != seen.phone_mtime && now - t > 60 {
            // Work on a copy so a half-synced file never locks Drive out.
            let tmp = crate::dirs::data(&app).map_err(err)?.join("phone-library.tmp.db");
            std::fs::copy(&phone, &tmp).map_err(err)?;
            let merged = LibraryDb::open(&tmp).map_err(err).and_then(|p| db.merge_from(&p).map_err(err));
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", tmp.display()));
            }
            let n = merged?;
            seen.phone_mtime = t;
            if n > 0 {
                eprintln!("[share] brought in {n} changes from the phone");
                load_ratings(app, &app.state::<PlayerState>());
                crate::winamp_link::export_if_wanted(app);
            }
        }
    }

    let fp = db.fingerprint().map_err(err)?;
    let out = dir.join(PC_DB);
    if fp != seen.fingerprint || !out.exists() {
        // Written beside it and then swapped in, so Drive never uploads half a file.
        let tmp = dir.join(format!("{PC_DB}.new"));
        let _ = std::fs::remove_file(&tmp);
        db.snapshot_to(&tmp).map_err(err)?;
        std::fs::rename(&tmp, &out).map_err(err)?;
        seen.fingerprint = fp;
    }
    std::fs::write(&sp, serde_json::to_vec(&seen).map_err(err)?).map_err(err)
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
                    eprintln!("[share] DJ show for the phone: {e}");
                }
            }
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}

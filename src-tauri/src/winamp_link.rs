//! The app runs on its own; Winamp is optional.
//!
//! Ratings and play counts live in the app's library database, and
//! playlists in the app's playlist folder. On the first run after this
//! change, Winamp's are copied in once (if Winamp is there), along with any
//! ratings older versions were still holding for Winamp. After that Winamp
//! is only touched if asked: "Import from Winamp" in Settings, and the
//! optional "Keep Winamp updated", which writes ratings and play counts back
//! one way while Winamp is closed.

use crate::player::{abs, key, library_db, library_root, load_ratings, old_overrides, PlayerState};
use crate::{err, load_settings, settings_path, winamp_ml_dir, CmdResult, Settings};
use rbsync_core::winamp;
use rbsync_core::winamp_import::{self, ImportReport};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};

pub(crate) const IMPORTED: &str = "winamp_imported";

/// The app's playlist folder, set in Settings or the app's own.
fn playlist_dir(app: &AppHandle, s: &mut Settings) -> CmdResult<PathBuf> {
    if s.extra_playlist_dir.trim().is_empty() {
        let dir = app.path().app_data_dir().map_err(err)?.join("Playlists");
        std::fs::create_dir_all(&dir).map_err(err)?;
        s.extra_playlist_dir = dir.display().to_string();
        std::fs::write(settings_path(app)?, serde_json::to_string_pretty(s).map_err(err)?).map_err(err)?;
    }
    Ok(PathBuf::from(&s.extra_playlist_dir))
}

fn winamp_playlists(s: &Settings) -> Option<PathBuf> {
    let set = PathBuf::from(&s.winamp_dir);
    if !s.winamp_dir.trim().is_empty() && set.join("playlists.xml").is_file() {
        return Some(set);
    }
    winamp::default_playlist_dir().filter(|d| d.join("playlists.xml").is_file())
}

fn import(app: &AppHandle, overwrite: bool) -> CmdResult<ImportReport> {
    let mut s = load_settings(app);
    library_root(app)?;
    let dir = playlist_dir(app, &mut s)?;
    let mut db = library_db(app)?;
    let (ml, src) = (winamp_ml_dir(&s), winamp_playlists(&s));
    winamp_import::import(&mut db, ml.as_deref(), src.as_deref(), &dir, &s.library_root, overwrite).map_err(err)
}

/// The first run with the app's own ratings: bring Winamp's in, plus any
/// ratings older versions kept for Winamp. Runs once, once the library
/// folder is set.
pub(crate) fn first_run(app: &AppHandle) {
    let Ok(root) = library_root(app) else { return };
    let Ok(mut db) = library_db(app) else { return };
    if db.meta(IMPORTED).ok().flatten().is_some() {
        return;
    }
    let mut s = load_settings(app);
    let Ok(dir) = playlist_dir(app, &mut s) else { return };
    let ml = winamp_ml_dir(&s);
    let src = winamp_playlists(&s);
    match winamp_import::import(&mut db, ml.as_deref(), src.as_deref(), &dir, &s.library_root, false) {
        Ok(r) => eprintln!("Imported from Winamp: {r:?}"),
        Err(e) => {
            eprintln!("Couldn't import from Winamp: {e}");
            return; // try again next start
        }
    }
    // Ratings set in the app that Winamp hadn't taken yet are newer.
    if let Some((file, ov)) = old_overrides(app) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let rows: Vec<(String, u8, i64)> = db
            .load()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|t| ov.get(&key(&abs(&root, &t.rel))).map(|&r| (t.rel, r, now)))
            .collect();
        if db.set_ratings(&rows).is_ok() {
            let _ = std::fs::rename(&file, file.with_extension("json.imported"));
        }
    }
    let _ = db.set_meta(IMPORTED, &format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())));
}

/// Write ratings and play counts into Winamp, if that's turned on and
/// Winamp is closed (it rewrites its library when it exits). Never fails
/// the caller: Winamp is a nice-to-have.
pub(crate) fn export_if_wanted(app: &AppHandle) {
    let s = load_settings(app);
    if !s.winamp_export || winamp::winamp_running() {
        return;
    }
    let Some(ml) = winamp_ml_dir(&s) else { return };
    let Ok(db) = library_db(app) else { return };
    let (Ok(ratings), Ok(plays)) = (db.ratings(), db.plays()) else { return };
    let Ok(backup) = app.path().app_data_dir().map(|d| d.join("winamp-backup")) else { return };
    if let Err(e) = winamp_import::export(&ml, &s.library_root, &ratings, &plays, &backup) {
        eprintln!("Couldn't update Winamp: {e}");
    }
}

/// Settings › Winamp › Import from Winamp: Winamp's newer ratings replace the
/// app's older ones, play counts take the higher, and playlists the
/// app doesn't have yet are copied in.
#[tauri::command]
pub async fn winamp_import_now(app: AppHandle, st: State<'_, PlayerState>) -> CmdResult<ImportReport> {
    let r = import(&app, true)?;
    if !r.found {
        return Err("Winamp's library wasn't found on this computer.".into());
    }
    load_ratings(&app, &st);
    Ok(r)
}

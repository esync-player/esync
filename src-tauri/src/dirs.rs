//! The app's folders, looked up once and remembered.
//!
//! On Android, Tauri asks the Java side for these on the app's main thread
//! and waits for the answer. A lookup that starts on the main thread itself
//! (the playback service, the screen's own timers) would wait for ever, and
//! Android closes the app as not responding. So they're looked up once at
//! start-up and never again.

use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

static CONFIG: OnceLock<PathBuf> = OnceLock::new();
static DATA: OnceLock<PathBuf> = OnceLock::new();
static LOCAL_DATA: OnceLock<PathBuf> = OnceLock::new();
static CACHE: OnceLock<PathBuf> = OnceLock::new();

fn get(cell: &OnceLock<PathBuf>, find: impl FnOnce() -> tauri::Result<PathBuf>) -> tauri::Result<PathBuf> {
    if let Some(p) = cell.get() {
        return Ok(p.clone());
    }
    let p = find()?;
    Ok(cell.get_or_init(|| p).clone())
}

pub fn config(app: &AppHandle) -> tauri::Result<PathBuf> {
    get(&CONFIG, || app.path().app_config_dir())
}

pub fn data(app: &AppHandle) -> tauri::Result<PathBuf> {
    get(&DATA, || app.path().app_data_dir())
}

pub fn local_data(app: &AppHandle) -> tauri::Result<PathBuf> {
    get(&LOCAL_DATA, || app.path().app_local_data_dir())
}

pub fn cache(app: &AppHandle) -> tauri::Result<PathBuf> {
    get(&CACHE, || app.path().app_cache_dir())
}

/// Look them all up now, at start-up, while that's safe.
pub fn init(app: &AppHandle) {
    let _ = config(app);
    let _ = data(app);
    let _ = local_data(app);
    let _ = cache(app);
}

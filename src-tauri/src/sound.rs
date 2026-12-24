//! Listening to the library for the DJ's mood sets: each song is analysed
//! once (energy, tempo, brightness, major or minor, builds), slowly, in the
//! background, and the result is kept in the library database.

use crate::dj::load_dj_settings;
use crate::player::{abs, library_db, library_root};
use rbsync_core::dj::Sound;
use rbsync_player::analyze;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);

/// What the DJ has heard so far, for mood sets: lowercase rel -> sound.
pub(crate) fn load_sounds(app: &AppHandle) -> HashMap<String, Sound> {
    let Ok(db) = library_db(app) else { return HashMap::new() };
    db.sounds()
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, (v, _))| *v == analyze::VERSION)
        .filter_map(|(rel, (_, json))| serde_json::from_str::<Sound>(&json).ok().filter(|s| s.loudness_db != 0.0).map(|s| (rel, s)))
        .collect()
}

/// Start listening in the background, if it's on and not already running.
/// Waits a minute after start-up, and rests a little between songs so the
/// player and syncs aren't slowed down.
pub(crate) fn start(app: &AppHandle) {
    if !load_dj_settings(app).analyze_enabled || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        run(&app);
        RUNNING.store(false, Ordering::SeqCst);
        let _ = app.emit("dj-analysis", ());
    });
}

fn run(app: &AppHandle) {
    let (Ok(db), Ok(root)) = (library_db(app), library_root(app)) else { return };
    let Ok(tracks) = db.load() else { return };
    let have = db.sounds().unwrap_or_default();
    let todo: Vec<String> = tracks.iter().filter(|t| have.get(&t.rel.to_lowercase()).is_none_or(|(v, json)| *v != analyze::VERSION || json == "{}")).map(|t| t.rel.clone()).collect();
    TOTAL.store(tracks.len(), Ordering::SeqCst);
    DONE.store(tracks.len() - todo.len(), Ordering::SeqCst);
    let _ = app.emit("dj-analysis", ());
    for (k, rel) in todo.iter().enumerate() {
        if !load_dj_settings(app).analyze_enabled {
            return;
        }
        let path = abs(&root, rel);
        // In the cloud and not on this phone (or on a drive that isn't
        // plugged in): nothing to say about it.
        if !path.is_file() {
            continue;
        }
        let json = match analyze::analyze(&path) {
            Ok(f) => serde_json::to_string(&f).unwrap_or_else(|_| "{}".into()),
            Err(_) => "{}".into(), // unreadable or too short: not before the next start
        };
        let _ = db.set_sound(rel, analyze::VERSION, &json);
        DONE.fetch_add(1, Ordering::SeqCst);
        if k % 25 == 24 {
            let _ = app.emit("dj-analysis", ());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

#[derive(Serialize)]
pub struct AnalysisStatus {
    done: usize,
    total: usize,
    running: bool,
    enabled: bool,
}

#[tauri::command]
pub fn dj_analysis_status(app: AppHandle) -> AnalysisStatus {
    AnalysisStatus { done: DONE.load(Ordering::SeqCst), total: TOTAL.load(Ordering::SeqCst), running: RUNNING.load(Ordering::SeqCst), enabled: load_dj_settings(&app).analyze_enabled }
}

/// Start listening (after it's turned on in the DJ settings).
#[tauri::command]
pub fn dj_analysis_start(app: AppHandle) {
    start(&app);
}

//! Listening to the library for the DJ's mood sets: each song is analysed
//! once (energy, tempo, brightness, major or minor, builds), slowly, in the
//! background, and the result is kept in the library database. On a computer
//! a listening model then hears how each one feels; a phone gets that from
//! the computer's shared library.

use crate::dj::load_dj_settings;
use crate::player::{abs, library_db, library_root};
use rbsync_core::dj::Sound;
use rbsync_core::dj_feel::MODEL;
#[cfg(not(mobile))]
use rbsync_core::dj_feel::Feel;
use rbsync_player::analyze;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static HEARD: AtomicUsize = AtomicUsize::new(0);
static TO_HEAR: AtomicUsize = AtomicUsize::new(0);
/// The listening model was asked for.
static WANTED: AtomicBool = AtomicBool::new(false);
static PROBLEM: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// What the DJ has heard so far, for mood sets: lowercase rel -> sound.
/// A version is the measurements' own, plus 100 for each listening model.
pub(crate) fn load_sounds(app: &AppHandle) -> HashMap<String, Sound> {
    let Ok(db) = library_db(app) else { return HashMap::new() };
    db.sounds()
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, (v, _))| v % 100 == analyze::VERSION)
        .filter_map(|(rel, (v, json))| {
            let mut s = serde_json::from_str::<Sound>(&json).ok().filter(|s| s.loudness_db != 0.0)?;
            if v / 100 != MODEL {
                s.feel = None;
            }
            Some((rel, s))
        })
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
        #[cfg(not(mobile))]
        hear(&app);
        RUNNING.store(false, Ordering::SeqCst);
        let _ = app.emit("dj-analysis", ());
    });
}

fn run(app: &AppHandle) {
    let (Ok(db), Ok(root)) = (library_db(app), library_root(app)) else { return };
    let Ok(tracks) = db.load() else { return };
    let have = db.sounds().unwrap_or_default();
    let todo: Vec<String> = tracks.iter().filter(|t| have.get(&t.rel.to_lowercase()).is_none_or(|(v, json)| v % 100 != analyze::VERSION || json == "{}")).map(|t| t.rel.clone()).collect();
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

/// The second round: how each song feels, with the listening model. Songs
/// you've rated or play most go first, so sets get better early on.
#[cfg(not(mobile))]
fn hear(app: &AppHandle) {
    if crate::voice::ear(app).is_none() && !(WANTED.load(Ordering::SeqCst) || crate::voice::has_ear_engine(app)) {
        return;
    }
    let fail = |e: String| {
        eprintln!("DJ listening: {e}");
        *PROBLEM.lock().unwrap() = Some(e);
        let _ = app.emit("dj-analysis", ());
    };
    PROBLEM.lock().unwrap().take();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() / 4).clamp(1, 4);
    let ear = crate::voice::get_ear(app).and_then(|(engine, model)| rbsync_player::listen::Listener::load(&engine, &model, threads).map_err(|e| e.to_string()));
    let mut ear = match ear {
        Ok(e) => e,
        Err(e) => return fail(e),
    };
    let (Ok(db), Ok(root)) = (library_db(app), library_root(app)) else { return };
    let (Ok(tracks), Ok(plays), Ok(stars)) = (db.load(), db.plays(), db.ratings()) else { return };
    let have = db.sounds().unwrap_or_default();
    let measured = |rel: &str| have.get(&rel.to_lowercase()).filter(|(v, json)| v % 100 == analyze::VERSION && json != "{}");
    let mut todo: Vec<(i64, String)> = tracks
        .iter()
        .filter(|t| measured(&t.rel).is_some_and(|(v, _)| v / 100 != MODEL))
        .map(|t| (-(100 * stars.get(&t.rel).map_or(0, |s| s.0 as i64) + (plays.get(&t.rel).map_or(0, |p| p.0 as i64)).min(99)), t.rel.clone()))
        .collect();
    todo.sort_by_key(|x| x.0);
    HEARD.store(tracks.iter().filter(|t| measured(&t.rel).is_some_and(|(v, _)| v / 100 == MODEL)).count(), Ordering::SeqCst);
    TO_HEAR.store(HEARD.load(Ordering::SeqCst) + todo.len(), Ordering::SeqCst);
    let _ = app.emit("dj-analysis", ());
    for (k, (_, rel)) in todo.iter().enumerate() {
        if !load_dj_settings(app).analyze_enabled {
            return;
        }
        let path = abs(&root, rel);
        if !path.is_file() {
            continue;
        }
        let feel = ear.song(&path).ok().and_then(|v| Feel::of(&v));
        // A song that can't be heard keeps its measurements and isn't tried
        // again.
        let Some(mut json) = measured(rel).and_then(|(_, j)| serde_json::from_str::<serde_json::Value>(j).ok()) else { continue };
        if let Some(f) = feel {
            json["feel"] = f.encode().into();
        }
        let _ = db.set_sound(rel, 100 * MODEL + analyze::VERSION, &json.to_string());
        HEARD.fetch_add(1, Ordering::SeqCst);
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
    /// Songs whose feel is known, and how many there are to hear (0 before
    /// that round starts).
    heard: usize,
    to_hear: usize,
    /// The listening model isn't here, and has to be asked for.
    can_get_ear: bool,
    problem: Option<String>,
}

/// Get the listening model (about 60 MB with its engine) and start.
#[tauri::command]
pub fn dj_hear(app: AppHandle) {
    WANTED.store(true, Ordering::SeqCst);
    start(&app);
}

#[tauri::command]
pub fn dj_analysis_status(app: AppHandle) -> AnalysisStatus {
    let get = |a: &AtomicUsize| a.load(Ordering::SeqCst);
    #[cfg(mobile)]
    let can_get_ear = false;
    #[cfg(not(mobile))]
    let can_get_ear = !WANTED.load(Ordering::SeqCst) && crate::voice::ear(&app).is_none() && !crate::voice::has_ear_engine(&app);
    AnalysisStatus {
        done: get(&DONE),
        total: get(&TOTAL),
        running: RUNNING.load(Ordering::SeqCst),
        enabled: load_dj_settings(&app).analyze_enabled,
        heard: get(&HEARD),
        to_hear: get(&TO_HEAR),
        can_get_ear,
        problem: PROBLEM.lock().unwrap().clone(),
    }
}

/// Start listening (after it's turned on in the DJ settings).
#[tauri::command]
pub fn dj_analysis_start(app: AppHandle) {
    start(&app);
}

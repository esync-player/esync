//! Smart playlist commands, and play counts from the app and the iPod.

use crate::player::{library_db, library_root, views, PlayerState};
use crate::{err, load_settings, CmdResult};
use rbsync_core::fatname::fat_key;
use rbsync_core::manifest::Manifest;
use rbsync_core::pathmap::PathMap;
use rbsync_core::smart::{self, Facts, Smart};
use rbsync_core::stats;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

fn defs_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("smart-playlists.json"))
}

fn on_ipod_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("smart-on-ipod.json"))
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Play counts and last-played times by lower-cased library path, combined
/// from the app's player, Winamp's library and every iPod the app has synced
/// the same way a sync combines them ([`stats::combined_plays`]): since each
/// sync gives every side the total, the sides aren't simply added.
pub(crate) fn plays(app: &AppHandle) -> HashMap<String, (u32, Option<i64>)> {
    #[derive(Default)]
    struct Song {
        counts: Vec<u32>,
        last: Option<i64>,
        base: Option<u32>,
    }
    let mut songs: HashMap<String, Song> = HashMap::new();
    let mut add = |rel: &str, n: u32, last: Option<i64>| {
        let e = songs.entry(rel.to_lowercase()).or_default();
        e.counts.push(n);
        e.last = e.last.max(last);
    };
    let mut sleep = Default::default();
    if let Ok(db) = library_db(app) {
        sleep = db.sleep_folders().unwrap_or_default();
        for (rel, (n, last)) in db.plays().unwrap_or_default() {
            add(&rel, n, Some(last).filter(|&t| t > 0));
        }
    }
    // iPod play counts, as saved at each sync. (Rockbox records play order,
    // not dates, so the iPod adds counts only.)
    let mut bases: HashMap<String, u32> = HashMap::new();
    if let Ok(dir) = crate::dirs::data(app).map(|d| d.join("manifests")) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) != Some("db") {
                continue;
            }
            let Ok(m) = Manifest::open(&entry.path()) else { continue };
            for (k, b) in m.play_bases().unwrap_or_default() {
                let e = bases.entry(k).or_insert(b);
                *e = (*e).max(b);
            }
            let (Ok(stats), Ok(maps)) = (m.device_stats(), m.mappings()) else { continue };
            let by_dev: HashMap<String, &str> = maps.iter().map(|m| (fat_key(&m.dev_rel), m.src_rel.as_str())).collect();
            for (key, (_, st)) in stats {
                if st.playcount > 0 {
                    if let Some(rel) = by_dev.get(&key) {
                        add(rel, st.playcount as u32, None);
                    }
                }
            }
        }
    }
    for (k, b) in bases {
        songs.entry(k).or_default().base = Some(b);
    }
    songs.retain(|k, _| !sleep.has(k));
    songs.into_iter().map(|(k, s)| (k, (stats::combined_plays(s.base, &s.counts), s.last))).collect()
}

/// Work out every smart playlist (or just `only`).
fn evaluate_all(app: &AppHandle, st: &PlayerState, defs: &[Smart]) -> CmdResult<Vec<Vec<String>>> {
    let root = library_root(app)?;
    let tv = views(app, &root, st);
    let p = plays(app);
    let facts: Vec<Facts> = tv
        .iter()
        .map(|v| {
            let (plays, last) = p.get(&v.track.rel.to_lowercase()).copied().unwrap_or((0, None));
            Facts { track: &v.track, rating: v.rating, plays, last_played: last }
        })
        .collect();
    let t = now();
    Ok(defs.iter().map(|d| smart::evaluate(d, &facts, t)).collect())
}

#[derive(Serialize)]
pub struct SmartView {
    #[serde(flatten)]
    def: Smart,
    songs: usize,
}

#[cfg_attr(desktop, allow(dead_code))]
impl SmartView {
    /// (id, name, how many songs it holds now)
    pub fn parts(&self) -> (String, String, usize) {
        (self.def.id.clone(), self.def.name.clone(), self.songs)
    }

    pub fn into_def(self) -> Smart {
        self.def
    }
}

#[tauri::command]
pub async fn smart_list(app: AppHandle, st: State<'_, PlayerState>) -> CmdResult<Vec<SmartView>> {
    let defs = smart::load(&defs_path(&app)?);
    let counts = if st.tracks.lock().unwrap().is_empty() { vec![vec![]; defs.len()] } else { evaluate_all(&app, &st, &defs)? };
    Ok(defs.into_iter().zip(counts).map(|(def, s)| SmartView { def, songs: s.len() }).collect())
}

/// The songs a smart playlist holds now (also for unsaved rules, as a preview).
#[tauri::command]
pub async fn smart_songs(app: AppHandle, st: State<'_, PlayerState>, def: Smart) -> CmdResult<Vec<String>> {
    Ok(evaluate_all(&app, &st, std::slice::from_ref(&def))?.remove(0))
}

/// Create or update (by id) a smart playlist.
#[tauri::command]
pub fn smart_save(app: AppHandle, mut def: Smart) -> CmdResult<Smart> {
    def.name = def.name.trim().to_string();
    smart::validate(&def).map_err(err)?;
    let path = defs_path(&app)?;
    let mut defs = smart::load(&path);
    if defs.iter().any(|d| d.id != def.id && d.name.eq_ignore_ascii_case(&def.name)) {
        return Err(format!("There's already a smart playlist called \"{}\".", def.name));
    }
    let s = load_settings(&app);
    let cfg = rbsync_core::pc_playlists::Config {
        library_root: s.library_root.clone(),
        winamp_dir: None,
        file_dir: (!s.extra_playlist_dir.trim().is_empty()).then(|| PathBuf::from(&s.extra_playlist_dir)),
    };
    if rbsync_core::pc_playlists::list(&cfg).unwrap_or_default().iter().any(|p| p.name.eq_ignore_ascii_case(&def.name)) {
        return Err(format!("There's already a playlist called \"{}\". Smart playlists need their own name, since both go to the iPod.", def.name));
    }
    if def.id.is_empty() {
        def.id = blake3::hash(format!("{}{:?}", def.name, std::time::SystemTime::now()).as_bytes()).to_hex()[..12].to_string();
    }
    match defs.iter_mut().find(|d| d.id == def.id) {
        Some(d) => *d = def.clone(),
        None => defs.push(def.clone()),
    }
    defs.sort_by_key(|d| d.name.to_lowercase());
    smart::save(&path, &defs).map_err(err)?;
    Ok(def)
}

#[tauri::command]
pub fn smart_delete(app: AppHandle, id: String) -> CmdResult<()> {
    let path = defs_path(&app)?;
    let defs: Vec<Smart> = smart::load(&path).into_iter().filter(|d| d.id != id).collect();
    smart::save(&path, &defs).map_err(err)
}

/// Count a play in the app's player.
#[tauri::command]
pub fn record_play(app: AppHandle, rel: String) -> CmdResult<()> {
    library_db(&app)?.record_play(&rel, now()).map_err(err)
}

/// Folders of sleep sounds: plays there don't count, and tidying skips them.
#[tauri::command]
pub fn sleep_folders(app: AppHandle) -> CmdResult<Vec<String>> {
    library_db(&app)?.sleep_folder_names().map_err(err)
}

#[tauri::command]
pub fn set_sleep_folder(app: AppHandle, folder: String, on: bool) -> CmdResult<Vec<String>> {
    let db = library_db(&app)?;
    db.set_sleep_folder(&folder, on, now()).map_err(err)?;
    db.sleep_folder_names().map_err(err)
}

/// Names of smart playlists that are, or were, on the iPod. The two-way
/// playlist sync must leave these alone, or it would copy them back to the
/// PC as ordinary playlists.
pub fn reserved_names(app: &AppHandle) -> Vec<String> {
    let mut names: Vec<String> = defs_path(app).map(|p| smart::load(&p).into_iter().map(|d| d.name).collect()).unwrap_or_default();
    if let Ok(p) = on_ipod_path(app) {
        names.extend(std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok()).unwrap_or_default());
    }
    names.extend(crate::dj::reserved_names(app));
    names
}

/// Write the smart playlists marked for the iPod. Called during a sync,
/// after the songs are copied.
pub fn sync_to_device(app: &AppHandle, st: &PlayerState, dev_root: &Path, pm: &PathMap) -> CmdResult<usize> {
    let defs: Vec<Smart> = smart::load(&defs_path(app)?).into_iter().filter(|d| d.sync).collect();
    if st.tracks.lock().unwrap().is_empty() {
        // The library index isn't loaded yet; load it so the lists aren't empty.
        let tracks = library_db(app)?.load().map_err(err)?;
        *st.tracks.lock().unwrap() = tracks;
    }
    let lists = evaluate_all(app, st, &defs)?;
    let named: Vec<(String, Vec<String>)> = defs.iter().map(|d| d.name.clone()).zip(lists).collect();
    let prev_path = on_ipod_path(app)?;
    let previous: Vec<String> = std::fs::read_to_string(&prev_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let written = smart::write_to_device(dev_root, &named, &previous, pm).map_err(err)?;
    std::fs::write(&prev_path, serde_json::to_string(&written).map_err(err)?).map_err(err)?;
    Ok(written.len())
}

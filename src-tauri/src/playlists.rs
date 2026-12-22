//! Playlist commands: list, edit, create, rename and delete PC playlists.
//!
//! The app's playlists are `.m3u8` files in its own playlist folder
//! (Settings, or the app's data folder). Winamp's are copied in once; see
//! `winamp_link`.

use crate::player::PlayerState;
use crate::{err, load_settings, settings_path, CmdResult, Settings};
use rbsync_core::pc_playlists::{self, Config, Info, Item, PendingOps};
use std::path::PathBuf;
use tauri::{AppHandle, State};

pub(crate) fn ops_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("playlist-ops.json"))
}

const OPS_KV_KEY: &str = "pending_playlist_ops";

fn load_ops_kv(m: &rbsync_core::manifest::Manifest) -> PendingOps {
    m.get_kv(OPS_KV_KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_ops_kv(m: &rbsync_core::manifest::Manifest, ops: &PendingOps) -> CmdResult<()> {
    let json = serde_json::to_string(ops).map_err(err)?;
    m.set_kv(OPS_KV_KEY, &json).map_err(err)
}

/// One-time migration: copy any legacy global `playlist-ops.json` into every
/// known iPod manifest so each iPod tracks its own pending renames/deletes.
fn migrate_global_ops(app: &AppHandle) {
    let Ok(ops_file) = ops_path(app) else { return };
    if !ops_file.is_file() {
        return;
    }
    let legacy = PendingOps::load(&ops_file);
    if !legacy.is_empty() {
        if let Ok(dir) = crate::dirs::data(app).map(|d| d.join("manifests")) {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) != Some("db") {
                        continue;
                    }
                    if let Ok(m) = rbsync_core::manifest::Manifest::open(&p) {
                        let mut cur = load_ops_kv(&m);
                        cur.renames.extend(legacy.renames.clone());
                        for d in &legacy.deletes {
                            if !cur.deletes.iter().any(|x| x.eq_ignore_ascii_case(d)) {
                                cur.deletes.push(d.clone());
                            }
                        }
                        let _ = save_ops_kv(&m, &cur);
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_file(&ops_file);
}

pub(crate) fn load_manifest_ops(app: &AppHandle, m: &rbsync_core::manifest::Manifest) -> PendingOps {
    migrate_global_ops(app);
    load_ops_kv(m)
}

pub(crate) fn clear_manifest_ops(m: &rbsync_core::manifest::Manifest) {
    let _ = m.set_kv(OPS_KV_KEY, "");
}

fn record_op_for_manifests(app: &AppHandle, ops: &PendingOps) {
    if ops.is_empty() {
        return;
    }
    migrate_global_ops(app);
    let Ok(dir) = crate::dirs::data(app).map(|d| d.join("manifests")) else { return };
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("db") {
            continue;
        }
        if let Ok(m) = rbsync_core::manifest::Manifest::open(&p) {
            let mut cur = load_ops_kv(&m);
            cur.renames.extend(ops.renames.clone());
            for d in &ops.deletes {
                if !cur.deletes.iter().any(|x| x.eq_ignore_ascii_case(d)) {
                    cur.deletes.push(d.clone());
                }
            }
            let _ = save_ops_kv(&m, &cur);
        }
    }
}

pub(crate) fn config(s: &Settings) -> Config {
    let opt = |v: &str| (!v.trim().is_empty()).then(|| PathBuf::from(v));
    Config { library_root: s.library_root.clone(), winamp_dir: None, file_dir: opt(&s.extra_playlist_dir) }
}

/// Run a playlist write. (Older versions closed Winamp around this.)
pub(crate) fn run_write<T>(_s: &Settings, f: impl FnOnce() -> CmdResult<T>) -> CmdResult<T> {
    f()
}

/// "Artist - Title" and seconds for library songs, for `#EXTINF` lines.
fn titles(st: &PlayerState) -> impl Fn(&str) -> Option<(String, i64)> + '_ {
    let map: std::collections::HashMap<String, (String, i64)> = st
        .tracks
        .lock()
        .unwrap()
        .iter()
        .map(|t| (t.rel.to_lowercase(), (if t.artist.is_empty() { t.title.clone() } else { format!("{} - {}", t.artist, t.title) }, (t.duration_ms / 1000) as i64)))
        .collect();
    move |rel: &str| map.get(&rel.to_lowercase()).cloned()
}

#[tauri::command]
pub fn playlists_list(app: AppHandle) -> CmdResult<Vec<Info>> {
    pc_playlists::list(&config(&load_settings(&app))).map_err(err)
}

#[tauri::command]
pub fn playlist_items(app: AppHandle, id: String) -> CmdResult<Vec<Item>> {
    pc_playlists::items(&config(&load_settings(&app)), &id).map_err(err)
}

/// Replace a playlist's songs (absolute paths, in order).
#[tauri::command]
pub async fn playlist_save(app: AppHandle, st: State<'_, PlayerState>, id: String, paths: Vec<String>) -> CmdResult<()> {
    let s = load_settings(&app);
    let cfg = config(&s);
    run_write(&s, || pc_playlists::save(&cfg, &id, &paths, &titles(&st)).map_err(err))
}

/// Add library songs to the end of a playlist. Songs already in it are
/// skipped. Returns how many were added.
#[tauri::command]
pub async fn playlist_add(app: AppHandle, st: State<'_, PlayerState>, id: String, rels: Vec<String>) -> CmdResult<usize> {
    let s = load_settings(&app);
    let cfg = config(&s);
    run_write(&s, || {
        let current = pc_playlists::items(&cfg, &id).map_err(err)?;
        let have: std::collections::HashSet<String> = current.iter().filter_map(|i| i.rel.as_ref().map(|r| r.to_lowercase())).collect();
        let mut seen = std::collections::HashSet::new();
        let new: Vec<String> = rels.into_iter().filter(|r| !have.contains(&r.to_lowercase()) && seen.insert(r.to_lowercase())).collect();
        if new.is_empty() {
            return Ok(0);
        }
        let mut paths: Vec<String> = current.into_iter().map(|i| i.path).collect();
        paths.extend(pc_playlists::abs_paths(&cfg, &new));
        pc_playlists::save(&cfg, &id, &paths, &titles(&st)).map_err(err)?;
        Ok(new.len())
    })
}

#[tauri::command]
pub async fn playlist_create(app: AppHandle, st: State<'_, PlayerState>, name: String, rels: Vec<String>) -> CmdResult<Info> {
    let mut s = load_settings(&app);
    if s.extra_playlist_dir.trim().is_empty() {
        // Nowhere to keep playlists yet: use a folder of the app's own, and
        // remember it so syncs pick the playlists up.
        let dir = crate::dirs::data(&app).map_err(err)?.join("Playlists");
        std::fs::create_dir_all(&dir).map_err(err)?;
        s.extra_playlist_dir = dir.display().to_string();
        let p = settings_path(&app)?;
        std::fs::write(p, serde_json::to_string_pretty(&s).map_err(err)?).map_err(err)?;
    }
    let cfg = config(&s);
    run_write(&s, || {
        let paths = pc_playlists::abs_paths(&cfg, &rels);
        pc_playlists::create(&cfg, &name, &paths, &titles(&st)).map_err(err)
    })
}

#[tauri::command]
pub async fn playlist_rename(app: AppHandle, id: String, name: String) -> CmdResult<String> {
    let s = load_settings(&app);
    let cfg = config(&s);
    run_write(&s, || {
        let mut ops = PendingOps::default();
        let new_id = pc_playlists::rename(&cfg, &id, &name, &mut ops).map_err(err)?;
        record_op_for_manifests(&app, &ops);
        Ok(new_id)
    })
}

#[tauri::command]
pub async fn playlist_delete(app: AppHandle, id: String) -> CmdResult<()> {
    let s = load_settings(&app);
    let cfg = config(&s);
    run_write(&s, || {
        let mut ops = PendingOps::default();
        pc_playlists::delete(&cfg, &id, &mut ops).map_err(err)?;
        record_op_for_manifests(&app, &ops);
        Ok(())
    })
}

//! Filling an iPod shuffle (see rbsync_core::shuffle). The page picks the
//! songs, most wanted first; this keeps as many as fit.

use crate::player::PlayerState;
use crate::{err, load_settings, AppState, CmdResult};
use rbsync_core::ipod::{self, SyncKind};
use rbsync_core::shuffle::{self, Layout, Preview, Want};
use rbsync_core::transcode;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};

fn shuffle_root(app: &AppHandle) -> CmdResult<(PathBuf, Layout)> {
    let s = load_settings(app);
    let root = PathBuf::from(&s.device_root);
    if s.device_root.is_empty() || !ipod::is_ipod(&root) {
        return Err("Plug in your iPod shuffle and pick it on the Device page.".into());
    }
    let id = ipod::identify(&root);
    match (id.sync, id.family) {
        (SyncKind::Shuffle, Some(f)) => Ok((root, Layout::for_family(f))),
        _ => Err(format!("This is an {}, not an iPod shuffle.", id.name)),
    }
}

fn wants(st: &PlayerState, rels: &[String]) -> Vec<Want> {
    let tracks = st.tracks.lock().unwrap();
    let by: HashMap<String, &rbsync_core::library::Track> = tracks.iter().map(|t| (t.rel.to_lowercase(), t)).collect();
    rels.iter()
        .filter_map(|r| by.get(&r.to_lowercase()))
        .map(|t| Want {
            rel: t.rel.clone(),
            title: if t.title.is_empty() { t.rel.rsplit('/').next().unwrap_or(&t.rel).to_string() } else { t.title.clone() },
            artist: t.artist.clone(),
            album: t.album.clone(),
            track: t.track.unwrap_or(0),
            duration_ms: t.duration_ms,
            size: t.size,
            mtime: t.mtime,
            codec: t.codec.clone(),
            sample_rate: t.sample_rate,
            bits: t.bits,
        })
        .collect()
}

#[tauri::command]
pub async fn shuffle_preview(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>) -> CmdResult<Preview> {
    let (root, _) = shuffle_root(&app)?;
    shuffle::preview(&root, &wants(&st, &rels)).map_err(err)
}

#[derive(Serialize, Clone)]
struct Progress {
    done: usize,
    total: usize,
    song: String,
}

/// Fill the shuffle. Progress comes as "shuffle-progress" events; Cancel on
/// the Sync page (cancel_sync) stops it between songs.
#[tauri::command]
pub async fn shuffle_fill(app: AppHandle, st: State<'_, PlayerState>, state: State<'_, AppState>, rels: Vec<String>) -> CmdResult<Preview> {
    let (root, layout) = shuffle_root(&app)?;
    let want = wants(&st, &rels);
    if want.iter().any(|w| !shuffle::playable_want(w)) && transcode::find_ffmpeg().is_none() {
        transcode::install_ffmpeg().map_err(|e| format!("Converting songs to MP3 for the shuffle needs ffmpeg, and installing it automatically failed: {e}"))?;
    }
    let s = load_settings(&app);
    let cache = crate::dirs::cache(&app).map_err(err)?.join("shuffle-mp3");
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("A sync is already running.".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let running = state.running.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        // Off again however this ends, or nothing could sync until a restart.
        struct Done(std::sync::Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _done = Done(running);
        shuffle::fill(
            &root,
            layout,
            Path::new(&s.library_root),
            &want,
            transcode::find_ffmpeg().as_deref(),
            &cache,
            &mut |done, total, song| {
                let _ = app.emit("shuffle-progress", Progress { done, total, song: song.to_string() });
            },
            &|| cancel.load(Ordering::SeqCst),
        )
    })
    .await
    .map_err(err)?;
    res.map_err(err)
}

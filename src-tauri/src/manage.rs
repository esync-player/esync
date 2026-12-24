//! Library management commands: editing song info (with undo) and finding
//! songs that need attention.

use crate::player::{library_db, library_root, load_ratings, merge_tracks, views, PlayerState, TrackView};
use crate::{err, CmdResult};
use rbsync_core::library::Track;
use rbsync_core::tags::{self, Batch, Change, Edit};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

fn pick<'a>(all: &'a [Track], rels: &[String]) -> Vec<&'a Track> {
    let want: std::collections::HashSet<&str> = rels.iter().map(String::as_str).collect();
    all.iter().filter(|t| want.contains(t.rel.as_str())).collect()
}

/// What saving `edit` on these songs would change.
#[tauri::command]
pub fn tags_preview(st: State<'_, PlayerState>, rels: Vec<String>, edit: Edit) -> CmdResult<Vec<Change>> {
    let all = st.tracks.lock().unwrap();
    tags::plan(&pick(&all, &rels), &edit).map_err(err)
}

#[derive(Serialize)]
pub struct EditResult {
    batch: Option<i64>,
    written: usize,
    skipped: Vec<(String, String)>,
    changed: Vec<TrackView>,
}

fn finish(app: &AppHandle, st: &PlayerState, report: tags::ApplyReport, db: &mut rbsync_core::library::LibraryDb) -> CmdResult<EditResult> {
    let root = library_root(app)?;
    let updated = db.reindex(&root, &report.written).map_err(err)?;
    let changed = merge_tracks(st, &updated);
    Ok(EditResult { batch: report.batch, written: report.written.len(), skipped: report.skipped, changed })
}

/// Write `edit` into the songs' files.
#[tauri::command]
pub async fn tags_apply(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>, edit: Edit) -> CmdResult<EditResult> {
    refuse_during_sync(&app)?;
    let root = library_root(&app)?;
    let index = st.tracks.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<PlayerState>();
        let changes = tags::plan(&pick(&index, &rels), &edit).map_err(err)?;
        let files: std::collections::HashSet<&str> = changes.iter().map(|c| c.rel.as_str()).collect();
        let label = match files.len() {
            1 => format!("Edited \"{}\"", index.iter().find(|t| files.contains(t.rel.as_str())).map_or("", |t| t.title.as_str())),
            n => format!("Edited {n} songs"),
        };
        let mut db = library_db(&app)?;
        let report = tags::apply(db.conn_mut(), &root, &index, &changes, &label).map_err(err)?;
        finish(&app, &st, report, &mut db)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn tags_history(app: AppHandle) -> CmdResult<Vec<Batch>> {
    let mut db = library_db(&app)?;
    tags::history(db.conn_mut(), 30).map_err(err)
}

#[tauri::command]
pub async fn tags_undo(app: AppHandle, st: State<'_, PlayerState>, batch: i64) -> CmdResult<EditResult> {
    refuse_during_sync(&app)?;
    let root = library_root(&app)?;
    let index = st.tracks.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<PlayerState>();
        let mut db = library_db(&app)?;
        let report = tags::undo(db.conn_mut(), &root, &index, batch).map_err(err)?;
        finish(&app, &st, report, &mut db)
    })
    .await
    .map_err(err)?
}

/// Album folders with no cover art at all.
#[tauri::command]
pub async fn library_missing_art(app: AppHandle, st: State<'_, PlayerState>) -> CmdResult<Vec<String>> {
    let root = library_root(&app)?;
    let rels: Vec<String> = st.tracks.lock().unwrap().iter().map(|t| t.rel.clone()).collect();
    tauri::async_runtime::spawn_blocking(move || {
        let refs: Vec<&str> = rels.iter().map(String::as_str).collect();
        Ok(rbsync_core::art::folders_without_art(&root, &refs))
    })
    .await
    .map_err(err)?
}

// ----- Tidy file names and duplicates -----

use rbsync_core::organize::{self, DupeGroup, Move};

/// After the app moved songs: update the library index, ratings and play
/// counts, active play queue paths, and point playlists at the new places.
/// `playlist_moves` can differ from the file moves (a set-aside duplicate
/// is replaced in playlists and the queue by the copy that was kept).
pub(crate) fn after_moves(app: &AppHandle, st: &PlayerState, moved: &[Move], playlist_moves: &[(String, String)]) -> CmdResult<Vec<TrackView>> {
    // Ratings and play counts move with the songs (rename_rels).
    let root = library_root(app)?;
    let mut db = library_db(app)?;
    let pairs: Vec<(String, String)> = moved.iter().map(|m| (m.from.clone(), m.to.clone())).collect();
    db.rename_rels(&pairs).map_err(err)?;
    follow_in_sync_records(app, &root, &pairs);
    *st.tracks.lock().unwrap() = db.load().map_err(err)?;
    let queue_pairs: Vec<(std::path::PathBuf, std::path::PathBuf)> = if playlist_moves.is_empty() {
        pairs.iter()
    } else {
        playlist_moves.iter()
    }
    .map(|(from, to)| (crate::player::abs(&root, from), crate::player::abs(&root, to)))
    .collect();
    st.player().rename_paths(&queue_pairs);
    if !playlist_moves.is_empty() {
        let s = crate::load_settings(app);
        let cfg = crate::playlists::config(&s);
        rbsync_core::pc_playlists::follow_moves(&cfg, playlist_moves).map_err(err)?;
    }
    load_ratings(app, st);
    Ok(views(app, &root, st))
}

/// Tell every iPod's sync records (kept on the PC, so the iPod needn't be
/// connected) about songs the app renamed, so the next sync updates their
/// iPod copies instead of deleting and copying them again. A problem here
/// only costs a re-copy, so it doesn't fail the rename.
pub(crate) fn follow_in_sync_records(app: &AppHandle, root: &std::path::Path, moved: &[(String, String)]) {
    let moves: Vec<(String, String, u64, i64)> = moved
        .iter()
        .filter(|(from, to)| !to.starts_with(organize::REMOVED_DIR) && !from.starts_with(organize::REMOVED_DIR))
        .filter_map(|(from, to)| {
            let meta = std::fs::metadata(crate::player::abs(root, to)).ok()?;
            Some((from.clone(), to.clone(), meta.len(), rbsync_core::scan::mtime_secs(&meta)))
        })
        .collect();
    if moves.is_empty() {
        return;
    }
    let Ok(dir) = crate::dirs::data(app).map(|d| d.join("manifests")) else { return };
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("db") {
            continue;
        }
        let mut m = match rbsync_core::manifest::Manifest::open(&p) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("couldn't open {}: {e}", p.display());
                continue;
            }
        };
        if let Err(e) = m.follow_library_moves(&moves) {
            eprintln!("couldn't update the sync records in {}: {e}", p.display());
        }
    }
}

/// Renaming or retagging songs while a sync copies them would make it copy
/// them again (or fail half-way), so these wait for the sync.
pub(crate) fn refuse_during_sync(app: &AppHandle) -> CmdResult<()> {
    if app.state::<crate::AppState>().running.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("Wait for the sync to finish first. Changing songs while they're being copied would copy them again.".into());
    }
    Ok(())
}

#[derive(Serialize)]
pub struct MoveResult {
    batch: Option<i64>,
    moved: usize,
    skipped: Vec<(String, String)>,
    tracks: Vec<TrackView>,
}

/// Renames that would file these songs by their tags.
#[tauri::command]
pub fn tidy_preview(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>) -> CmdResult<Vec<Move>> {
    let sleep = library_db(&app)?.sleep_folders().map_err(err)?;
    let all = st.tracks.lock().unwrap();
    Ok(plan_tidy(&all, &rels, &sleep))
}

/// Sleep sounds stay in the folder they were put in, not under their artists.
fn plan_tidy(all: &[Track], rels: &[String], sleep: &rbsync_core::library::SleepFolders) -> Vec<Move> {
    let songs: Vec<&Track> = pick(all, rels).into_iter().filter(|t| !sleep.has(&t.rel)).collect();
    organize::plan_tidy(&songs, all)
}

#[tauri::command]
pub async fn tidy_apply(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>) -> CmdResult<MoveResult> {
    refuse_during_sync(&app)?;
    let root = library_root(&app)?;
    let index = st.tracks.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<PlayerState>();
        let mut db = library_db(&app)?;
        let moves = plan_tidy(&index, &rels, &db.sleep_folders().map_err(err)?);
        let label = format!("Tidied {} file names", moves.len());
        let r = organize::apply(db.conn_mut(), &root, &index, &moves, &label).map_err(err)?;
        drop(db);
        let pl: Vec<(String, String)> = r.moved.iter().map(|m| (m.from.clone(), m.to.clone())).collect();
        let tracks = after_moves(&app, &st, &r.moved, &pl)?;
        rbsync_core::standard::update_folder_playlists(&root, &r.moved);
        Ok(MoveResult { batch: r.batch, moved: r.moved.len(), skipped: r.skipped, tracks })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn dupes_find(st: State<'_, PlayerState>) -> CmdResult<Vec<DupeGroup>> {
    let all = st.tracks.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || Ok(organize::find_duplicates(&all))).await.map_err(err)?
}

/// Set duplicates aside (into the hidden removed-songs folder). `pairs` are
/// (song to set aside, copy to keep); history copies to the kept copy while
/// staying under the removed path so Undo restores both file and ratings.
#[tauri::command]
pub async fn dupes_set_aside(app: AppHandle, st: State<'_, PlayerState>, pairs: Vec<(String, String)>) -> CmdResult<MoveResult> {
    refuse_during_sync(&app)?;
    let root = library_root(&app)?;
    let index = st.tracks.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<PlayerState>();
        let day = {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            format!("set-aside-{secs}")
        };
        let rels: Vec<String> = pairs.iter().map(|p| p.0.clone()).collect();
        let moves = organize::plan_set_aside(&rels, &day);
        let label = format!("Set aside {} duplicate{}", moves.len(), if moves.len() == 1 { "" } else { "s" });
        let mut db = library_db(&app)?;
        let r = organize::apply(db.conn_mut(), &root, &index, &moves, &label).map_err(err)?;
        let done: std::collections::HashSet<&str> = r.moved.iter().map(|m| m.from.as_str()).collect();
        let pl: Vec<(String, String)> = pairs.iter().filter(|p| done.contains(p.0.as_str())).cloned().collect();
        db.copy_history(&pl).map_err(err)?;
        drop(db);
        let tracks = after_moves(&app, &st, &r.moved, &pl)?;
        Ok(MoveResult { batch: r.batch, moved: r.moved.len(), skipped: r.skipped, tracks })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn moves_history(app: AppHandle) -> CmdResult<Vec<organize::Batch>> {
    let mut db = library_db(&app)?;
    organize::history(db.conn_mut(), 30).map_err(err)
}

#[tauri::command]
pub async fn moves_undo(app: AppHandle, batch: i64) -> CmdResult<MoveResult> {
    refuse_during_sync(&app)?;
    let root = library_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<PlayerState>();
        let mut db = library_db(&app)?;
        let r = organize::undo(db.conn_mut(), &root, batch).map_err(err)?;
        drop(db);
        // Songs coming back from the removed folder aren't in the index; a
        // targeted re-read adds them, and rename_rels brings their ratings back.
        let back: Vec<String> = r.moved.iter().filter(|m| m.from.starts_with(organize::REMOVED_DIR)).map(|m| m.to.clone()).collect();
        let all_pl: Vec<(String, String)> = r.moved.iter().map(|m| (m.from.clone(), m.to.clone())).collect();
        let mut tracks = after_moves(&app, &st, &r.moved, &all_pl)?;
        // Album playlist files go back to the old names too.
        rbsync_core::standard::update_folder_playlists(&root, &r.moved);
        if !back.is_empty() {
            let mut db = library_db(&app)?;
            let restored = db.reindex(&root, &back).map_err(err)?;
            merge_tracks(&st, &restored);
            tracks = views(&app, &root, &st);
        }
        Ok(MoveResult { batch: None, moved: r.moved.len(), skipped: r.skipped, tracks })
    })
    .await
    .map_err(err)?
}

// ----- Fix to the library standard -----

use rbsync_core::standard::{self, AlbumFix, DiskSources};
use std::collections::HashMap;

/// For each library folder, the iPod folder its songs were copied to (from
/// the sync's records), or the same path under the iPod's Music folder.
/// Empty if no iPod is connected.
fn device_dirs(app: &AppHandle, folders: &std::collections::HashSet<String>) -> HashMap<String, std::path::PathBuf> {
    let s = crate::load_settings(app);
    let Some(dev) = crate::device_opt(&s) else { return HashMap::new() };
    let mut out: HashMap<String, std::path::PathBuf> = HashMap::new();
    if let Ok(m) = crate::open_manifest(app, &dev) {
        if let Ok(maps) = m.mappings() {
            for mp in maps {
                let folder = mp.src_rel.rsplit_once('/').map_or("", |(d, _)| d);
                if folders.contains(folder) && !out.contains_key(folder) {
                    if let Some((dir, _)) = mp.dev_rel.rsplit_once('/') {
                        out.insert(folder.to_string(), dir.split('/').fold(dev.clone(), |p, c| p.join(c)));
                    }
                }
            }
        }
    }
    for f in folders {
        out.entry(f.clone()).or_insert_with(|| f.split('/').fold(dev.join(rbsync_core::pathmap::DEVICE_MUSIC_DIR), |p, c| p.join(c)));
    }
    out
}

fn check_standard(app: &AppHandle, all: &[Track], rels: &[String], overrides: &HashMap<String, u32>) -> CmdResult<Vec<AlbumFix>> {
    let root = library_root(app)?;
    let folders: std::collections::HashSet<String> = if rels.is_empty() {
        all.iter().map(|t| t.rel.rsplit_once('/').map_or("", |(d, _)| d).to_string()).collect()
    } else {
        rels.iter().map(|r| r.rsplit_once('/').map_or("", |(d, _)| d).to_string()).collect()
    };
    let sources = DiskSources { root: &root, device_dirs: device_dirs(app, &folders) };
    Ok(standard::check(all, rels, &sources, overrides))
}

/// Albums that don't meet the library standard, with the fix for each.
/// `rels` limits the check to these songs' folders (all if empty);
/// `overrides` are track numbers typed in by hand.
#[tauri::command]
pub async fn standard_check(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>, overrides: HashMap<String, u32>) -> CmdResult<Vec<AlbumFix>> {
    let all = st.tracks.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || check_standard(&app, &all, &rels, &overrides)).await.map_err(err)?
}

#[derive(Serialize)]
pub struct StandardResult {
    /// Journal ids, for undo.
    tag_batch: Option<i64>,
    move_batch: Option<i64>,
    albums: usize,
    retagged: usize,
    renamed: usize,
    playlists: Vec<String>,
    skipped: Vec<(String, String)>,
    tracks: Vec<TrackView>,
}

/// Fix the chosen album folders: track numbers first, then file names from
/// the corrected tags, then the album's own playlist files.
#[tauri::command]
pub async fn standard_apply(
    app: AppHandle,
    sync: State<'_, crate::AppState>,
    folders: Vec<String>,
    overrides: HashMap<String, u32>,
) -> CmdResult<StandardResult> {
    if sync.running.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("Wait for the sync to finish before fixing albums. Changing files while they are being copied would copy them again.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<PlayerState>();
        let root = library_root(&app)?;
        let index = st.tracks.lock().unwrap().clone();
        let wanted: std::collections::HashSet<&str> = folders.iter().map(String::as_str).collect();
        let rels: Vec<String> = index.iter().filter(|t| wanted.contains(t.rel.rsplit_once('/').map_or("", |(d, _)| d))).map(|t| t.rel.clone()).collect();
        if rels.is_empty() {
            return Err("Those albums aren't in the library any more. Rescan and try again.".into());
        }
        let fixes: Vec<AlbumFix> = check_standard(&app, &index, &rels, &overrides)?.into_iter().filter(|a| a.fixable).collect();
        let albums = fixes.len();
        let mut skipped = Vec::new();

        // 1. Track and disc numbers.
        let changes = standard::tag_changes(&fixes);
        let mut tag_batch = None;
        let mut retagged = 0;
        if !changes.is_empty() {
            let label = format!("Fixed track numbers in {albums} album{}", if albums == 1 { "" } else { "s" });
            let mut db = library_db(&app)?;
            let report = tags::apply(db.conn_mut(), &root, &index, &changes, &label).map_err(err)?;
            let updated = db.reindex(&root, &report.written).map_err(err)?;
            merge_tracks(&st, &updated);
            tag_batch = report.batch;
            retagged = report.written.len();
            skipped.extend(report.skipped);
        }

        // 2. File names, worked out again from the corrected tags. Songs whose
        // numbers couldn't be written keep their names.
        let index = st.tracks.lock().unwrap().clone();
        let failed: std::collections::HashSet<&str> = skipped.iter().map(|(r, _)| r.as_str()).collect();
        let after = check_standard(&app, &index, &rels, &HashMap::new())?;
        let moves: Vec<Move> = after
            .iter()
            .filter(|a| a.fixable && wanted.contains(a.folder.as_str()))
            .flat_map(|a| a.songs.iter())
            .filter(|s| !failed.contains(s.rel.as_str()))
            .filter_map(|s| s.to.clone().map(|to| Move { from: s.rel.clone(), to }))
            .collect();
        let (moves, stuck) = standard::order_moves(moves);
        skipped.extend(stuck.into_iter().map(|m| (m.from, "its new name is taken by another song in the album; fix it by hand".to_string())));
        let mut move_batch = None;
        let mut renamed = 0;
        let mut playlists = Vec::new();
        if !moves.is_empty() {
            let label = format!("Renamed {} files to the library standard", moves.len());
            let mut db = library_db(&app)?;
            let r = organize::apply(db.conn_mut(), &root, &index, &moves, &label).map_err(err)?;
            drop(db);
            move_batch = r.batch;
            renamed = r.moved.len();
            skipped.extend(r.skipped);
            let pl: Vec<(String, String)> = r.moved.iter().map(|m| (m.from.clone(), m.to.clone())).collect();
            after_moves(&app, &st, &r.moved, &pl)?;
            // 3. Playlist files saved with the albums.
            playlists = standard::update_folder_playlists(&root, &r.moved);
        }
        Ok(StandardResult { tag_batch, move_batch, albums, retagged, renamed, playlists, skipped, tracks: views(&app, &root, &st) })
    })
    .await
    .map_err(err)?
}

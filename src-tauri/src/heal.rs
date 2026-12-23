//! Healing albums after a new CD rip: spotting new rips in the library
//! folder, showing the fix, and applying it once the listener approves.
//! The plan itself is worked out in `rbsync_core::rip`.

use crate::manage::{after_moves, refuse_during_sync};
use crate::player::{library_db, library_root, views, PlayerState, TrackView};
use crate::{err, load_settings, CmdResult, Settings};
use rbsync_core::library::{LibraryDb, Track};
use rbsync_core::organize::{self, Move};
use rbsync_core::rip::{self, HealPlan};
use rbsync_core::riplog::Verdict;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

/// How often the library folder is looked through for new rips.
#[cfg(not(target_os = "android"))]
const WATCH_EVERY_SECS: u64 = 90;
/// A rip counts as finished once nothing in its folder changed for this long.
#[cfg(not(target_os = "android"))]
const SETTLE_SECS: i64 = 60;
/// On first use, rips from the last two weeks are still checked.
#[cfg(not(target_os = "android"))]
const FIRST_LOOK_BACK_SECS: i64 = 14 * 24 * 3600;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PendingRip {
    pub folder: String,
    pub artist: String,
    pub album: String,
    /// The rip log's verdict, if it has a log.
    pub verdict: Option<Verdict>,
}

/// One album check or fix at a time: the background look and the window
/// take turns instead of writing the index at the same moment.
static BUSY: Mutex<()> = Mutex::new(());

fn take_turn() -> std::sync::MutexGuard<'static, ()> {
    BUSY.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
pub struct HealState {
    pending: Mutex<Vec<PendingRip>>,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn join(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|p| !p.is_empty())
        .fold(root.to_path_buf(), |p, c| p.join(c))
}

/// Where set-aside songs go: the folder chosen in Settings, or else a
/// folder next to the library named after it ("Music" -> "Music-Set-Aside").
/// It is outside the library, so it isn't scanned or synced.
pub(crate) fn set_aside_root(s: &Settings, root: &Path) -> PathBuf {
    if !s.set_aside_dir.trim().is_empty() {
        return PathBuf::from(s.set_aside_dir.trim());
    }
    match (root.parent(), root.file_name()) {
        (Some(parent), Some(name)) => parent.join(format!("{}-Set-Aside", name.to_string_lossy())),
        // A whole drive as the library: a hidden folder inside it.
        _ => root.join(organize::REMOVED_DIR),
    }
}

fn done_key(folder: &str) -> String {
    format!("rip_done:{}", folder.to_lowercase())
}

/// Re-read the songs of one folder from disk into the index, and drop the
/// ones that are gone. Returns the whole index.
fn reindex_folder(db: &mut LibraryDb, root: &Path, folder: &str) -> CmdResult<Vec<Track>> {
    let dir = join(root, folder);
    let rd = std::fs::read_dir(&dir).map_err(|e| format!("Can't open {}: {e}", dir.display()))?;
    let on_disk: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| rbsync_core::scan::is_audio(n) && !n.starts_with('.'))
        .map(|n| format!("{folder}/{n}"))
        .collect();
    let have: HashSet<&str> = on_disk.iter().map(String::as_str).collect();
    let gone: Vec<String> = db
        .load()
        .map_err(err)?
        .into_iter()
        .map(|t| t.rel)
        .filter(|r| {
            r.rsplit_once('/').map(|(d, _)| d) == Some(folder) && !have.contains(r.as_str())
        })
        .collect();
    if !gone.is_empty() {
        db.forget(&gone).map_err(err)?;
    }
    db.reindex(root, &on_disk).map_err(err)?;
    db.load().map_err(err)
}

/// Look at one folder and work out its fix. Updates the index for it.
fn check_folder(app: &AppHandle, folder: &str) -> CmdResult<(HealPlan, Vec<Track>)> {
    let root = library_root(app)?;
    let mut db = library_db(app)?;
    let all = reindex_folder(&mut db, &root, folder)?;
    let songs: Vec<Track> = all
        .iter()
        .filter(|t| t.rel.rsplit_once('/').map(|(d, _)| d) == Some(folder))
        .cloned()
        .collect();
    let orphans = db.orphans_in(folder).map_err(err)?;
    let view = rip::gather(&root, folder, songs, orphans);
    *app.state::<PlayerState>().tracks.lock().unwrap() = all.clone();
    Ok((rip::plan(&view), all))
}

/// The fix for the newest CD rip in a folder (or the folder of a song).
#[tauri::command]
pub async fn rip_check(app: AppHandle, folder: String) -> CmdResult<HealPlan> {
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = take_turn();
        check_folder(&app, &folder).map(|(p, _)| p)
    })
    .await
    .map_err(err)?
}

/// New rips waiting for the listener to review.
#[tauri::command]
pub fn rips_pending(st: State<'_, HealState>) -> Vec<PendingRip> {
    st.pending.lock().unwrap().clone()
}

/// "Not now / leave it as it is": don't bring this rip up again.
#[tauri::command]
pub fn rip_dismiss(app: AppHandle, folder: String) -> CmdResult<Vec<PendingRip>> {
    library_db(&app)?
        .set_meta(&done_key(&folder), &now().to_string())
        .map_err(err)?;
    let st = app.state::<HealState>();
    let mut p = st.pending.lock().unwrap();
    p.retain(|r| r.folder != folder);
    Ok(p.clone())
}

#[derive(Serialize)]
pub struct HealResult {
    set_aside: usize,
    retagged: usize,
    renamed: usize,
    cover: bool,
    playlists: usize,
    /// Songs whose listening history moved to the CD copy.
    carried: usize,
    /// Where the set-aside songs went.
    set_aside_dir: String,
    /// Cloud backup apps closed during the fix and started again.
    paused: Vec<String>,
    skipped: Vec<(String, String)>,
    tracks: Vec<TrackView>,
}

/// Apply the fix the listener approved. `fingerprint` is the plan they saw;
/// if the folder changed since, nothing is done.
#[tauri::command]
pub async fn rip_apply(
    app: AppHandle,
    folder: String,
    fingerprint: String,
) -> CmdResult<HealResult> {
    refuse_during_sync(&app)?;
    tauri::async_runtime::spawn_blocking(move || fix_now(&app, &folder, &fingerprint))
        .await
        .map_err(err)?
}

/// Apply a fix, with cloud backup apps paused if the listener wants that.
fn fix_now(app: &AppHandle, folder: &str, fingerprint: &str) -> CmdResult<HealResult> {
    // Cloud backup apps mirroring the library could upload songs halfway
    // through being renamed, or bring old names back. The guard resumes them
    // automatically even on early return or panic.
    let paused = load_settings(app).pause_cloud.then(crate::cloud::pause_guarded);
    let r = {
        let _turn = take_turn();
        apply(app, folder, fingerprint)
    };
    let names = paused.as_ref().map_or_else(Vec::new, |g| g.names());
    drop(paused);
    r.map(|mut r| {
        r.paused = names;
        r
    })
}

/// A rip fixed without asking, for the "fixed" note in the window.
#[cfg(not(target_os = "android"))]
#[derive(Serialize, Clone)]
struct AutoFixed {
    folder: String,
    artist: String,
    album: String,
    renamed: usize,
    retagged: usize,
    cover: bool,
    paused: Vec<String>,
    skipped: usize,
}

fn apply(app: &AppHandle, folder: &str, fingerprint: &str) -> CmdResult<HealResult> {
    let root = library_root(app)?;
    let settings = load_settings(app);
    let (plan, index) = check_folder(app, folder)?;
    if plan.fingerprint != fingerprint {
        return Err("The album's folder changed since you looked at it. Have another look at the fix and try again.".into());
    }
    if let Some(b) = plan.blockers.first() {
        return Err(b.clone());
    }
    let aside_root = set_aside_root(&settings, &root);
    let st = app.state::<PlayerState>();
    let mut skipped: Vec<(String, String)> = Vec::new();
    let mut db = library_db(app)?;

    // 1-3. Older copies the CD replaces leave the library first (so the CD
    // copies can take their names), then cover.jpg, then one checked write
    // per song for tags, totals, the ID3 block and the embedded cover.
    let files = rip::apply_files(&root, &aside_root, &plan, &index).map_err(err)?;
    skipped.extend(files.skipped);
    let aside_done = files.set_aside;
    if !aside_done.is_empty() {
        db.forget(&aside_done).map_err(err)?;
        let gone: HashSet<String> = aside_done.iter().map(|r| r.to_lowercase()).collect();
        st.tracks.lock().unwrap().retain(|t| !gone.contains(&t.rel.to_lowercase()));
    }
    let made_cover = files.cover_made;
    let written = files.written;
    let mut journal = files.changes;
    let updated = db.reindex(&root, &written).map_err(err)?;
    crate::player::merge_tracks(&st, &updated);
    let index = st.tracks.lock().unwrap().clone();

    // 4. File names.
    let moves: Vec<Move> = plan
        .songs
        .iter()
        .filter_map(|s| {
            s.to.clone().map(|to| Move {
                from: s.rel.clone(),
                to,
            })
        })
        .collect();
    let (moves, stuck) = rbsync_core::standard::order_moves(moves);
    skipped.extend(stuck.into_iter().map(|m| {
        (
            m.from,
            "its new name is taken by another song in the album".to_string(),
        )
    }));
    let mut renamed: HashMap<String, String> = HashMap::new();
    if !moves.is_empty() {
        let label = format!(
            "Renamed {} songs in {} after a CD rip",
            moves.len(),
            plan.album
        );
        let r = organize::apply(db.conn_mut(), &root, &index, &moves, &label).map_err(err)?;
        skipped.extend(r.skipped);
        renamed = r
            .moved
            .iter()
            .map(|m| (m.from.clone(), m.to.clone()))
            .collect();
        let pl: Vec<(String, String)> = r
            .moved
            .iter()
            .map(|m| (m.from.clone(), m.to.clone()))
            .collect();
        drop(db);
        after_moves(app, &st, &r.moved, &pl)?;
        db = library_db(app)?;
    }

    // The tag edits, journaled under the songs' new names so Edits can undo
    // them.
    for c in &mut journal {
        if let Some(to) = renamed.get(&c.rel) {
            c.rel = to.clone();
        }
    }
    let retagged = written.len();
    rbsync_core::tags::journal(
        db.conn_mut(),
        &journal,
        &format!("Fixed tags in {} after a CD rip", plan.album),
    )
    .map_err(err)?;

    // 5. Ratings and play counts of replaced copies go to the CD copy, and
    // the app's playlists switch to it.
    let failed: HashSet<&str> = plan
        .set_aside
        .iter()
        .filter(|s| !aside_done.contains(&s.rel))
        .map(|s| s.rel.as_str())
        .collect();
    let carry: Vec<(String, String)> = plan
        .carry
        .iter()
        .filter(|(f, _)| !failed.contains(f.as_str()))
        .cloned()
        .collect();
    let carried = db.carry_history(&carry).map_err(err)?;
    let replaced: Vec<(String, String)> = plan
        .set_aside
        .iter()
        .filter(|s| aside_done.contains(&s.rel))
        .map(|s| (s.rel.clone(), s.replaced_by.clone()))
        .collect();
    if !replaced.is_empty() {
        let cfg = crate::playlists::config(&settings);
        if let Err(e) = rbsync_core::pc_playlists::follow_moves(&cfg, &replaced) {
            skipped.push(("playlists".into(), e.to_string()));
        }
    }

    // 6. The album's own playlist file; the old one is kept with the
    // set-aside songs.
    let (playlists, pl_skipped) = rip::rewrite_playlists(&root, &aside_root, &plan);
    skipped.extend(pl_skipped);

    // Done: don't bring this rip up again.
    db.set_meta(&done_key(folder), &now().to_string())
        .map_err(err)?;
    let tracks = db.load().map_err(err)?;
    *st.tracks.lock().unwrap() = tracks;
    crate::player::load_ratings(app, &st);
    let pending = {
        let hs = app.state::<HealState>();
        let mut p = hs.pending.lock().unwrap();
        p.retain(|r| r.folder != folder);
        p.clone()
    };
    let _ = app.emit("rips-pending", pending);
    Ok(HealResult {
        set_aside: aside_done.len(),
        retagged,
        renamed: renamed.len(),
        cover: made_cover,
        playlists,
        carried: carry.len().min(carried),
        set_aside_dir: aside_root.display().to_string(),
        paused: Vec::new(),
        skipped,
        tracks: views(app, &root, &st),
    })
}

/// Look at rips finished after this: everything since the last look, and
/// always the last two weeks, so a rip copied in with older dates isn't
/// missed. (Rips already dealt with are remembered one by one.)
#[cfg(any(test, not(target_os = "android")))]
fn look_from(since: i64, now: i64) -> i64 {
    since.min(now - FIRST_LOOK_BACK_SECS)
}

/// Look through the library for finished rips that need a fix. Runs in the
/// background; new ones arrive in the UI as `rips-pending`.
#[cfg(not(target_os = "android"))]
fn look(app: &AppHandle) -> CmdResult<()> {
    let s = load_settings(app);
    if !s.rip_watch || s.library_root.is_empty() {
        return Ok(());
    }
    if app
        .state::<crate::AppState>()
        .running
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        return Ok(()); // a sync is copying files: look again later
    }
    let root = library_root(app)?;
    let since = {
        let db = library_db(app)?;
        match db
            .meta("rip_watch_since")
            .map_err(err)?
            .and_then(|v| v.parse::<i64>().ok())
        {
            Some(v) => v,
            None => {
                let v = now() - FIRST_LOOK_BACK_SECS;
                db.set_meta("rip_watch_since", &v.to_string())
                    .map_err(err)?;
                v
            }
        }
    };
    let scan_started = now();
    let marks = rip::find_new(&root, look_from(since, scan_started));
    let t = now();
    let mut changed = false;
    let mut earliest_retry: Option<i64> = None;
    let note_retry = |slot: &mut Option<i64>, mtime: i64| {
        *slot = Some(slot.map_or(mtime, |cur| cur.min(mtime)));
    };
    for m in marks {
        let done = library_db(app)?
            .meta(&done_key(&m.folder))
            .map_err(err)?
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        if m.mtime <= done {
            continue;
        }
        if t - m.mtime < SETTLE_SECS {
            note_retry(&mut earliest_retry, m.mtime);
            continue;
        }
        if app
            .state::<HealState>()
            .pending
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.folder == m.folder)
        {
            note_retry(&mut earliest_retry, m.mtime);
            continue;
        }
        // Still being written to? Look again next time.
        let busy = std::fs::read_dir(join(&root, &m.folder))
            .map(|rd| {
                rd.flatten().any(|e| {
                    e.metadata()
                        .ok()
                        .is_some_and(|md| t - rbsync_core::scan::mtime_secs(&md) < SETTLE_SECS)
                })
            })
            .unwrap_or(true);
        if busy {
            note_retry(&mut earliest_retry, m.mtime);
            continue;
        }
        // One unreadable folder mustn't stop the look at the others.
        let checked = {
            let _turn = take_turn();
            check_folder(app, &m.folder)
        };
        let plan = match checked {
            Ok((p, _)) => p,
            Err(e) => {
                eprintln!("[rips] {}: {e}", m.folder);
                note_retry(&mut earliest_retry, m.mtime);
                continue;
            }
        };
        if plan.blockers.iter().any(|b| b.contains("isn't finished")) {
            note_retry(&mut earliest_retry, m.mtime);
            continue;
        }
        if !plan.has_work() || !plan.blockers.is_empty() {
            library_db(app)?
                .set_meta(&done_key(&m.folder), &t.to_string())
                .map_err(err)?;
            continue;
        }
        // A good rip with nothing to replace: tidy it up without asking.
        // Everything it does can be undone from Edits.
        if s.rip_auto_fix && plan.routine() {
            match fix_now(app, &m.folder, &plan.fingerprint) {
                Ok(r) => {
                    let _ = app.emit(
                        "rip-fixed",
                        AutoFixed {
                            folder: m.folder.clone(),
                            artist: plan.artist.clone(),
                            album: plan.album.clone(),
                            renamed: r.renamed,
                            retagged: r.retagged,
                            cover: r.cover,
                            paused: r.paused,
                            skipped: r.skipped.len(),
                        },
                    );
                    continue;
                }
                // Couldn't: offer it the usual way instead.
                Err(e) => eprintln!("[rips] {}: {e}", m.folder),
            }
        }
        // It waits for an answer, and only this run of the app remembers that:
        // find it again next time until it's fixed or left alone.
        note_retry(&mut earliest_retry, m.mtime);
        let verdict = plan.logs.iter().map(|l| l.verdict).max_by_key(|v| match v {
            Verdict::Problems => 3,
            Verdict::Incomplete => 2,
            Verdict::Clean => 1,
            Verdict::Verified => 0,
        });
        app.state::<HealState>()
            .pending
            .lock()
            .unwrap()
            .push(PendingRip {
                folder: m.folder.clone(),
                artist: plan.artist.clone(),
                album: plan.album.clone(),
                verdict,
            });
        changed = true;
    }
    // (Back to before `since` when one of the older rips still waits.)
    let next_since = earliest_retry.map_or(scan_started - SETTLE_SECS, |u| u.saturating_sub(1));
    if next_since != since {
        let _ = library_db(app)?.set_meta("rip_watch_since", &next_since.to_string());
    }
    if changed {
        let pending = app.state::<HealState>().pending.lock().unwrap().clone();
        let _ = app.emit("rips-pending", pending);
    }
    Ok(())
}

/// Start looking for new rips in the background.
#[cfg(not(target_os = "android"))]
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        // Give the app a moment to start up first.
        std::thread::sleep(std::time::Duration::from_secs(20));
        loop {
            if let Err(e) = look(&app) {
                eprintln!("[rips] {e}");
            }
            std::thread::sleep(std::time::Duration::from_secs(WATCH_EVERY_SECS));
        }
    });
}

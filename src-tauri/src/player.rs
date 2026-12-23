//! Player and library commands.

use crate::{err, load_settings, CmdResult};
use base64::Engine;
use rbsync_core::art::{self, ArtOptions};
use rbsync_core::library::{LibraryDb, RefreshReport, Track};
use rbsync_player::engine::{Cmd, Entry, Mark, Place, QueueEntry, Saved};
use rbsync_player::blend::Sort;
use rbsync_player::queue::Repeat;
use rbsync_player::{Player, PlayerSettings, Status};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

pub struct PlayerState {
    player: Player,
    pub(crate) tracks: Mutex<Vec<Track>>,
    /// The app's star ratings, by lower-cased library path.
    pub(crate) ratings: Mutex<HashMap<String, u8>>,
    art_cache: Mutex<lru::Cache>,
    /// True once OS media controls (SMTC / Now Playing / MPRIS) are attached.
    pub(crate) os_media: std::sync::atomic::AtomicBool,
    /// While a DJ show plays: shuffle and repeat as they were before it
    /// started (the DJ turns both off), put back when the DJ ends.
    dj: Mutex<Option<DjMode>>,
}

#[derive(Serialize, serde::Deserialize, Clone, Copy)]
struct DjMode {
    shuffle: bool,
    repeat: Repeat,
    #[serde(skip)]
    started: Option<std::time::Instant>,
}

mod lru {
    use std::collections::VecDeque;
    /// A tiny most-recently-used cache for album art data URLs.
    #[derive(Default)]
    pub struct Cache {
        items: VecDeque<(String, Option<String>)>,
    }
    impl Cache {
        pub fn get(&mut self, k: &str) -> Option<Option<String>> {
            let i = self.items.iter().position(|(kk, _)| kk == k)?;
            let v = self.items.remove(i)?;
            let out = v.1.clone();
            self.items.push_front(v);
            Some(out)
        }
        pub fn put(&mut self, k: String, v: Option<String>) {
            self.items.push_front((k, v));
            self.items.truncate(64);
        }
    }
}

impl PlayerState {
    pub fn player(&self) -> &Player {
        &self.player
    }
}

fn config_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    crate::dirs::config(app).map_err(err)
}

fn player_settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(config_dir(app)?.join("player.json"))
}

fn ratings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(config_dir(app)?.join("ratings.json"))
}

/// Ratings older versions set in the app and hadn't given Winamp yet
/// (by folded full path). Only read once, by the move to the app's own
/// ratings (see `winamp_link`), which then retires the file.
pub(crate) fn old_overrides(app: &AppHandle) -> Option<(PathBuf, HashMap<String, u8>)> {
    let p = ratings_path(app).ok()?;
    let map = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?;
    Some((p, map))
}

pub fn init(app: &AppHandle) -> PlayerState {
    let settings: PlayerSettings = player_settings_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let player = Player::new(settings);
    player.set_mark_check(mark_check(app.clone()));
    // A DJ show was playing when eSync last closed: still the DJ's.
    let dj = dj_mode_path(app).ok().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<DjMode>(&b).ok());
    player.set_dj(dj.is_some());
    restore_queue(app, &player);
    PlayerState {
        player,
        tracks: Mutex::new(Vec::new()),
        ratings: Mutex::new(HashMap::new()),
        art_cache: Mutex::new(lru::Cache::default()),
        os_media: std::sync::atomic::AtomicBool::new(false),
        dj: Mutex::new(dj),
    }
}

/// Shuffle weight of a song rated 1 star (percent of a normal song's).
const ONE_STAR_WEIGHT: u8 = 25;
/// Shuffle weight of a song rated 2 stars.
const TWO_STAR_WEIGHT: u8 = 50;

/// How shuffle treats songs: it skips intros, outros, skits and silence, by
/// title and length (see `rbsync_core::filler`), unless rated 4 or 5 stars,
/// and plays songs rated 1 or 2 stars less often.
fn mark_check(app: AppHandle) -> rbsync_player::engine::MarkCheck {
    std::sync::Arc::new(move |paths: &[PathBuf]| marks_for(&app, paths))
}

fn marks_for(app: &AppHandle, paths: &[PathBuf]) -> Vec<Mark> {
    let Some(st) = app.try_state::<PlayerState>() else { return Vec::new() };
    let root = PathBuf::from(load_settings(app).library_root);
    let rels: Vec<Option<String>> = paths.iter().map(|p| rel_of(&root, &p.display().to_string()).map(|r| r.to_lowercase())).collect();
    let wanted: std::collections::HashSet<&str> = rels.iter().flatten().map(String::as_str).collect();
    let filler: std::collections::HashSet<String> = {
        let tracks = st.tracks.lock().unwrap();
        let mut set = std::collections::HashSet::new();
        let wanted_lens: std::collections::HashSet<usize> = wanted.iter().map(|s| s.len()).collect();
        for t in tracks.iter() {
            if !wanted_lens.contains(&t.rel.len()) && t.rel.is_ascii() {
                continue;
            }
            let lower = t.rel.to_lowercase();
            if wanted.contains(lower.as_str()) && rbsync_core::filler::is_filler(t) {
                set.insert(lower);
            }
        }
        set
    };
    let ratings = st.ratings.lock().unwrap();
    rels.iter()
        .zip(paths)
        .map(|(r, p)| {
            let Some(r) = r else {
                // Outside the library: the DJ talking, or a podcast.
                let sort = if crate::voice::is_clip(app, p) { Sort::Voice } else { Sort::Alone };
                return Mark { sort, ..Mark::default() };
            };
            let stars = ratings.get(r).copied().unwrap_or(0);
            Mark {
                filler: filler.contains(r) && stars < 4,
                weight: match stars {
                    1 => ONE_STAR_WEIGHT,
                    2 => TWO_STAR_WEIGHT,
                    _ => 100,
                },
                sort: Sort::Song,
            }
        })
        .collect()
}

pub(crate) fn key(path: &Path) -> String {
    rbsync_core::library::fold(&path.display().to_string().replace('/', "\\"))
}

pub(crate) fn library_root(app: &AppHandle) -> CmdResult<PathBuf> {
    let s = load_settings(app);
    if s.library_root.is_empty() || !Path::new(&s.library_root).is_dir() {
        return Err("Choose your music library folder in Settings first.".into());
    }
    Ok(PathBuf::from(s.library_root))
}

pub(crate) fn abs(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

pub(crate) fn rel_of(root: &Path, p: &str) -> Option<String> {
    Path::new(p).strip_prefix(root).ok().map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
}

#[derive(Serialize, Clone)]
pub struct TrackView {
    #[serde(flatten)]
    pub(crate) track: Track,
    pub(crate) rating: u8,
}

pub(crate) fn views(_app: &AppHandle, _root: &Path, st: &PlayerState) -> Vec<TrackView> {
    let tracks = st.tracks.lock().unwrap();
    let ratings = st.ratings.lock().unwrap();
    tracks.iter().map(|t| TrackView { rating: ratings.get(&t.rel.to_lowercase()).copied().unwrap_or(0), track: t.clone() }).collect()
}

/// Merge re-indexed tracks into `st.tracks` in place and return only their views.
pub(crate) fn merge_tracks(st: &PlayerState, changed: &[Track]) -> Vec<TrackView> {
    if !changed.is_empty() {
        let mut tracks = st.tracks.lock().unwrap();
        let mut by_key: HashMap<String, usize> = tracks.iter().enumerate().map(|(i, t)| (t.rel.to_lowercase(), i)).collect();
        for c in changed {
            let k = c.rel.to_lowercase();
            if let Some(&idx) = by_key.get(&k) {
                tracks[idx] = c.clone();
            } else {
                by_key.insert(k, tracks.len());
                tracks.push(c.clone());
            }
        }
        rbsync_core::library::sort_default(&mut tracks);
    }
    let ratings = st.ratings.lock().unwrap();
    changed
        .iter()
        .map(|t| TrackView { rating: ratings.get(&t.rel.to_lowercase()).copied().unwrap_or(0), track: t.clone() })
        .collect()
}

pub(crate) fn library_db(app: &AppHandle) -> CmdResult<LibraryDb> {
    LibraryDb::open(&crate::dirs::data(app).map_err(err)?.join("library.db")).map_err(err)
}

/// Read the app's ratings into memory (after anything changed them).
pub(crate) fn load_ratings(app: &AppHandle, st: &PlayerState) {
    let map = library_db(app).and_then(|db| db.ratings().map_err(err)).unwrap_or_default();
    *st.ratings.lock().unwrap() = map.into_iter().map(|(k, (stars, _))| (k.to_lowercase(), stars)).collect();
}

/// The library as last indexed (instant).
#[tauri::command]
pub async fn library_load(app: AppHandle, st: State<'_, PlayerState>) -> CmdResult<Vec<TrackView>> {
    let root = library_root(&app)?;
    let tracks = library_db(&app)?.load().map_err(err)?;
    *st.tracks.lock().unwrap() = tracks;
    crate::winamp_link::first_run(&app);
    load_ratings(&app, &st);
    // A queue brought back at start-up was marked before the library and
    // ratings were in: mark it again so shuffle skips filler and weights stars.
    st.player.send(Cmd::Remark);
    crate::winamp_link::export_if_wanted(&app);
    Ok(views(&app, &root, &st))
}

#[derive(Serialize, Clone)]
struct ScanProgress {
    done: usize,
    total: usize,
}

#[derive(Serialize)]
pub struct RefreshResult {
    tracks: Vec<TrackView>,
    report: RefreshReport,
}

/// Rescan the library folder. Progress arrives as `library-progress`.
#[tauri::command]
pub async fn library_refresh(app: AppHandle, st: State<'_, PlayerState>) -> CmdResult<RefreshResult> {
    let root = library_root(&app)?;
    if crate::drive::enabled(&app) {
        // The library is the folder on Google Drive. Offline, the last list stands.
        // Reading the whole Drive folder takes a while: at most every 15 minutes from here.
        let a = app.clone();
        let synced = if crate::drive::synced_within(&app, 15 * 60) {
            Err("checked recently".to_string())
        } else {
            tauri::async_runtime::spawn_blocking(move || crate::drive::sync_now(&a)).await.map_err(err)?
        };
        if let Err(e) = &synced {
            eprintln!("[drive] sync: {e}");
            *st.tracks.lock().unwrap() = library_db(&app)?.load().map_err(err)?;
            load_ratings(&app, &st);
        }
        let total = st.tracks.lock().unwrap().len();
        return Ok(RefreshResult { tracks: views(&app, &root, &st), report: rbsync_core::library::RefreshReport { total, ..Default::default() } });
    }
    let app2 = app.clone();
    let root2 = root.clone();
    let (tracks, report) = tauri::async_runtime::spawn_blocking(move || -> CmdResult<_> {
        let mut db = library_db(&app2)?;
        let app3 = app2.clone();
        let res = db
            .refresh(&root2, &move |done, total| {
                let _ = app3.emit("library-progress", ScanProgress { done, total });
            })
            .map_err(err)?;
        // Songs renamed outside the app: their iPod copies follow them too.
        crate::manage::follow_in_sync_records(&app2, &root2, &res.1.renames);
        Ok(res)
    })
    .await
    .map_err(err)??;
    *st.tracks.lock().unwrap() = tracks;
    load_ratings(&app, &st);
    Ok(RefreshResult { tracks: views(&app, &root, &st), report })
}

/// Set star ratings (0–5) for library tracks.
#[tauri::command]
pub async fn set_rating(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>, stars: u8) -> CmdResult<bool> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let rows: Vec<(String, u8, i64)> = rels.iter().map(|r| (r.clone(), stars.min(5), now)).collect();
    library_db(&app)?.set_ratings(&rows).map_err(err)?;
    load_ratings(&app, &st);
    st.player.send(Cmd::Remark);
    // The lock screen and notification show the playing song's stars.
    st.player.poke();
    crate::winamp_link::export_if_wanted(&app);
    Ok(true)
}

#[derive(Serialize, Clone)]
pub struct StatusView {
    #[serde(flatten)]
    pub(crate) status: Status,
    /// The playing file relative to the library, when it's in it.
    pub(crate) rel: Option<String>,
    /// OS media controls are attached and handle hardware media keys globally.
    pub(crate) os_media: bool,
    /// The podcast episode playing, when it is one.
    pub(crate) podcast: Option<crate::podcasts::PodcastNow>,
}

pub(crate) fn build_status_view(app: &AppHandle, st: &PlayerState) -> StatusView {
    let status = st.player.status();
    let root = PathBuf::from(load_settings(app).library_root);
    let rel = status.path.as_deref().and_then(|p| rel_of(&root, p));
    let os_media = st.os_media.load(std::sync::atomic::Ordering::Relaxed);
    let podcast = if rel.is_none() { status.path.as_deref().and_then(|p| crate::podcasts::now_playing(app, p)) } else { None };
    StatusView { status, rel, os_media, podcast }
}

#[tauri::command]
pub fn player_status(app: AppHandle, st: State<'_, PlayerState>) -> StatusView {
    build_status_view(&app, &st)
}

/// One library song with its rating (for windows that don't load the
/// whole library, like the pop-out visualizer).
#[tauri::command]
pub fn track_info(st: State<'_, PlayerState>, rel: String) -> Option<TrackView> {
    let track = st.tracks.lock().unwrap().iter().find(|t| t.rel.eq_ignore_ascii_case(&rel))?.clone();
    let rating = st.ratings.lock().unwrap().get(&rel.to_lowercase()).copied().unwrap_or(0);
    Some(TrackView { track, rating })
}

#[derive(Serialize, Clone)]
pub struct QueueView {
    pub(crate) items: Vec<QueueItemView>,
    pub(crate) current: Option<usize>,
}

#[derive(Serialize, Clone)]
pub struct QueueItemView {
    #[serde(flatten)]
    pub(crate) entry: QueueEntry,
    pub(crate) rel: Option<String>,
    /// For a podcast episode: its title and show.
    pub(crate) podcast: Option<crate::podcasts::PodcastNow>,
}

pub(crate) fn build_queue_view(app: &AppHandle, st: &PlayerState) -> QueueView {
    let root = PathBuf::from(load_settings(app).library_root);
    let (items, current) = st.player.queue();
    QueueView { items: items
            .into_iter()
            .map(|e| {
                let rel = rel_of(&root, &e.path);
                let podcast = if rel.is_none() { crate::podcasts::now_playing(app, &e.path) } else { None };
                QueueItemView { rel, podcast, entry: e }
            })
            .collect(), current }
}

#[tauri::command]
pub fn player_queue(app: AppHandle, st: State<'_, PlayerState>) -> QueueView {
    build_queue_view(&app, &st)
}

/// Play library tracks (by relative path), starting at `start`. No `start`
/// shuffles them (whether or not shuffle is on), leaving out intros, outros,
/// skits and silence, with songs rated 1 or 2 stars mostly near the end.
#[tauri::command]
pub fn player_play(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>, start: Option<usize>) -> CmdResult<()> {
    let root = library_root(&app)?;
    // Other music: the DJ is done.
    dj_mode_off(&app, &st);
    crate::voice::drop_rest_of_show(&app);
    #[cfg(target_os = "android")]
    crate::car::note_pick(&app, rels.clone());
    let mut paths: Vec<PathBuf> = rels.iter().map(|r| abs(&root, r)).collect();
    let start = match start {
        Some(i) => i,
        None => {
            let mut marks = marks_for(&app, &paths);
            marks.resize(paths.len(), Mark::default());
            if marks.iter().any(|m| !m.filler) {
                (paths, marks) = paths.into_iter().zip(marks).filter(|(_, m)| !m.filler).unzip();
            }
            let weights: Vec<u8> = marks.iter().map(|m| m.weight).collect();
            let order = rbsync_player::queue::weighted_order(&weights, &mut rand::thread_rng());
            let mut slots: Vec<Option<PathBuf>> = paths.into_iter().map(Some).collect();
            paths = order.into_iter().filter_map(|i| slots[i].take()).collect();
            0
        }
    };
    st.player.send(Cmd::PlayQueue { paths, start });
    Ok(())
}

/// Add library tracks to the queue: at the end, right after the current
/// song, or now (then back to what was playing).
#[tauri::command]
pub fn player_enqueue(app: AppHandle, st: State<'_, PlayerState>, rels: Vec<String>, place: Place) -> CmdResult<()> {
    let root = library_root(&app)?;
    let entries = rels.iter().map(|r| Entry::from(abs(&root, r))).collect();
    st.player.send(Cmd::Enqueue { entries, place });
    Ok(())
}

/// Move a queue entry from one play position to another.
#[tauri::command]
pub fn player_move(st: State<'_, PlayerState>, from: usize, to: usize) {
    st.player.send(Cmd::Move { from, to });
}

fn queue_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(config_dir(app)?.join("queue.json"))
}

/// Save the queue (and where the current song got to) for next time.
pub(crate) fn save_queue(app: &AppHandle, st: &PlayerState) {
    let Ok(p) = queue_path(app) else { return };
    let saved = st.player.saved_queue();
    if let Ok(json) = serde_json::to_vec(&saved) {
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// Bring back last run's queue, paused on the song you were hearing. Files
/// that are gone are dropped.
fn restore_queue(app: &AppHandle, player: &Player) {
    let Some(mut saved) = queue_path(app)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
    else {
        return;
    };
    if saved.paths.is_empty() {
        return;
    }
    #[cfg(target_os = "ios")]
    for p in &mut saved.paths {
        *p = crate::ios::here(&p.to_string_lossy()).into();
    }
    // Only drop files missing from a folder that's there (an unplugged
    // drive comes back). The phone streams Drive songs it hasn't stored, so
    // it keeps everything.
    let gone: Vec<bool> = if cfg!(mobile) {
        vec![false; saved.paths.len()]
    } else {
        saved.paths.iter().map(|p| !p.exists() && p.parent().is_some_and(|d| d.is_dir())).collect()
    };
    if gone.iter().any(|&g| g) {
        let cur = saved.pos.map(|p| saved.order[p]);
        let mut new_index = vec![None; saved.paths.len()];
        let mut paths = Vec::new();
        for (i, p) in saved.paths.iter().enumerate() {
            if !gone[i] {
                new_index[i] = Some(paths.len());
                paths.push(p.clone());
            }
        }
        let order: Vec<usize> = saved.order.iter().filter_map(|&i| new_index[i]).collect();
        let pos = match cur {
            Some(c) if new_index[c].is_some() => order.iter().position(|&i| Some(i) == new_index[c]),
            Some(c) => {
                saved.position_ms = 0;
                // The next one still there, in play order.
                let at = saved.order.iter().position(|&i| i == c).unwrap_or(0);
                saved.order[at..].iter().find_map(|&i| new_index[i]).and_then(|n| order.iter().position(|&i| i == n))
            }
            None => None,
        };
        saved.paths = paths;
        saved.order = order;
        saved.pos = pos;
    }
    player.send(Cmd::Restore(saved));
}

#[tauri::command]
pub fn player_command(app: AppHandle, st: State<'_, PlayerState>, cmd: String, arg: Option<u64>) -> CmdResult<()> {
    if cmd == "next" {
        crate::dj::note_next(&app, &st);
    }
    let c = match cmd.as_str() {
        "toggle" => Cmd::Toggle,
        "play" => Cmd::Play,
        "pause" => Cmd::Pause,
        "stop" => Cmd::Stop,
        "next" => Cmd::Next,
        "prev" => Cmd::Prev,
        "clear" => Cmd::Clear,
        "seek" => Cmd::Seek(arg.unwrap_or(0)),
        "jump" => Cmd::Jump(arg.unwrap_or(0) as usize),
        "remove" => Cmd::Remove(arg.unwrap_or(0) as usize),
        other => return Err(format!("unknown player command {other}")),
    };
    st.player.send(c);
    Ok(())
}

pub(crate) fn apply_player_settings(app: &AppHandle, st: &PlayerState, settings: PlayerSettings) -> CmdResult<()> {
    st.player.send(Cmd::Settings(settings.clone()));
    let p = player_settings_path(app)?;
    std::fs::create_dir_all(p.parent().expect("has parent")).map_err(err)?;
    std::fs::write(p, serde_json::to_string_pretty(&settings).map_err(err)?).map_err(err)
}

#[tauri::command]
pub fn player_set_settings(app: AppHandle, st: State<'_, PlayerState>, settings: PlayerSettings) -> CmdResult<()> {
    apply_player_settings(&app, &st, settings)
}

fn dj_mode_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(config_dir(app)?.join("dj-mode.json"))
}

/// Change shuffle and repeat, and remember them.
fn set_play_mode(app: &AppHandle, st: &PlayerState, shuffle: bool, repeat: Repeat) {
    let mut s = st.player.settings();
    if s.shuffle == shuffle && s.repeat == repeat {
        return;
    }
    s.shuffle = shuffle;
    s.repeat = repeat;
    let _ = apply_player_settings(app, st, s);
}

/// A DJ show starts: shuffle would scatter its sets and intros, and repeat
/// would loop them, so both go off until the DJ ends. What they were is
/// kept (on disk too, so a restart mid-show still puts them back).
pub(crate) fn dj_mode_on(app: &AppHandle, st: &PlayerState) {
    let mut dj = st.dj.lock().unwrap();
    let now = st.player.settings();
    let mode = match *dj {
        // A new show while one plays keeps the settings from before the first.
        Some(m) => DjMode { started: Some(std::time::Instant::now()), ..m },
        None => DjMode { shuffle: now.shuffle, repeat: now.repeat, started: Some(std::time::Instant::now()) },
    };
    *dj = Some(mode);
    drop(dj);
    if let (Ok(p), Ok(json)) = (dj_mode_path(app), serde_json::to_vec(&mode)) {
        let _ = std::fs::write(p, json);
    }
    st.player.set_dj(true);
    set_play_mode(app, st, false, Repeat::Off);
    let _ = app.emit("dj-mode", true);
}

/// The DJ ends (other music started, the show ran out, or End DJ): shuffle
/// and repeat go back to what they were.
pub(crate) fn dj_mode_off(app: &AppHandle, st: &PlayerState) {
    let Some(mode) = st.dj.lock().unwrap().take() else { return };
    if let Ok(p) = dj_mode_path(app) {
        let _ = std::fs::remove_file(p);
    }
    st.player.set_dj(false);
    set_play_mode(app, st, mode.shuffle, mode.repeat);
    let _ = app.emit("dj-mode", false);
}

/// Playing stopped. The end of the show ends the DJ, but not in the first
/// seconds of a show (the song before it may stop as the show starts).
pub(crate) fn dj_stopped(app: &AppHandle, st: &PlayerState) {
    let fresh = st.dj.lock().unwrap().is_some_and(|m| m.started.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(5)));
    if !fresh {
        dj_mode_off(app, st);
    }
}

/// For the phone's Home page: songs played lately (newest first, with when)
/// and songs rated 4 or 5 stars lately.
#[derive(Serialize)]
pub struct HomeFeed {
    recent: Vec<(String, i64)>,
    rated: Vec<(String, u8, i64)>,
}

#[tauri::command]
pub fn home_feed(app: AppHandle) -> CmdResult<HomeFeed> {
    let db = library_db(&app)?;
    let mut recent: Vec<(String, i64)> = db.plays().map_err(err)?.into_iter().map(|(rel, (_, last))| (rel, last)).collect();
    recent.sort_by_key(|a| std::cmp::Reverse(a.1));
    recent.truncate(300);
    let mut rated: Vec<(String, u8, i64)> =
        db.ratings().map_err(err)?.into_iter().filter(|(_, (stars, _))| *stars >= 4).map(|(rel, (stars, at))| (rel, stars, at)).collect();
    rated.sort_by_key(|a| std::cmp::Reverse(a.2));
    rated.truncate(40);
    Ok(HomeFeed { recent, rated })
}

/// Whether a DJ show is what's playing.
#[tauri::command]
pub fn dj_mode(st: State<'_, PlayerState>) -> bool {
    st.dj.lock().unwrap().is_some()
}

/// End DJ: the show keeps playing as a plain queue, with shuffle and
/// repeat back as they were.
#[tauri::command]
pub fn dj_end(app: AppHandle, st: State<'_, PlayerState>) {
    dj_mode_off(&app, &st);
}

/// Album art for a track as a data URL (embedded picture, else the
/// folder's cover image), or null.
#[tauri::command]
pub async fn track_art(app: AppHandle, st: State<'_, PlayerState>, rel: String, size: Option<u32>) -> CmdResult<Option<String>> {
    if !rbsync_core::pathmap::is_safe_rel(&rel) {
        return Ok(None);
    }
    let size = size.unwrap_or(512).clamp(64, 1024);
    let cache_key = format!("{size}:{rel}");
    if let Some(v) = st.art_cache.lock().unwrap().get(&cache_key) {
        return Ok(v);
    }
    let root = library_root(&app)?;
    let url = tauri::async_runtime::spawn_blocking(move || -> Option<String> {
        crate::drive::ensure_art(&app, &rel);
        let path = abs(&root, &rel);
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let opts = ArtOptions { max_size: size, ..Default::default() };
        let jpeg = art::find_source(&dir, std::slice::from_ref(&path)).and_then(|src| art::render(&src, opts).ok());
        let url = jpeg.map(|j| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(j)));
        let can_cache_none = !crate::drive::enabled(&app) || path.is_file();
        if url.is_some() || can_cache_none {
            let st = app.state::<PlayerState>();
            st.art_cache.lock().unwrap().put(cache_key, url.clone());
        }
        url
    })
    .await
    .map_err(err)?;
    Ok(url)
}

/// Audio for the visualizer: 1024 frames ending `lead_ms` after what's
/// heard, as raw bytes (1024 left then 1024 right, 128 = silence).
#[tauri::command]
pub fn vis_audio(st: State<'_, PlayerState>, lead_ms: Option<u32>) -> tauri::ipc::Response {
    tauri::ipc::Response::new(st.player.vis_bytes(1024, lead_ms.unwrap_or(0).min(15_000)))
}

#[derive(Serialize)]
pub struct MonitorView {
    index: usize,
    name: String,
    width: u32,
    height: u32,
    scale: f64,
    primary: bool,
    /// The main window is on this monitor.
    has_app: bool,
}

#[tauri::command]
pub fn vis_monitors(app: AppHandle) -> CmdResult<Vec<MonitorView>> {
    let main = app.get_webview_window("main").ok_or("no main window")?;
    let primary = main.primary_monitor().map_err(err)?.map(|m| m.position().x);
    let current = main.current_monitor().map_err(err)?.map(|m| (m.position().x, m.position().y));
    Ok(main
        .available_monitors()
        .map_err(err)?
        .into_iter()
        .enumerate()
        .map(|(index, m)| MonitorView {
            index,
            name: m.name().cloned().unwrap_or_else(|| format!("Monitor {}", index + 1)),
            width: m.size().width,
            height: m.size().height,
            scale: m.scale_factor(),
            primary: primary == Some(m.position().x),
            has_app: current == Some((m.position().x, m.position().y)),
        })
        .collect())
}

/// Open (or move) the pop-out visualizer window. `monitor`: an index from
/// `vis_monitors`, or None for a monitor other than the app's.
#[tauri::command]
pub async fn vis_window(app: AppHandle, open: bool, monitor: Option<usize>, fullscreen: bool) -> CmdResult<()> {
    if !open {
        if let Some(w) = app.get_webview_window("vis") {
            w.close().map_err(err)?;
        }
        return Ok(());
    }
    // A phone has one window: the visualizer shows inside the app there.
    #[cfg(mobile)]
    {
        let _ = (monitor, fullscreen);
        Err("The pop-out visualizer needs a computer.".into())
    }
    #[cfg(desktop)]
    {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    let main = app.get_webview_window("main").ok_or("no main window")?;
    let monitors = main.available_monitors().map_err(err)?;
    let app_mon = main.current_monitor().map_err(err)?.map(|m| *m.position());
    let target = match monitor {
        Some(i) => monitors.get(i).cloned(),
        None => monitors.iter().find(|m| Some(*m.position()) != app_mon).or(monitors.first()).cloned(),
    };
    let w = match app.get_webview_window("vis") {
        Some(w) => w,
        None => WebviewWindowBuilder::new(&app, "vis", WebviewUrl::App("index.html#vis".into()))
            .title("eSync Visualizer")
            .inner_size(960.0, 540.0)
            .additional_browser_args(crate::tv::BROWSER_ARGS)
            .visible(false)
            .build()
            .map_err(err)?,
    };
    if let Some(m) = target {
        let _ = w.set_fullscreen(false);
        let pos = m.position();
        let size = m.size();
        // Centre a window on the monitor first, so fullscreen lands there.
        let (ww, wh) = (size.width * 2 / 3, size.height * 2 / 3);
        w.set_size(tauri::PhysicalSize::new(ww, wh)).map_err(err)?;
        w.set_position(tauri::PhysicalPosition::new(pos.x + ((size.width - ww) / 2) as i32, pos.y + ((size.height - wh) / 2) as i32)).map_err(err)?;
    }
    w.show().map_err(err)?;
    w.set_fullscreen(fullscreen).map_err(err)?;
    let _ = w.set_focus();
    let _ = app.emit("vis-window", true);
    Ok(())
    }
}

// ---------------------------------------------------------------- sleep timer

/// When the sleep timer pauses the music: at a time, or when the song that
/// is playing now ends. Kept here, not in the page, so it works with the
/// screen off.
#[derive(Clone, Copy)]
enum Sleep {
    At(std::time::Instant),
    EndOf(Option<u64>),
}

static SLEEP: Mutex<Option<Sleep>> = Mutex::new(None);

#[derive(Serialize)]
pub struct SleepView {
    /// Seconds left, for a timer set in minutes.
    seconds: Option<u64>,
    /// Pausing when this song ends.
    end_of_song: bool,
}

fn sleep_view() -> Option<SleepView> {
    match *SLEEP.lock().unwrap() {
        None => None,
        Some(Sleep::At(t)) => Some(SleepView { seconds: Some(t.saturating_duration_since(std::time::Instant::now()).as_secs()), end_of_song: false }),
        Some(Sleep::EndOf(_)) => Some(SleepView { seconds: None, end_of_song: true }),
    }
}

/// Set the sleep timer: `minutes`, or `end_of_song`; neither turns it off.
#[tauri::command]
pub fn player_sleep(st: State<'_, PlayerState>, minutes: Option<u32>, end_of_song: bool) -> Option<SleepView> {
    let next = if end_of_song {
        Some(Sleep::EndOf(st.player.status().item_id))
    } else {
        minutes.filter(|m| *m > 0).map(|m| Sleep::At(std::time::Instant::now() + std::time::Duration::from_secs(m as u64 * 60)))
    };
    // Waiting for the end of the song: it plays out in full, no crossfade.
    st.player.set_to_the_end(matches!(next, Some(Sleep::EndOf(_))));
    *SLEEP.lock().unwrap() = next;
    sleep_view()
}

#[tauri::command]
pub fn player_sleep_status() -> Option<SleepView> {
    sleep_view()
}

/// Watches the sleep timer once a second.
pub fn start_sleep_timer(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let Some(sleep) = *SLEEP.lock().unwrap() else { continue };
        let st = app.state::<PlayerState>();
        let due = match sleep {
            Sleep::At(t) => std::time::Instant::now() >= t,
            Sleep::EndOf(item) => {
                let s = st.player.status();
                s.item_id != item || s.state == rbsync_player::engine::PlayState::Stopped
            }
        };
        if due {
            *SLEEP.lock().unwrap() = None;
            st.player.send(Cmd::Pause);
            st.player.set_to_the_end(false);
        }
    });
}

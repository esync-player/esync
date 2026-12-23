//! Podcasts, on the computer and the phone alike.
//!
//! eSync follows a few shows (NPR News Now and the BBC's Global News
//! Podcast to start with; more can be added by their feed link). Feeds are
//! read in the background every half hour and the newest episodes are
//! downloaded, so the news plays at once and offline, in the car too. An
//! episode is played from its downloaded file through the normal player;
//! where you stopped is remembered, and an episode heard to the end is
//! marked played. Podcasts stay out of the music library: they don't count
//! as plays, skips or DJ picks.
//!
//! Files: `podcasts.json` (shows, where you stopped) in the config folder;
//! `podcasts/feeds.json` (the feeds as last read) and
//! `podcasts/<show>/<episode file>` + `cover.jpg` in the data folder.

use crate::player::PlayerState;
use crate::{err, CmdResult};
use base64::Engine;
use rbsync_core::podcast::{self, Episode, Feed, Show};
use rbsync_player::engine::{Cmd, Entry, Place};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Read the feeds this often (and when the Podcasts page opens, if older).
const REFRESH_SECS: i64 = 30 * 60;
/// Downloaded episodes kept per show (newest first), besides the one playing.
const KEEP: usize = 3;
/// Episodes shown per show.
const SHOWN: usize = 30;

fn now() -> i64 {
    crate::now_secs()
}

// ------------------------------------------------------------------ state

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct EpState {
    pos_ms: u64,
    dur_ms: u64,
    played: bool,
    /// When it was last listened to (Unix time).
    at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    shows: Vec<Show>,
    /// Download the newest episodes by themselves.
    auto_download: bool,
    /// By "<show>/<guid>".
    episodes: HashMap<String, EpState>,
}

impl Default for Saved {
    fn default() -> Self {
        Self { shows: podcast::default_shows(), auto_download: true, episodes: HashMap::new() }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Cached {
    feed: Feed,
    fetched_at: i64,
    error: Option<String>,
}

static SAVED: Mutex<Option<Saved>> = Mutex::new(None);
static FEEDS: Mutex<Option<HashMap<String, Cached>>> = Mutex::new(None);
/// Episodes downloading now, by "<show>/<guid>".
static DOWNLOADING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// Only one feed refresh at a time.
static REFRESHING: Mutex<()> = Mutex::new(());

fn ep_key(show: &str, guid: &str) -> String {
    format!("{show}/{guid}")
}

fn config_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("podcasts.json"))
}

fn data_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::data(app).map_err(err)?.join("podcasts"))
}

fn show_dir(app: &AppHandle, show: &str) -> CmdResult<PathBuf> {
    Ok(data_dir(app)?.join(show))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> CmdResult<()> {
    std::fs::create_dir_all(path.parent().expect("has parent")).map_err(err)?;
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, bytes).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

fn with_saved<T>(app: &AppHandle, f: impl FnOnce(&mut Saved) -> T) -> T {
    let mut g = SAVED.lock().unwrap();
    let s = g.get_or_insert_with(|| {
        config_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    });
    f(s)
}

fn store_saved(app: &AppHandle) {
    let json = with_saved(app, |s| serde_json::to_vec_pretty(s).ok());
    if let (Some(json), Ok(p)) = (json, config_path(app)) {
        let _ = write_atomic(&p, &json);
    }
}

fn with_feeds<T>(app: &AppHandle, f: impl FnOnce(&mut HashMap<String, Cached>) -> T) -> T {
    let mut g = FEEDS.lock().unwrap();
    let m = g.get_or_insert_with(|| {
        data_dir(app).ok().and_then(|d| std::fs::read_to_string(d.join("feeds.json")).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    });
    f(m)
}

fn store_feeds(app: &AppHandle) {
    let json = with_feeds(app, |m| serde_json::to_vec(m).ok());
    if let (Some(json), Ok(d)) = (json, data_dir(app)) {
        let _ = write_atomic(&d.join("feeds.json"), &json);
    }
}

fn downloading(key: &str) -> bool {
    DOWNLOADING.lock().unwrap().as_ref().is_some_and(|s| s.contains(key))
}

// ------------------------------------------------------------------ fetching

fn agent() -> ureq::Agent {
    // Podcast links go through a few redirects (measurement services) first.
    ureq::AgentBuilder::new().redirects(10).timeout_connect(Duration::from_secs(20)).build()
}

fn get_text(url: &str) -> Result<String, String> {
    let r = agent().get(url).set("User-Agent", rbsync_core::dj_news::USER_AGENT).timeout(Duration::from_secs(30)).call().map_err(|e| e.to_string())?;
    let mut s = String::new();
    r.into_reader().take(16 << 20).read_to_string(&mut s).map_err(|e| e.to_string())?;
    Ok(s)
}

fn get_bytes(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let r = agent().get(url).set("User-Agent", rbsync_core::dj_news::USER_AGENT).timeout(Duration::from_secs(60)).call().map_err(|e| e.to_string())?;
    let mut v = Vec::new();
    r.into_reader().take(limit).read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

/// Read one show's feed now; keeps the last good copy if it fails.
fn fetch_show(app: &AppHandle, show: &Show) {
    let res = get_text(&show.feed).map(|xml| podcast::parse_feed(&xml));
    let old_image = with_feeds(app, |m| m.get(&show.id).map(|c| c.feed.image.clone()));
    match res {
        Ok(feed) if !feed.episodes.is_empty() => {
            let cover = show_dir(app, &show.id).map(|d| d.join("cover.jpg"));
            if !feed.image.is_empty() && (old_image.as_deref() != Some(feed.image.as_str()) || cover.as_ref().is_ok_and(|c| !c.exists())) {
                if let (Ok(bytes), Ok(cover)) = (get_bytes(&feed.image, 16 << 20), cover) {
                    if let Ok(jpeg) = rbsync_core::art::render_bytes(&bytes, rbsync_core::art::ArtOptions { max_size: 512, ..Default::default() }) {
                        let _ = write_atomic(&cover, &jpeg);
                    }
                }
            }
            if !feed.title.is_empty() && feed.title != show.title {
                with_saved(app, |s| {
                    if let Some(x) = s.shows.iter_mut().find(|x| x.id == show.id) {
                        x.title = feed.title.clone();
                    }
                });
                store_saved(app);
            }
            with_feeds(app, |m| m.insert(show.id.clone(), Cached { feed, fetched_at: now(), error: None }));
        }
        other => {
            let msg = match other {
                Err(e) => format!("Couldn't read the feed: {e}"),
                Ok(_) => "The feed has no episodes to play.".into(),
            };
            with_feeds(app, |m| {
                let c = m.entry(show.id.clone()).or_default();
                c.error = Some(msg);
                c.fetched_at = now();
            });
        }
    }
}

/// Read the feeds that are due (or all of them), then download the newest
/// episodes and clear out old ones.
fn refresh(app: &AppHandle, force: bool) {
    let Ok(_one) = REFRESHING.try_lock() else { return };
    let shows = with_saved(app, |s| s.shows.clone());
    let due: Vec<Show> = shows.iter().filter(|s| force || with_feeds(app, |m| m.get(&s.id).is_none_or(|c| now() - c.fetched_at >= REFRESH_SECS))).cloned().collect();
    if !due.is_empty() {
        for s in &due {
            fetch_show(app, s);
        }
        store_feeds(app);
        let _ = app.emit("podcasts", ());
    }
    if with_saved(app, |s| s.auto_download) {
        for s in &shows {
            let newest = with_feeds(app, |m| m.get(&s.id).and_then(|c| c.feed.episodes.first().cloned()));
            if let Some(ep) = newest {
                let played = with_saved(app, |sv| sv.episodes.get(&ep_key(&s.id, &ep.guid)).is_some_and(|e| e.played));
                let have = episode_path(app, &s.id, &ep).is_ok_and(|p| p.is_file());
                if !played && !have && download(app, &s.id, &ep).is_ok() {
                    let _ = app.emit("podcasts", ());
                }
            }
        }
    }
    tidy(app);
}

fn episode_path(app: &AppHandle, show: &str, ep: &Episode) -> CmdResult<PathBuf> {
    Ok(show_dir(app, show)?.join(ep.file_name()))
}

/// Download an episode (or wait for the download already running).
fn download(app: &AppHandle, show: &str, ep: &Episode) -> CmdResult<PathBuf> {
    let path = episode_path(app, show, ep)?;
    if path.is_file() {
        return Ok(path);
    }
    let key = ep_key(show, &ep.guid);
    loop {
        let mut g = DOWNLOADING.lock().unwrap();
        let set = g.get_or_insert_with(HashSet::new);
        if !set.contains(&key) {
            set.insert(key.clone());
            break;
        }
        drop(g);
        std::thread::sleep(Duration::from_millis(250));
        if path.is_file() {
            return Ok(path);
        }
    }
    let _ = app.emit("podcasts", ());
    let res = (|| -> CmdResult<()> {
        std::fs::create_dir_all(path.parent().expect("has parent")).map_err(err)?;
        let r = agent().get(&ep.url).set("User-Agent", rbsync_core::dj_news::USER_AGENT).timeout(Duration::from_secs(30 * 60)).call().map_err(|e| format!("Couldn't download the episode: {e}"))?;
        let part = path.with_extension("part");
        let mut f = std::fs::File::create(&part).map_err(err)?;
        let mut body = r.into_reader().take(2 << 30);
        let mut buf = vec![0u8; 256 * 1024];
        let mut got = 0u64;
        loop {
            let n = body.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n]).map_err(err)?;
            got += n as u64;
        }
        f.flush().map_err(err)?;
        drop(f);
        if got < 8 * 1024 {
            let _ = std::fs::remove_file(&part);
            return Err("The episode's download was empty. Try again later.".into());
        }
        std::fs::rename(&part, &path).map_err(err)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(path.with_extension("part"));
    }
    DOWNLOADING.lock().unwrap().get_or_insert_with(HashSet::new).remove(&key);
    res.map(|_| path)
}

/// Delete downloads that are no longer wanted: all but the newest few of
/// each show, never the one playing; and everything of shows unfollowed.
fn tidy(app: &AppHandle) {
    let Ok(root) = data_dir(app) else { return };
    let player = app.state::<PlayerState>();
    let playing = player.player().status().path.map(PathBuf::from);
    let shows = with_saved(app, |s| s.shows.clone());
    // Episodes waiting in the play queue stay until they've played.
    let mut keep: HashSet<PathBuf> = player.player().saved_queue().paths.into_iter().collect();
    for s in &shows {
        let Ok(dir) = show_dir(app, &s.id) else { continue };
        keep.insert(dir.join("cover.jpg"));
        let eps = with_feeds(app, |m| m.get(&s.id).map(|c| c.feed.episodes.clone()).unwrap_or_default());
        let saved = with_saved(app, |sv| sv.episodes.clone());
        let mut kept = 0;
        for e in &eps {
            let st = saved.get(&ep_key(&s.id, &e.guid));
            // Started and not finished in the last week: keep it to come back to.
            let started = st.is_some_and(|st| !st.played && st.pos_ms > 0 && now() - st.at < 7 * 86_400);
            if kept < KEEP || started {
                keep.insert(dir.join(e.file_name()));
                kept += 1;
            }
        }
    }
    let Ok(dirs) = std::fs::read_dir(&root) else { return };
    for d in dirs.flatten() {
        let dir = d.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&dir) else { continue };
        for f in files.flatten() {
            let p = f.path();
            let busy = p.extension().is_some_and(|e| e == "part");
            if !busy && !keep.contains(&p) && playing.as_deref() != Some(p.as_path()) {
                let _ = std::fs::remove_file(&p);
            }
        }
        let _ = std::fs::remove_dir(&dir); // only if empty
    }
}

// ------------------------------------------------------------------ playing

/// What's playing, when it's an episode.
#[derive(Serialize, Clone, Debug)]
pub struct PodcastNow {
    pub show_id: String,
    pub show: String,
    pub guid: String,
    pub title: String,
}

/// The episode a file belongs to.
fn find_by_path(app: &AppHandle, path: &str) -> Option<(Show, Episode)> {
    let root = data_dir(app).ok()?;
    let p = Path::new(path);
    let rest = p.strip_prefix(&root).ok()?;
    let show_id = rest.components().next()?.as_os_str().to_string_lossy().into_owned();
    let file = p.file_name()?.to_string_lossy().into_owned();
    let show = with_saved(app, |s| s.shows.iter().find(|s| s.id == show_id).cloned())?;
    let ep = with_feeds(app, |m| m.get(&show_id).and_then(|c| c.feed.episodes.iter().find(|e| e.file_name() == file).cloned()))?;
    Some((show, ep))
}

/// The episode playing from `path`, if it is one (for the player's title).
pub fn now_playing(app: &AppHandle, path: &str) -> Option<PodcastNow> {
    let (show, ep) = find_by_path(app, path)?;
    Some(PodcastNow { show_id: show.id, show: show.title, guid: ep.guid, title: ep.title })
}

/// The show's picture as JPEG bytes.
pub fn cover_jpeg(app: &AppHandle, show: &str) -> Option<Vec<u8>> {
    std::fs::read(show_dir(app, show).ok()?.join("cover.jpg")).ok()
}

fn find(app: &AppHandle, show: &str, guid: &str) -> CmdResult<Episode> {
    with_feeds(app, |m| m.get(show).and_then(|c| c.feed.episodes.iter().find(|e| e.guid == guid).cloned())).ok_or_else(|| "That episode is no longer in the show's feed.".to_string())
}

/// Play episodes in order (downloading them first if needed), each from
/// where you stopped. `place` None replaces the queue; otherwise they go
/// into it (now, next or at the end).
pub(crate) fn play_episodes(app: &AppHandle, eps: &[(String, Episode)], place: Option<Place>) -> CmdResult<()> {
    if eps.is_empty() {
        return Err("Nothing to play.".into());
    }
    let mut entries = Vec::new();
    for (show, ep) in eps {
        let path = download(app, show, ep)?;
        let start_ms = with_saved(app, |s| s.episodes.get(&ep_key(show, &ep.guid)).map(|e| podcast::resume_at(e.pos_ms, e.dur_ms)).unwrap_or(0));
        entries.push(Entry::at(path, start_ms));
    }
    let st = app.state::<PlayerState>();
    // Inserted episodes keep their order even while shuffling.
    let place = match place {
        Some(p) => p,
        None => {
            // Replacing the queue ends a DJ show.
            crate::player::dj_mode_off(app, &st);
            crate::voice::drop_rest_of_show(app);
            st.player().send(Cmd::Clear);
            Place::Now
        }
    };
    st.player().send(Cmd::Enqueue { entries, place });
    Ok(())
}

/// The newest episode of each show that you haven't finished, in show order.
pub(crate) fn latest_unplayed(app: &AppHandle) -> Vec<(String, Episode)> {
    let shows = with_saved(app, |s| s.shows.clone());
    shows
        .iter()
        .filter_map(|s| {
            let newest = with_feeds(app, |m| m.get(&s.id).and_then(|c| c.feed.episodes.first().cloned()))?;
            let played = with_saved(app, |sv| sv.episodes.get(&ep_key(&s.id, &newest.guid)).is_some_and(|e| e.played));
            (!played).then(|| (s.id.clone(), newest))
        })
        .collect()
}

/// For the car: each show with its newest episode's title.
#[cfg_attr(desktop, allow(dead_code))]
pub(crate) fn shows_for_car(app: &AppHandle) -> Vec<(String, String, String)> {
    let shows = with_saved(app, |s| s.shows.clone());
    shows.into_iter().map(|s| {
        let newest = with_feeds(app, |m| m.get(&s.id).and_then(|c| c.feed.episodes.first().map(|e| e.title.clone()))).unwrap_or_default();
        (s.id, s.title, newest)
    }).collect()
}

/// For the car: a show's latest episodes (guid, title, "new" / "played" / time left).
#[cfg_attr(desktop, allow(dead_code))]
pub(crate) fn episodes_for_car(app: &AppHandle, show: &str) -> Vec<(String, String, String)> {
    let eps = with_feeds(app, |m| m.get(show).map(|c| c.feed.episodes.clone()).unwrap_or_default());
    let saved = with_saved(app, |s| s.episodes.clone());
    eps.into_iter()
        .take(15)
        .map(|e| {
            let st = saved.get(&ep_key(show, &e.guid));
            let sub = match st {
                Some(st) if st.played => "Played".to_string(),
                Some(st) if st.pos_ms > 0 && st.dur_ms > st.pos_ms => format!("{} min left", (st.dur_ms - st.pos_ms) / 60_000 + 1),
                _ if e.secs > 0 => format!("{} min", (e.secs + 30) / 60),
                _ => String::new(),
            };
            (e.guid, e.title, sub)
        })
        .collect()
}

/// For the car: play "news", "podshow:<id>" (its newest) or "podcast:<show>|<guid>".
#[cfg_attr(desktop, allow(dead_code))]
pub(crate) fn play_car(app: &AppHandle, id: &str) -> CmdResult<()> {
    let eps = if id == "news" {
        latest_unplayed(app)
    } else if let Some(show) = id.strip_prefix("podshow:") {
        let newest = with_feeds(app, |m| m.get(show).and_then(|c| c.feed.episodes.first().cloned())).ok_or("That show has no episodes yet.")?;
        vec![(show.to_string(), newest)]
    } else {
        let (show, guid) = id.strip_prefix("podcast:").and_then(|r| r.split_once('|')).ok_or("bad episode")?;
        vec![(show.to_string(), find(app, show, guid)?)]
    };
    if eps.is_empty() {
        return Err("You're all caught up: no new episodes.".into());
    }
    // The news cuts in, then the music carries on.
    play_episodes(app, &eps, if id == "news" { Some(Place::Now) } else { None })
}

/// Follow what's played: remember where each episode got to, and mark it
/// played once it's heard to the end.
fn track_progress(app: &AppHandle) {
    let mut last_save = 0i64;
    let mut dirty = false;
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let s = app.state::<PlayerState>().player().status();
        if let Some(path) = s.path.as_deref() {
            if s.state != rbsync_player::engine::PlayState::Stopped {
                if let Some((show, ep)) = find_by_path(app, path) {
                    let dur = s.duration_ms.unwrap_or(ep.secs * 1000);
                    let key = ep_key(&show.id, &ep.guid);
                    with_saved(app, |sv| {
                        let e = sv.episodes.entry(key).or_default();
                        if e.pos_ms != s.position_ms {
                            e.pos_ms = s.position_ms;
                            e.dur_ms = dur;
                            e.at = now();
                            if podcast::finished(s.position_ms, dur) {
                                e.played = true;
                            }
                            dirty = true;
                        }
                    });
                }
            }
        }
        if dirty && now() - last_save >= 15 {
            store_saved(app);
            last_save = now();
            dirty = false;
            let _ = app.emit("podcasts", ());
        }
    }
}

/// Start the background work: feeds every half hour, progress tracking.
pub fn start(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || {
        // Let the app open first.
        std::thread::sleep(Duration::from_secs(20));
        loop {
            refresh(&a, false);
            std::thread::sleep(Duration::from_secs(5 * 60));
        }
    });
    let a = app.clone();
    std::thread::spawn(move || track_progress(&a));
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
pub struct EpisodeView {
    guid: String,
    title: String,
    summary: String,
    at: i64,
    secs: u64,
    downloaded: bool,
    downloading: bool,
    pos_ms: u64,
    dur_ms: u64,
    played: bool,
}

#[derive(Serialize)]
pub struct ShowView {
    id: String,
    title: String,
    feed: String,
    /// The show's picture as a data URL.
    cover: Option<String>,
    fetched_at: i64,
    error: Option<String>,
    episodes: Vec<EpisodeView>,
    /// One of the shows every install starts with.
    builtin: bool,
}

#[derive(Serialize)]
pub struct PodcastsView {
    shows: Vec<ShowView>,
    auto_download: bool,
}

fn view(app: &AppHandle) -> PodcastsView {
    let saved = with_saved(app, |s| s.clone());
    let builtin: HashSet<String> = podcast::default_shows().into_iter().map(|s| s.id).collect();
    let shows = saved
        .shows
        .iter()
        .map(|s| {
            let cached = with_feeds(app, |m| m.get(&s.id).cloned()).unwrap_or_default();
            let dir = show_dir(app, &s.id).ok();
            let episodes = cached
                .feed
                .episodes
                .iter()
                .take(SHOWN)
                .map(|e| {
                    let st = saved.episodes.get(&ep_key(&s.id, &e.guid)).cloned().unwrap_or_default();
                    EpisodeView {
                        guid: e.guid.clone(),
                        title: e.title.clone(),
                        summary: e.summary.clone(),
                        at: e.at,
                        secs: e.secs,
                        downloaded: dir.as_ref().is_some_and(|d| d.join(e.file_name()).is_file()),
                        downloading: downloading(&ep_key(&s.id, &e.guid)),
                        pos_ms: st.pos_ms,
                        dur_ms: st.dur_ms,
                        played: st.played,
                    }
                })
                .collect();
            ShowView {
                id: s.id.clone(),
                title: s.title.clone(),
                feed: s.feed.clone(),
                cover: cover_jpeg(app, &s.id).map(|j| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(j))),
                fetched_at: cached.fetched_at,
                error: cached.error,
                episodes,
                builtin: builtin.contains(&s.id),
            }
        })
        .collect();
    PodcastsView { shows, auto_download: saved.auto_download }
}

/// The shows and their episodes. `refresh` reads the feeds now (else only
/// those not read in the last half hour, in the background).
#[tauri::command]
pub async fn podcasts_list(app: AppHandle, refresh: bool) -> CmdResult<PodcastsView> {
    let a = app.clone();
    if refresh {
        tauri::async_runtime::spawn_blocking(move || {
            let shows = with_saved(&a, |s| s.shows.clone());
            for s in &shows {
                fetch_show(&a, s);
            }
            store_feeds(&a);
        })
        .await
        .map_err(err)?;
        let a = app.clone();
        std::thread::spawn(move || self::refresh(&a, false));
    } else {
        std::thread::spawn(move || self::refresh(&a, false));
    }
    Ok(view(&app))
}

/// A show's picture as a data URL (for the player).
#[tauri::command]
pub fn podcast_cover(app: AppHandle, show: String) -> Option<String> {
    cover_jpeg(&app, &show).map(|j| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(j)))
}

#[tauri::command]
pub async fn podcast_play(app: AppHandle, show: String, guid: String) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let ep = find(&app, &show, &guid)?;
        play_episodes(&app, &[(show, ep)], None)
    })
    .await
    .map_err(err)?
}

/// Put an episode in the queue: now (then back to the music), next, or at the end.
#[tauri::command]
pub async fn podcast_enqueue(app: AppHandle, show: String, guid: String, place: Place) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let ep = find(&app, &show, &guid)?;
        play_episodes(&app, &[(show, ep)], Some(place))
    })
    .await
    .map_err(err)?
}

/// "Play the news": the newest episode of each show you haven't finished,
/// in your show order, then back to the music that was playing (or, with
/// another `place`, next or at the end of the queue).
#[tauri::command]
pub async fn podcast_play_latest(app: AppHandle, place: Option<Place>) -> CmdResult<usize> {
    tauri::async_runtime::spawn_blocking(move || {
        let eps = latest_unplayed(&app);
        if eps.is_empty() {
            return Err("You're all caught up: no new episodes.".into());
        }
        play_episodes(&app, &eps, Some(place.unwrap_or(Place::Now)))?;
        Ok(eps.len())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn podcast_download(app: AppHandle, show: String, guid: String) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let ep = find(&app, &show, &guid)?;
        download(&app, &show, &ep)?;
        let _ = app.emit("podcasts", ());
        Ok(())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn podcast_mark(app: AppHandle, show: String, guid: String, played: bool) {
    with_saved(&app, |s| {
        let e = s.episodes.entry(ep_key(&show, &guid)).or_default();
        e.played = played;
        if !played {
            e.pos_ms = 0;
        }
        e.at = now();
    });
    store_saved(&app);
}

/// Follow a show by its feed link. Returns its title.
#[tauri::command]
pub async fn podcast_add(app: AppHandle, feed: String) -> CmdResult<String> {
    let feed = feed.trim().to_string();
    if !feed.starts_with("https://") && !feed.starts_with("http://") {
        return Err("Paste the show's RSS feed link (it starts with https://).".into());
    }
    let id = podcast::show_id(&feed);
    if with_saved(&app, |s| s.shows.iter().any(|x| x.feed == feed || x.id == id)) {
        return Err("You already follow that show.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let xml = get_text(&feed).map_err(|e| format!("Couldn't open that link: {e}"))?;
        let parsed = podcast::parse_feed(&xml);
        if parsed.episodes.is_empty() {
            return Err("That link isn't a podcast feed with episodes to play.".to_string());
        }
        let show = Show { id, title: if parsed.title.is_empty() { feed.clone() } else { parsed.title.clone() }, feed };
        with_saved(&app, |s| s.shows.push(show.clone()));
        store_saved(&app);
        fetch_show(&app, &show);
        store_feeds(&app);
        let a = app.clone();
        std::thread::spawn(move || refresh(&a, false));
        Ok(show.title)
    })
    .await
    .map_err(err)?
}

/// Stop following a show (its downloads are deleted).
#[tauri::command]
pub fn podcast_remove(app: AppHandle, id: String) {
    with_saved(&app, |s| {
        s.shows.retain(|x| x.id != id);
        s.episodes.retain(|k, _| !k.starts_with(&format!("{id}/")));
    });
    store_saved(&app);
    with_feeds(&app, |m| m.remove(&id));
    store_feeds(&app);
    let a = app.clone();
    std::thread::spawn(move || tidy(&a));
}

/// Move a show up or down: "Play the news" goes in this order.
#[tauri::command]
pub fn podcast_move_show(app: AppHandle, id: String, up: bool) {
    with_saved(&app, |s| {
        if let Some(i) = s.shows.iter().position(|x| x.id == id) {
            let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|&j| j < s.shows.len()) };
            if let Some(j) = j {
                s.shows.swap(i, j);
            }
        }
    });
    store_saved(&app);
    let _ = app.emit("podcasts", ());
}

/// Put back the shows eSync starts with (after removing one).
#[tauri::command]
pub fn podcast_restore_defaults(app: AppHandle) {
    with_saved(&app, |s| {
        for d in podcast::default_shows() {
            if !s.shows.iter().any(|x| x.id == d.id) {
                s.shows.push(d);
            }
        }
    });
    store_saved(&app);
    let a = app.clone();
    std::thread::spawn(move || refresh(&a, false));
}

#[tauri::command]
pub fn podcast_set_auto(app: AppHandle, on: bool) {
    with_saved(&app, |s| s.auto_download = on);
    store_saved(&app);
}

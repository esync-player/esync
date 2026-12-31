//! DJ commands: stations, shows, skips and bans, and the DJ playlists the
//! sync writes to the iPod.

use crate::player::{library_db, library_root, views, PlayerState, TrackView};
use crate::{err, load_settings, playlists, CmdResult};
use rbsync_core::dj::{self, Profile, ShowOptions, SkipStats, Song, Station, StationId, Status};
use rbsync_core::dj_taste::{Taste, AVOID};
use rbsync_core::pathmap::{from_rockbox_abs, PathMap};
use rbsync_core::smart;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use tauri::{AppHandle, Manager, State};

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DjSettings {
    /// Write the stations to the iPod as playlists at each sync.
    pub sync_stations: bool,
    /// Songs per station on the iPod.
    pub station_length: usize,
    /// Also write a fresh show ("DJ Show") at each sync.
    pub sync_show: bool,
    /// Length of a show, in minutes.
    pub show_minutes: u32,
    /// How many shows to write to the iPod at each sync.
    pub ipod_shows: u32,
    /// Speak the intros (once the voice is set up).
    pub voice_enabled: bool,
    /// Kokoro voice name, e.g. "am_michael".
    pub voice: String,
    /// Let the AI write the intros (once it's set up).
    pub ai_intros: bool,
    /// 0 = the voice as recorded, 1 = a little deeper, 2 = deeper and slower.
    pub voice_depth: u8,
    /// How much heavier to make the voice's British accent: 0, 0.5, 1 or 1.5.
    pub voice_accent: f32,
    /// How the DJ says names: (name, sounds like). These add to, or replace,
    /// the built-in list; an empty "sounds like" removes a built-in name.
    pub names: Vec<(String, String)>,
    /// Look up new albums by your favorite artists and music news about
    /// your artists (sends favorite artists' names to MusicBrainz).
    pub news_enabled: bool,
    /// Listen to each song once, in the background, for mood sets.
    pub analyze_enabled: bool,
    /// How the studio voice sounds, in words.
    pub studio_description: String,
    /// Android: speak with the phone's built-in voice even when Fenrir's is
    /// downloaded.
    pub phone_own_voice: bool,
    /// The listener's star sign ("scorpio"), for a daily sign set; empty = off.
    /// Settings saved before this existed were made for a Scorpio.
    #[serde(default = "legacy_sign")]
    pub star_sign: String,
}

fn legacy_sign() -> String {
    "scorpio".into()
}

impl DjSettings {
    pub fn sign(&self) -> Option<rbsync_core::star_sign::Sign> {
        rbsync_core::star_sign::Sign::from_id(&self.star_sign)
    }
}

impl Default for DjSettings {
    fn default() -> Self {
        DjSettings { sync_stations: true, station_length: 100, sync_show: true, show_minutes: 90, ipod_shows: 3, voice_enabled: true, voice: "am_fenrir".into(), ai_intros: true, voice_depth: 1, voice_accent: 1.5, names: Vec::new(), news_enabled: true, analyze_enabled: true, studio_description: rbsync_core::dj_voice::DEFAULT_STUDIO_DESCRIPTION.into(), phone_own_voice: false, star_sign: String::new() }
    }
}

fn settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("dj.json"))
}

fn on_ipod_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("dj-on-ipod.json"))
}

fn history_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("dj-history.json"))
}

/// The shows the DJ played lately (empty if none or unreadable).
pub(crate) fn load_history(app: &AppHandle) -> dj::History {
    history_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Remember a show that was played or written to the iPod, so the next
/// ones give its songs, themes and lines a rest.
pub(crate) fn remember_show(app: &AppHandle, show: &dj::Show) {
    save_show(app, show, false);
}

/// Remember a show written to the iPod.
fn remember_ipod_show(app: &AppHandle, show: &dj::Show) {
    save_show(app, show, true);
}

fn save_show(app: &AppHandle, show: &dj::Show, ipod: bool) {
    let mut h = load_history(app);
    if ipod {
        h.record_ipod(show, now());
    } else {
        h.record(show, now());
    }
    if let Ok(p) = history_path(app) {
        let _ = std::fs::create_dir_all(p.parent().expect("has parent"));
        if let Ok(json) = serde_json::to_string(&h) {
            let tmp = p.with_extension("json.part");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    }
}

pub(crate) fn load_dj_settings(app: &AppHandle) -> DjSettings {
    settings_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[tauri::command]
pub fn dj_settings(app: AppHandle) -> DjSettings {
    load_dj_settings(&app)
}

pub(crate) fn save_dj_settings(app: &AppHandle, cfg: &DjSettings) {
    if let Ok(p) = settings_path(app) {
        let _ = std::fs::create_dir_all(p.parent().expect("has parent"));
        if let Ok(json) = serde_json::to_string_pretty(cfg) {
            let _ = std::fs::write(p, json);
        }
    }
}

#[tauri::command]
pub fn dj_save_settings(app: AppHandle, settings: DjSettings) -> CmdResult<()> {
    let p = settings_path(&app)?;
    std::fs::create_dir_all(p.parent().expect("has parent")).map_err(err)?;
    std::fs::write(p, serde_json::to_string_pretty(&settings).map_err(err)?).map_err(err)
}

/// Lower-cased library paths of the songs in the PC's Liked playlist(s).
fn liked(app: &AppHandle) -> HashSet<String> {
    let cfg = playlists::config(&load_settings(app));
    let mut out = HashSet::new();
    for p in rbsync_core::pc_playlists::list(&cfg).unwrap_or_default() {
        if p.name.trim().to_lowercase().starts_with("liked") {
            for it in rbsync_core::pc_playlists::items(&cfg, &p.id).unwrap_or_default() {
                if let Some(rel) = it.rel {
                    out.insert(rel.to_lowercase());
                }
            }
        }
    }
    out
}

/// Everything the DJ needs, gathered once.
struct Inputs {
    views: Vec<TrackView>,
    plays: HashMap<String, (u32, Option<i64>)>,
    listens: HashMap<String, rbsync_core::library::Listens>,
    liked: HashSet<String>,
    bans: HashSet<String>,
    now: i64,
    taste: Taste,
}

fn inputs(app: &AppHandle, st: &PlayerState) -> CmdResult<Inputs> {
    if st.tracks.lock().unwrap().is_empty() {
        let tracks = library_db(app)?.load().map_err(err)?;
        *st.tracks.lock().unwrap() = tracks;
    }
    let root = library_root(app)?;
    let db = library_db(app)?;
    Ok(Inputs {
        views: views(app, &root, st),
        plays: crate::smart::plays(app),
        listens: db.listens().map_err(err)?,
        liked: liked(app),
        bans: db.dj_bans().map_err(err)?.into_iter().map(|r| r.to_lowercase()).collect(),
        now: now(),
        taste: db.taste().map_err(err)?,
    })
}

impl Inputs {
    fn profile(&self) -> Profile<'_> {
        let songs = self
            .views
            .iter()
            .map(|v| {
                let k = v.track.rel.to_lowercase();
                let (plays, last) = self.plays.get(&k).copied().unwrap_or((0, None));
                let l = self.listens.get(&k);
                let last_full = last.max(l.and_then(|l| l.last_full));
                let skips = l.map_or_else(SkipStats::default, |l| SkipStats::from_times(&l.skips, last_full, self.now));
                Song { track: &v.track, rating: v.rating, plays, last_played: last_full, liked: self.liked.contains(&k), skips, banned: self.bans.contains(&k) }
            })
            .collect();
        let mut p = Profile::new(songs, self.now);
        p.taste = self.taste.clone();
        p
    }
}

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64 & ((1 << 53) - 1)).unwrap_or(1)
}

#[derive(Serialize)]
pub struct TasteView {
    taste: Taste,
    /// What can be avoided: (id, as shown).
    avoidable: Vec<(&'static str, &'static str)>,
}

/// What the listener has told the DJ about their taste.
#[tauri::command]
pub fn dj_taste(app: AppHandle) -> CmdResult<TasteView> {
    Ok(TasteView { taste: library_db(&app)?.taste().map_err(err)?, avoidable: AVOID.to_vec() })
}

#[tauri::command]
pub fn dj_set_taste(app: AppHandle, taste: Taste) -> CmdResult<Taste> {
    let taste = Taste { at: now(), ..taste }.tidy();
    library_db(&app)?.set_taste(&taste).map_err(err)?;
    Ok(taste)
}

#[tauri::command]
pub async fn dj_stations(app: AppHandle, st: State<'_, PlayerState>, length: Option<usize>) -> CmdResult<Vec<Station>> {
    let inp = inputs(&app, &st)?;
    let p = inp.profile();
    let mut rng = dj::Rng::new(seed());
    Ok(StationId::ALL.iter().map(|&id| dj::station(&p, id, length.unwrap_or(50), &mut rng)).collect())
}

#[tauri::command]
pub async fn dj_show(app: AppHandle, st: State<'_, PlayerState>, minutes: Option<u32>, seed_value: Option<u64>) -> CmdResult<dj::Show> {
    let inp = inputs(&app, &st)?;
    let p = inp.profile();
    let cfg = load_dj_settings(&app);
    let minutes = minutes.unwrap_or(cfg.show_minutes);
    refresh_news(&app, &p);
    let show = dj::show(&p, &ShowOptions { minutes, seed: seed_value.unwrap_or_else(seed), history: load_history(&app), news: crate::news::load_news(&app), sounds: crate::sound::load_sounds(&app), ipod: false, sign: cfg.sign() });
    #[cfg(target_os = "android")]
    crate::voice::warm_up(&app, &show);
    Ok(show)
}

/// A show made to a request in plain words ("calm rainy night", "upbeat 80s,
/// 45 minutes"). The word list works everywhere. Where the DJ's writer is set
/// up, it also reads requests the list can't place, and checks that the songs
/// suit their sets.
#[tauri::command]
pub async fn dj_ask(app: AppHandle, text: String) -> CmdResult<dj::Show> {
    tauri::async_runtime::spawn_blocking(move || ask(&app, &text)).await.map_err(err)?
}

pub(crate) fn ask(app: &AppHandle, text: &str) -> CmdResult<dj::Show> {
    use rbsync_core::dj_ask;
    let inp = inputs(app, &app.state::<PlayerState>())?;
    let p = inp.profile();
    let cfg = load_dj_settings(app);
    let mut ask = dj_ask::parse(text, &p);
    let mut writer = crate::voice::writer_ready(app);
    if writer && dj_ask::needs_model(&ask) {
        match crate::voice::chat_as(app, dj_ask::MODEL_SYSTEM, &dj_ask::model_prompt(&ask), 0.2, 80, Some(dj_ask::model_schema())) {
            Ok(reply) => {
                dj_ask::apply_model(&mut ask, &reply);
            }
            Err(e) => {
                eprintln!("DJ request: {e}");
                writer = false;
            }
        }
    }
    let opts = ShowOptions { minutes: cfg.show_minutes, seed: seed(), history: load_history(app), news: Default::default(), sounds: crate::sound::load_sounds(app), ipod: false, sign: None };
    if !writer {
        return dj_ask::show(&p, &opts, &ask);
    }
    // About three seconds a set; once it fails, the show goes on without it.
    let mut judge = |set: &dj_ask::Angle, songs: &[String]| -> Vec<Option<u32>> {
        if !writer {
            return Vec::new();
        }
        match crate::voice::chat_as(app, dj_ask::JUDGE_SYSTEM, &dj_ask::judge_prompt(text, set, songs), 0.0, 60 * songs.len(), Some(dj_ask::judge_schema(songs.len()))) {
            Ok(reply) => dj_ask::read_scores(&reply, songs.len()),
            Err(e) => {
                eprintln!("DJ song check: {e}");
                writer = false;
                Vec::new()
            }
        }
    };
    dj_ask::show_judged(&p, &opts, &ask, Some(&mut judge))
}

/// Start fetching news for this library's artists, if it's due.
fn refresh_news(app: &AppHandle, p: &Profile) {
    let fav: Vec<(String, String)> = p.favorites.iter().take(40).map(|k| (k.clone(), p.artists[k].name.clone())).collect();
    let mut all: Vec<(String, String)> = p.artists.iter().filter(|(_, a)| a.songs.len() >= 3).map(|(k, a)| (k.clone(), a.name.clone())).collect();
    all.sort();
    crate::news::refresh_in_background(app, fav, all);
}

#[derive(Serialize)]
pub struct HeldBack {
    rel: String,
    status: Status,
    why: String,
}

/// Songs the DJ won't play right now: banned, benched and resting.
#[tauri::command]
pub async fn dj_held_back(app: AppHandle, st: State<'_, PlayerState>) -> CmdResult<Vec<HeldBack>> {
    let inp = inputs(&app, &st)?;
    let p = inp.profile();
    let mut out: Vec<(i64, HeldBack)> = Vec::new();
    for (i, s) in p.songs.iter().enumerate() {
        let status = p.status[i];
        let why = match status {
            Status::Banned => "You banned it from the DJ".to_string(),
            Status::Benched => format!("Skipped {} times since you last played it through", s.skips.since_play),
            Status::Resting => format!("Skipped on {}; back in two weeks", s.skips.last.map(dj::month_day).unwrap_or_default()),
            Status::Ok | Status::TooShort => continue,
        };
        let order = if status == Status::Banned { i64::MAX } else { s.skips.last.unwrap_or(0) };
        out.push((order, HeldBack { rel: s.track.rel.clone(), status, why }));
    }
    out.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
    Ok(out.into_iter().map(|(_, h)| h).collect())
}

/// Ban songs from the DJ, or let them back in (which also clears their skips).
#[tauri::command]
pub fn dj_ban(app: AppHandle, rels: Vec<String>, banned: bool) -> CmdResult<()> {
    let mut db = library_db(&app)?;
    db.set_dj_ban(&rels, banned, now()).map_err(err)?;
    if !banned {
        for r in &rels {
            db.forgive_skips(r).map_err(err)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- skips in the app

/// When the last skip was counted (ms), so flicking through the queue with
/// Next doesn't count every song on the way as a skip.
static LAST_SKIP_MS: AtomicI64 = AtomicI64::new(0);

/// Called when Next is pressed: count a skip if the song was left early.
pub(crate) fn note_next(app: &AppHandle, st: &PlayerState) {
    let s = st.player().status();
    let (Some(path), Some(dur)) = (s.path.as_deref(), s.duration_ms) else { return };
    if !dj::is_skip(s.position_ms, dur) {
        return;
    }
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let prev = LAST_SKIP_MS.swap(now_ms, Ordering::SeqCst);
    if s.position_ms < 2_000 && now_ms - prev < 2_500 {
        return; // flicking through
    }
    let Ok(root) = library_root(app) else { return };
    let Ok(rel) = Path::new(path).strip_prefix(&root) else { return };
    let rel = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
    if let Ok(db) = library_db(app) {
        let _ = db.record_listen(&rel, now_ms / 1000, "app", true);
    }
}

// ---------------------------------------------------------------- the iPod

/// Read the iPod's playback log and record its skips and full plays.
pub(crate) fn import_ipod_listens(app: &AppHandle, dev_root: &Path, pm: &PathMap) -> CmdResult<usize> {
    let to_utc = rbsync_core::stats::local_clock_to_utc();
    let rows: Vec<(String, i64, bool)> = dj::read_log_listens(dev_root)
        .into_iter()
        .filter_map(|l| pm.src_for(&from_rockbox_abs(&l.path)).map(|src| (src.to_string(), l.at + to_utc, l.skipped)))
        .collect();
    let mut db = library_db(app)?;
    db.record_listens(&rows, "ipod").map_err(err)
}

const PREFIX: &str = "DJ ";

/// Names the DJ writes, or wrote, to the iPod. The two-way playlist sync
/// must leave these alone.
pub(crate) fn reserved_names(app: &AppHandle) -> Vec<String> {
    let mut names: Vec<String> = StationId::ALL.iter().map(|id| format!("{PREFIX}{}", id.name())).collect();
    names.push(format!("{PREFIX}Show"));
    names.extend((2..=5).map(|k| format!("{PREFIX}Show {k}")));
    names.extend(rbsync_core::star_sign::Sign::ALL.iter().map(|s| format!("{PREFIX}{} Daily", s.name())));
    if let Ok(p) = on_ipod_path(app) {
        names.extend(std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok()).unwrap_or_default());
    }
    names
}

/// The spoken intros copied to the iPod, in `DJ/Shows` (which the iPod's
/// database leaves out, so they never come up on shuffle).
struct IpodClips {
    dir: PathBuf,
    used: std::collections::HashSet<String>,
}

impl IpodClips {
    const DIR: &'static str = "DJ/Shows";

    fn new(dev_root: &Path) -> Self {
        let dir = dev_root.join(Self::DIR);
        let _ = std::fs::create_dir_all(&dir);
        // Rockbox skips folders with this file when it builds its database.
        let _ = std::fs::write(dev_root.join("DJ").join("database.ignore"), b"");
        IpodClips { dir, used: Default::default() }
    }

    /// Copy a clip over (once) and give its playlist entry.
    fn place(&mut self, clip: &Path) -> Option<String> {
        let name = clip.file_name()?.to_string_lossy().into_owned();
        let dest = self.dir.join(&name);
        let size = std::fs::metadata(clip).ok()?.len();
        if std::fs::metadata(&dest).map(|m| m.len()).ok() != Some(size) {
            let part = dest.with_extension("part");
            std::fs::copy(clip, &part).ok()?;
            std::fs::rename(&part, &dest).ok()?;
        }
        self.used.insert(name.to_lowercase());
        Some(format!("{}{}/{name}", smart::ON_DEVICE, Self::DIR))
    }

    /// Remove clips no playlist uses any more.
    fn finish(self) {
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            if !self.used.contains(&e.file_name().to_string_lossy().to_lowercase()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// A show to be played later (on the phone): no time of day in the
/// opener, the AI's intros when it's set up. Remembered like the iPod's, so
/// the next shows don't repeat it.
#[cfg(desktop)]
pub(crate) fn later_show(app: &AppHandle, st: &PlayerState) -> CmdResult<dj::Show> {
    let cfg = load_dj_settings(app);
    let inp = inputs(app, st)?;
    let p = inp.profile();
    let mut show = dj::show(&p, &ShowOptions { minutes: cfg.show_minutes, seed: seed(), history: load_history(app), news: crate::news::load_news(app), sounds: crate::sound::load_sounds(app), ipod: true, sign: cfg.sign() });
    show.opener = dj::anytime_opener(&p, show.seed);
    crate::voice::write_show_intros(app, st, &mut show);
    remember_ipod_show(app, &show);
    Ok(show)
}

/// Take every DJ playlist and spoken intro off an iPod (someone else's iPod:
/// the DJ is built from the library owner's taste). Only names the DJ uses
/// are touched; the list of what's on the owner's iPod is left as it is.
pub(crate) fn remove_from_device(app: &AppHandle, dev_root: &Path) -> CmdResult<()> {
    let names = reserved_names(app);
    smart::write_to_device(dev_root, &[], &names, &PathMap::default()).map_err(err)?;
    let clips = dev_root.join(IpodClips::DIR);
    if clips.is_dir() {
        std::fs::remove_dir_all(&clips).map_err(err)?;
    }
    Ok(())
}

/// The slow steps of [`sync_to_device`], for the sync screen.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DjStep {
    /// The DJ's writer is writing a show's talk-ups.
    Writing,
    /// The DJ's voice is recording them.
    Voicing,
}

/// Whether a DJ playlist on the iPod is one of the shows ("Show", "Show 2").
fn is_show(name: &str) -> bool {
    let rest = name.strip_prefix(PREFIX).and_then(|n| n.strip_prefix("Show"));
    rest.is_some_and(|r| r.is_empty() || r.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// Write the DJ playlists to the iPod (fresh picks every sync), and remove
/// ones that were turned off. Returns how many were written.
///
/// `progress(step, done, total)` reports the slow part (writing and
/// recording the shows' talk-ups) so the sync screen isn't silent for
/// minutes; `cancelled()` skips what's left of it.
pub(crate) fn sync_to_device(
    app: &AppHandle,
    st: &PlayerState,
    dev_root: &Path,
    pm: &PathMap,
    progress: &dyn Fn(DjStep, usize, usize),
    cancelled: &dyn Fn() -> bool,
) -> CmdResult<usize> {
    let cfg = load_dj_settings(app);
    let prev_path = on_ipod_path(app)?;
    let mut previous: Vec<String> = std::fs::read_to_string(&prev_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    // Shows from the last sync that stay because this one was cut short.
    let mut kept: Vec<String> = Vec::new();
    let mut lists: Vec<(String, Vec<String>)> = Vec::new();
    if cfg.sync_stations || cfg.sync_show {
        let inp = inputs(app, st)?;
        let p = inp.profile();
        let mut rng = dj::Rng::new(seed());
        if cfg.sync_stations {
            for id in StationId::ALL {
                let s = dj::station(&p, id, cfg.station_length.clamp(10, 1000), &mut rng);
                if !s.picks.is_empty() {
                    lists.push((format!("{PREFIX}{}", s.name), s.picks.into_iter().map(|p| p.rel).collect()));
                }
            }
        }
        if cfg.sync_show {
            // A few shows, each fresh after the last. With the voice set up,
            // the spoken intros go along, right before their sets.
            let (news, sounds) = (crate::news::load_news(app), crate::sound::load_sounds(app));
            let mut clips = IpodClips::new(dev_root);
            // All the writing first, then all the speaking: the graphics
            // card holds the writer or the studio voice, not both.
            let mut shows = Vec::new();
            let n_shows = cfg.ipod_shows.clamp(1, 5) as usize;
            for k in 0..n_shows {
                if cancelled() {
                    break;
                }
                progress(DjStep::Writing, k, n_shows);
                let mut show = dj::show(&p, &ShowOptions { minutes: cfg.show_minutes, seed: rng.next_u64(), history: load_history(app), news: news.clone(), sounds: sounds.clone(), ipod: true, sign: cfg.sign() });
                show.opener = dj::anytime_opener(&p, show.seed);
                crate::voice::write_show_intros(app, st, &mut show);
                remember_ipod_show(app, &show);
                shows.push(show);
            }
            let total: usize = shows.iter().map(|s| crate::voice::clips_in_show(app, s)).sum();
            let mut done = 0usize;
            for (k, show) in shows.into_iter().enumerate() {
                let spoken = crate::voice::speak_show_with(app, &show, &mut || {
                    if cancelled() {
                        return false;
                    }
                    progress(DjStep::Voicing, done, total);
                    done += 1;
                    true
                });
                let mut entries: Vec<String> = Vec::new();
                if let Some((opener, intros)) = &spoken {
                    entries.extend(opener.as_ref().and_then(|c| clips.place(c)));
                    for (set, intro) in show.sets.iter().zip(intros) {
                        entries.extend(intro.as_ref().and_then(|c| clips.place(c)));
                        entries.extend(set.picks.iter().map(|p| p.rel.clone()));
                    }
                } else {
                    entries.extend(show.sets.iter().flat_map(|s| s.picks.iter().map(|p| p.rel.clone())));
                }
                let name = if k == 0 { format!("{PREFIX}Show") } else { format!("{PREFIX}Show {}", k + 1) };
                lists.push((name, entries));
            }
            if lists.iter().filter(|(n, _)| is_show(n)).count() < n_shows && cancelled() {
                (kept, previous) = previous.into_iter().partition(|p| is_show(p) && !lists.iter().any(|(n, _)| n.eq_ignore_ascii_case(p)));
            }
            // The kept shows still use their clips; the next full sync tidies up.
            if kept.is_empty() {
                clips.finish();
            }
        }
        if cfg.sync_stations {
            // The daily sign mix: the same all day, new each day.
            let day = (now() - 6 * 3600).div_euclid(86_400) as u64;
            let opts = ShowOptions { minutes: 0, seed: day, history: load_history(app), news: crate::news::load_news(app), sounds: crate::sound::load_sounds(app), ipod: false, sign: cfg.sign() };
            let mix = dj::sign_daily(&p, &opts, 15);
            if let (Some(sign), false) = (cfg.sign(), mix.is_empty()) {
                lists.push((format!("{PREFIX}{} Daily", sign.name()), mix.into_iter().map(|p| p.rel).collect()));
            }
        }
    }
    let mut written = smart::write_to_device(dev_root, &lists, &previous, pm).map_err(err)?;
    written.extend(kept);
    std::fs::write(&prev_path, serde_json::to_string(&written).map_err(err)?).map_err(err)?;
    Ok(written.len())
}

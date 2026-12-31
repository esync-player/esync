//! Tauri command layer. All real work happens in `rbsync_core`; this file
//! wires settings, per-device manifests and background jobs to the UI.

use rbsync_core::art::{self, ArtOptions, ArtReport};
use rbsync_core::device::{self, DeviceInfo, RockboxConfig};
use rbsync_core::manifest::Manifest;
use rbsync_core::merge::MergePolicy;
use rbsync_core::pathmap::{PathMap, DEVICE_MUSIC_DIR};
use rbsync_core::plan::{self, Plan, PlanOptions, PlanStamp, PlanSummary};
use rbsync_core::playlist_sync::{self, PlaylistConfig, PlaylistReport};
use rbsync_core::scan::{self, FileEntry};
use rbsync_core::stats::{self, StatsConfig, StatsReport};
use rbsync_core::{like, nde};
use rbsync_core::sync::{self, ExecOptions, ProgressEvent};
use rbsync_core::transcode::{self, Profile};
use rbsync_core::firmware;
use rbsync_core::themes::{self, Issue};
use rbsync_core::winamp;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
mod awake;
#[cfg(target_os = "ios")]
mod ios;
// Android Auto. Only the phone uses it, but every build compiles it, so a
// mistake shows up without an Android build.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod car;
// Ripping CDs happens on a computer.
#[cfg(desktop)]
mod cdrip;
mod cloud;
mod dirs;
mod dj;
mod drive;
mod remote;
mod heal;
mod news;
mod pc_shows;
mod sound;
mod voice;
mod lyrics;
mod manage;
mod media;
mod player;
mod phone_ipod;
mod playlists;
#[cfg(target_os = "android")]
mod phone_voice;
mod podcasts;
mod smart;
mod secret;
#[cfg(desktop)]
mod share;
mod shuffle;
mod keyboard;
mod keyboard_fx;
mod tv;
mod tv_audio;
mod updates;
mod winamp_link;
#[cfg(desktop)]
mod windows;

async fn tokio_sleep(secs: u64) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(std::time::Duration::from_secs(secs))).await;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub library_root: String,
    pub device_root: String,
    /// Winamp's playlist folder (`...\Plugins\ml\playlists`), for importing
    /// from Winamp. Winamp is optional: the app keeps its own data.
    pub winamp_dir: String,
    /// Also write the app's ratings and play counts into Winamp's library
    /// (one way, while Winamp is closed).
    pub winamp_export: bool,
    /// The app's playlist folder (`.m3u8` files).
    pub extra_playlist_dir: String,
    /// Delete device copies of files removed from the library (PC is truth).
    pub delete_removed: bool,
    pub verify_hash: bool,
    /// Update the Rockbox database after a sync: take out removed files and
    /// turn on Rockbox's Auto Update so it adds new ones on boot. (The name
    /// is from when this moved the database aside for a full rebuild.)
    pub rebuild_database: bool,
    /// Write a resized baseline-JPEG `cover.jpg` into each album folder.
    pub art_enabled: bool,
    pub art_max_size: u32,
    /// Optional conversion for the iPod copy (needs ffmpeg).
    pub transcode: Profile,
    /// Sync star ratings and play counts both ways with the iPod.
    pub sync_ratings: bool,
    /// Copy at most this many GB per sync (0 = no limit); the rest waits for
    /// the next sync. Gentler on a worn iPod card.
    pub batch_gb: u32,
    /// Show the iPod pages (Device, Sync, Themes). Off for a new install
    /// until the listener says they have an iPod; settings saved before
    /// this existed came from an iPod owner.
    #[serde(default = "yes")]
    pub ipod: bool,
    /// The first-run welcome has been shown (settings saved before it
    /// existed had already been set up).
    #[serde(default = "yes")]
    pub welcomed: bool,
    /// Watch the library folder for new CD rips and offer to fix their
    /// albums.
    #[serde(default = "yes")]
    pub rip_watch: bool,
    /// Where songs replaced by a CD rip are set aside ("" = a folder next
    /// to the library, named after it with "-Set-Aside").
    pub set_aside_dir: String,
    /// Close cloud backup apps (Google Drive, OneDrive, Dropbox) while an
    /// album is being fixed, and start them again afterwards.
    #[serde(default = "yes")]
    pub pause_cloud: bool,
    /// Leave ratings, plays and song details in the library's `.esync`
    /// folder for the phone app (through Google Drive), and bring the
    /// phone's back.
    #[serde(default)]
    pub share_with_phone: bool,
    /// The CD drive's read offset correction in samples (None = not set:
    /// taken from the listener's older rip logs if there are any).
    pub cd_offset: Option<i32>,
    /// Fix good rips that replace nothing without asking first.
    #[serde(default = "yes")]
    pub rip_auto_fix: bool,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library_root: String::new(),
            device_root: String::new(),
            winamp_dir: winamp::default_playlist_dir().map(|p| p.display().to_string()).unwrap_or_default(),
            winamp_export: false,
            extra_playlist_dir: String::new(),
            delete_removed: true,
            verify_hash: false,
            rebuild_database: true,
            art_enabled: true,
            art_max_size: ArtOptions::default().max_size,
            transcode: Profile::Off,
            sync_ratings: true,
            batch_gb: 0,
            ipod: false,
            welcomed: false,
            // CD rips happen on a computer.
            rip_watch: !cfg!(mobile),
            set_aside_dir: String::new(),
            pause_cloud: true,
            share_with_phone: false,
            cd_offset: None,
            rip_auto_fix: true,
        }
    }
}

#[derive(Default)]
struct AppState {
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    /// The app is closing: a cancel now means stop everything.
    closing: Arc<AtomicBool>,
    /// The previewed plan, and which iPod and manifest state it was made for.
    last_plan: Mutex<Option<(Plan, PlanStamp)>>,
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn plan_stamp(dev_root: &Path, manifest: &Manifest) -> CmdResult<PlanStamp> {
    Ok(PlanStamp { device_id: device_id(dev_root)?, manifest: manifest.fingerprint().map_err(err)?, created_at: now_secs() })
}

/// Keep this much free on the iPod beyond what the sync itself needs (album
/// art, playlists and the Rockbox database are written afterwards).
const SPACE_MARGIN: u64 = 256 * 1024 * 1024;

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub(crate) fn settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("settings.json"))
}

fn load_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .map(settle_in)
        .unwrap_or_default()
}

/// iPhone and iPad: point saved folders at where the app lives now (see
/// `rebase_container`). Nothing to do elsewhere.
fn settle_in(s: Settings) -> Settings {
    #[cfg(target_os = "ios")]
    let s = Settings { library_root: ios::here(&s.library_root), extra_playlist_dir: ios::here(&s.extra_playlist_dir), ..s };
    s
}

/// iOS gives an app a new folder (.../Containers/Data/Application/<id>/)
/// every time it is updated or installed again, and moves its files there.
/// A path saved before that points at the old folder: put it under `home`,
/// the current one. Other paths stay as they are.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn rebase_container(path: &str, home: &str) -> String {
    const MARK: &str = "/Containers/Data/Application/";
    let Some((_, rest)) = path.split_once(MARK) else { return path.to_string() };
    let inside = rest.split_once('/').map_or("", |x| x.1);
    format!("{}/{inside}", home.trim_end_matches('/')).trim_end_matches('/').to_string()
}

#[cfg(test)]
mod container_tests {
    use super::rebase_container;

    #[test]
    fn saved_paths_follow_the_app() {
        let home = "/var/mobile/Containers/Data/Application/NEW";
        let old = "/private/var/mobile/Containers/Data/Application/OLD/Library/Application Support/dev.rbsync.app/drive-music/A/B/01 - C.flac";
        assert_eq!(rebase_container(old, home), format!("{home}/Library/Application Support/dev.rbsync.app/drive-music/A/B/01 - C.flac"));
        assert_eq!(rebase_container("/var/mobile/Containers/Data/Application/OLD", home), home);
        assert_eq!(rebase_container("", home), "");
        assert_eq!(rebase_container("/elsewhere/Music", home), "/elsewhere/Music");
    }
}

/// Each device gets a random id in `.rockbox/rbsync-id`, so manifests follow
/// the iPod even if its drive letter changes.
fn device_id(root: &Path) -> CmdResult<String> {
    let p = device::rockbox_dir(root).join("rbsync-id");
    if let Ok(id) = std::fs::read_to_string(&p) {
        let id = id.trim().to_string();
        if !id.is_empty() {
            return Ok(id);
        }
    }
    let seed = format!("{:?}{}", std::time::SystemTime::now(), root.display());
    let id = blake3::hash(seed.as_bytes()).to_hex()[..16].to_string();
    std::fs::write(&p, &id).map_err(err)?;
    Ok(id)
}

fn open_manifest(app: &AppHandle, device_root: &Path) -> CmdResult<Manifest> {
    let dir = crate::dirs::data(app).map_err(err)?.join("manifests");
    Manifest::open(&dir.join(format!("{}.db", device_id(device_root)?))).map_err(err)
}

/// What one iPod gets, kept in its own manifest so each iPod has its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IpodOptions {
    /// Song format for this iPod (`None` = the default in Settings).
    pub format: Option<Profile>,
    /// Only these library folders (or files) go on it, as library-relative
    /// paths with `/`. `None` = the whole library.
    pub folders: Option<Vec<String>>,
    /// Someone else's iPod: its ratings, play counts and Liked songs stay
    /// on it and don't change the library, and playlists only go to it.
    pub separate: bool,
}

const IPOD_OPTIONS_KEY: &str = "ipod_options";

fn ipod_options(manifest: &Manifest) -> IpodOptions {
    manifest.get_kv(IPOD_OPTIONS_KEY).ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

impl IpodOptions {
    fn format(&self, s: &Settings) -> Profile {
        self.format.unwrap_or(s.transcode)
    }

    /// The library files picked for this iPod (`None` = all of them).
    fn selection(&self, library: &[FileEntry]) -> Option<std::collections::HashSet<String>> {
        let folders = self.folders.as_ref()?;
        let picked = |rel: &str| {
            folders.iter().any(|f| {
                let f = f.trim_matches('/');
                !f.is_empty()
                    && rel.is_char_boundary(f.len())
                    && rel[..f.len()].eq_ignore_ascii_case(f)
                    && (rel.len() == f.len() || rel.as_bytes()[f.len()] == b'/')
            })
        };
        Some(library.iter().filter(|f| picked(&f.rel)).map(|f| f.rel.clone()).collect())
    }
}

#[derive(Serialize)]
struct IpodOptionsView {
    options: IpodOptions,
    /// The format from Settings, used when the iPod has none of its own.
    default_format: Profile,
    total_bytes: u64,
}

/// This iPod's own format, song choice and listening setting.
#[tauri::command]
async fn get_ipod_options(app: AppHandle) -> CmdResult<IpodOptionsView> {
    let s = load_settings(&app);
    if s.device_root.trim().is_empty() {
        return Err("Connect your iPod first.".into());
    }
    let dev_root = PathBuf::from(&s.device_root);
    let manifest = open_manifest(&app, &dev_root)?;
    let total_bytes = device::probe(&dev_root).map(|d| d.total_bytes).unwrap_or(0);
    Ok(IpodOptionsView { options: ipod_options(&manifest), default_format: s.transcode, total_bytes })
}

#[tauri::command]
async fn set_ipod_options(app: AppHandle, state: State<'_, AppState>, options: IpodOptions) -> CmdResult<()> {
    let s = load_settings(&app);
    if s.device_root.trim().is_empty() {
        return Err("Connect your iPod first.".into());
    }
    if options.folders.as_ref().is_some_and(|f| f.is_empty()) {
        return Err("Tick at least one artist or folder, or choose the whole library.".into());
    }
    let manifest = open_manifest(&app, Path::new(&s.device_root))?;
    manifest.set_kv(IPOD_OPTIONS_KEY, &serde_json::to_string(&options).map_err(err)?).map_err(err)?;
    // The old preview was made for the old choice.
    *state.last_plan.lock().expect("lock") = None;
    Ok(())
}

fn playlist_config(s: &Settings, separate: bool) -> PlaylistConfig {
    let opt = |v: &str| (!v.trim().is_empty()).then(|| PathBuf::from(v));
    PlaylistConfig {
        library_root: s.library_root.clone(),
        device_root: PathBuf::from(&s.device_root),
        winamp_dir: None,
        extra_dir: opt(&s.extra_playlist_dir),
        policy: MergePolicy { pc_only: separate, ..MergePolicy::default() },
    }
}

/// Playlists to sync. Someone else's iPod keeps its own Liked playlist.
fn wanted_pair(p: &playlist_sync::PlaylistPair, reserved: &[String], separate: bool, liked: &Path) -> bool {
    if reserved.iter().any(|n| n.eq_ignore_ascii_case(&p.name)) {
        return false;
    }
    !(separate && p.device.to_string_lossy().eq_ignore_ascii_case(&liked.to_string_lossy()))
}

fn scan_device(root: &Path) -> CmdResult<Vec<FileEntry>> {
    let music = root.join(DEVICE_MUSIC_DIR);
    if !music.exists() {
        return Ok(Vec::new());
    }
    let mut files = scan::scan(&music, scan::is_syncable).map_err(err)?;
    for f in &mut files {
        f.rel = format!("{DEVICE_MUSIC_DIR}/{}", f.rel);
    }
    Ok(files)
}

fn require_paths(s: &Settings) -> CmdResult<()> {
    if s.library_root.is_empty() || !Path::new(&s.library_root).is_dir() {
        return Err("Choose your music library folder in Settings first.".into());
    }
    if s.device_root.is_empty() || !device::is_rockbox(Path::new(&s.device_root)) {
        let root = Path::new(&s.device_root);
        if !s.device_root.is_empty() && rbsync_core::ipod::is_ipod(root) {
            let id = rbsync_core::ipod::identify(root);
            return Err(match id.sync {
                rbsync_core::ipod::SyncKind::Shuffle => "This is an iPod shuffle: fill it from the Device page.".into(),
                _ => format!("This {} isn't running Rockbox. {}", id.name, id.note),
            });
        }
        return Err("Connect your iPod and select it on the Device page.".into());
    }
    Ok(())
}

/// First-run guess at the music library: a `Music` folder on a drive that
/// isn't the iPod, else the user's Music folder.
pub(crate) fn guess_library() -> Option<String> {
    // A phone's Music folder. It may not be readable until the listener
    // allows access, so don't check it.
    if cfg!(target_os = "android") {
        return Some("/storage/emulated/0/Music".into());
    }
    // iPhone and iPad: eSync's own folder, which the Files app shows.
    #[cfg(target_os = "ios")]
    if let Some(p) = ios::music_folder() {
        return Some(p.display().to_string());
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        candidates.extend((b'C'..=b'Z').map(|c| PathBuf::from(format!("{}:\\Music", c as char))));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        candidates.push(PathBuf::from(home).join("Music"));
    }
    candidates
        .into_iter()
        .find(|p| p.is_dir() && p.parent().is_none_or(|root| !device::is_rockbox(root)))
        .map(|p| p.display().to_string())
}

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    let mut s = load_settings(&app);
    if s.library_root.is_empty() {
        if let Some(lib) = guess_library() {
            s.library_root = lib;
        }
    }
    s
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> CmdResult<()> {
    save_settings_inner(&app, &settings)
}

pub(crate) fn save_settings_inner(app: &AppHandle, settings: &Settings) -> CmdResult<()> {
    let p = settings_path(app)?;
    std::fs::create_dir_all(p.parent().expect("config path has a parent")).map_err(err)?;
    std::fs::write(p, serde_json::to_string_pretty(&settings).map_err(err)?).map_err(err)
}

#[tauri::command]
async fn detect_devices() -> Vec<DeviceInfo> {
    device::detect()
}

#[tauri::command]
async fn probe_device(root: String) -> CmdResult<DeviceInfo> {
    device::probe(Path::new(&root)).map_err(err)
}

#[tauri::command]
fn winamp_running() -> bool {
    winamp::winamp_running()
}

#[derive(Serialize)]
struct Preview {
    summary: PlanSummary,
    plan: Plan,
    playlists: Vec<PlaylistReport>,
    free_bytes: u64,
    /// Free space the sync needs at its peak, including a safety margin.
    needed_bytes: u64,
    library_files: usize,
}

/// Dry run: scan both sides and report what a sync would do.
#[tauri::command]
async fn preview_sync(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Preview> {
    // Winamp's ratings and playlists come in before the first sync without it.
    winamp_link::first_run(&app);
    let s = load_settings(&app);
    require_paths(&s)?;
    let lib_root = PathBuf::from(&s.library_root);
    let dev_root = PathBuf::from(&s.device_root);
    let mut manifest = open_manifest(&app, &dev_root)?;
    let library = scan::scan(&lib_root, scan::is_syncable).map_err(err)?;
    let dev_files = scan_device(&dev_root)?;
    let mappings = manifest.mappings().map_err(err)?;
    let opts = ipod_options(&manifest);
    let format = opts.format(&s);
    if format != Profile::Off && transcode::find_ffmpeg().is_none() {
        // Install it on first need rather than asking.
        transcode::install_ffmpeg().map_err(|e| format!("Transcoding needs ffmpeg, and installing it automatically failed: {e}"))?;
        if transcode::find_ffmpeg().is_none() {
            return Err("ffmpeg was installed but can't be found yet. Restart the app and try again.".into());
        }
    }
    let selection = opts.selection(&library);
    let picked: Vec<FileEntry> = match &selection {
        Some(sel) => library.iter().filter(|f| sel.contains(&f.rel)).cloned().collect(),
        None => library.clone(),
    };
    let encodes = transcode::plan_encodes(&lib_root, &picked, format);
    let plan = plan::build(&library, &dev_files, &mappings, &PlanOptions { delete_removed: s.delete_removed, selection, encodes });

    // Playlist preview against the paths the device will have after the sync.
    let mut pm = PathMap::from_mappings(&mappings);
    for a in &plan.actions {
        match a {
            plan::Action::Copy { src, dst, .. } | plan::Action::Adopt { src, dst } | plan::Action::Replace { src, dst, .. } => pm.insert(src, dst),
            plan::Action::Move { src, to, .. } => pm.insert(src, to),
            plan::Action::Delete { src, .. } => pm.release(src),
        }
    }
    let pcfg = playlist_config(&s, opts.separate);
    // Renames and deletes made in the app reach the iPod at the next sync;
    // preview as if they already had (on every iPod, so a renamed playlist
    // doesn't leave its old copy behind on someone else's iPod either).
    let ops = playlists::load_manifest_ops(&app, &manifest);
    let reserved = smart::reserved_names(&app);
    let liked = like::liked_playlist(&dev_root);
    let pairs: Vec<_> = ops
        .adjust_pairs(playlist_sync::discover(&pcfg).map_err(err)?)
        .into_iter()
        .filter(|p| wanted_pair(p, &reserved, opts.separate, &liked))
        .collect();
    let playlists = pairs
        .iter()
        .map(|p| playlist_sync::sync_pair(&pcfg, p, &pm, &mut manifest, true))
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;

    let free_bytes = device::probe(&dev_root).map(|d| d.free_bytes).unwrap_or(0);
    let needed_bytes = if plan.actions.is_empty() { 0 } else { plan.peak_bytes + SPACE_MARGIN };
    let preview = Preview { summary: plan.summary(), plan: plan.clone(), playlists, free_bytes, needed_bytes, library_files: library.len() };
    let stamp = plan_stamp(&dev_root, &manifest)?;
    *state.last_plan.lock().expect("lock") = Some((plan, stamp));
    Ok(preview)
}

#[derive(Clone, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
enum JobEvent {
    Files { event: ProgressEvent },
    Playlists { reports: Vec<PlaylistReport> },
    Art { report: ArtReport },
    Stats { report: StatsReport },
    DatabaseUpdate { removed: usize, carried: usize, note: Option<String> },
    /// The DJ's shows for the iPod: writing them, then recording the voice.
    Dj { step: dj::DjStep, done: usize, total: usize },
    Done,
    Failed { error: String },
}

/// Winamp's Media Library folder (`...\Plugins\ml`), next to the playlist folder.
fn winamp_ml_dir(s: &Settings) -> Option<PathBuf> {
    let from_playlists = PathBuf::from(&s.winamp_dir).parent().map(Path::to_path_buf).filter(|d| d.join("main.dat").exists());
    from_playlists.or_else(nde::default_dir)
}

/// Rockbox only keeps play counts and ratings with "Gather Runtime Data"
/// on, and only logs play times with "Logging" on. Turn both on if needed.
fn ensure_runtime_settings(root: &Path) -> CmdResult<()> {
    let mut cfg = RockboxConfig::load(root).map_err(err)?;
    let mut changed = false;
    for (k, v) in [("gather runtime data", "on"), ("play log", "on")] {
        if cfg.get(k) != Some(v) {
            cfg.set(k, v);
            changed = true;
        }
    }
    if changed {
        cfg.save(root).map_err(err)?;
    }
    Ok(())
}

fn sync_stats(app: &AppHandle, s: &Settings, dev_root: &Path, manifest: &mut Manifest) -> CmdResult<StatsReport> {
    let mut db = player::library_db(app)?;
    // Ratings of songs renamed outside the app since they were rated.
    match db.follow_outside_renames() {
        Ok(pairs) => {
            for (from, to) in &pairs {
                let meta = std::fs::metadata(to.split('/').fold(PathBuf::from(&s.library_root), |p, c| p.join(c)));
                if let Ok(meta) = meta {
                    let _ = manifest.follow_library_move(from, to, meta.len(), rbsync_core::scan::mtime_secs(&meta));
                }
            }
        }
        Err(e) => eprintln!("couldn't follow renamed songs: {e}"),
    }
    // The iPod's copy of a renamed song can still be recorded under the old
    // name (its move is left to a later sync). Its stars and plays belong to
    // the song's name now, not to one nothing has any more.
    let mut maps = manifest.mappings().map_err(err)?;
    let moved = db.moved_on().map_err(err)?;
    let known: std::collections::HashSet<String> = maps.iter().map(|m| m.src_rel.to_lowercase()).collect();
    for m in &mut maps {
        if let Some(to) = moved.get(&m.src_rel.to_lowercase()).filter(|to| !known.contains(&to.to_lowercase())) {
            m.src_rel = to.clone();
        }
    }
    let pm = PathMap::from_mappings(&maps);
    // Until Winamp's ratings have been brought in, the app's ratings are
    // incomplete; merging them would clear ratings on the iPod.
    let imported = db.meta(winamp_link::IMPORTED).ok().flatten().is_some();
    let cfg = StatsConfig {
        device_root: dev_root,
        library_root: &s.library_root,
        app_ratings: if s.sync_ratings && imported { Some(db.ratings().map_err(err)?) } else { None },
        ipod_clock_to_utc: stats::local_clock_to_utc(),
        app_plays: db.plays().ok(),
        sleep: db.sleep_folders().map_err(err)?,
    };
    drop(db);
    let report = stats::sync(&cfg, &pm, manifest).map_err(err)?;
    let mut db = player::library_db(app)?;
    if !report.app_plays.is_empty() {
        db.set_play_counts(&report.app_plays).map_err(err)?;
    }
    if !report.app_ratings.is_empty() {
        db.set_ratings(&report.app_ratings).map_err(err)?;
    }
    drop(db);
    player::load_ratings(app, &app.state::<player::PlayerState>());
    winamp_link::export_if_wanted(app);
    Ok(report)
}

/// Run the previewed plan in the background, then sync playlists and
/// trigger a database rebuild. Progress arrives as `sync-progress` events.
///
/// `confirm_deletes` must repeat the plan's `confirm_deletes` count when the
/// plan removes an unusual number of files. The plan must also still match
/// the connected iPod (see [`PlanStamp::check`]) and fit in its free space.
#[tauri::command]
fn run_sync(app: AppHandle, state: State<'_, AppState>, confirm_deletes: Option<usize>) -> CmdResult<()> {
    let s = load_settings(&app);
    require_paths(&s)?;
    let (mut plan, stamp) = state.last_plan.lock().expect("lock").clone().ok_or("Run a preview first.")?;
    let dev_root = PathBuf::from(&s.device_root);
    {
        let manifest = open_manifest(&app, &dev_root)?;
        if let Err(e) = stamp.check(&plan_stamp(&dev_root, &manifest)?) {
            *state.last_plan.lock().expect("lock") = None;
            return Err(e);
        }
    }
    if let Some(n) = plan.confirm_deletes {
        if confirm_deletes != Some(n) {
            return Err(format!("This sync would remove {n} songs from your iPod. Tick the box on the Sync page to confirm, or preview again if that's wrong."));
        }
    }
    if s.batch_gb > 0 {
        plan::limit_writes(&mut plan, u64::from(s.batch_gb) * 1_000_000_000);
    }
    if !plan.actions.is_empty() {
        let free = device::probe(&dev_root).map(|d| d.free_bytes).map_err(err)?;
        if plan.peak_bytes + SPACE_MARGIN > free {
            return Err("There isn't enough free space on the iPod for this sync.".into());
        }
    }
    if state.running.swap(true, Ordering::SeqCst) {
        return Err("A sync is already running.".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let closing = state.closing.clone();
    let running = state.running.clone();

    std::thread::spawn(move || {
        let emit = |e: JobEvent| {
            let _ = app.emit("sync-progress", e);
        };
        let result = (|| -> CmdResult<()> {
            let dev_root = PathBuf::from(&s.device_root);
            let mut manifest = open_manifest(&app, &dev_root)?;
            sync::clean_temp_files(&dev_root.join(DEVICE_MUSIC_DIR)).ok();

            struct P<'a, F: Fn(JobEvent) + Sync> {
                emit: &'a F,
                cancel: &'a AtomicBool,
            }
            impl<F: Fn(JobEvent) + Sync> sync::Progress for P<'_, F> {
                fn event(&self, event: ProgressEvent) {
                    (self.emit)(JobEvent::Files { event });
                }
                fn cancelled(&self) -> bool {
                    self.cancel.load(Ordering::SeqCst)
                }
            }
            let report = sync::execute(
                &plan,
                Path::new(&s.library_root),
                &dev_root,
                &manifest,
                ExecOptions {
                    verify_hash: s.verify_hash,
                    ffmpeg: transcode::find_ffmpeg(),
                    encode_cache: Some(crate::dirs::cache(&app).map_err(err)?.join("encodes")),
                },
                &P { emit: &emit, cancel: &cancel },
            )
            .map_err(err)?;
            if report.cancelled {
                return Err("Sync cancelled. Everything copied so far is safe, and the next sync picks up where this one stopped.".into());
            }

            let pm = PathMap::from_mappings(&manifest.mappings().map_err(err)?);
            let separate = ipod_options(&manifest).separate;
            let pcfg = playlist_config(&s, separate);
            // Playlists renamed or deleted in the app: apply to this iPod
            // first (someone else's iPod too: it gets the app's playlists one
            // way, so an old name would stay behind), then clear only this
            // iPod's pending queue so other iPods still receive them.
            let ops = playlists::load_manifest_ops(&app, &manifest);
            if !ops.is_empty() {
                ops.apply(&dev_root, &mut manifest).map_err(err)?;
                playlists::clear_manifest_ops(&manifest);
            }
            // Smart playlists are written separately, one way.
            let reserved = smart::reserved_names(&app);
            let liked = like::liked_playlist(&dev_root);
            let pairs: Vec<_> = playlist_sync::discover(&pcfg)
                .map_err(err)?
                .into_iter()
                .filter(|p| wanted_pair(p, &reserved, separate, &liked))
                .collect();
            let reports = pairs
                .iter()
                .map(|p| playlist_sync::sync_pair(&pcfg, p, &pm, &mut manifest, false))
                .collect::<Result<Vec<_>, _>>()
                .map_err(err)?;
            emit(JobEvent::Playlists { reports });
            // Smart playlists go on every iPod.
            smart::sync_to_device(&app, &app.state::<player::PlayerState>(), &dev_root, &pm)?;
            if separate {
                // The DJ is built from the library owner's own taste, so
                // someone else's iPod gets none (and loses any written before).
                if let Err(e) = dj::remove_from_device(&app, &dev_root) {
                    eprintln!("DJ: couldn't take the DJ playlists off this iPod: {e}");
                }
            } else {
                // The DJ: skips and plays from the iPod's log first, so the new
                // picks already know about them. A problem here doesn't stop the sync.
                if let Err(e) = dj::import_ipod_listens(&app, &dev_root, &pm) {
                    eprintln!("DJ: couldn't read the iPod's playback log: {e}");
                }
                let dj_progress = |step: dj::DjStep, done: usize, total: usize| emit(JobEvent::Dj { step, done, total });
                let dj_cancelled = || cancel.load(Ordering::SeqCst);
                if let Err(e) = dj::sync_to_device(&app, &app.state::<player::PlayerState>(), &dev_root, &pm, &dj_progress, &dj_cancelled) {
                    eprintln!("DJ: couldn't write the DJ playlists: {e}");
                }
                // Cancel here only skipped what was left of the DJ (the sync
                // screen says so): the album art and the iPod's database still
                // follow, or the new songs wouldn't show up on it.
                cancel.store(false, Ordering::SeqCst);
                if closing.load(Ordering::SeqCst) {
                    cancel.store(true, Ordering::SeqCst);
                }
            }

            // Ratings and play counts.
            ensure_runtime_settings(&dev_root)?;
            like::install(&dev_root).map_err(err)?;
            let report = if separate {
                StatsReport { notes: vec!["This iPod keeps its own ratings and play counts.".into()], ..Default::default() }
            } else {
                sync_stats(&app, &s, &dev_root, &mut manifest)?
            };
            emit(JobEvent::Stats { report });

            if s.art_enabled {
                let cache = crate::dirs::cache(&app).map_err(err)?.join("art");
                let opts = ArtOptions { max_size: s.art_max_size.clamp(100, 640), ..ArtOptions::default() };
                let report = art::sync_art(Path::new(&s.library_root), &dev_root, &manifest, &cache, opts, &|| cancel.load(Ordering::SeqCst))
                    .map_err(err)?;
                emit(JobEvent::Art { report });
            }

            if s.rebuild_database {
                // Update the database in place (no rebuild), so play counts
                // and ratings stay put. Rockbox adds the new files on boot.
                // A problem here doesn't undo the sync, so it's only a note.
                match stats::update_database_after_sync(&dev_root, &mut manifest, &plan.actions) {
                    Ok(u) => {
                        let u = u.unwrap_or_default();
                        emit(JobEvent::DatabaseUpdate { removed: u.removed, carried: u.carried, note: None });
                    }
                    Err(e) => emit(JobEvent::DatabaseUpdate { removed: 0, carried: 0, note: Some(format!("The iPod's database wasn't updated: {e}. Your music was synced; the next sync tries again.")) }),
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => emit(JobEvent::Done),
            Err(error) => emit(JobEvent::Failed { error }),
        }
        running.store(false, Ordering::SeqCst);
    });
    Ok(())
}

/// Path of ffmpeg if installed.
#[tauri::command]
fn ffmpeg_status() -> Option<String> {
    transcode::find_ffmpeg().map(|p| p.display().to_string())
}

#[tauri::command]
async fn install_ffmpeg() -> CmdResult<Option<String>> {
    transcode::install_ffmpeg().map_err(err)?;
    Ok(ffmpeg_status())
}

fn themes_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    let d = crate::dirs::data(app).map_err(err)?.join("themes");
    std::fs::create_dir_all(&d).map_err(err)?;
    Ok(d)
}

/// Themes that ship with the app (the repository's `firmware/themes`).
static BUILTIN_THEMES: include_dir::Dir<'static> = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../firmware/themes");

/// Unpack the built-in themes into the app's data folder when they've
/// changed since the last run.
fn builtin_themes_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    let dir = crate::dirs::data(app).map_err(err)?.join("builtin-themes");
    let mut files = Vec::new();
    fn walk<'a>(d: &'a include_dir::Dir<'a>, out: &mut Vec<&'a include_dir::File<'a>>) {
        out.extend(d.files());
        for sub in d.dirs() {
            walk(sub, out);
        }
    }
    walk(&BUILTIN_THEMES, &mut files);
    files.retain(|f| !f.path().components().next().is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('_')));
    let mut h = blake3::Hasher::new();
    for f in &files {
        h.update(f.path().to_string_lossy().as_bytes());
        h.update(f.contents());
    }
    let stamp = h.finalize().to_hex().to_string();
    let stamp_file = dir.join(".version");
    if std::fs::read_to_string(&stamp_file).ok().as_deref() != Some(stamp.as_str()) {
        let _ = std::fs::remove_dir_all(&dir);
        for f in &files {
            let dst = dir.join(f.path());
            std::fs::create_dir_all(dst.parent().expect("has parent")).map_err(err)?;
            std::fs::write(&dst, f.contents()).map_err(err)?;
        }
        std::fs::write(&stamp_file, stamp).map_err(err)?;
    }
    Ok(dir)
}

#[derive(Serialize)]
struct ThemeView {
    name: String,
    package: String,
    issues: Vec<Issue>,
    valid: bool,
    builtin: bool,
    /// data: URLs of PNG thumbnails (Now Playing, and the menu).
    preview: Option<String>,
    preview_menu: Option<String>,
    /// Theme the iPod is set to now.
    active: bool,
}

fn device_opt(s: &Settings) -> Option<PathBuf> {
    let p = PathBuf::from(&s.device_root);
    (!s.device_root.is_empty() && device::is_rockbox(&p)).then_some(p)
}

fn data_url(png: &Option<Vec<u8>>) -> Option<String> {
    png.as_ref().map(|b| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
}

#[tauri::command]
async fn list_themes(app: AppHandle) -> CmdResult<Vec<ThemeView>> {
    let s = load_settings(&app);
    let dev = device_opt(&s);
    let list = themes::list_all(&builtin_themes_dir(&app)?, &themes_dir(&app)?, dev.as_deref()).map_err(err)?;
    // The theme whose skin the iPod's config.cfg points at.
    let current_wps = dev.as_deref().and_then(|d| RockboxConfig::load(d).ok()).and_then(|c| c.get("wps").map(str::to_string));
    Ok(list
        .into_iter()
        .map(|t| {
            let wps = themes::read_cfg(&t.cfg_path()).ok().and_then(|c| c.into_iter().find(|(k, _)| k == "wps").map(|(_, v)| v));
            ThemeView {
                valid: t.is_valid(),
                preview: data_url(&t.preview_png),
                preview_menu: data_url(&t.preview_menu_png),
                active: wps.is_some() && wps == current_wps,
                builtin: t.builtin,
                name: t.name,
                package: t.package.display().to_string(),
                issues: t.issues,
            }
        })
        .collect())
}

/// Import a theme from a .zip file or a folder containing `.rockbox/`.
#[tauri::command]
async fn import_theme(app: AppHandle, path: String) -> CmdResult<Vec<String>> {
    let p = PathBuf::from(&path);
    let lib = themes_dir(&app)?;
    let list = if p.is_dir() { themes::import_folder(&p, &lib) } else { themes::import_zip(&p, &lib) }.map_err(err)?;
    Ok(list.into_iter().map(|t| t.name).collect())
}

fn find_theme(app: &AppHandle, package: &str, name: &str) -> CmdResult<themes::ThemeInfo> {
    let lib = themes_dir(app)?;
    let builtin = builtin_themes_dir(app)?;
    let pkg = PathBuf::from(package);
    if !pkg.starts_with(&lib) && !pkg.starts_with(&builtin) {
        return Err("That theme isn't in the theme library.".into());
    }
    themes::list_all(&builtin, &lib, None)
        .map_err(err)?
        .into_iter()
        .find(|t| t.package == pkg && t.name == name)
        .ok_or_else(|| "Theme not found.".into())
}

#[tauri::command]
async fn activate_theme(app: AppHandle, package: String, name: String) -> CmdResult<()> {
    let s = load_settings(&app);
    let dev = device_opt(&s).ok_or("Connect your iPod first.")?;
    themes::activate(&find_theme(&app, &package, &name)?, &dev).map_err(err)
}

#[tauri::command]
async fn revert_theme(app: AppHandle) -> CmdResult<()> {
    let s = load_settings(&app);
    let dev = device_opt(&s).ok_or("Connect your iPod first.")?;
    themes::revert(&dev).map_err(err)
}

#[tauri::command]
async fn remove_theme(app: AppHandle, package: String) -> CmdResult<()> {
    let lib = themes_dir(&app)?;
    let pkg = PathBuf::from(package);
    if !pkg.starts_with(&lib) || pkg == lib {
        return Err("Built-in themes can't be removed.".into());
    }
    std::fs::remove_dir_all(pkg).map_err(err)
}

#[derive(Serialize)]
struct FirmwareView {
    installed: firmware::Installed,
    /// Packages built on GitHub (the firmware-builds branch).
    available: Vec<firmware::PackageInfo>,
    /// Why the newest packages couldn't be fetched from GitHub, if they couldn't.
    download_error: Option<String>,
    usb: Vec<firmware::UsbIdentity>,
    builds: Vec<firmware::BuildDef>,
}

/// What firmware is on the iPod, and how it shows up on USB.
#[tauri::command]
async fn firmware_status(app: AppHandle) -> CmdResult<FirmwareView> {
    let s = load_settings(&app);
    let dev = device_opt(&s).ok_or("Connect your iPod first.")?;
    let installed = firmware::installed(&dev).map_err(err)?;
    let usb = tauri::async_runtime::spawn_blocking(firmware::usb_identities).await.map_err(err)?;
    let dir = updates::firmware_dir(&app)?;
    // The repository's folder, filled by Update and Run, for builds run from
    // the code folder. The installed app downloads its own copy.
    let repo_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("firmware-builds");
    let bundled = updates::bundled_firmware_dir(&app);
    let (available, download_error) = tauri::async_runtime::spawn_blocking(move || {
        let download_error = updates::refresh_firmware(&dir).err();
        let mut available = firmware::available(&dir);
        if available.is_empty() {
            if let Some(b) = &bundled {
                available = firmware::available(b);
            }
        }
        if available.is_empty() {
            available = firmware::available(&repo_dir);
        }
        (available, download_error)
    })
    .await
    .map_err(err)?;
    Ok(FirmwareView { installed, usb, available, download_error, builds: firmware::builds() })
}

/// Check a firmware package before installing it.
#[tauri::command]
async fn inspect_firmware(path: String) -> CmdResult<firmware::PackageInfo> {
    tauri::async_runtime::spawn_blocking(move || firmware::inspect(Path::new(&path))).await.map_err(err)?.map_err(err)
}

/// Install a firmware package. The UI asks the person to confirm first.
#[tauri::command]
async fn install_firmware(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<firmware::InstallReport> {
    if state.running.load(Ordering::SeqCst) {
        return Err("Wait for the sync to finish before changing the firmware.".into());
    }
    let s = load_settings(&app);
    let dev = device_opt(&s).ok_or("Connect your iPod first.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let pkg = firmware::inspect(Path::new(&path))?;
        firmware::install(&pkg, &dev)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Put back the firmware from a backup made by an earlier install.
#[tauri::command]
async fn restore_firmware(app: AppHandle, state: State<'_, AppState>, backup: String) -> CmdResult<()> {
    if state.running.load(Ordering::SeqCst) {
        return Err("Wait for the sync to finish before changing the firmware.".into());
    }
    let s = load_settings(&app);
    let dev = device_opt(&s).ok_or("Connect your iPod first.")?;
    tauri::async_runtime::spawn_blocking(move || firmware::restore(&dev, Path::new(&backup))).await.map_err(err)?.map_err(err)
}

#[tauri::command]
async fn eject_device(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    if state.running.load(Ordering::SeqCst) {
        return Err("Wait for the sync to finish (or cancel it) before ejecting.".into());
    }
    let s = load_settings(&app);
    rbsync_core::eject::eject(Path::new(&s.device_root)).map_err(err)
}

#[tauri::command]
fn cancel_sync(state: State<'_, AppState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn rebuild_database(app: AppHandle, state: State<'_, AppState>) -> CmdResult<usize> {
    if state.running.load(Ordering::SeqCst) {
        return Err("Wait for the sync to finish before rebuilding the iPod's database.".into());
    }
    let s = load_settings(&app);
    let root = Path::new(&s.device_root);
    let mut manifest = open_manifest(&app, root)?;
    stats::preserve_before_rebuild(root, &mut manifest).map_err(err)?;
    device::invalidate_tagcache(root).map_err(err)
}

/// Install the Like script on the iPod. Returns the playlist it adds to.
#[tauri::command]
fn install_like_button(app: AppHandle) -> CmdResult<String> {
    let s = load_settings(&app);
    let root = device_opt(&s).ok_or("Connect your iPod first.")?;
    ensure_runtime_settings(&root)?;
    like::install(&root).map_err(err)?;
    let pl = like::liked_playlist(&root);
    Ok(pl.file_name().map(|n| n.to_string_lossy().trim_end_matches(".m3u8").trim().to_string()).unwrap_or_default())
}

/// Turn on auto-update and directory cache, turn off loading the database
/// into RAM. Returns the path of the backup of the previous config.
#[tauri::command]
fn apply_rockbox_settings(app: AppHandle) -> CmdResult<Option<String>> {
    let s = load_settings(&app);
    let root = Path::new(&s.device_root);
    let mut cfg = RockboxConfig::load(root).map_err(err)?;
    cfg.apply_large_library_defaults();
    Ok(cfg.save(root).map_err(err)?.map(|p| p.display().to_string()))
}

fn context() -> tauri::Context {
    #[allow(unused_mut)]
    let mut c = tauri::generate_context!();
    // On Android the screen comes and goes while the player runs, so its
    // window is made each time a screen opens (see android::open_window).
    #[cfg(target_os = "android")]
    for w in &mut c.config_mut().app.windows {
        w.create = false;
    }
    c
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "ios")]
    let builder = builder.plugin(tauri_plugin_deep_link::init()).plugin(tauri_plugin_opener::init());
    let builder = builder
        // The page learns which system it runs on before any of its code
        // (an iPad's browser says "Macintosh", so the page can't tell).
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("esync-platform")
                .js_init_script(format!("window.eSyncPlatform = {:?};", std::env::consts::OS))
                .build(),
        );
    // Desktop only: a phone runs one copy by itself and updates through
    // `updates.rs`'s APK check instead of the desktop updater.
    #[cfg(desktop)]
    let builder = builder
        // Must come first. Opening eSync while it is already running
        // brings the open window to the front instead of starting a second
        // copy (two copies could sync to the same iPod at once). The lock is
        // released when the app exits, so the updater's relaunch still works.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            windows::show_main(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .manage(updates::UpdateState::default())
        .setup(|app| {
            dirs::init(app.handle());
            #[cfg(desktop)]
            windows::start(app.handle());
            let st = player::init(app.handle());
            app.manage(st);
            player::start_sleep_timer(app.handle());
            #[cfg(target_os = "ios")]
            {
                ios::init(app.handle());
                remote::gdrive::init_ios(app.handle());
                // Google's sign-in page hands its answer back through
                // eSync's own address (com.googleusercontent.apps...).
                use tauri_plugin_deep_link::DeepLinkExt;
                let h = app.handle().clone();
                app.deep_link().on_open_url(move |e| {
                    // Not on the screen's thread: this asks Google for the
                    // lasting sign-in, which can take a while.
                    let (h, urls) = (h.clone(), e.urls());
                    std::thread::spawn(move || {
                        for u in urls {
                            remote::oauth::answer(&h, u.as_str());
                        }
                    });
                });
            }
            #[cfg(desktop)]
            share::start(app.handle());
            #[cfg(mobile)]
            {
                drive::install_opener(app.handle());
                drive::start(app.handle());
            }
            media::start(app.handle());
            #[cfg(target_os = "linux")]
            awake::start(app.handle());
            app.manage(tv::TvState::default());
            app.manage(keyboard::KbState::default());
            app.manage(voice::VoiceState::default());
            sound::start(app.handle());
            podcasts::start(app.handle());
            app.manage(heal::HealState::default());
            #[cfg(desktop)]
            heal::start(app.handle());
            // Last: from here on the car and the lock screen can use everything above.
            #[cfg(target_os = "android")]
            android::init(app.handle());
            // Testing aid: RBSYNC_TV_TEST=1 presses "Send to TV" after start-up.
            // RBSYNC_TV_CALIBRATE=<wav> then also plays that file with the TV
            // in flash-on-beep mode (see TvWindow), for camera calibration.
            if std::env::var_os("RBSYNC_TV_TEST").is_some() || std::env::var_os("RBSYNC_TV_CALIBRATE").is_some() {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio_sleep(8).await;
                    eprintln!("[tv] test send: {:?}", tv::tv_send(h.clone()).await);
                    if let Some(wav) = std::env::var_os("RBSYNC_TV_CALIBRATE") {
                        tokio_sleep(6).await;
                        let _ = h.emit("tv-calibrate", true);
                        h.state::<player::PlayerState>().player().send(rbsync_player::engine::Cmd::PlayQueue { paths: vec![wav.into()], start: 0 });
                        eprintln!("[tv] calibration playing");
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            #[cfg(desktop)]
            match e {
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => windows::changed(w.app_handle(), w.label()),
                tauri::WindowEvent::CloseRequested { .. } if w.label() == "main" => windows::leaving(w.app_handle()),
                tauri::WindowEvent::Destroyed => windows::closed(w.app_handle(), w.label()),
                _ => {}
            }
            // Closing the app during a sync: stop the sync at a safe point
            // (between files, with its records saved) and then quit, rather
            // than cutting it off mid-copy or while Winamp is closed.
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                let st = w.app_handle().state::<AppState>();
                if w.label() == "main" && st.running.load(Ordering::SeqCst) {
                    api.prevent_close();
                    st.closing.store(true, Ordering::SeqCst);
                    st.cancel.store(true, Ordering::SeqCst);
                    let running = st.running.clone();
                    let h = w.app_handle().clone();
                    std::thread::spawn(move || {
                        // A cancel lands within a few seconds; don't hang forever.
                        for _ in 0..600 {
                            if !running.load(Ordering::SeqCst) {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                        h.exit(0);
                    });
                    return;
                }
            }
            if let tauri::WindowEvent::Destroyed = e {
                if w.label() == "vis" {
                    let _ = w.app_handle().emit("vis-window", false);
                } else if w.label() == "tv" {
                    tv::stopped(w.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(target_os = "ios")]
            ios::keep_screen_on,
            #[cfg(desktop)]
            windows::win_drag,
            #[cfg(desktop)]
            windows::win_drag_move,
            #[cfg(desktop)]
            windows::win_drag_end,
            #[cfg(desktop)]
            windows::win_list,
            #[cfg(desktop)]
            windows::win_open,
            #[cfg(desktop)]
            windows::win_close,
            #[cfg(desktop)]
            windows::win_roll,
            #[cfg(desktop)]
            windows::win_fill,
            #[cfg(desktop)]
            windows::win_minimize,
            #[cfg(desktop)]
            windows::win_mini,
            #[cfg(desktop)]
            windows::win_mini_size,
            #[cfg(desktop)]
            windows::win_main,
            #[cfg(desktop)]
            windows::win_quit,
            #[cfg(desktop)]
            windows::win_reopen,
            #[cfg(desktop)]
            windows::skin_write,
            #[cfg(desktop)]
            windows::skin_read,
            get_settings,
            get_ipod_options,
            set_ipod_options,
            winamp_link::winamp_import_now,
            save_settings,
            drive::drive_status,
            drive::drive_sync,
            drive::drive_find_folders,
            drive::drive_use_folder,
            drive::drive_set_cache,
            drive::drive_download,
            drive::drive_on_phone,
            drive::cloud_browse,
            drive::cloud_sign_in,
            drive::cloud_webdav,
            drive::cloud_sign_out,
            detect_devices,
            probe_device,
            winamp_running,
            preview_sync,
            run_sync,
            cancel_sync,
            shuffle::shuffle_preview,
            shuffle::shuffle_fill,
            ffmpeg_status,
            install_ffmpeg,
            list_themes,
            import_theme,
            activate_theme,
            revert_theme,
            remove_theme,
            firmware_status,
            inspect_firmware,
            install_firmware,
            restore_firmware,
            eject_device,
            rebuild_database,
            install_like_button,
            apply_rockbox_settings,
            player::library_load,
            player::library_refresh,
            player::set_rating,
            manage::tags_preview,
            manage::tags_apply,
            manage::tags_history,
            manage::tags_undo,
            manage::library_missing_art,
            manage::tidy_preview,
            manage::tidy_apply,
            manage::standard_check,
            manage::standard_apply,
            #[cfg(desktop)]
            cdrip::cd_drives,
            #[cfg(desktop)]
            cdrip::cd_read,
            #[cfg(desktop)]
            cdrip::cd_library_match,
            #[cfg(desktop)]
            cdrip::cd_cover,
            #[cfg(desktop)]
            cdrip::cd_offset_guess,
            #[cfg(desktop)]
            cdrip::cd_rip,
            #[cfg(desktop)]
            cdrip::cd_rip_cancel,
            #[cfg(desktop)]
            cdrip::cd_rip_busy,
            heal::rip_check,
            heal::rip_apply,
            heal::rips_pending,
            heal::rip_dismiss,
            manage::dupes_find,
            manage::dupes_set_aside,
            manage::moves_history,
            manage::moves_undo,
            playlists::playlists_list,
            playlists::playlist_items,
            playlists::playlist_save,
            playlists::playlist_add,
            playlists::playlist_create,
            playlists::playlist_rename,
            playlists::playlist_delete,
            smart::smart_list,
            smart::smart_songs,
            smart::smart_save,
            smart::smart_delete,
            smart::record_play,
            smart::sleep_folders,
            smart::set_sleep_folder,
            dj::dj_settings,
            dj::dj_save_settings,
            dj::dj_stations,
            dj::dj_show,
            dj::dj_ask,
            news::dj_news,
            podcasts::podcasts_list,
            podcasts::podcast_play,
            podcasts::podcast_cover,
            podcasts::podcast_play_latest,
            podcasts::podcast_enqueue,
            podcasts::podcast_move_show,
            podcasts::podcast_download,
            podcasts::podcast_mark,
            podcasts::podcast_add,
            podcasts::podcast_remove,
            podcasts::podcast_restore_defaults,
            podcasts::podcast_set_auto,
            sound::dj_analysis_status,
            sound::dj_analysis_start,
            sound::dj_hear,
            dj::dj_taste,
            dj::dj_set_taste,
            dj::dj_held_back,
            dj::dj_ban,
            voice::voice_status,
            voice::voice_setup,
            voice::voice_cancel_setup,
            voice::voice_remove_phone,
            voice::dj_write_intros,
            voice::dj_play_show,
            pc_shows::dj_pc_show,
            phone_ipod::phone_ipod_state,
            phone_ipod::phone_ipod_copy,
            phone_ipod::phone_ipod_cancel,
            voice::voice_sample,
            voice::voice_builtin_names,
            voice::voice_try_name,
            player::player_status,
            player::track_info,
            player::player_queue,
            player::player_play,
            player::dj_mode,
            player::dj_end,
            player::home_feed,
            player::player_enqueue,
            player::player_move,
            player::player_command,
            player::player_set_settings,
            player::player_sleep,
            player::player_sleep_status,
            player::track_art,
            player::vis_audio,
            lyrics::song_lyrics,
            lyrics::lyrics_adjust,
            lyrics::lyrics_online,
            lyrics::song_at,
            keyboard::kb_status,
            keyboard::kb_set,
            keyboard::kb_frame,
            tv::tv_settings,
            tv::tv_set_settings,
            tv::tv_status,
            tv::tv_discover,
            tv::tv_install,
            tv::tv_send,
            tv::tv_stop,
            tv::tv_stream_start,
            tv::tv_chunk,
            tv::tv_error,
            tv::tv_clock,
            player::vis_monitors,
            player::vis_window,
            updates::app_version,
            updates::check_for_update,
            updates::install_update
        ])
        .build(context())
        .expect("error while running eSync")
        .run(|app, event| {
            // The phone's player outlives its screen: Android closes screens to
            // save memory, and the car can run eSync without one.
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = &event {
                api.prevent_exit();
            }
            if let tauri::RunEvent::Exit = event {
                // Free the graphics card: the DJ's AI server is ours to stop.
                voice::stop_server(app);
            }
        });
}

#[cfg(test)]
mod ipod_options_tests {
    use super::*;

    #[test]
    fn ticked_folders_pick_their_songs() {
        let lib: Vec<FileEntry> = ["ABBA/Gold/01 - Dancing Queen.flac", "ABBA Tribute/x.flac", "Elton John/Hits/01.flac", "Queen/A/1.flac", "Queen/B/1.flac", "loose.mp3"]
            .iter()
            .map(|r| FileEntry { rel: r.to_string(), size: 1, mtime: 0 })
            .collect();
        let all = IpodOptions::default();
        assert!(all.selection(&lib).is_none());
        let some = IpodOptions { folders: Some(vec!["abba".into(), "Queen/B".into(), "loose.mp3".into()]), ..Default::default() };
        let mut got: Vec<_> = some.selection(&lib).unwrap().into_iter().collect();
        got.sort();
        assert_eq!(got, ["ABBA/Gold/01 - Dancing Queen.flac", "Queen/B/1.flac", "loose.mp3"]);
        let s = Settings { transcode: Profile::FlacCd, ..Default::default() };
        assert_eq!(all.format(&s), Profile::FlacCd);
        assert_eq!(IpodOptions { format: Some(Profile::Aac128), ..Default::default() }.format(&s), Profile::Aac128);
    }
}

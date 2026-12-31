//! The DJ's voice in the app: one-click setup (downloads), the local AI
//! server, writing intros, and playing a show with spoken intros.

use crate::dj::{load_dj_settings, DjSettings};
use crate::player::{abs, library_root, PlayerState};
use crate::{err, CmdResult};
use rbsync_core::dj::{month_year, DjSet, Show};
use rbsync_core::dj_voice::{self as dv, Layout, Part, SongFacts};
use rbsync_player::engine::Cmd;
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
#[cfg(not(target_os = "android"))]
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

const PORT: u16 = 8089;
/// Free the graphics card after this long without a request.
const IDLE_SECS: i64 = 600;

#[derive(Default)]
pub struct VoiceState {
    server: Mutex<Option<Child>>,
    /// The model the server has loaded (the writer or the studio voice; the
    /// graphics card holds one at a time).
    loaded: Mutex<Option<PathBuf>>,
    /// Held while a request is using the server, so it isn't swapped mid-way.
    gpu: Mutex<()>,
    /// The studio voice's decoder, loaded once.
    #[cfg(not(target_os = "android"))]
    decoder: Mutex<Option<Arc<rbsync_maya::Decoder>>>,
    last_used: AtomicI64,
    setup_running: AtomicBool,
    cancel_setup: AtomicBool,
    /// Bumped by each Play show, so an older show stops adding to the queue.
    show_generation: AtomicU64,
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn layout(app: &AppHandle) -> CmdResult<Layout> {
    Ok(Layout { root: crate::dirs::local_data(app).map_err(err)?.join("dj-voice") })
}

#[cfg(windows)]
fn hide(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn hide(cmd: &mut Command) -> &mut Command {
    cmd
}

// ---------------------------------------------------------------- status and setup

#[derive(Serialize)]
pub struct PartView {
    id: &'static str,
    label: &'static str,
    size: u64,
    installed: bool,
}

#[derive(Serialize)]
pub struct VoiceStatus {
    parts: Vec<PartView>,
    /// The studio voice's downloads (empty where it can't run).
    studio_parts: Vec<PartView>,
    /// This computer can run the studio voice (a suitable graphics card).
    studio_available: bool,
    studio_ready: bool,
    /// The voice can speak.
    voice_ready: bool,
    /// The AI can write intros.
    words_ready: bool,
    setup_running: bool,
    voices: Vec<(String, String)>,
    /// Android: Fenrir's voice on the phone.
    #[cfg(target_os = "android")]
    phone: crate::phone_voice::PhoneVoice,
}

#[tauri::command]
pub fn voice_status(app: AppHandle, vs: State<'_, VoiceState>) -> CmdResult<VoiceStatus> {
    let l = layout(&app)?;
    let parts: Vec<PartView> = dv::all_parts().iter().map(|p| PartView { id: p.id, label: p.label, size: p.size, installed: l.installed(p) }).collect();
    let ok = |ids: &[&str]| parts.iter().filter(|p| ids.contains(&p.id)).all(|p| p.installed);
    let studio_available = dv::studio_available();
    let studio_parts: Vec<PartView> = if studio_available { dv::STUDIO_PARTS.iter().map(|p| PartView { id: p.id, label: p.label, size: p.size, installed: l.installed(p) }).collect() } else { vec![] };
    let studio_ready = studio_ready(&l);
    let mut voices: Vec<(String, String)> = dv::VOICES.iter().map(|v| (v.0.to_string(), v.2.to_string())).collect();
    if studio_ready {
        voices.insert(0, (dv::STUDIO_VOICE.to_string(), "Studio: British DJ (Maya1)".to_string()));
    }
    Ok(VoiceStatus {
        studio_parts,
        studio_available,
        studio_ready,
        voice_ready: ok(&["tts-program", "tts-model"]),
        words_ready: ok(&dv::llm_part_ids()),
        parts,
        setup_running: vs.setup_running.load(Ordering::SeqCst),
        voices,
        #[cfg(target_os = "android")]
        phone: crate::phone_voice::status(&l),
    })
}

/// The studio voice is downloaded, and the AI program it runs on too.
fn studio_ready(l: &Layout) -> bool {
    dv::studio_available() && dv::STUDIO_PARTS.iter().all(|p| l.installed(p)) && l.llm_server().is_some()
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SetupEvent {
    Progress { part: String, label: String, done: u64, total: u64 },
    Unpacking { part: String, label: String },
    Done,
    Failed { error: String },
}

/// Download `url` to `dest`, resuming a partial download. Reports bytes done.
fn download(url: &str, dest: &Path, expected: u64, cancel: &AtomicBool, progress: &dyn Fn(u64, u64)) -> CmdResult<()> {
    let part = dest.with_extension("part");
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(err)?;
    }
    for attempt in 0..4 {
        let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if expected > 0 && have == expected {
            break;
        }
        let mut req = ureq::get(url).set("User-Agent", "rockbox-sync");
        if have > 0 {
            req = req.set("Range", &format!("bytes={have}-"));
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(e) if attempt < 3 => {
                eprintln!("download retry: {e}");
                std::thread::sleep(Duration::from_secs(2 << attempt));
                continue;
            }
            Err(e) => return Err(format!("Couldn't download {url}: {e}")),
        };
        let resumed = resp.status() == 206;
        let len: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
        let total = if resumed { have + len } else { len.max(expected) };
        let mut f = std::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(&part).map_err(err)?;
        let mut done = if resumed { have } else { 0 };
        let mut r = resp.into_reader();
        let mut buf = vec![0u8; 1 << 20];
        let mut last = Instant::now();
        let res: std::io::Result<()> = (|| loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(std::io::Error::other("cancelled"));
            }
            let n = r.read(&mut buf)?;
            if n == 0 {
                return Ok(());
            }
            f.write_all(&buf[..n])?;
            done += n as u64;
            if last.elapsed() > Duration::from_millis(250) {
                progress(done, total);
                last = Instant::now();
            }
        })();
        match res {
            Ok(()) => {
                progress(done, total);
                if total > 0 && done < total {
                    continue; // cut off; resume
                }
                break;
            }
            Err(e) if e.to_string() == "cancelled" => return Err("Setup cancelled. It picks up where it stopped next time.".into()),
            Err(e) if attempt < 3 => {
                eprintln!("download interrupted: {e}");
                continue;
            }
            Err(e) => return Err(format!("Download failed: {e}")),
        }
    }
    let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if expected > 0 && got != expected {
        return Err(format!("The download of {} came out the wrong size ({got} of {expected} bytes). Try again.", dest.display()));
    }
    std::fs::rename(&part, dest).map_err(err)
}

fn install_part(l: &Layout, p: &Part, cancel: &AtomicBool, emit: &dyn Fn(SetupEvent)) -> CmdResult<()> {
    let progress = |done, total| emit(SetupEvent::Progress { part: p.id.into(), label: p.label.into(), done, total });
    // Models are bare files.
    if p.id == "llm-model" || p.id == dv::EAR_MODEL.id || p.id.starts_with("studio-") {
        return download(p.url, &l.llm_model(p.dest), p.size, cancel, &progress);
    }
    let name = p.url.rsplit('/').next().unwrap_or("download");
    let archive = l.root.join("downloads").join(name);
    download(p.url, &archive, p.size, cancel, &progress)?;
    emit(SetupEvent::Unpacking { part: p.id.into(), label: p.label.into() });
    #[cfg(target_os = "android")]
    if p.id == "phone-voice" {
        let unpacked = crate::phone_voice::unpack(l, &archive);
        // A bad download would fail the same way each time: fetch it anew.
        let _ = std::fs::remove_file(&archive);
        return unpacked;
    }
    dv::unpack(&archive, &l.root.join(p.dest)).map_err(err)?;
    let _ = std::fs::remove_file(&archive);
    Ok(())
}

/// What the DJ listens to songs with, if it's here: (engine, model).
#[cfg(not(mobile))]
pub(crate) fn ear(app: &AppHandle) -> Option<(PathBuf, PathBuf)> {
    let l = layout(app).ok()?;
    let model = l.llm_model(dv::EAR_MODEL.dest);
    Some((l.ear_engine()?, model)).filter(|(_, m)| m.is_file())
}

/// Is the DJ's voice program here? Then the listening model is a small
/// addition to it, and comes by itself.
#[cfg(not(mobile))]
pub(crate) fn has_ear_engine(app: &AppHandle) -> bool {
    layout(app).is_ok_and(|l| l.ear_engine().is_some())
}

/// Download what listening needs. Waits its turn behind a voice setup.
#[cfg(not(mobile))]
pub(crate) fn get_ear(app: &AppHandle) -> CmdResult<(PathBuf, PathBuf)> {
    let st = app.state::<VoiceState>();
    while st.setup_running.swap(true, Ordering::SeqCst) {
        std::thread::sleep(Duration::from_secs(5));
    }
    let done = (|| {
        let l = layout(app)?;
        let never = AtomicBool::new(false);
        if l.ear_engine().is_none() {
            install_part(&l, &dv::EAR_ENGINE, &never, &|_| {})?;
        }
        if !l.llm_model(dv::EAR_MODEL.dest).is_file() {
            install_part(&l, &dv::EAR_MODEL, &never, &|_| {})?;
        }
        Ok(())
    })();
    st.setup_running.store(false, Ordering::SeqCst);
    done.and_then(|()| ear(app).ok_or_else(|| "The listening model isn't there after downloading it.".into()))
}

/// Download and unpack whatever the voice is missing, in the background.
/// Progress arrives as `voice-setup` events.
/// `which` is "studio" for the studio voice (and the AI program it runs
/// on); anything else sets up the writer and the classic voice. On an
/// Android phone it's always Fenrir's voice.
#[tauri::command]
pub fn voice_setup(app: AppHandle, vs: State<'_, VoiceState>, which: Option<String>) -> CmdResult<()> {
    let studio = which.as_deref() == Some("studio");
    if studio && !dv::studio_available() {
        return Err("The studio voice needs an NVIDIA graphics card (or a Mac with Apple silicon).".into());
    }
    if vs.setup_running.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    vs.cancel_setup.store(false, Ordering::SeqCst);
    let l = layout(&app).inspect_err(|_| vs.setup_running.store(false, Ordering::SeqCst))?;
    std::thread::spawn(move || {
        let emit = |e: SetupEvent| {
            let _ = app.emit("voice-setup", e);
        };
        let st = app.state::<VoiceState>();
        let mut result = Ok(());
        #[cfg(target_os = "android")]
        let parts: Vec<Part> = {
            crate::phone_voice::forgive(&l);
            vec![crate::phone_voice::part()]
        };
        #[cfg(not(target_os = "android"))]
        let parts: Vec<Part> = if studio { dv::llm_parts().into_iter().chain(dv::STUDIO_PARTS).collect() } else { dv::all_parts() };
        for p in parts {
            if l.installed(&p) {
                continue;
            }
            if let Err(e) = install_part(&l, &p, &st.cancel_setup, &emit) {
                result = Err(e);
                break;
            }
        }
        // The studio voice was asked for: use it.
        if studio && result.is_ok() {
            let mut cfg = load_dj_settings(&app);
            cfg.voice = dv::STUDIO_VOICE.into();
            crate::dj::save_dj_settings(&app, &cfg);
        }
        match result {
            Ok(()) => emit(SetupEvent::Done),
            Err(error) => emit(SetupEvent::Failed { error }),
        }
        st.setup_running.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[tauri::command]
pub fn voice_cancel_setup(vs: State<'_, VoiceState>) {
    vs.cancel_setup.store(true, Ordering::SeqCst);
}

// ---------------------------------------------------------------- the AI server

fn healthy() -> bool {
    ureq::get(&format!("http://127.0.0.1:{PORT}/health")).timeout(Duration::from_secs(2)).call().is_ok()
}

/// Start llama-server with `model` if it isn't running with it already
/// (loading takes a few seconds; the graphics card holds one model at a
/// time, so the writer and the studio voice take turns), and stop it again
/// after ten idle minutes. Call with the `gpu` lock held.
fn ensure_server(app: &AppHandle, model: &Path) -> CmdResult<()> {
    let vs = app.state::<VoiceState>();
    vs.last_used.store(now(), Ordering::SeqCst);
    if vs.loaded.lock().unwrap().as_deref() == Some(model) && healthy() {
        return Ok(());
    }
    let l = layout(app)?;
    let exe = l.llm_server().ok_or("The DJ's AI isn't set up yet.")?;
    if !model.is_file() {
        return Err("The DJ's AI model isn't downloaded yet.".into());
    }
    {
        *vs.loaded.lock().unwrap() = Some(model.to_path_buf());
        let mut guard = vs.server.lock().unwrap();
        if let Some(mut old) = guard.take() {
            let _ = old.kill();
            let _ = old.wait();
        }
        // Wait for the old one to let go of the port.
        let t = Instant::now();
        while healthy() && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(200));
        }
        let mut cmd = Command::new(&exe);
        cmd.args(["-m", &model.display().to_string(), "-ngl", "99", "-c", "4096", "--host", "127.0.0.1", "--port", &PORT.to_string()]);
        if let Some(dir) = exe.parent() {
            cmd.current_dir(dir);
        }
        cmd.stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null());
        *guard = Some(hide(&mut cmd).spawn().map_err(|e| format!("Couldn't start the DJ's AI: {e}"))?);
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        if healthy() {
            spawn_reaper(app.clone());
            return Ok(());
        }
        if let Some(c) = vs.server.lock().unwrap().as_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                return Err(format!("The DJ's AI stopped while starting ({status})."));
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    Err("The DJ's AI took too long to start.".into())
}

fn spawn_reaper(app: AppHandle) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        let vs = app.state::<VoiceState>();
        if now() - vs.last_used.load(Ordering::SeqCst) > IDLE_SECS {
            stop_server(&app);
            RUNNING.store(false, Ordering::SeqCst);
            return;
        }
    });
}

/// Stop the AI server (frees the graphics card). Called on exit too.
pub fn stop_server(app: &AppHandle) {
    if let Some(vs) = app.try_state::<VoiceState>() {
        *vs.loaded.lock().unwrap() = None;
        if let Some(mut c) = vs.server.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// How the writer should talk for the chosen voice: British slang for a
/// British voice, and a chuckle now and then for the studio voice.
fn writer_style(app: &AppHandle) -> String {
    let cfg = load_dj_settings(app);
    let studio = cfg.voice == dv::STUDIO_VOICE && layout(app).is_ok_and(|l| studio_ready(&l));
    let british = if studio { cfg.studio_description.to_lowercase().contains("british") } else { cfg.voice.starts_with('b') || cfg.voice_accent > 0.0 };
    dv::system_prompt(british, studio)
}

fn chat(app: &AppHandle, user: &str) -> CmdResult<String> {
    chat_as(app, &writer_style(app), user, 0.9, 100, None)
}

/// The DJ's writer is downloaded and turned on.
pub(crate) fn writer_ready(app: &AppHandle) -> bool {
    load_dj_settings(app).ai_intros && layout(app).is_ok_and(|l| l.llm_server().is_some() && l.llm_model(dv::LLM_MODEL.dest).is_file())
}

/// Ask the local model something, told to behave as `system` says, for at
/// most `max_tokens`. With a `schema`, the answer is JSON of that shape.
pub(crate) fn chat_as(app: &AppHandle, system: &str, user: &str, temperature: f64, max_tokens: usize, schema: Option<serde_json::Value>) -> CmdResult<String> {
    let vs = app.state::<VoiceState>();
    let _gpu = vs.gpu.lock().unwrap();
    ensure_server(app, &layout(app)?.llm_model(dv::LLM_MODEL.dest))?;
    let mut body = serde_json::json!({
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user },
        ],
        "temperature": temperature,
        "top_p": 0.95,
        "max_tokens": max_tokens,
    });
    if let Some(schema) = schema {
        body["response_format"] = serde_json::json!({ "type": "json_schema", "json_schema": { "name": "answer", "strict": true, "schema": schema } });
    }
    let resp: serde_json::Value = ureq::post(&format!("http://127.0.0.1:{PORT}/v1/chat/completions"))
        .timeout(Duration::from_secs(60))
        .send_json(body)
        .map_err(|e| format!("The DJ's AI didn't answer: {e}"))?
        .into_json()
        .map_err(err)?;
    app.state::<VoiceState>().last_used.store(now(), Ordering::SeqCst);
    Ok(resp["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string())
}

// ---------------------------------------------------------------- intros

fn song_facts(st: &PlayerState, set: &DjSet) -> Vec<SongFacts> {
    let tracks = st.tracks.lock().unwrap();
    let by: HashMap<&str, &rbsync_core::library::Track> = tracks.iter().map(|t| (t.rel.as_str(), t)).collect();
    set.picks
        .iter()
        .filter_map(|p| by.get(p.rel.as_str()))
        .map(|t| SongFacts { title: t.title.clone(), artist: rbsync_core::dj::main_artist(t).to_string(), year: t.year, album: t.album.clone() })
        .collect()
}

fn time_of_day() -> &'static str {
    // The PC's local hour, from the same clock offset the iPod sync uses.
    let local = now() - rbsync_core::stats::local_clock_to_utc();
    match (local.rem_euclid(86_400)) / 3600 {
        5..=11 => "morning",
        12..=16 => "afternoon",
        17..=21 => "evening",
        _ => "late at night",
    }
}

/// Have the AI write the opener and every set's intro. Any line it can't
/// write keeps the DJ's written one. Returns the show with new intros.
#[tauri::command]
pub async fn dj_write_intros(app: AppHandle, st: State<'_, PlayerState>, mut show: Show) -> CmdResult<Show> {
    write_intros(&app, &st, &mut show, time_of_day());
    // The studio voice takes a few seconds a line: start speaking them now,
    // so Play show finds them ready.
    let cfg = load_dj_settings(&app);
    if cfg.voice_enabled && cfg.voice == dv::STUDIO_VOICE {
        let (app2, show2) = (app.clone(), show.clone());
        std::thread::spawn(move || {
            let _ = speak_show(&app2, &show2);
        });
    }
    Ok(show)
}

/// Have the AI write the opener and each set's intro (keeping the written
/// ones where it can't). `time_of_day` is "" for a show played later.
fn write_intros(app: &AppHandle, st: &PlayerState, show: &mut Show, time_of_day: &str) {
    let titles: Vec<String> = show.sets.iter().map(|s| s.title.clone()).collect();
    let month = month_year(now()).split(' ').next().unwrap_or("").to_string();
    let prompt = dv::opener_prompt(time_of_day, &month, &titles);
    if let Ok(text) = chat(app, &prompt) {
        if let Some(t) = dv::clean_reply(&text).filter(|t| !dv::adds_facts(t, &prompt)) {
            show.opener = t;
        }
    }
    let mut previous: Option<String> = None;
    // Lines from recent shows, so the AI doesn't say them again.
    let recent = crate::dj::load_history(app).recent_intros(8);
    for set in &mut show.sets {
        let songs = song_facts(st, set);
        let prompt = dv::intro_prompt(&set.title, &set.why, &songs, previous.as_deref(), &recent);
        match chat(app, &prompt) {
            Ok(text) => {
                // A line that adds a year or a chart claim it wasn't given
                // made something up: keep the written intro.
                if let Some(t) = dv::clean_reply(&text).filter(|t| !dv::adds_facts(t, &prompt)) {
                    set.intro = t;
                }
            }
            Err(e) => {
                eprintln!("DJ intro: {e}");
                break; // the AI isn't available; keep the written intros
            }
        }
        previous = Some(set.intro.clone());
    }
}

/// For a show going onto the iPod: the AI's intros, if it's set up and
/// turned on (and the voice is on), with no time of day.
pub(crate) fn write_show_intros(app: &AppHandle, st: &PlayerState, show: &mut Show) {
    let cfg: DjSettings = load_dj_settings(app);
    let Ok(l) = layout(app) else { return };
    if cfg.voice_enabled && cfg.ai_intros && l.llm_server().is_some() && l.llm_model(dv::LLM_MODEL.dest).is_file() {
        write_intros(app, st, show, "");
    }
}

/// A show's opener and intros, spoken. Returns the opener's clip and each
/// set's, or None when the voice is off or not set up.
pub(crate) fn speak_show(app: &AppHandle, show: &Show) -> Option<(Option<PathBuf>, Vec<Option<PathBuf>>)> {
    let cfg: DjSettings = load_dj_settings(app);
    let l = layout(app).ok()?;
    let voice = voice_of(&cfg, &l)?;
    if !cfg.voice_enabled || show.sets.is_empty() {
        return None;
    }
    let opener = render(app, &l, &voice, &show.opener, "Welcome").ok();
    let intros = show.sets.iter().map(|s| render(app, &l, &voice, &s.intro, &s.title).ok()).collect();
    Some((opener, intros))
}

/// How many clips [`speak_show`] would record for this show (opener + one
/// per set), or 0 when the voice is off or not set up.
pub(crate) fn clips_in_show(app: &AppHandle, show: &Show) -> usize {
    let cfg: DjSettings = load_dj_settings(app);
    let Ok(l) = layout(app) else { return 0 };
    if !cfg.voice_enabled || show.sets.is_empty() || voice_of(&cfg, &l).is_none() {
        return 0;
    }
    1 + show.sets.len()
}

/// [`speak_show`], asking `go` before each clip. When `go` says no (the sync
/// was cancelled), the rest of the clips are skipped (None).
pub(crate) fn speak_show_with(app: &AppHandle, show: &Show, go: &mut dyn FnMut() -> bool) -> Option<(Option<PathBuf>, Vec<Option<PathBuf>>)> {
    let cfg: DjSettings = load_dj_settings(app);
    let l = layout(app).ok()?;
    let voice = voice_of(&cfg, &l)?;
    if !cfg.voice_enabled || show.sets.is_empty() {
        return None;
    }
    let opener = if go() { render(app, &l, &voice, &show.opener, "Welcome").ok() } else { None };
    let intros = show.sets.iter().map(|s| if go() { render(app, &l, &voice, &s.intro, &s.title).ok() } else { None }).collect();
    Some((opener, intros))
}

/// Whether a file is the DJ talking (a recorded line), not music.
pub(crate) fn is_clip(app: &AppHandle, p: &Path) -> bool {
    layout(app).is_ok_and(|l| p.starts_with(l.clips())) || crate::pc_shows::is_clip(app, p)
}

/// The DJ's voice is set up and turned on.
#[cfg(desktop)]
pub(crate) fn ready(app: &AppHandle) -> bool {
    let cfg = load_dj_settings(app);
    cfg.voice_enabled && layout(app).ok().and_then(|l| voice_of(&cfg, &l)).is_some()
}

/// Which voice speaks now: "studio" (Maya) or "classic" (Kokoro).
#[cfg(desktop)]
pub(crate) fn voice_kind(app: &AppHandle) -> String {
    let cfg = load_dj_settings(app);
    match layout(app).ok().and_then(|l| voice_of(&cfg, &l)) {
        Some(v) if v.starts_with("maya@") => "studio".into(),
        _ => "classic".into(),
    }
}

/// The phone's own voice (see [`voice_of`]).
#[cfg(mobile)]
const PHONE_VOICE: &str = "android-tts";

/// The voice to speak with: the studio voice when chosen and downloaded,
/// else the classic one ("am_fenrir@1@1.5"). None if neither is set up.
fn voice_of(cfg: &DjSettings, l: &Layout) -> Option<String> {
    // A phone speaks with its own voice (Android's text-to-speech, the
    // iPhone's speech voices), or on Android with the classic one once it's
    // downloaded. The studio voice needs a computer's graphics card.
    #[cfg(mobile)]
    {
        #[cfg(target_os = "android")]
        if cfg.voice_enabled && !cfg.phone_own_voice && crate::phone_voice::ready(l) {
            return Some(rbsync_core::dj_local::ID.into());
        }
        let _ = l;
        return cfg.voice_enabled.then_some(PHONE_VOICE.to_string());
    }
    #[allow(unreachable_code)]
    if cfg.voice == dv::STUDIO_VOICE && studio_ready(l) {
        return Some(format!("maya@{}", cfg.studio_description.trim()));
    }
    if !l.installed(&dv::TTS_PARTS[0]) || !l.installed(&dv::TTS_PARTS[1]) {
        return None;
    }
    // The studio voice was chosen but isn't here: the default classic voice.
    let (name, depth, accent) = if cfg.voice == dv::STUDIO_VOICE { ("am_fenrir", 1, 1.5) } else { (cfg.voice.as_str(), cfg.voice_depth, cfg.voice_accent) };
    Some(format!("{name}@{depth}@{accent}"))
}

// ---------------------------------------------------------------- the studio voice

/// Speak `text` in the studio voice (Maya1 on llama.cpp, then the SNAC
/// decoder on the processor) to a WAV at `out`.
#[cfg(not(target_os = "android"))]
fn studio_say(app: &AppHandle, l: &Layout, description: &str, text: &str, out: &Path) -> CmdResult<()> {
    let vs = app.state::<VoiceState>();
    let tokens: Vec<i64> = {
        let _gpu = vs.gpu.lock().unwrap();
        // Spoken already, while this waited its turn?
        if out.is_file() {
            return Ok(());
        }
        ensure_server(app, &l.llm_model(dv::STUDIO_PARTS[0].dest))?;
        let mut body = rbsync_maya::request(description, text, 1997);
        // Stop at the end of speech (it would chat on otherwise).
        body["stop"] = serde_json::json!(["<custom_token_2>"]);
        let resp: serde_json::Value = ureq::post(&format!("http://127.0.0.1:{PORT}/completion"))
            .timeout(Duration::from_secs(180))
            .send_json(body)
            .map_err(|e| format!("The studio voice didn't answer: {e}"))?
            .into_json()
            .map_err(err)?;
        vs.last_used.store(now(), Ordering::SeqCst);
        resp["tokens"].as_array().map(|a| a.iter().filter_map(|t| t.as_i64()).collect()).unwrap_or_default()
    };
    let frames = rbsync_maya::frames(&tokens).ok_or("The studio voice came out garbled. Try again.")?;
    let decoder = {
        let mut d = vs.decoder.lock().unwrap();
        if d.is_none() {
            *d = Some(Arc::new(rbsync_maya::Decoder::load(&l.llm_model(dv::STUDIO_PARTS[1].dest))?));
        }
        d.clone().expect("loaded")
    };
    let audio = decoder.decode(&frames)?;
    let wav = rbsync_maya::wav(&audio, rbsync_maya::RATE);
    // Same loudness and lead-in as the classic voice.
    let leveled = dv::level_wav(&wav, -18.0, 0.35, 0.6).map_err(err)?;
    std::fs::create_dir_all(l.clips()).map_err(err)?;
    let part = out.with_extension("part");
    std::fs::write(&part, leveled).map_err(err)?;
    std::fs::rename(&part, out).map_err(err)
}

// ---------------------------------------------------------------- playing a show

/// Speak a line to a cached WAV (rendered once per voice and text).
/// `voice` is from [`voice_of`].
fn render(app: &AppHandle, l: &Layout, voice: &str, text: &str, label: &str) -> CmdResult<PathBuf> {
    render_with(app, l, voice, &load_dj_settings(app).names, text, label)
}

/// [`render`] with your own names list (name, sounds like).
fn render_with(app: &AppHandle, l: &Layout, voice: &str, own: &[(String, String)], text: &str, label: &str) -> CmdResult<PathBuf> {
    // Recorded on the PC in the DJ's own voice? Then that.
    #[cfg(mobile)]
    if let Some(p) = crate::pc_shows::clip_for(app, text) {
        return Ok(p);
    }
    #[cfg(target_os = "android")]
    if voice == rbsync_core::dj_local::ID {
        let names = dv::merged_names(own);
        let mut key = voice.to_string();
        names.iter().for_each(|(n, s)| key.push_str(&format!("|{n}={s}")));
        let out = l.clips().join(dv::clip_name(&key, text, label));
        if out.is_file() {
            return Ok(out);
        }
        match crate::phone_voice::say(l, &names, text, &out) {
            Ok(()) => return Ok(out),
            // The phone's own voice says it instead.
            Err(e) => crate::android::log(&format!("the DJ's voice didn't speak: {e}")),
        }
        return render_with(app, l, PHONE_VOICE, own, text, label);
    }
    #[cfg(mobile)]
    if voice == PHONE_VOICE {
        let swaps: Vec<(String, String)> = own.iter().filter(|(n, s)| !n.trim().is_empty() && !s.trim().is_empty()).cloned().collect();
        let said = dv::swap_names(&dv::strip_tags(text), &swaps);
        let out = l.clips().join(dv::clip_name(voice, &said, label));
        if !out.is_file() {
            std::fs::create_dir_all(l.clips()).map_err(err)?;
            let raw = out.with_extension("tts");
            #[cfg(target_os = "android")]
            crate::android::speak_to_file(&said, &raw)?;
            #[cfg(target_os = "ios")]
            crate::ios::speak_to_file(&said, &raw)?;
            let wav = std::fs::read(&raw).map_err(err);
            let _ = std::fs::remove_file(&raw);
            // Same loudness and lead-in as the PC's voices.
            let leveled = dv::level_wav(&wav?, -18.0, 0.35, 0.6).map_err(err)?;
            let part = out.with_extension("part");
            std::fs::write(&part, leveled).map_err(err)?;
            std::fs::rename(&part, &out).map_err(err)?;
        }
        return Ok(out);
    }
    #[cfg(not(target_os = "android"))]
    if let Some(description) = voice.strip_prefix("maya@") {
        // The studio voice says names well; only your own "sounds like"
        // entries are swapped in, as plain words.
        let swaps: Vec<(String, String)> = own.iter().filter(|(n, s)| !n.trim().is_empty() && !s.trim().is_empty()).cloned().collect();
        let said = dv::swap_names(text, &swaps);
        let out = l.clips().join(dv::clip_name(&format!("maya2|{description}"), &said, label));
        if !out.is_file() {
            studio_say(app, l, description, &said, &out)?;
        }
        return Ok(out);
    }
    let text = &dv::strip_tags(text);
    let names = dv::merged_names(own);
    let names = names.as_slice();
    // `voice` may carry a depth and accent strength: "bm_fable@1@0.5".
    let mut parts = voice.split('@');
    let name = parts.next().unwrap_or(voice);
    let depth: u8 = parts.next().and_then(|d| d.parse().ok()).unwrap_or(0);
    let accent: f32 = parts.next().and_then(|a| a.parse().ok()).unwrap_or(0.0);
    let mut said_as = voice.to_string();
    for (n, s) in names {
        said_as.push_str(&format!("|{n}={s}"));
    }
    let out = l.clips().join(dv::clip_name(&said_as, text, label));
    if out.is_file() {
        return Ok(out);
    }
    let exe = l.tts_exe().ok_or("The DJ's voice isn't set up yet.")?;
    let kokoro = l.kokoro_dir().ok_or("The DJ's voice model isn't downloaded yet.")?;
    dv::speak_styled(&exe, &kokoro, name, depth, accent, names, text, &out).map_err(err)?;
    Ok(out)
}

/// A spoken intro, or None (noted in the log) when the voice failed: the
/// show goes on without that intro.
fn spoken(r: CmdResult<PathBuf>) -> Option<PathBuf> {
    match r {
        Ok(p) => Some(p),
        Err(e) => {
            #[cfg(target_os = "android")]
            crate::android::log(&format!("DJ intro not spoken: {e}"));
            #[cfg(not(target_os = "android"))]
            eprintln!("DJ intro not spoken: {e}");
            None
        }
    }
}

/// A new show is on the page: speak its first lines now, so that Play finds
/// them ready. (Fenrir takes a few seconds a line on a phone; the phone's own
/// voice is quick enough without.)
#[cfg(target_os = "android")]
pub(crate) fn warm_up(app: &AppHandle, show: &Show) {
    let Some(first) = show.sets.first() else { return };
    let lines = [(show.opener.clone(), "Welcome".to_string()), (first.intro.clone(), first.title.clone())];
    let app = app.clone();
    std::thread::spawn(move || {
        let Ok(l) = layout(&app) else { return };
        let Some(voice) = voice_of(&load_dj_settings(&app), &l).filter(|v| v == rbsync_core::dj_local::ID) else { return };
        for (text, label) in lines {
            let _ = spoken(render(&app, &l, &voice, &text, &label));
        }
    });
}

/// Android: take Fenrir's voice off the phone again.
#[tauri::command]
pub async fn voice_remove_phone(app: AppHandle) -> CmdResult<()> {
    #[cfg(target_os = "android")]
    return crate::phone_voice::remove(&layout(&app)?);
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(())
    }
}

/// Keep the clip cache from growing forever: drop clips older than 30 days.
fn prune_clips(l: &Layout) {
    let cutoff = std::time::SystemTime::now() - Duration::from_secs(30 * 86_400);
    for e in std::fs::read_dir(l.clips()).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cutoff) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Other music replaced the show: the sets still waiting for their spoken
/// intros mustn't be added behind it.
pub(crate) fn drop_rest_of_show(app: &AppHandle) {
    if let Some(vs) = app.try_state::<VoiceState>() {
        vs.show_generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// Play a show. With the voice set up and turned on, the opener and each
/// set's intro are spoken before the set: the first set starts as soon as
/// its intro is ready, and the rest are added to the queue as their intros
/// are rendered. Without the voice, the songs simply play in order.
///
/// Speaking can take a while (the studio voice may still be busy with the
/// intros it started after "New show"), so this works off the window's
/// thread: the app stays responsive while the first intro gets ready.
#[tauri::command]
pub async fn dj_play_show(app: AppHandle, show: Show) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || play_show(&app, show)).await.map_err(err)?
}

pub(crate) fn play_show(app: &AppHandle, show: Show) -> CmdResult<()> {
    let (st, vs) = (app.state::<PlayerState>(), app.state::<VoiceState>());
    let app = app.clone();
    let root = library_root(&app)?;
    let cfg: DjSettings = load_dj_settings(&app);
    crate::dj::remember_show(&app, &show);
    #[cfg(mobile)]
    crate::pc_shows::mark_played(&app, &show);
    let l = layout(&app)?;
    let voice = voice_of(&cfg, &l);
    let speak = cfg.voice_enabled && voice.is_some();
    let songs = |set: &DjSet| -> Vec<PathBuf> { set.picks.iter().map(|p| abs(&root, &p.rel)).collect() };
    if !speak || show.sets.is_empty() {
        let all: Vec<PathBuf> = show.sets.iter().flat_map(&songs).collect();
        // A show is a running order: shuffle and repeat go off until it ends.
        crate::player::dj_mode_on(&app, &st);
        st.player().send(Cmd::PlayQueue { paths: all, start: 0 });
        return Ok(());
    }
    let generation = vs.show_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let voice = voice.expect("checked");
    // First: opener and the first set, so music starts quickly.
    let mut first: Vec<PathBuf> = Vec::new();
    if let Some(p) = spoken(render(&app, &l, &voice, &show.opener, "Welcome")) {
        first.push(p);
    }
    if let Some(p) = spoken(render(&app, &l, &voice, &show.sets[0].intro, &show.sets[0].title)) {
        first.push(p);
    }
    first.extend(songs(&show.sets[0]));
    crate::player::dj_mode_on(&app, &st);
    st.player().send(Cmd::PlayQueue { paths: first, start: 0 });
    // The rest, in order, in the background.
    let rest: Vec<(String, String, Vec<PathBuf>)> = show.sets[1..].iter().map(|s| (s.intro.clone(), s.title.clone(), songs(s))).collect();
    let app2 = app.clone();
    std::thread::spawn(move || {
        for (intro, title, paths) in rest {
            let mut items = Vec::new();
            if let Some(p) = spoken(render(&app2, &l, &voice, &intro, &title)) {
                items.push(p);
            }
            items.extend(paths);
            let vs = app2.state::<VoiceState>();
            if vs.show_generation.load(Ordering::SeqCst) != generation {
                return; // a newer show started
            }
            app2.state::<PlayerState>().player().send(Cmd::Append(items));
        }
        prune_clips(&l);
    });
    Ok(())
}

/// Speak a short sample in a voice (for choosing one), through the player.
#[tauri::command]
pub async fn voice_sample(app: AppHandle, st: State<'_, PlayerState>, voice: String, depth: Option<u8>, accent: Option<f32>) -> CmdResult<()> {
    let l = layout(&app)?;
    let (voice, line) = if voice == dv::STUDIO_VOICE {
        if !studio_ready(&l) {
            return Err("The studio voice isn't downloaded yet.".into());
        }
        (format!("maya@{}", load_dj_settings(&app).studio_description.trim()), "Evening, it's your DJ. Right then, everything tonight comes from your own library, picked for you and nobody else.")
    } else {
        #[cfg(target_os = "android")]
        let voice = voice_of(&load_dj_settings(&app), &l).unwrap_or_else(|| PHONE_VOICE.into());
        #[cfg(target_os = "android")]
        let _ = (depth, accent);
        #[cfg(not(target_os = "android"))]
        let voice = format!("{voice}@{}@{}", depth.unwrap_or(0), accent.unwrap_or(0.0));
        (voice, "Hey, it's your DJ. Everything tonight comes from your own library, picked for you and nobody else.")
    };
    let p = render(&app, &l, &voice, line, "Voice sample")?;
    play_now(&st, p);
    Ok(())
}

fn play_now(st: &PlayerState, p: PathBuf) {
    if st.player().status().path.is_some() {
        st.player().send(Cmd::PlayNext(vec![p]));
        st.player().send(Cmd::Next);
    } else {
        st.player().send(Cmd::PlayQueue { paths: vec![p], start: 0 });
    }
}

/// The built-in names list (name, sounds like).
#[tauri::command]
pub fn voice_builtin_names() -> Vec<(String, String)> {
    dv::BUILTIN_NAMES.iter().map(|(n, s)| (n.to_string(), s.to_string())).collect()
}

/// Say a name the way `sounds` describes it, in the chosen voice, to try a
/// "sounds like". Fails with the parts the voice doesn't know.
#[tauri::command]
pub async fn voice_try_name(app: AppHandle, st: State<'_, PlayerState>, name: String, sounds: String) -> CmdResult<()> {
    let cfg = load_dj_settings(&app);
    let l = layout(&app)?;
    if cfg.voice == dv::STUDIO_VOICE && studio_ready(&l) {
        if sounds.trim().is_empty() {
            return Err("Type how the name sounds first.".into());
        }
        let voice = format!("maya@{}", cfg.studio_description.trim());
        let swaps = [(name.clone(), sounds)];
        let p = render(&app, &l, &voice, &dv::swap_names(&format!("{name}."), &swaps), &format!("Name {name}"))?;
        play_now(&st, p);
        return Ok(());
    }
    let kokoro = l.kokoro_dir().ok_or("The DJ's voice model isn't downloaded yet.")?;
    let lexicon = dv::load_lexicon(&kokoro.join(if dv::takes_accent(&cfg.voice) && cfg.voice_accent > 0.0 { "lexicon-gb-en.txt" } else { dv::lexicon_for(&cfg.voice) }));
    if let Err(missing) = dv::sounds_to_phonemes(&sounds, &lexicon) {
        return Err(if missing.is_empty() {
            "Type how the name sounds first.".into()
        } else {
            format!("The voice doesn't know \"{}\". Try other everyday words, or single sounds like b, k, sh or y.", missing.join("\", \""))
        });
    }
    let voice = format!("{}@{}@{}", cfg.voice, cfg.voice_depth, cfg.voice_accent);
    let p = render_with(&app, &l, &voice, &[(name.clone(), sounds)], &format!("{name}."), &format!("Name {name}"))?;
    play_now(&st, p);
    Ok(())
}

//! Keyboard lighting from the music: Logitech LIGHTSYNC keyboards (G815
//! and friends) through Logitech G HUB.
//!
//! While the setting is on, a thread listens to what the player is playing
//! (the same decoded audio the visualizer gets) and runs the light show in
//! `keyboard_fx`, lighting every key on its own about 60 times a second.
//! We use G HUB's own lighting library (found through the registry, nothing
//! of Logitech's is shipped with eSync). When the music stops, G HUB gets
//! the lights back.
//!
//! Some visualizers have a keyboard show of their own (`src/vis/keys`). While
//! one is on screen the page sends its colours (`kb_frame`) and they take the
//! light show's place.

use crate::keyboard_fx::{Matched, Show, Style, LIGHTS, WIN};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};

/// Not playing this long: give the lights back to G HUB.
const IDLE: Duration = Duration::from_millis(1500);
/// G HUB and the keyboard take about this long to show a frame, so the
/// show listens this far ahead of what the speakers play.
const LEAD_MS: u32 = 40;
/// A visualizer that hasn't sent colours for this long is gone.
const MATCH_STALE: Duration = Duration::from_millis(400);
const FRAME: Duration = Duration::from_micros(16_667);

#[derive(Default)]
pub struct KbState {
    inner: Mutex<Inner>,
    /// The newest frame from a visualizer with its own keyboard show.
    matched: Mutex<Option<FromVis>>,
}

struct FromVis {
    /// Which window's visualizer sent it.
    tag: [u8; 4],
    at: Instant,
    lights: [u8; LIGHTS],
}

#[derive(Default)]
struct Inner {
    /// The show's thread runs while this is set.
    run: Option<Arc<AtomicBool>>,
    active: bool,
    /// Why it isn't working (once it has been tried).
    error: Option<String>,
    style: Option<Style>,
    cover: bool,
}

#[derive(Serialize)]
pub struct KbStatus {
    /// This computer can do it at all (Windows).
    supported: bool,
    /// Lights are being driven right now.
    active: bool,
    message: Option<String>,
}

#[tauri::command]
pub fn kb_status(st: State<'_, KbState>) -> KbStatus {
    let i = st.inner.lock().unwrap();
    KbStatus { supported: cfg!(windows), active: i.active, message: i.error.clone() }
}

/// Turn the keyboard light show on or off, pick its look, and whether its
/// colours follow the album cover (the app sends the saved settings when it
/// starts, and again whenever they change).
#[tauri::command]
pub fn kb_set(app: AppHandle, st: State<'_, KbState>, on: bool, style: Option<Style>, cover: Option<bool>) {
    let mut i = st.inner.lock().unwrap();
    if !cfg!(windows) {
        return;
    }
    if let Some(s) = style {
        i.style = Some(s);
    }
    if let Some(c) = cover {
        i.cover = c;
    }
    match (on, i.run.is_some()) {
        (true, false) => {
            let run = Arc::new(AtomicBool::new(true));
            i.run = Some(run.clone());
            std::thread::spawn(move || show_loop(app, run));
        }
        (false, true) => {
            if let Some(r) = i.run.take() {
                r.store(false, Ordering::Relaxed);
            }
        }
        _ => {}
    }
}

/// The colours a visualizer draws for the keyboard: 4 bytes saying which
/// window's visualizer it is, then r, g, b for every light. Two at once would
/// flicker, so the first one keeps the keyboard until it stops.
#[tauri::command]
pub fn kb_frame(st: State<'_, KbState>, request: tauri::ipc::Request<'_>) {
    let tauri::ipc::InvokeBody::Raw(b) = request.body() else { return };
    let Some((tag, lights)) = b.split_first_chunk::<4>() else { return };
    let Ok(lights) = <[u8; LIGHTS]>::try_from(lights) else { return };
    let mut m = st.matched.lock().unwrap();
    if m.as_ref().is_some_and(|f| f.tag != *tag && f.at.elapsed() < MATCH_STALE) {
        return;
    }
    *m = Some(FromVis { tag: *tag, at: Instant::now(), lights });
}

fn from_vis(app: &AppHandle) -> Option<[u8; LIGHTS]> {
    let st = app.state::<KbState>();
    let m = st.matched.lock().unwrap();
    m.as_ref().filter(|f| f.at.elapsed() < MATCH_STALE).map(|f| f.lights)
}

fn options(app: &AppHandle) -> (Style, bool) {
    let st = app.state::<KbState>();
    let i = st.inner.lock().unwrap();
    (i.style.unwrap_or(Style::Shockwave), i.cover)
}

/// The hues of the playing song's cover (None: no cover, or no colour in it).
fn cover_hues(path: &str) -> Option<Vec<f32>> {
    let audio = std::path::PathBuf::from(path);
    let dir = audio.parent()?;
    let src = rbsync_core::art::find_source(dir, std::slice::from_ref(&audio))?;
    rbsync_core::art::cover_hues(&src, 3)
}

fn set_state(app: &AppHandle, run: &Arc<AtomicBool>, active: bool, error: Option<String>) {
    let st = app.state::<KbState>();
    let mut i = st.inner.lock().unwrap();
    // Switched off and on again: the old show's thread has no say any more.
    if i.run.as_ref().is_some_and(|r| !Arc::ptr_eq(r, run)) {
        return;
    }
    i.active = active;
    i.error = error;
}

fn show_loop(app: AppHandle, run: Arc<AtomicBool>) {
    let mut sdk: Option<sdk::Sdk> = None;
    let mut tried: Option<Instant> = None;
    let (style, _) = options(&app);
    let mut show = Show::new(style);
    let mut matched = Matched::default();
    // Which song's cover the colours come from, checked about once a second.
    let mut cover_of: Option<String> = None;
    let mut checked = Instant::now() - Duration::from_secs(5);
    let mut heard_at: Option<Instant> = None;
    let mut last = Instant::now();
    let mut mono = vec![0f32; WIN];
    while run.load(Ordering::Relaxed) {
        let started = Instant::now();
        let now = {
            let player = app.state::<crate::player::PlayerState>();
            let p = player.player();
            let now = p.vis_now(LEAD_MS);
            let from = now.pos.saturating_sub(WIN as u64);
            let pcm = if now.running { p.vis_pcm(now.gen, from, WIN) } else { None };
            if let Some(pcm) = pcm {
                for (k, m) in mono.iter_mut().enumerate() {
                    *m = (pcm[2 * k] + pcm[2 * k + 1]) * 0.5;
                }
                heard_at = Some(started);
            }
            now
        };
        let playing = heard_at.is_some_and(|t| t.elapsed() < IDLE);
        if !playing {
            if let Some(s) = sdk.take() {
                s.close();
                eprintln!("[keyboard] lighting handed back to G HUB");
                set_state(&app, &run, false, None);
            }
            show = Show::new(options(&app).0);
            matched = Matched::default();
            cover_of = None;
            std::thread::sleep(Duration::from_millis(100));
            last = Instant::now();
            continue;
        }
        if sdk.is_none() {
            // Tried and failed: don't retry every frame (once a minute).
            if tried.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            tried = Some(Instant::now());
            match sdk::Sdk::open() {
                Ok(s) => {
                    eprintln!("[keyboard] lighting started");
                    sdk = Some(s);
                    // Only a failure waits: after a pause the lights come right back.
                    tried = None;
                    set_state(&app, &run, true, None);
                }
                Err(e) => {
                    eprintln!("[keyboard] {e}");
                    set_state(&app, &run, false, Some(e));
                    continue;
                }
            }
        }
        if checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            let (style, cover) = options(&app);
            show.set_style(style);
            let path = if cover { app.state::<crate::player::PlayerState>().player().status().path } else { None };
            if path != cover_of {
                show.set_cover(path.as_deref().and_then(cover_hues));
                cover_of = path;
            }
        }
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        if !now.running {
            mono.iter_mut().for_each(|m| *m = 0.0);
        }
        let (mut frame, _) = show.step(&mono, now.rate, dt);
        matched.apply(&mut frame, from_vis(&app).as_ref(), dt);
        if let Some(s) = &sdk {
            s.show(&frame.bitmap, &frame.extra);
        }
        if let Some(rest) = FRAME.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    if let Some(s) = sdk.take() {
        s.close();
        eprintln!("[keyboard] lighting handed back to G HUB");
    }
    set_state(&app, &run, false, None);
}

#[cfg(windows)]
mod sdk {
    use std::ffi::CString;

    type FnBool = unsafe extern "C" fn() -> bool;
    type FnName = unsafe extern "C" fn(*const std::os::raw::c_char) -> bool;
    type FnInt = unsafe extern "C" fn(i32) -> bool;
    type FnBitmap = unsafe extern "C" fn(*mut u8) -> bool;
    type FnKey = unsafe extern "C" fn(i32, i32, i32, i32) -> bool;
    type FnVoid = unsafe extern "C" fn();

    const LOGI_DEVICETYPE_ALL: i32 = 7;
    const LOGI_DEVICETYPE_PERKEY_RGB: i32 = 4;
    /// G1-G5 and the logo, by Logitech's key names.
    const EXTRA_KEYS: [i32; crate::keyboard_fx::EXTRA] = [0xFFF1, 0xFFF2, 0xFFF3, 0xFFF4, 0xFFF5, 0xFFFF1];
    /// G HUB (and the older Logitech Gaming Software) register their LED
    /// library under this class id.
    const CLSID: &str = r"SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary";

    pub struct Sdk {
        target: FnInt,
        set_key: Option<FnKey>,
        set_bitmap: FnBitmap,
        restore: FnBool,
        shutdown: FnVoid,
        _lib: libloading::Library,
    }

    fn library_paths() -> Vec<String> {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        let mut v = Vec::new();
        if let Ok(k) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(CLSID) {
            if let Ok(p) = k.get_value::<String, _>("") {
                v.push(p);
            }
        }
        v.push(r"C:\Program Files\LGHUB\sdk_legacy_led_x64.dll".into());
        v.push("LogitechLed.dll".into());
        v
    }

    impl Sdk {
        pub fn open() -> Result<Sdk, String> {
            let lib = library_paths()
                .into_iter()
                .find_map(|p| unsafe { libloading::Library::new(&p) }.ok())
                .ok_or("Logitech G HUB isn't installed (it's needed for keyboard lighting).")?;
            unsafe {
                let init: FnName = *lib.get::<FnName>(b"LogiLedInitWithName\0").map_err(|e| e.to_string())?;
                let target: FnInt = *lib.get::<FnInt>(b"LogiLedSetTargetDevice\0").map_err(|e| e.to_string())?;
                let sdk = Sdk {
                    target,
                    set_key: lib.get::<FnKey>(b"LogiLedSetLightingForKeyWithKeyName\0").ok().map(|f| *f),
                    set_bitmap: *lib.get::<FnBitmap>(b"LogiLedSetLightingFromBitmap\0").map_err(|e| e.to_string())?,
                    restore: *lib.get::<FnBool>(b"LogiLedRestoreLighting\0").map_err(|e| e.to_string())?,
                    shutdown: *lib.get::<FnVoid>(b"LogiLedShutdown\0").map_err(|e| e.to_string())?,
                    _lib: lib,
                };
                let name = CString::new("eSync").expect("no nul");
                if !init(name.as_ptr()) {
                    return Err("G HUB didn't let eSync control the lights. Open G HUB, Settings, and turn on \"Allow games & applications to control my lighting\". G HUB must be running.".into());
                }
                target(LOGI_DEVICETYPE_ALL);
                let save: Result<libloading::Symbol<FnBool>, _> = sdk._lib.get(b"LogiLedSaveCurrentLighting\0");
                if let Ok(save) = save {
                    save();
                }
                Ok(sdk)
            }
        }

        /// Keys from the bitmap, then the G keys and logo one by one.
        /// Nothing sets one colour for "all devices": G HUB applies that to
        /// the keyboard's keys too, on top of the bitmap, and the whole
        /// board ends up one colour (seen on a G815, 2026-12-22).
        pub fn show(&self, bitmap: &[u8], extra: &[[i32; 3]; crate::keyboard_fx::EXTRA]) {
            let mut b = bitmap.to_vec();
            unsafe {
                (self.target)(LOGI_DEVICETYPE_PERKEY_RGB);
                (self.set_bitmap)(b.as_mut_ptr());
                if let Some(set_key) = self.set_key {
                    for (k, c) in EXTRA_KEYS.iter().zip(extra) {
                        set_key(*k, c[0], c[1], c[2]);
                    }
                }
            }
        }

        pub fn close(self) {
            unsafe {
                (self.restore)();
                (self.shutdown)();
            }
        }
    }
}

#[cfg(not(windows))]
mod sdk {
    pub struct Sdk;

    impl Sdk {
        pub fn open() -> Result<Sdk, String> {
            Err("Keyboard lighting needs Windows with Logitech G HUB.".into())
        }
        pub fn show(&self, _bitmap: &[u8], _extra: &[[i32; 3]; crate::keyboard_fx::EXTRA]) {}
        pub fn close(self) {}
    }
}

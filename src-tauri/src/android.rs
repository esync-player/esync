//! The phone's own controls (lock screen, notification, Bluetooth buttons,
//! Android Auto) talk to the player through these two calls from
//! `EsyncNative.kt`. The playback service asks for the status every second;
//! it can't use the page, which Android pauses with the screen off.

use crate::player::{abs, library_root, PlayerState};
use base64::Engine;
use jni::objects::{JClass, JString};
use jni::sys::{jlong, jstring};
use jni::JNIEnv;
use rbsync_core::art::{self, ArtOptions};
use rbsync_player::engine::Cmd;
use std::path::Path;
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

static APP: OnceLock<AppHandle> = OnceLock::new();
/// For calling into Kotlin from Rust's own threads (the phone's voice).
static JVM: OnceLock<jni::JavaVM> = OnceLock::new();
static NATIVE_CLASS: OnceLock<jni::objects::GlobalRef> = OnceLock::new();

/// Called once by `EsyncNative` as it loads: keeps what Rust needs to call
/// back into Kotlin. (A thread Rust started can't look the class up itself:
/// it only sees the system's classes.)
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeHello(env: JNIEnv, class: JClass) {
    if let Ok(vm) = env.get_java_vm() {
        let _ = JVM.set(vm);
    }
    if let Ok(g) = env.new_global_ref(&class) {
        let _ = NATIVE_CLASS.set(g);
    }
}

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: std::os::raw::c_int, tag: *const std::os::raw::c_char, text: *const std::os::raw::c_char) -> std::os::raw::c_int;
}

/// A line in the phone's log (logcat, tag "eSync").
pub fn log(msg: &str) {
    let Ok(text) = std::ffi::CString::new(msg.replace('\0', " ")) else { return };
    // 4 = INFO
    unsafe { __android_log_write(4, c"eSync".as_ptr(), text.as_ptr()) };
}

/// Speak `text` with the phone's text-to-speech into a WAV at `out`. Blocks
/// (up to about half a minute); never call it on the main thread.
pub fn speak_to_file(text: &str, out: &Path) -> Result<(), String> {
    let vm = JVM.get().ok_or("The phone's voice isn't ready yet.")?;
    let class = NATIVE_CLASS.get().ok_or("The phone's voice isn't ready yet.")?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let jtext = env.new_string(text).map_err(|e| e.to_string())?;
    let jpath = env.new_string(out.to_string_lossy()).map_err(|e| e.to_string())?;
    let class: &JClass = class.as_obj().into();
    let r = env
        .call_static_method(class, "speakToFile", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[(&jtext).into(), (&jpath).into()])
        .and_then(|v| v.l());
    let r = match r {
        Ok(o) => o,
        Err(e) => {
            let _ = env.exception_clear();
            return Err(format!("The phone's voice failed: {e}"));
        }
    };
    let msg: String = env.get_string(&JString::from(r)).map(|s| s.into()).unwrap_or_default();
    if msg.is_empty() && out.is_file() {
        Ok(())
    } else if msg.is_empty() {
        Err("The phone's voice made no sound.".into())
    } else {
        Err(msg)
    }
}

/// Call one of `EsyncNative`'s functions that answer "=result", or a
/// sentence saying what went wrong. Never call it on the main thread.
pub fn kotlin<F>(name: &str, sig: &str, args: F) -> Result<String, String>
where
    F: for<'l> FnOnce(&mut JNIEnv<'l>) -> jni::errors::Result<Vec<jni::objects::JValueOwned<'l>>>,
{
    let vm = JVM.get().ok_or("eSync is still starting.")?;
    let class = NATIVE_CLASS.get().ok_or("eSync is still starting.")?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let class: &JClass = class.as_obj().into();
    let answer = env.with_local_frame(16, |env| -> jni::errors::Result<String> {
        let args = args(env)?;
        let args: Vec<_> = args.iter().map(|a| a.borrow()).collect();
        let r = env.call_static_method(class, name, sig, &args)?.l()?;
        let r = JString::from(r);
        let s = env.get_string(&r)?.into();
        Ok(s)
    });
    match answer {
        Ok(s) => match s.strip_prefix('=') {
            Some(r) => Ok(r.to_string()),
            None => Err(s),
        },
        Err(e) => {
            let _ = env.exception_clear();
            Err(e.to_string())
        }
    }
}

/// Android's time limit for background copying ran out.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeIpodCancel<'l>(_: JNIEnv<'l>, _: JClass<'l>) {
    crate::phone_ipod::cancel();
}

pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
    // The car and the lock screen need the library too, and the page that
    // normally loads it may not be open.
    let app = app.clone();
    std::thread::spawn(move || crate::car::warm_up(&app));
}

/// Make the window for a screen that just opened. When the screen before it
/// is still closing, wait for that. (A screen that's only being redrawn,
/// after a rotation say, keeps its window, and this gives up quietly.)
fn open_window() {
    let wait = std::time::Duration::from_millis(50);
    let mut app = APP.get();
    for _ in 0..400 {
        if app.is_some() {
            break;
        }
        std::thread::sleep(wait);
        app = APP.get();
    }
    let Some(app) = app else { return log("the player didn't start, so there's no window") };
    for _ in 0..200 {
        if app.get_webview_window("main").is_none() {
            let Some(cfg) = app.config().app.windows.first() else { return };
            match tauri::WebviewWindowBuilder::from_config(app, cfg).and_then(|b| b.build()) {
                Ok(_) => return,
                Err(e) => log(&format!("window: {e}")),
            }
        }
        std::thread::sleep(wait);
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeOpenWindow<'l>(_: JNIEnv<'l>, _: JClass<'l>) {
    let _ = std::panic::catch_unwind(open_window);
}

fn status_json(app: &AppHandle) -> String {
    let st = app.state::<PlayerState>();
    let s = st.player().status();
    let root = library_root(app).ok();
    let rel = match (&root, s.path.as_deref()) {
        (Some(r), Some(p)) => crate::player::rel_of(r, p),
        _ => None,
    };
    let track = rel.as_ref().and_then(|rel| st.tracks.lock().unwrap().iter().find(|t| &t.rel == rel).cloned());
    let file_title = s.path.as_deref().and_then(|p| Path::new(p).file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // A podcast episode: its own title and show, and its show's picture
    // ("podcast:<show>/<file>" stands in for the song's place in the library).
    if rel.is_none() {
        if let Some(path) = s.path.as_deref() {
            if let Some(p) = crate::podcasts::now_playing(app, path) {
                let file = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                return serde_json::json!({
                    "state": match s.state { rbsync_player::engine::PlayState::Playing => "playing", rbsync_player::engine::PlayState::Paused => "paused", _ => "stopped" },
                    "item": s.item_id,
                    "rel": format!("podcast:{}/{file}", p.show_id),
                    "title": p.title,
                    "artist": p.show,
                    "album": "Podcasts",
                    "position": s.position_ms,
                    "duration": s.duration_ms.unwrap_or(0),
                    "needDriveToken": crate::drive::needs_token(),
                    "rating": 0,
                    "queueVersion": s.queue_version,
                })
                .to_string();
            }
        }
    }
    serde_json::json!({
        "state": match s.state { rbsync_player::engine::PlayState::Playing => "playing", rbsync_player::engine::PlayState::Paused => "paused", _ => "stopped" },
        "item": s.item_id,
        "rel": rel,
        "title": track.as_ref().map(|t| t.title.clone()).filter(|t| !t.is_empty()).unwrap_or(file_title),
        "artist": track.as_ref().map(|t| t.artist.clone()).unwrap_or_default(),
        "album": track.as_ref().map(|t| t.album.clone()).unwrap_or_default(),
        "position": s.position_ms,
        "duration": s.duration_ms.unwrap_or(0),
        "needDriveToken": crate::drive::needs_token(),
        "rating": rel.as_ref().and_then(|r| st.ratings.lock().unwrap().get(&r.to_lowercase()).copied()).unwrap_or(0),
        "queueVersion": s.queue_version,
        "shuffle": s.settings.shuffle,
        "dj": crate::player::dj_mode(st.clone()),
    })
    .to_string()
}

fn send(app: &AppHandle, cmd: &str, arg: i64) {
    let st = app.state::<PlayerState>();
    if cmd == "shuffle" {
        return crate::car::toggle_shuffle(app);
    }
    // Play with nothing to play: a driver pressing it wants music, so the DJ starts.
    if matches!(cmd, "play" | "toggle") && st.player().queue().0.is_empty() {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = crate::car::play(&app, "show") {
                log(&format!("play with an empty queue: {e}"));
            }
        });
        return;
    }
    if cmd == "next" {
        crate::dj::note_next(app, &st);
    }
    let c = match cmd {
        // Explicit, from the state now (the same as the page's button).
        "toggle" => match st.player().status().state {
            rbsync_player::engine::PlayState::Playing => Cmd::Pause,
            _ => Cmd::Play,
        },
        "play" => Cmd::Play,
        "pause" => Cmd::Pause,
        "stop" => Cmd::Stop,
        "next" => Cmd::Next,
        "prev" => Cmd::Prev,
        "seek" => Cmd::Seek(arg.max(0) as u64),
        // A song picked from "Up next" (lock screen, car), by its queue id.
        "jumpid" => match st.player().queue().0.iter().position(|e| e.id as i64 == arg) {
            Some(p) => Cmd::Jump(p),
            None => return,
        },
        _ => return,
    };
    st.player().send(c);
}

type ArtCache = std::sync::Mutex<Option<std::collections::VecDeque<(String, Vec<u8>)>>>;
static ART_CACHE: ArtCache = std::sync::Mutex::new(None);

fn cache_art_get(rel: &str) -> Option<Vec<u8>> {
    let mut g = ART_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let items = g.as_mut()?;
    let i = items.iter().position(|(k, _)| k == rel)?;
    let entry = items.remove(i)?;
    let bytes = entry.1.clone();
    items.push_front(entry);
    Some(bytes)
}

fn cache_art_put(rel: String, bytes: Vec<u8>) {
    let mut g = ART_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let items = g.get_or_insert_with(std::collections::VecDeque::new);
    items.retain(|(k, _)| k != &rel);
    items.push_front((rel, bytes));
    items.truncate(32);
}

/// The cover of the song playing as JPEG bytes, with a 32-entry LRU cache
/// (only hits are cached, never missing cloud art).
fn art_bytes(app: &AppHandle, rel: &str) -> Option<Vec<u8>> {
    if rel.is_empty() {
        return None;
    }
    if let Some(cached) = cache_art_get(rel) {
        return Some(cached);
    }
    if let Some(rest) = rel.strip_prefix("podcast:") {
        let show = rest.split('/').next().unwrap_or("");
        if !rbsync_core::pathmap::is_safe_rel(show) {
            return None;
        }
        let jpg = crate::podcasts::cover_jpeg(app, show)?;
        cache_art_put(rel.to_string(), jpg.clone());
        return Some(jpg);
    }
    // Asked for by other apps too (the cover provider): only songs inside
    // the library.
    if !rbsync_core::pathmap::is_safe_rel(rel) {
        return None;
    }
    crate::drive::ensure_art(app, rel);
    let root = library_root(app).ok()?;
    let path = abs(&root, rel);
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let opts = ArtOptions { max_size: 512, ..Default::default() };
    let jpg = art::find_source(&dir, std::slice::from_ref(&path)).and_then(|src| art::render(&src, opts).ok())?;
    cache_art_put(rel.to_string(), jpg.clone());
    Some(jpg)
}

/// The cover of the song playing, as base64 JPEG (kept for backwards compatibility).
fn art_b64(app: &AppHandle, rel: &str) -> String {
    art_bytes(app, rel).map(|j| base64::engine::general_purpose::STANDARD.encode(j)).unwrap_or_default()
}

fn jstr(env: &JNIEnv, s: String) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeStatus<'l>(env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let json = APP.get().map(status_json).unwrap_or_else(|| "{}".into());
        jstr(&env, json)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Returns what the player's state was before sending the command, for the log.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeCommand<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, cmd: JString<'l>, arg: jlong) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(cmd) = env.get_string(&cmd).map(String::from) else { return jstr(&env, "bad command".into()) };
        let r = match APP.get() {
            Some(app) => {
                let before = app.state::<PlayerState>().player().status().state;
                send(app, &cmd, arg);
                format!("{cmd}: sent from {before:?}")
            }
            None => format!("{cmd}: player not started"),
        };
        jstr(&env, r)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeArt<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, rel: JString<'l>) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let rel: String = env.get_string(&rel).map(String::from).unwrap_or_default();
        let b64 = APP.get().map(|a| art_b64(a, &rel)).unwrap_or_default();
        jstr(&env, b64)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeArtBytes<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, rel: JString<'l>) -> jni::sys::jbyteArray {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let rel: String = env.get_string(&rel).map(String::from).unwrap_or_default();
        let Some(bytes) = APP.get().and_then(|a| art_bytes(a, &rel)) else { return std::ptr::null_mut() };
        env.byte_array_from_slice(&bytes).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// The phone hands over a fresh Google Drive access token (from Google's
/// sign-in on the Kotlin side) and how many seconds it stays valid.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeSetDriveToken<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, token: JString<'l>, secs: jlong) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let token: String = env.get_string(&token).map(String::from).unwrap_or_default();
        crate::drive::set_token(token, secs.max(0) as u64);
    }));
}

/// The browser came back from Dropbox's or OneDrive's sign-in page with
/// its answer (dev.rbsync.app://oauth?code=...).
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeOauthRedirect<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let url: String = env.get_string(&url).map(String::from).unwrap_or_default();
        if let Some(app) = APP.get() {
            crate::remote::oauth::answer(app, &url);
        }
    }));
}

fn jin(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(String::from).unwrap_or_default()
}

fn result_json(r: crate::CmdResult<()>) -> String {
    match r {
        Ok(()) => String::new(),
        Err(e) => e,
    }
}

/// Waits (up to `timeout_ms`, or for ever when 0) until the player changes;
/// returns the new change number. Lets the playback service sleep while
/// nothing happens instead of asking every second.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeWaitChange<'l>(_: JNIEnv<'l>, _: JClass<'l>, seen: jlong, timeout_ms: jlong) -> jlong {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(app) = APP.get() else {
            std::thread::sleep(std::time::Duration::from_millis(500));
            return seen;
        };
        let t = (timeout_ms > 0).then(|| std::time::Duration::from_millis(timeout_ms as u64));
        app.state::<PlayerState>().player().wait_change(seen.max(0) as u64, t) as jlong
    }))
    .unwrap_or(seen)
}

/// "Up next" for the lock screen and the car: the song playing and up to 40
/// after it, as JSON [{id, title, artist, rel}].
fn queue_json(app: &AppHandle) -> String {
    let st = app.state::<PlayerState>();
    let view = crate::player::build_queue_view(app, &st);
    let status = st.player().status();
    let at = status.item_id.and_then(|id| view.items.iter().position(|q| q.entry.id == id)).or(view.current).unwrap_or(0);
    let tracks = st.tracks.lock().unwrap();
    let by_rel: std::collections::HashMap<&str, &rbsync_core::library::Track> = tracks.iter().map(|t| (t.rel.as_str(), t)).collect();
    let items: Vec<serde_json::Value> = view
        .items
        .iter()
        .skip(at)
        .take(41)
        .map(|q| {
            let file = Path::new(&q.entry.path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let (title, artist) = match (q.rel.as_deref().and_then(|r| by_rel.get(r)), &q.podcast) {
                (Some(t), _) => (if t.title.is_empty() { file } else { t.title.clone() }, t.artist.clone()),
                (None, Some(p)) => (p.title.clone(), p.show.clone()),
                _ => (file, String::new()),
            };
            serde_json::json!({ "id": q.entry.id, "title": title, "artist": artist, "rel": q.rel })
        })
        .collect();
    serde_json::Value::Array(items).to_string()
}

#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeQueue<'l>(env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let json = APP.get().map(queue_json).unwrap_or_else(|| "[]".into());
        jstr(&env, json)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// The media browser (Android Auto, lock screen): the children of a folder, as JSON.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeBrowse<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, parent: JString<'l>) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let parent = jin(&mut env, &parent);
        let json = APP.get().map(|a| serde_json::to_string(&crate::car::browse(a, &parent)).unwrap_or_default()).unwrap_or_else(|| "[]".into());
        jstr(&env, json)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Search results for the car's search screen, as JSON.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeSearch<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, query: JString<'l>) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let q = jin(&mut env, &query);
        let json = APP.get().map(|a| serde_json::to_string(&crate::car::search(a, &q)).unwrap_or_default()).unwrap_or_else(|| "[]".into());
        jstr(&env, json)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Play a browser item by id. Returns "" or what went wrong.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativePlayItem<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, id: JString<'l>) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let id = jin(&mut env, &id);
        let r = APP.get().map(|a| result_json(crate::car::play(a, &id))).unwrap_or_else(|| "Open eSync on your phone first.".into());
        jstr(&env, r)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// "Play …" by voice. Returns "" or what went wrong.
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativePlaySearch<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, query: JString<'l>) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let q = jin(&mut env, &query);
        let r = APP.get().map(|a| result_json(crate::car::play_search(a, &q))).unwrap_or_else(|| "Open eSync on your phone first.".into());
        jstr(&env, r)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Stars for one song by its library path (the lock-screen rating card,
/// which may still be open after the next song started).
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeRateSong<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, rel: JString<'l>, stars: jlong) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let rel = jin(&mut env, &rel);
        if let Some(a) = APP.get() {
            let _ = crate::car::rate_song(a, &rel, stars.clamp(0, 5) as u8);
        }
    }));
}

/// Stars for the song playing now (lock screen, notification, car).
#[no_mangle]
pub extern "system" fn Java_dev_rbsync_app_EsyncNative_nativeRate<'l>(_: JNIEnv<'l>, _: JClass<'l>, stars: jlong) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(a) = APP.get() {
            let _ = crate::car::rate_current(a, stars.clamp(0, 5) as u8);
        }
    }));
}

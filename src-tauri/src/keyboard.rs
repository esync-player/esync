//! Keyboard lighting that follows the visualizer: Logitech LIGHTSYNC
//! keyboards (G815 and friends) through Logitech G HUB.
//!
//! The visualizer page shrinks each frame to the keyboard's grid (21 x 6
//! keys) and sends it here; the keys show the picture, the G keys and logo
//! take its average colour. We use G HUB's own lighting library (found
//! through the registry, nothing of Logitech's is shipped with eSync). When
//! frames stop (nothing playing, setting off) G HUB gets the lights back.

use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};

pub const W: usize = 21;
pub const H: usize = 6;
const KEYS: usize = W * H;
/// No frame this long: give the lights back to G HUB.
const IDLE: Duration = Duration::from_millis(1500);
/// A frame from a busier visualizer (higher priority) wins for this long.
const HOLD: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct KbState {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    sdk: Option<sdk::Sdk>,
    /// Why it isn't working (once it has been tried).
    error: Option<String>,
    tried: Option<Instant>,
    last: Option<Instant>,
    prio: u8,
    prev: Option<[f32; KEYS * 3]>,
    watchdog: bool,
}

#[derive(Serialize)]
pub struct KbStatus {
    /// This computer can do it at all (Windows).
    supported: bool,
    /// Lights are being driven right now.
    active: bool,
    message: Option<String>,
}

/// RGBA pixels (row by row, 21 x 6) to the keyboard's BGRA bitmap, brighter
/// and a little more saturated (most visualizer frames are dark, and LEDs
/// wash colour out), blended with the last frame so keys don't flicker.
/// Also returns the average colour (0-100 per channel) for the zones.
pub fn to_bitmap(rgba: &[u8], prev: &mut Option<[f32; KEYS * 3]>) -> ([u8; KEYS * 4], [i32; 3]) {
    let mut cur = [0f32; KEYS * 3];
    for k in 0..KEYS {
        let p = &rgba[k * 4..k * 4 + 3];
        let (r, g, b) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let max = r.max(g).max(b);
        if max <= 0.0 {
            continue;
        }
        // Lift brightness (gamma 0.6) and push colours away from grey.
        let lift = max.powf(0.6) / max;
        let mean = (r + g + b) / 3.0;
        for (c, v) in [r, g, b].into_iter().enumerate() {
            let s = (mean + (v - mean) * 1.35).clamp(0.0, 1.0);
            cur[k * 3 + c] = (s * lift).clamp(0.0, 1.0);
        }
    }
    if let Some(p) = prev {
        for (c, q) in cur.iter_mut().zip(p.iter()) {
            *c = *c * 0.6 + *q * 0.4;
        }
    }
    *prev = Some(cur);
    let mut out = [0u8; KEYS * 4];
    let mut sum = [0f32; 3];
    for k in 0..KEYS {
        let (r, g, b) = (cur[k * 3], cur[k * 3 + 1], cur[k * 3 + 2]);
        out[k * 4] = (b * 255.0).round() as u8;
        out[k * 4 + 1] = (g * 255.0).round() as u8;
        out[k * 4 + 2] = (r * 255.0).round() as u8;
        out[k * 4 + 3] = 255;
        sum[0] += r;
        sum[1] += g;
        sum[2] += b;
    }
    let avg = sum.map(|s| (s / KEYS as f32 * 100.0).round() as i32);
    (out, avg)
}

#[tauri::command]
pub fn kb_status(st: State<'_, KbState>) -> KbStatus {
    let i = st.inner.lock().unwrap();
    KbStatus { supported: cfg!(windows), active: i.sdk.is_some(), message: i.error.clone() }
}

/// One frame: 21 x 6 RGBA pixels, then one byte of priority (the pop-out
/// visualizer beats the full page, which beats the dim background).
#[tauri::command]
pub fn kb_frame(app: AppHandle, st: State<'_, KbState>, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("expected bytes".into());
    };
    if data.len() < KEYS * 4 {
        return Err("short frame".into());
    }
    let prio = data.get(KEYS * 4).copied().unwrap_or(0);
    let mut i = st.inner.lock().unwrap();
    let now = Instant::now();
    if prio < i.prio && i.last.is_some_and(|t| now.duration_since(t) < HOLD) {
        return Ok(());
    }
    if i.sdk.is_none() {
        // Tried and failed: don't retry every frame (once a minute).
        if i.error.is_some() && i.tried.is_some_and(|t| now.duration_since(t) < Duration::from_secs(60)) {
            return Ok(());
        }
        i.tried = Some(now);
        match sdk::Sdk::open() {
            Ok(s) => {
                eprintln!("[keyboard] lighting started");
                i.sdk = Some(s);
                i.error = None;
            }
            Err(e) => {
                eprintln!("[keyboard] {e}");
                i.error = Some(e);
                return Ok(());
            }
        }
    }
    i.last = Some(now);
    i.prio = prio;
    let mut prev = i.prev.take();
    let (bitmap, avg) = to_bitmap(&data[..KEYS * 4], &mut prev);
    i.prev = prev;
    if let Some(s) = &i.sdk {
        s.show(&bitmap, avg);
    }
    if !i.watchdog {
        i.watchdog = true;
        let app = app.clone();
        std::thread::spawn(move || watchdog(app));
    }
    Ok(())
}

/// Give the lights back now (the setting was turned off).
#[tauri::command]
pub fn kb_release(st: State<'_, KbState>) {
    let mut i = st.inner.lock().unwrap();
    release(&mut i);
}

fn release(i: &mut Inner) {
    if let Some(s) = i.sdk.take() {
        s.close();
        eprintln!("[keyboard] lighting handed back to G HUB");
    }
    i.prev = None;
    i.prio = 0;
}

fn watchdog(app: AppHandle) {
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let st = app.state::<KbState>();
        let mut i = st.inner.lock().unwrap();
        if i.sdk.is_some() && i.last.is_none_or(|t| t.elapsed() > IDLE) {
            release(&mut i);
        }
        if i.sdk.is_none() {
            i.watchdog = false;
            return;
        }
    }
}

#[cfg(windows)]
mod sdk {
    use std::ffi::CString;

    type FnBool = unsafe extern "C" fn() -> bool;
    type FnName = unsafe extern "C" fn(*const std::os::raw::c_char) -> bool;
    type FnInt = unsafe extern "C" fn(i32) -> bool;
    type FnRgb = unsafe extern "C" fn(i32, i32, i32) -> bool;
    type FnBitmap = unsafe extern "C" fn(*mut u8) -> bool;
    type FnVoid = unsafe extern "C" fn();

    const LOGI_DEVICETYPE_ALL: i32 = 7;
    /// G HUB (and the older Logitech Gaming Software) register their LED
    /// library under this class id.
    const CLSID: &str = r"SOFTWARE\Classes\CLSID\{a6519e67-7632-4375-afdf-caa889744403}\ServerBinary";

    pub struct Sdk {
        set_lighting: FnRgb,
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
                    set_lighting: *lib.get::<FnRgb>(b"LogiLedSetLighting\0").map_err(|e| e.to_string())?,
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

        pub fn show(&self, bitmap: &[u8], avg: [i32; 3]) {
            let mut b = bitmap.to_vec();
            unsafe {
                // Zones first (G keys, logo, mice, headsets), then the keys.
                (self.set_lighting)(avg[0], avg[1], avg[2]);
                (self.set_bitmap)(b.as_mut_ptr());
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
        pub fn show(&self, _bitmap: &[u8], _avg: [i32; 3]) {}
        pub fn close(self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_become_bright_bgra_keys() {
        let mut rgba = vec![0u8; KEYS * 4];
        // First key dark red, second mid grey, rest black.
        rgba[..4].copy_from_slice(&[64, 0, 0, 255]);
        rgba[4..8].copy_from_slice(&[128, 128, 128, 255]);
        let mut prev = None;
        let (b, avg) = to_bitmap(&rgba, &mut prev);
        // BGRA order, red lifted well above its 25%.
        assert_eq!((b[0], b[1]), (0, 0));
        assert!(b[2] > 110, "{}", b[2]);
        assert_eq!(b[3], 255);
        // Grey stays grey, brighter.
        assert!(b[4] == b[5] && b[5] == b[6] && b[6] > 160);
        // Black stays off.
        assert_eq!(&b[8..11], &[0, 0, 0]);
        assert!(avg[0] >= avg[1]);
        // The next frame blends with this one.
        let (b2, _) = to_bitmap(&vec![0u8; KEYS * 4], &mut prev);
        assert!(b2[2] > 0 && b2[2] < b[2]);
    }
}

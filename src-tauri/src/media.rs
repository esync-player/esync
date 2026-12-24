//! OS-wide media keys, Now Playing info (Windows SMTC, macOS Now Playing,
//! Linux MPRIS), and event-driven player status pushes to the UI.

#![cfg_attr(target_os = "android", allow(unused_imports))]
use crate::player::{
    abs, apply_player_settings, build_queue_view, build_status_view, library_db, library_root, save_queue, PlayerState,
};
use rbsync_core::art::{self, ArtOptions};
use rbsync_player::engine::{Cmd, PlayState};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

#[cfg(not(target_os = "android"))]
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};

pub fn start(app: &AppHandle) {
    #[cfg(not(target_os = "android"))]
    let mut controls = attach_os_controls(app);
    #[cfg(not(target_os = "android"))]
    if controls.is_some() {
        app.state::<PlayerState>().os_media.store(true, Ordering::SeqCst);
    }

    let h = app.clone();
    let _ = std::thread::Builder::new().name("player-events".into()).spawn(move || {
        let st = h.state::<PlayerState>();
        let mut seen_seq = st.player().change_seq();
        let mut last_queue_ver: Option<u64> = None;
        let mut heard: (Option<u64>, Option<String>, bool) = (None, None, false);
        // The queue is saved when it changes, when playing stops or pauses,
        // and every 15 s while playing (so a crash loses little).
        let mut saved_at = std::time::Instant::now();
        let mut last_state = None;
        let mut first = true;

        #[cfg(not(target_os = "android"))]
        let mut os_sync = OsSync::default();

        loop {
            let view = build_status_view(&h, &st);
            let _ = h.emit("player-status", &view);

            let queue_changed = last_queue_ver != Some(view.status.queue_version);
            if queue_changed {
                last_queue_ver = Some(view.status.queue_version);
                let _ = h.emit("player-queue", build_queue_view(&h, &st));
            }
            let state_changed = last_state != Some(view.status.state);
            // A DJ show ran out (or was stopped): shuffle and repeat come back.
            if state_changed && last_state.is_some() && view.status.state == PlayState::Stopped {
                crate::player::dj_stopped(&h, &st);
            }
            last_state = Some(view.status.state);
            // Not on the first pass: last run's queue may not be back yet.
            if !first && (queue_changed || state_changed || (view.status.state == PlayState::Playing && saved_at.elapsed() >= Duration::from_secs(15))) {
                save_queue(&h, &st);
                saved_at = std::time::Instant::now();
            }
            first = false;

            // A play counts once half the song (or 4 minutes) has been heard,
            // even while the window is unfocused or minimized.
            if view.status.item_id != heard.0 {
                heard = (view.status.item_id, view.rel.clone(), false);
            }
            let dur = view.status.duration_ms.unwrap_or(0);
            if !heard.2 && dur > 0 && view.status.position_ms >= (dur / 2).min(240_000) {
                heard.2 = true;
                if let Some(rel) = &heard.1 {
                    if let Ok(db) = library_db(&h) {
                        let _ = db.record_play(rel, crate::now_secs());
                    }
                }
            }

            #[cfg(not(target_os = "android"))]
            if let Some(ctrl) = controls.as_mut() {
                #[cfg(target_os = "ios")]
                objc2::rc::autoreleasepool(|_| os_sync.update(&h, &st, ctrl, &view));
                #[cfg(not(target_os = "ios"))]
                os_sync.update(&h, &st, ctrl, &view);
            }

            let timeout = if view.status.state == PlayState::Playing {
                Some(Duration::from_millis(250))
            } else {
                None
            };
            seen_seq = st.player().wait_change(seen_seq, timeout);
        }
    });
}

#[cfg(not(target_os = "android"))]
fn attach_os_controls(app: &AppHandle) -> Option<MediaControls> {
    #[cfg(windows)]
    let hwnd = app.get_webview_window("main").and_then(|w| {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match w.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut std::ffi::c_void),
            _ => None,
        }
    });
    #[cfg(not(windows))]
    let hwnd = None;

    #[cfg(windows)]
    if hwnd.is_none() {
        return None;
    }

    let config = PlatformConfig { dbus_name: "esync", display_name: "eSync", hwnd };
    let mut controls = MediaControls::new(config).ok()?;
    let h = app.clone();
    controls
        .attach(move |event| handle_os_event(&h, event))
        .ok()?;
    Some(controls)
}

#[cfg(not(target_os = "android"))]
fn handle_os_event(app: &AppHandle, event: MediaControlEvent) {
    let st = app.state::<PlayerState>();
    match event {
        MediaControlEvent::Play => st.player().send(Cmd::Play),
        MediaControlEvent::Pause => st.player().send(Cmd::Pause),
        MediaControlEvent::Toggle => st.player().send(Cmd::Toggle),
        MediaControlEvent::Next => {
            crate::dj::note_next(app, &st);
            st.player().send(Cmd::Next);
        }
        MediaControlEvent::Previous => st.player().send(Cmd::Prev),
        MediaControlEvent::Stop => st.player().send(Cmd::Stop),
        MediaControlEvent::SetPosition(MediaPosition(d)) => {
            st.player().send(Cmd::Seek(d.as_millis() as u64));
        }
        MediaControlEvent::Seek(dir) => {
            let cur = st.player().status().position_ms;
            let next = match dir {
                SeekDirection::Forward => cur.saturating_add(10_000),
                SeekDirection::Backward => cur.saturating_sub(10_000),
            };
            st.player().send(Cmd::Seek(next));
        }
        MediaControlEvent::SeekBy(dir, d) => {
            let cur = st.player().status().position_ms;
            let step = d.as_millis() as u64;
            let next = match dir {
                SeekDirection::Forward => cur.saturating_add(step),
                SeekDirection::Backward => cur.saturating_sub(step),
            };
            st.player().send(Cmd::Seek(next));
        }
        MediaControlEvent::SetVolume(v) => {
            let mut s = st.player().settings();
            s.volume = (v as f32).clamp(0.0, 1.0);
            let _ = apply_player_settings(app, &st, s);
        }
        MediaControlEvent::SetShuffle(shuffle) => {
            let mut s = st.player().settings();
            s.shuffle = shuffle;
            let _ = apply_player_settings(app, &st, s);
        }
        MediaControlEvent::Raise => {
            if let Some(w) = app.get_webview_window("main") {
                #[cfg(desktop)]
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }
        MediaControlEvent::Quit
            if !app.state::<crate::AppState>().running.load(Ordering::SeqCst) => {
                app.exit(0);
            }
        _ => {}
    }
}

#[cfg(not(target_os = "android"))]
type MetaKey = (String, String, String, Option<u64>, Option<String>);

#[cfg(not(target_os = "android"))]
#[derive(Default)]
struct OsSync {
    meta_key: Option<MetaKey>,
    art_source: Option<String>,
    cover_url: Option<String>,
    /// Turns true once the cover has been fetched from the cloud.
    #[cfg(target_os = "ios")]
    cover_here: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    state: Option<PlayState>,
    item_id: Option<u64>,
    pos_ms: u64,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    shuffle: Option<bool>,
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
    volume: Option<u32>,
}

#[cfg(not(target_os = "android"))]
impl OsSync {
    fn update(
        &mut self,
        app: &AppHandle,
        st: &PlayerState,
        controls: &mut MediaControls,
        view: &crate::player::StatusView,
    ) {
        let s = &view.status;
        if let Some(path) = s.path.as_deref() {
            let (title, artist, album, track_dur) = match &view.podcast {
                Some(p) => (p.title.clone(), p.show.clone(), "Podcasts".to_string(), None),
                None => lookup_meta(st, view.rel.as_deref(), path),
            };
            let duration_ms = s.duration_ms.or(track_dur);
            let art_key = view
                .rel
                .as_deref()
                .map(|r| r.rsplit_once('/').map_or(r, |(d, _)| d).to_string())
                .or_else(|| Some(path.to_string()));
            if art_key != self.art_source {
                self.art_source = art_key;
                self.cover_url = write_cover_file(app, view.rel.as_deref(), path).map(|p| cover_file_url(&p));
                #[cfg(target_os = "ios")]
                {
                    self.cover_here = view.rel.clone().filter(|_| self.cover_url.is_none()).map(|rel| fetch_cover(app, rel));
                }
            }
            #[cfg(target_os = "ios")]
            if self.cover_here.take_if(|h| h.load(Ordering::SeqCst)).is_some() {
                self.cover_url = write_cover_file(app, view.rel.as_deref(), path).map(|p| cover_file_url(&p));
            }
            let key = (title.clone(), artist.clone(), album.clone(), duration_ms, self.cover_url.clone());
            if self.meta_key.as_ref() != Some(&key) {
                let _ = controls.set_metadata(MediaMetadata {
                    title: Some(&title),
                    artist: (cfg!(windows) || !artist.is_empty()).then_some(artist.as_str()),
                    album: (cfg!(windows) || !album.is_empty()).then_some(album.as_str()),
                    duration: duration_ms.filter(|&d| d > 0).map(Duration::from_millis),
                    cover_url: self.cover_url.as_deref(),
                });
                self.meta_key = Some(key);
                // On Apple systems that forgot the position: say it again below.
                #[cfg(any(target_os = "macos", target_os = "ios"))]
                {
                    self.state = None;
                }
            }
        } else if self.meta_key.take().is_some() {
            self.art_source = None;
            self.cover_url = None;
            let empty = if cfg!(windows) {
                MediaMetadata { title: Some(""), artist: Some(""), album: Some(""), ..Default::default() }
            } else {
                MediaMetadata::default()
            };
            let _ = controls.set_metadata(empty);
        }

        let pos = s.position_ms;
        let jumped = match s.state {
            PlayState::Playing => pos > self.pos_ms.saturating_add(1500) || pos.saturating_add(500) < self.pos_ms,
            PlayState::Paused => pos != self.pos_ms,
            PlayState::Stopped => false,
        };
        if self.state != Some(s.state) || self.item_id != s.item_id || jumped {
            let progress = Some(MediaPosition(Duration::from_millis(pos)));
            let pb = match s.state {
                PlayState::Playing => MediaPlayback::Playing { progress },
                PlayState::Paused => MediaPlayback::Paused { progress },
                PlayState::Stopped => MediaPlayback::Stopped,
            };
            let _ = controls.set_playback(pb);
            #[cfg(target_os = "ios")]
            crate::ios::set_playback_rate(s.state == PlayState::Playing);
            self.state = Some(s.state);
            self.item_id = s.item_id;
        }
        self.pos_ms = pos;

        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if self.shuffle != Some(s.settings.shuffle) {
            self.shuffle = Some(s.settings.shuffle);
            let _ = controls.set_shuffle(Some(s.settings.shuffle));
        }

        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        {
            let v = (s.settings.volume.clamp(0.0, 1.0) * 1000.0) as u32;
            if self.volume != Some(v) {
                self.volume = Some(v);
                let _ = controls.set_volume(s.settings.volume.clamp(0.0, 1.0) as f64);
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
fn lookup_meta(st: &PlayerState, rel: Option<&str>, path: &str) -> (String, String, String, Option<u64>) {
    if let Some(rel) = rel {
        let low = rel.to_lowercase();
        let tracks = st.tracks.lock().unwrap();
        if let Some(t) = tracks.iter().find(|t| t.rel.to_lowercase() == low) {
            let dur = (t.duration_ms > 0).then_some(t.duration_ms);
            return (t.title.clone(), t.artist.clone(), t.album.clone(), dur);
        }
    }
    let title = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    (title, String::new(), String::new(), None)
}

#[cfg(not(target_os = "android"))]
fn write_cover_file(app: &AppHandle, rel: Option<&str>, path: &str) -> Option<PathBuf> {
    let audio_path = match rel {
        Some(r) => abs(&library_root(app).ok()?, r),
        None => PathBuf::from(path),
    };
    let dir = audio_path.parent()?;
    let src = art::find_source(dir, std::slice::from_ref(&audio_path))?;
    let jpeg = art::render(&src, ArtOptions { max_size: 512, ..Default::default() }).ok()?;
    let cache_dir = crate::dirs::cache(app).or_else(|_| crate::dirs::data(app)).ok()?;
    std::fs::create_dir_all(&cache_dir).ok()?;
    let out = cache_dir.join("now-playing.jpg");
    std::fs::write(&out, jpeg).ok()?;
    Some(out)
}

/// A streamed song's cover isn't on the phone yet: bring it down without
/// holding up the player's news, then have the lock screen look again.
#[cfg(target_os = "ios")]
fn fetch_cover(app: &AppHandle, rel: String) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let here = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (app, done) = (app.clone(), here.clone());
    std::thread::spawn(move || {
        crate::drive::ensure_art(&app, &rel);
        done.store(true, Ordering::SeqCst);
        app.state::<PlayerState>().player().poke();
    });
    here
}

#[cfg(not(target_os = "android"))]
fn cover_file_url(path: &Path) -> String {
    #[cfg(windows)]
    {
        // Souvlaki on Windows strips "file://" and passes the rest to StorageFile::GetFileFromPathAsync.
        format!("file://{}", path.display())
    }
    #[cfg(not(windows))]
    {
        let mut out = String::from("file://");
        for b in path.to_string_lossy().as_bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }
}

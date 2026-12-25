//! The visualizer on a Roku TV.
//!
//! A hidden-away window (`index.html#tv`) draws the visualizer at 1080p a
//! few seconds ahead of the music and encodes it to H.264 (WebCodecs, on the
//! GPU). The chunks come here, ffmpeg cuts them into a live HLS stream, and
//! a small web server hands that to our Roku channel. The TV's remote talks
//! back through `/control`.
//!
//! Several TVs can watch the same stream (one per room). With "Sound on the
//! TVs" the stream carries the music too (see `tv_audio`), and each TV is
//! held back just enough that every room plays the same beat as this PC.

use crate::{err, CmdResult};
use rbsync_core::roku::{self, RokuDevice};
use rbsync_player::engine::Cmd;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

/// Browser flags shared by every window: keep drawing when covered or in
/// the background (WebView2 needs the same flags on all its windows).
#[cfg(desktop)]
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows";

const PORTS: std::ops::Range<u16> = 47810..47820;

/// Credential Manager name for the TV's developer password.
const PASSWORD_KEY: &str = "roku-developer-password";

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
struct TvEntry {
    ip: String,
    name: String,
    /// "Send to TV" includes this one.
    on: bool,
    /// Version of our app last installed on it (see [`CHANNEL_VERSION`]).
    channel: u32,
    /// Fine adjustment for this TV, in ms, added to its measured lag
    /// (positive = its sound reaches the room later than measured).
    /// Measured once with a microphone that hears the TV and the PC.
    trim_ms: i32,
}

/// Bumped when the TV app changes in a way the PC relies on: "Send to TV"
/// reinstalls it on TVs that have an older one. 2: sound, pause, hold.
const CHANNEL_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct TvSettings {
    /// The TVs (one per room). Older versions had a single `ip`/`name`,
    /// moved in here by [`load`].
    tvs: Vec<TvEntry>,
    #[serde(skip_serializing_if = "String::is_empty")]
    ip: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    name: String,
    /// The stream carries the music as well as the picture.
    sound: bool,
    /// Developer-mode password. Older versions kept it here in plain text;
    /// it now lives in Windows Credential Manager and this is always empty
    /// once [`load`] has moved it.
    #[serde(skip_serializing_if = "String::is_empty")]
    password: String,
    /// Secret part of the stream server's URLs, so only our Roku channel
    /// (which is given the full URL) can fetch the stream or press buttons.
    token: String,
    /// How far behind the TV shows the picture (ms); we draw this far ahead.
    delay_ms: u32,
    /// Bumped each install so the TV sees a new version.
    build: u32,
    /// Stream segment length and how many the playlist lists. Shorter and
    /// fewer = less lag on the TV, but less slack for network hiccups.
    segment_ms: u32,
    list_size: u32,
    /// Match the lead to the TV's measured lag on its own.
    auto_delay: bool,
}

#[derive(Serialize)]
pub struct StreamParams {
    delay_ms: u32,
    /// Frames between keyframes (one per segment).
    gop: u32,
}

impl Default for TvSettings {
    fn default() -> Self {
        Self {
            tvs: Vec::new(),
            ip: String::new(),
            name: String::new(),
            sound: true,
            password: String::new(),
            token: String::new(),
            delay_ms: 4000,
            build: 0,
            segment_ms: 1000,
            list_size: 6,
            auto_delay: true,
        }
    }
}

#[derive(Serialize)]
pub struct TvView {
    ip: String,
    name: String,
    on: bool,
    has_password: bool,
}

#[derive(Serialize)]
pub struct TvSettingsView {
    tvs: Vec<TvView>,
    sound: bool,
    delay_ms: u32,
}

fn settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("tv.json"))
}

fn load(app: &AppHandle) -> TvSettings {
    let mut s: TvSettings = settings_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mut changed = false;
    // One TV from an older version: it becomes the first in the list.
    if !s.ip.is_empty() {
        if !s.tvs.iter().any(|t| t.ip == s.ip) {
            s.tvs.insert(0, TvEntry { ip: std::mem::take(&mut s.ip), name: std::mem::take(&mut s.name), on: true, channel: 1, ..Default::default() });
        }
        s.ip.clear();
        s.name.clear();
        changed = true;
    }
    // Move a password saved by an older version into Credential Manager.
    if !s.password.is_empty() && crate::secret::set(PASSWORD_KEY, &s.password).is_ok() {
        s.password.clear();
        changed = true;
    }
    if s.token.is_empty() {
        s.token = new_token();
        changed = true;
    }
    if changed {
        let _ = save(app, &s);
    }
    s
}

/// The developer password of the TV at `ip`; TVs without their own use the
/// first one saved (most people pick the same password for each).
fn password(s: &TvSettings, ip: &str) -> String {
    crate::secret::get(&format!("{PASSWORD_KEY}-{ip}"))
        .or_else(|| crate::secret::get(PASSWORD_KEY))
        .unwrap_or_else(|| s.password.clone())
}

fn on_tvs(s: &TvSettings) -> Vec<TvEntry> {
    s.tvs.iter().filter(|t| t.on && !t.ip.is_empty()).cloned().collect()
}

/// 128 random bits as hex, from the OS-seeded hasher keys.
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(i);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            format!("{:016x}", h.finish())
        })
        .collect()
}

fn save(app: &AppHandle, s: &TvSettings) -> CmdResult<()> {
    let p = settings_path(app)?;
    std::fs::create_dir_all(p.parent().expect("has parent")).map_err(err)?;
    std::fs::write(p, serde_json::to_string_pretty(s).map_err(err)?).map_err(err)
}

struct Encoder {
    child: Child,
    tx: SyncSender<Vec<u8>>,
    _audio: Option<crate::tv_audio::Pump>,
}

/// Send a message to the eSync app on every TV the stream went to.
pub(crate) fn tell_tvs(app: &AppHandle, fields: &[(&str, &str)]) {
    let ips = app.state::<TvState>().live.lock().unwrap().clone();
    let fields: Vec<(String, String)> = fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    for ip in ips {
        let f = fields.clone();
        std::thread::spawn(move || {
            let f: Vec<(&str, &str)> = f.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            if let Err(e) = roku::input(&ip, &f) {
                eprintln!("[tv] {ip}: {e}");
            }
        });
    }
}

#[derive(Default)]
pub struct TvState {
    /// The server's address and port, once started.
    server: Mutex<Option<(std::net::IpAddr, u16)>>,
    encoder: Mutex<Option<Encoder>>,
    /// Last lines ffmpeg wrote (for error reports).
    log: Arc<Mutex<Vec<String>>>,
    status: Mutex<TvStatus>,
    chunks: std::sync::atomic::AtomicU64,
    /// Wall-clock time (unix ms) the first streamed frame was drawn.
    pub(crate) t0_ms: Mutex<Option<f64>>,
    /// Segment number -> when the TV first asked for it (unix ms).
    seg_requests: Mutex<Vec<(u64, f64)>>,
    /// Segment length of the running stream (ms).
    seg_ms: std::sync::atomic::AtomicU64,
    /// Bumped per Send to TV so an older lag-measuring thread stops.
    measure_run: std::sync::atomic::AtomicU64,
    /// How far ahead the picture (and sound) is drawn, ms.
    pub(crate) lead_ms: std::sync::atomic::AtomicU32,
    /// The TVs the stream was sent to.
    live: Mutex<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TvStatus {
    /// The TV window is drawing and streaming.
    pub active: bool,
    pub message: Option<String>,
    pub error: Option<String>,
}

fn hls_dir() -> PathBuf {
    std::env::temp_dir().join("rbsync-tv")
}

fn set_status(app: &AppHandle, f: impl FnOnce(&mut TvStatus)) {
    let st = app.state::<TvState>();
    let mut s = st.status.lock().unwrap();
    f(&mut s);
    let _ = app.emit("tv-status", s.clone());
}

/// Start the little web server the TV talks to, listening only on this
/// PC's address on the TV's network (not every network the PC is on).
fn ensure_server(app: &AppHandle, addr: std::net::IpAddr) -> CmdResult<u16> {
    let st = app.state::<TvState>();
    let mut cur = st.server.lock().unwrap();
    if let Some((a, p)) = *cur {
        if a == addr {
            return Ok(p);
        }
    }
    let token = load(app).token;
    let mut last = String::new();
    for p in PORTS {
        match tiny_http::Server::http((addr, p)) {
            Ok(server) => {
                let app = app.clone();
                let token = token.clone();
                std::thread::Builder::new()
                    .name("tv-http".into())
                    .spawn(move || serve(app, server, token))
                    .map_err(err)?;
                *cur = Some((addr, p));
                return Ok(p);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("Couldn't start the TV stream server: {last}"))
}

fn serve(app: AppHandle, server: tiny_http::Server, token: String) {
    let prefix = format!("/t/{token}");
    for req in server.incoming_requests() {
        let app = app.clone();
        let prefix = prefix.clone();
        // Segments are small; a thread each keeps a slow TV from blocking control.
        std::thread::spawn(move || handle(&app, req, &prefix));
    }
}

/// The request path without the token prefix, or None if the token is wrong.
fn strip_token<'a>(url: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = url.strip_prefix(prefix)?;
    (rest.is_empty() || rest.starts_with('/') || rest.starts_with('?')).then_some(rest)
}

fn header(k: &str, v: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("valid header")
}

fn handle(app: &AppHandle, req: tiny_http::Request, prefix: &str) {
    use tiny_http::Response;
    let full = req.url().to_string();
    let url = match strip_token(&full, prefix) {
        Some(rest) if req.remote_addr().is_some_and(|a| roku::is_private(&a.ip())) => rest.to_string(),
        _ => {
            let _ = req.respond(Response::from_string("forbidden").with_status_code(403));
            return;
        }
    };
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    if let Some(name) = path.strip_prefix("/tv/") {
        let ok_name = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
            && !name.contains("..");
        let ctype = if name.ends_with(".m3u8") {
            "application/vnd.apple.mpegurl"
        } else if name.ends_with(".ts") {
            "video/mp2t"
        } else {
            ""
        };
        if ok_name && name.starts_with("seg") && name.ends_with(".ts") {
            if let Ok(n) = name[3..name.len() - 3].parse::<u64>() {
                let st = app.state::<TvState>();
                let mut r = st.seg_requests.lock().unwrap();
                if !r.iter().any(|(k, _)| *k == n) {
                    r.push((n, now_ms()));
                    if r.len() <= 3 {
                        eprintln!("[tv] TV fetched segment {n}");
                    }
                }
            }
        }
        if ok_name && !ctype.is_empty() {
            // Just started: give ffmpeg a few seconds to write the playlist.
            let file = hls_dir().join(name);
            for _ in 0..30 {
                if file.exists() || !name.ends_with(".m3u8") {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            if let Ok(data) = std::fs::read(&file) {
                let _ = req.respond(
                    Response::from_data(data)
                        .with_header(header("Content-Type", ctype))
                        .with_header(header("Cache-Control", "no-cache")),
                );
                return;
            }
        }
        let _ = req.respond(Response::from_string("not found").with_status_code(404));
        return;
    }
    if path == "/control" {
        let action = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("a="))
            .unwrap_or("");
        remote(app, action);
        let _ = req.respond(Response::from_string("ok"));
        return;
    }
    if path == "/ping" {
        let _ = req.respond(Response::from_string("rockbox-sync"));
        return;
    }
    let _ = req.respond(Response::from_string("not found").with_status_code(404));
}

/// A button pressed on the TV remote.
fn remote(app: &AppHandle, action: &str) {
    let player = |c: Cmd| app.state::<crate::player::PlayerState>().player().send(c);
    match action {
        "next" | "prev" | "random" => {
            let _ = app.emit("vis-control", serde_json::json!({ "action": action }));
        }
        "lock" => {
            let _ = app.emit(
                "vis-control",
                serde_json::json!({ "action": "toggle-lock" }),
            );
        }
        "fav" => {
            let _ = app.emit("vis-control", serde_json::json!({ "action": "toggle-fav" }));
        }
        "toggle" => player(Cmd::Toggle),
        "track_next" => player(Cmd::Next),
        "track_prev" => player(Cmd::Prev),
        _ => {}
    }
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// The H.264 encoder to use: an NVIDIA card's, or the best one this ffmpeg has.
fn h264_encoder(ffmpeg: &std::path::Path) -> &'static str {
    let list = hidden(Command::new(ffmpeg).args(["-hide_banner", "-encoders"])).output();
    pick_h264(&list.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
}

/// This ffmpeg's major version (0 if it can't be told).
fn ffmpeg_major(ffmpeg: &std::path::Path) -> u32 {
    let out = hidden(Command::new(ffmpeg).args(["-hide_banner", "-version"])).output();
    parse_major(&out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
}

fn parse_major(version: &str) -> u32 {
    // "ffmpeg version 9.1-full_build-www.gyan.dev ..." / "ffmpeg version n7.0.2 ..."
    let v = version.split_whitespace().nth(2).unwrap_or("");
    let digits: String = v.trim_start_matches('n').chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

/// ffmpeg notes that are not errors (kept out of error messages).
fn harmless(line: &str) -> bool {
    line.contains("Guessed Channel Layout")
}

/// The last `n` real ffmpeg messages, for an error.
fn log_tail(log: &[String], n: usize) -> String {
    let real: Vec<&str> = log.iter().map(String::as_str).filter(|l| !harmless(l)).collect();
    real[real.len().saturating_sub(n)..].join(" / ")
}

fn pick_h264(encoders: &str) -> &'static str {
    // Fedora's own ffmpeg comes without x264; it has Cisco's encoder.
    ["h264_nvenc", "libx264", "libopenh264"].into_iter().find(|e| encoders.split_whitespace().any(|w| w == *e)).unwrap_or("libx264")
}

/// Start ffmpeg. `input`: "h264" (already encoded: just cut into segments)
/// or "webm" (MediaRecorder output: re-encode, on the GPU if possible).
fn start_encoder(app: &AppHandle, input: &str, fps: u32, seg_ms: u32, list_size: u32, sound: bool) -> CmdResult<()> {
    let st = app.state::<TvState>();
    stop_encoder(&st);
    // The music comes in over a local socket (a second pipe isn't portable).
    let audio = if sound { Some(crate::tv_audio::listen().map_err(err)?) } else { None };
    let audio_in: Vec<String> = match &audio {
        Some((_, port)) => [
            "-f", "s16le", "-ar", &crate::tv_audio::OUT_RATE.to_string(), "-ac", "2",
            "-i", &format!("tcp://127.0.0.1:{port}"),
        ]
        .map(String::from)
        .to_vec(),
        None => Vec::new(),
    };
    let audio_out: Vec<String> = if sound {
        ["-map", "0:v", "-map", "1:a", "-c:a", "aac", "-b:a", "256k", "-ar", "48000"].map(String::from).to_vec()
    } else {
        Vec::new()
    };
    let ffmpeg = rbsync_core::transcode::find_ffmpeg()
        .ok_or("ffmpeg is needed for the TV stream. Install it from the Settings page.")?;
    let dir = hls_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(err)?;
    let fps_s = fps.to_string();
    let mut args: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "warning",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    match input {
        "h264" => {
            args.extend(
                [
                    "-f",
                    "h264",
                    "-framerate",
                    &fps_s,
                ]
                .map(String::from),
            );
            // Raw H.264 carries no timestamps. ffmpeg 7 and later schedule
            // inputs by timestamp, so without them on the way in it stops
            // reading the music after a second and the stream stalls.
            // Number the frames as they arrive (input filters need 7+).
            if ffmpeg_major(&ffmpeg) >= 7 {
                args.extend(["-bsf:v".to_string(), format!("setts=ts=N/({fps}*TB)")]);
            }
            args.extend(["-i", "pipe:0"].map(String::from));
            args.extend(audio_in.iter().cloned());
            args.extend(audio_out.iter().cloned());
            args.extend(
                [
                    "-c:v",
                    "copy",
                    // Raw H.264 carries no timestamps: number the frames.
                    "-bsf:v",
                    &format!("setts=ts=N/({fps}*TB)"),
                ]
                .map(String::from),
            );
        }
        _ => {
            args.extend(["-f", "webm", "-i", "pipe:0"].map(String::from));
            args.extend(audio_in.iter().cloned());
            args.extend(audio_out.iter().cloned());
            args.extend(["-r", &fps_s, "-pix_fmt", "yuv420p"].map(String::from));
            let encoder = h264_encoder(&ffmpeg);
            if encoder == "h264_nvenc" {
                args.extend(
                    [
                        "-c:v",
                        "h264_nvenc",
                        "-preset",
                        "p4",
                        "-tune",
                        "ll",
                        "-rc",
                        "vbr",
                        "-b:v",
                        "16M",
                        "-maxrate",
                        "24M",
                        "-bufsize",
                        "16M",
                        "-bf",
                        "0",
                    ]
                    .map(String::from),
                );
            } else if encoder == "libopenh264" {
                args.extend(["-c:v", "libopenh264", "-b:v", "12M", "-maxrate", "16M"].map(String::from));
            } else {
                args.extend(
                    [
                        "-c:v",
                        "libx264",
                        "-preset",
                        "veryfast",
                        "-tune",
                        "zerolatency",
                        "-b:v",
                        "12M",
                        "-maxrate",
                        "16M",
                        "-bufsize",
                        "12M",
                    ]
                    .map(String::from),
                );
            }
            args.extend(
                [
                    "-g",
                    &(fps * seg_ms / 1000).max(1).to_string(),
                    "-force_key_frames",
                    &format!("expr:gte(t,n_forced*{})", seg_ms as f64 / 1000.0),
                ]
                .map(String::from),
            );
        }
    }
    let seg = dir.join("seg%05d.ts").display().to_string();
    let list = dir.join("live.m3u8").display().to_string();
    args.extend(
        [
            "-f",
            "hls",
            "-hls_time",
            &(seg_ms as f64 / 1000.0).to_string(),
            "-hls_list_size",
            &list_size.to_string(),
            "-hls_flags",
            "delete_segments+independent_segments+omit_endlist",
            // Keep old segments a little while: the TV may still ask.
            "-hls_delete_threshold",
            "6",
            "-hls_segment_filename",
            &seg,
            &list,
        ]
        .map(String::from),
    );
    let mut child = hidden(
        Command::new(&ffmpeg)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .spawn()
    .map_err(|e| format!("Couldn't start ffmpeg: {e}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let log = st.log.clone();
    log.lock().unwrap().clear();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stderr)
            .lines()
            .map_while(|l| l.ok())
        {
            eprintln!("[tv] ffmpeg: {line}");
            let mut l = log.lock().unwrap();
            l.push(line);
            let n = l.len();
            if n > 30 {
                l.drain(..n - 30);
            }
        }
    });
    // Writes happen off the UI thread; if ffmpeg falls far behind, drop.
    let (tx, rx) = sync_channel::<Vec<u8>>(240);
    let app2 = app.clone();
    std::thread::spawn(move || {
        while let Ok(buf) = rx.recv() {
            if stdin.write_all(&buf).is_err() {
                let st = app2.state::<TvState>();
                let tail = log_tail(&st.log.lock().unwrap(), 3);
                set_status(&app2, |s| {
                    s.error = Some(format!("The video encoder stopped. {tail}"))
                });
                break;
            }
        }
    });
    let pump = audio.map(|(l, _)| crate::tv_audio::start(app.clone(), l));
    *st.encoder.lock().unwrap() = Some(Encoder { child, tx, _audio: pump });
    Ok(())
}

fn stop_encoder(st: &TvState) {
    if let Some(mut e) = st.encoder.lock().unwrap().take() {
        drop(e.tx);
        let _ = e.child.kill();
        let _ = e.child.wait();
    }
}

fn server_url(app: &AppHandle, ip: &str) -> CmdResult<String> {
    let me = roku::local_ip_for(ip).ok_or("Can't find this PC's address on the TV's network.")?;
    let port = ensure_server(app, me.into())?;
    Ok(format!("http://{me}:{port}/t/{}", load(app).token))
}

fn delay_ms(app: &AppHandle) -> u32 {
    load(app).delay_ms
}

fn view(s: &TvSettings) -> TvSettingsView {
    TvSettingsView {
        tvs: s
            .tvs
            .iter()
            .map(|t| TvView { ip: t.ip.clone(), name: t.name.clone(), on: t.on, has_password: !password(s, &t.ip).is_empty() })
            .collect(),
        sound: s.sound,
        delay_ms: s.delay_ms,
    }
}

// ---- Commands ----

#[tauri::command]
pub fn tv_settings(app: AppHandle) -> TvSettingsView {
    view(&load(&app))
}

/// Change settings. With `ip`: add that TV (sending to it) or change it:
/// `name`, `on` (include it in "Send to TV"), `password`, `remove`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn tv_set_settings(
    app: AppHandle,
    ip: Option<String>,
    name: Option<String>,
    password: Option<String>,
    delay_ms: Option<u32>,
    on: Option<bool>,
    remove: Option<bool>,
    sound: Option<bool>,
) -> CmdResult<()> {
    let mut s = load(&app);
    let ip = ip.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    if let Some(ip) = &ip {
        if remove == Some(true) {
            s.tvs.retain(|t| &t.ip != ip);
        } else {
            if !s.tvs.iter().any(|t| &t.ip == ip) {
                s.tvs.push(TvEntry { ip: ip.clone(), name: String::new(), on: true, channel: 0, ..Default::default() });
            }
            let t = s.tvs.iter_mut().find(|t| &t.ip == ip).expect("just added");
            if let Some(v) = name {
                t.name = v;
            }
            if let Some(v) = on {
                t.on = v;
            }
        }
    }
    if let Some(v) = password {
        // The first password saved is every TV's fallback.
        if crate::secret::get(PASSWORD_KEY).is_none() || ip.is_none() {
            crate::secret::set(PASSWORD_KEY, &v)?;
        }
        if let Some(ip) = &ip {
            crate::secret::set(&format!("{PASSWORD_KEY}-{ip}"), &v)?;
        }
        s.password.clear();
    }
    if let Some(v) = sound {
        s.sound = v;
    }
    save(&app, &s)?;
    if let Some(v) = delay_ms {
        set_delay(&app, v);
    }
    Ok(())
}

/// Draw this far ahead for the TV (and save it as the starting guess).
fn set_delay(app: &AppHandle, ms: u32) {
    let mut s = load(app);
    s.delay_ms = ms.clamp(0, 12_000);
    let _ = save(app, &s);
    app.state::<TvState>().lead_ms.store(s.delay_ms, std::sync::atomic::Ordering::Relaxed);
    if app.state::<TvState>().status.lock().unwrap().active {
        app.state::<crate::player::PlayerState>().player().set_vis_lookahead(s.delay_ms + 1000);
    }
    let _ = app.emit("tv-delay", s.delay_ms);
}

#[tauri::command]
pub fn tv_status(st: State<'_, TvState>) -> TvStatus {
    st.status.lock().unwrap().clone()
}

#[tauri::command]
pub async fn tv_discover() -> Vec<RokuDevice> {
    tauri::async_runtime::spawn_blocking(|| roku::discover(std::time::Duration::from_millis(2500)))
        .await
        .unwrap_or_default()
}

/// Put the eSync app on a TV (developer mode): the one at `ip`, else every
/// TV that is ticked.
#[tauri::command]
pub async fn tv_install(app: AppHandle, ip: Option<String>) -> CmdResult<String> {
    let mut s = load(&app);
    let targets: Vec<TvEntry> = match ip {
        Some(ip) => s.tvs.iter().filter(|t| t.ip == ip).cloned().collect(),
        None => on_tvs(&s),
    };
    if targets.is_empty() {
        return Err("Pick your TV first.".into());
    }
    s.build += 1;
    save(&app, &s)?;
    let mut msgs = Vec::new();
    for t in &targets {
        let label = if t.name.is_empty() { t.ip.clone() } else { t.name.clone() };
        let pass = password(&s, &t.ip);
        if pass.is_empty() {
            msgs.push(format!("{label}: enter the TV's developer password first."));
            continue;
        }
        let server = server_url(&app, &t.ip)?;
        let zip = roku::channel_zip(&server, s.build).map_err(err)?;
        let ip = t.ip.clone();
        let r = tauri::async_runtime::spawn_blocking(move || roku::install(&ip, &pass, &zip)).await.map_err(err)?;
        if r.is_ok() {
            let mut cur = load(&app);
            if let Some(e) = cur.tvs.iter_mut().find(|e| e.ip == t.ip) {
                e.channel = CHANNEL_VERSION;
            }
            save(&app, &cur)?;
        }
        match r {
            Ok(m) if targets.len() == 1 => return Ok(m),
            Ok(m) => msgs.push(format!("{label}: {m}")),
            Err(e) if targets.len() == 1 => return Err(e.to_string()),
            Err(e) => msgs.push(format!("{label}: {e}")),
        }
    }
    Ok(msgs.join(" "))
}

/// Start drawing for the TVs, then wake each ticked TV and open the app.
#[tauri::command]
pub async fn tv_send(app: AppHandle) -> CmdResult<()> {
    let s = load(&app);
    let tvs = on_tvs(&s);
    if tvs.is_empty() {
        return Err("Pick your TV first.".into());
    }
    let server = server_url(&app, &tvs[0].ip)?;
    if app.get_webview_window("tv").is_none() {
        // Segments left from an earlier run would make the TV start on a
        // stream that's about to vanish (seconds of buffering, extra lag).
        let _ = std::fs::remove_dir_all(hls_dir());
        app.state::<TvState>().seg_requests.lock().unwrap().clear();
    }
    open_window(&app)?;
    let many = tvs.len() > 1;
    set_status(&app, |st| {
        st.message = Some(if many { "Waking the TVs...".into() } else { "Waking the TV...".into() });
        st.error = None;
    });
    // All at once: a TV that is slow to wake doesn't hold up the others.
    let jobs: Vec<_> = tvs
        .iter()
        .map(|t| {
            let (ip, srv) = (t.ip.clone(), server.clone());
            // An older app on the TV: wake it, then put the new one on below.
            let update = t.channel < CHANNEL_VERSION && !password(&s, &t.ip).is_empty();
            tauri::async_runtime::spawn_blocking(move || {
                if update {
                    let _ = roku::wake(&ip);
                    return Err(rbsync_core::Error::Other("isn't installed (older version)".into()));
                }
                roku::wake_and_launch(&ip, &srv)
            })
        })
        .collect();
    let mut ok = Vec::new();
    let mut errors = Vec::new();
    for (t, job) in tvs.iter().zip(jobs) {
        let label = if t.name.is_empty() { t.ip.clone() } else { t.name.clone() };
        let r = job.await.map_err(err)?;
        match r {
            Ok(()) => ok.push(t.ip.clone()),
            Err(e) if e.to_string().contains("isn't installed") && !password(&s, &t.ip).is_empty() => {
                set_status(&app, |st| st.message = Some(format!("Installing the app on {label}...")));
                // Installing opens it too.
                match tv_install(app.clone(), Some(t.ip.clone())).await {
                    Ok(_) => ok.push(t.ip.clone()),
                    Err(e) => errors.push(if many { format!("{label}: {e}") } else { e }),
                }
            }
            Err(e) => errors.push(if many { format!("{label}: {e}") } else { e.to_string() }),
        }
    }
    *app.state::<TvState>().live.lock().unwrap() = ok.clone();
    if ok.is_empty() {
        let msg = errors.join(" ");
        set_status(&app, |st| st.error = Some(msg.clone()));
        return Err(msg);
    }
    let names: Vec<String> = tvs.iter().filter(|t| ok.contains(&t.ip)).map(|t| if t.name.is_empty() { t.ip.clone() } else { t.name.clone() }).collect();
    set_status(&app, |st| {
        st.message = Some(if many { format!("On {}", names.join(", ")) } else { "On the TV".into() });
        st.error = (!errors.is_empty()).then(|| errors.join(" "));
    });
    let app2 = app.clone();
    let run = app.state::<TvState>().measure_run.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    std::thread::spawn(move || measure_lag(&app2, &ok, run));
    Ok(())
}

#[tauri::command]
pub fn tv_stop(app: AppHandle) -> CmdResult<()> {
    if let Some(w) = app.get_webview_window("tv") {
        w.close().map_err(err)?;
    }
    stopped(&app);
    Ok(())
}

/// The TV window went away (closed or stopped).
pub fn stopped(app: &AppHandle) {
    stop_encoder(&app.state::<TvState>());
    app.state::<TvState>().live.lock().unwrap().clear();
    app.state::<crate::player::PlayerState>()
        .player()
        .set_vis_lookahead(0);
    set_status(app, |s| {
        s.active = false;
        s.message = None;
    });
}

/// From the TV window: its encoder is ready. `input` is "h264" or "webm".
#[tauri::command]
pub fn tv_stream_start(app: AppHandle, input: String, fps: u32) -> CmdResult<StreamParams> {
    let fps = fps.clamp(24, 60);
    let s = load(&app);
    let seg_ms = s.segment_ms.clamp(1000, 4000); // the TV never starts on shorter ones
    let list_size = s.list_size.clamp(2, 10);
    eprintln!("[tv] stream start: {input} at {fps} fps, {seg_ms} ms segments, list of {list_size}");
    {
        let st = app.state::<TvState>();
        st.chunks.store(0, std::sync::atomic::Ordering::Relaxed);
        *st.t0_ms.lock().unwrap() = None;
        st.seg_requests.lock().unwrap().clear();
        st.seg_ms.store(seg_ms as u64, std::sync::atomic::Ordering::Relaxed);
    }
    let delay = delay_ms(&app);
    app.state::<TvState>().lead_ms.store(delay, std::sync::atomic::Ordering::Relaxed);
    start_encoder(&app, &input, fps, seg_ms, list_size, s.sound)?;
    app.state::<crate::player::PlayerState>()
        .player()
        .set_vis_lookahead(delay + 1000);
    set_status(&app, |s| {
        s.active = true;
        s.error = None;
    });
    // The TV can only play once the first segments exist: check they do.
    let started = std::time::SystemTime::now();
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(8));
        let st = app2.state::<TvState>();
        if !st.status.lock().unwrap().active {
            return;
        }
        let fresh = std::fs::metadata(hls_dir().join("live.m3u8")).and_then(|m| m.modified()).is_ok_and(|t| t >= started);
        if !fresh {
            let tail = log_tail(&st.log.lock().unwrap(), 2);
            eprintln!("[tv] no stream after 8 s");
            set_status(&app2, |s| s.error = Some(format!("The TV stream didn't start. {tail}")));
        } else {
            eprintln!("[tv] stream is being written");
        }
    });
    Ok(StreamParams { delay_ms: delay, gop: (fps * seg_ms / 1000).max(1) })
}

/// From the TV window: a piece of encoded video.
#[tauri::command]
pub fn tv_chunk(st: State<'_, TvState>, request: tauri::ipc::Request<'_>) -> CmdResult<()> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("expected bytes".into());
    };
    let enc = st.encoder.lock().unwrap();
    let Some(e) = enc.as_ref() else { return Ok(()) };
    if st.chunks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
        eprintln!("[tv] first video from the TV window ({} bytes)", data.len());
    }
    // Full queue: ffmpeg is stuck; dropping is better than freezing the UI.
    let _ = e.tx.try_send(data.clone());
    Ok(())
}

/// From the TV window: something failed there.
#[tauri::command]
pub fn tv_error(app: AppHandle, message: String) {
    eprintln!("[tv] error: {message}");
    set_status(&app, |s| s.error = Some(message));
}

#[cfg(mobile)]
fn open_window(_app: &AppHandle) -> CmdResult<()> {
    Err("Sending to the TV needs a computer.".into())
}

#[cfg(desktop)]
fn open_window(app: &AppHandle) -> CmdResult<()> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    if app.get_webview_window("tv").is_some() {
        return Ok(());
    }
    // Park it just off the edge of the desktop: it must stay "visible" to
    // keep drawing, but nobody needs to see it.
    let main = app.get_webview_window("main").ok_or("no main window")?;
    let monitors = main.available_monitors().map_err(err)?;
    let left = monitors.iter().map(|m| m.position().x).min().unwrap_or(0);
    let top = monitors.iter().map(|m| m.position().y).min().unwrap_or(0);
    let w = WebviewWindowBuilder::new(app, "tv", WebviewUrl::App("index.html#tv".into()))
        .title("eSync TV")
        .inner_size(320.0, 180.0)
        .decorations(false)
        .skip_taskbar(true)
        .focused(false)
        .resizable(false)
        .additional_browser_args(BROWSER_ARGS)
        .visible(false)
        .build()
        .map_err(err)?;
    w.set_position(tauri::PhysicalPosition::new(left - 2000, top - 2000))
        .map_err(err)?;
    w.show().map_err(err)?;
    Ok(())
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// From the TV window: the first streamed frame was drawn at `t0` (unix ms).
#[tauri::command]
pub fn tv_clock(st: State<'_, TvState>, t0: f64) {
    // The page's clock (performance.timeOrigin + now) can drift far from
    // the system clock, e.g. after the PC sleeps: the music then waited
    // that long to start and the stream never began. Use our own clock,
    // read as the message arrives (a few ms after the frame was drawn),
    // unless the page's time is plausibly close to it.
    let here = now_ms();
    let page = t0;
    let t0 = if (here - page).abs() < 1000.0 { page } else { here };
    eprintln!("[tv] first frame drawn at {t0:.0} (page said {page:.0})");
    *st.t0_ms.lock().unwrap() = Some(t0);
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[v.len() / 2])
}

/// The TV puts a frame on screen about this long after it reports having
/// reached it (decoding and the panel), measured with a camera.
const DISPLAY_MS: f64 = 430.0;

/// How far behind the PC the TV is showing the picture right now: from where
/// the TV says it is in the stream and when the PC drew that frame.
/// Where in our stream the TV is, in ms from stream time 0. The TV's own
/// position counts from where it joined the live stream; the segment it
/// is playing (sequence number, and where in its playback that began)
/// tells us where that was.
fn stream_time(pos: u64, segment: Option<(u64, u64)>, seg_ms: f64) -> f64 {
    let joined = match segment {
        Some((seq, at)) if seg_ms > 0.0 => (seq as f64 * seg_ms - at as f64).max(0.0),
        _ => 0.0,
    };
    joined + pos as f64
}

/// The last few lag readings of one TV.
#[derive(Default)]
struct LagHistory(std::collections::VecDeque<f64>);

impl LagHistory {
    /// Add a reading; returns the average to follow. A reading far from
    /// the rest means the TV really moved (it rejoined): start over there.
    fn add(&mut self, lag: f64) -> f64 {
        let mean = |v: &std::collections::VecDeque<f64>| v.iter().sum::<f64>() / v.len() as f64;
        if !self.0.is_empty() && (lag - mean(&self.0)).abs() > 400.0 {
            self.0.clear();
        }
        self.0.push_back(lag);
        if self.0.len() > 5 {
            self.0.pop_front();
        }
        mean(&self.0)
    }
}

/// How far the delay moves per check while following a TV. The music
/// glides to a new delay at up to 2 ms a second (too little to hear), so
/// a step this size is done before the next check.
const STEP_MS: f64 = 40.0;

/// The next delay on the way from `cur` to `want`: small steps the music
/// can glide through, unless it is far off (a TV rejoined), then all at
/// once. None when close enough already.
fn step_toward(cur: f64, want: f64) -> Option<f64> {
    let d = want - cur;
    if d.abs() <= STEP_MS {
        None
    } else if d.abs() > 400.0 {
        Some(want)
    } else {
        Some(cur + d.signum() * STEP_MS)
    }
}

fn sample_lag(st: &TvState, ip: &str, n: usize) -> Option<f64> {
    let t0 = (*st.t0_ms.lock().unwrap())?;
    let mut lags = Vec::new();
    for _ in 0..n {
        let a = now_ms();
        let m = roku::media_player(ip);
        let b = now_ms();
        if let Ok(roku::MediaPlayer { state, position_ms: Some(pos), segment }) = m {
            if state == "play" {
                let seg_ms = st.seg_ms.load(std::sync::atomic::Ordering::Relaxed) as f64;
                lags.push((a + b) / 2.0 - (t0 + stream_time(pos, segment, seg_ms)) + DISPLAY_MS);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    // The TV reports position in coarse steps: need a fair number of samples.
    if lags.len() < n / 2 {
        return None;
    }
    median(lags)
}

/// What to do once each TV's lag is known: the lead to draw with (the
/// slowest TV's lag) and how long to hold back each faster TV so every room
/// is in step. TVs within `slack` ms of the slowest are left alone.
fn plan_sync(lags: &[(String, f64)], slack: f64) -> (f64, Vec<(String, u32)>) {
    let target = lags.iter().map(|(_, l)| *l).fold(0.0f64, f64::max).clamp(0.0, 12_000.0);
    let holds = lags
        .iter()
        .filter(|(_, l)| target - l > slack)
        .map(|(ip, l)| (ip.clone(), (target - l).round() as u32))
        .collect();
    (target, holds)
}

/// Keep the drawing lead matched to the TVs' actual lag: measure once they
/// play, then re-check every 20 s (a rebuffer adds seconds). With several
/// TVs, the lead follows the slowest and the others are held back to match.
fn measure_lag(app: &AppHandle, ips: &[String], run: u64) {
    let st = app.state::<TvState>();
    let current = || st.measure_run.load(std::sync::atomic::Ordering::Relaxed) == run && st.status.lock().unwrap().active;
    let start = std::time::Instant::now();
    // Wait for a TV to start playing this stream (it has fetched one of
    // the new segments).
    loop {
        if start.elapsed() > std::time::Duration::from_secs(60) {
            eprintln!("[tv] lag: no TV started playing");
            return;
        }
        let fetched = !st.seg_requests.lock().unwrap().is_empty() && st.t0_ms.lock().unwrap().is_some();
        if fetched && ips.iter().any(|ip| roku::media_player(ip).is_ok_and(|m| m.state == "play" && m.position_ms.is_some())) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    // Give the slower TVs a moment to catch up.
    std::thread::sleep(std::time::Duration::from_secs(if ips.len() > 1 { 5 } else { 3 }));
    let mut applied: Option<f64> = None;
    // A TV whose hold didn't stick (it jumped back to live) twice is left be.
    let mut failed_holds: std::collections::HashMap<String, u32> = Default::default();
    let mut held: Vec<(String, f64)> = Vec::new();
    let mut history: std::collections::HashMap<String, LagHistory> = Default::default();
    while current() {
        let n = if applied.is_none() { 24 } else { 12 };
        // Each TV at the same time.
        let trims = load(app).tvs;
        let trim = |ip: &str| trims.iter().find(|t| t.ip == ip).map_or(0.0, |t| t.trim_ms as f64);
        let raw: Vec<(String, f64)> = std::thread::scope(|sc| {
            let hs: Vec<_> = ips.iter().map(|ip| (ip.clone(), sc.spawn(|| sample_lag(&st, ip, n)))).collect();
            hs.into_iter().filter_map(|(ip, h)| h.join().ok().flatten().map(|l| { let t = trim(&ip); (ip, l + t) })).collect()
        });
        // Each reading is rough (the TV reports its place in half-second
        // steps): follow the average of the last few, per TV.
        let lags: Vec<(String, f64)> = raw
            .iter()
            .map(|(ip, l)| {
                eprintln!("[tv] lag reading {l:.0} ms on {ip}");
                (ip.clone(), history.entry(ip.clone()).or_default().add(*l))
            })
            .collect();
        if !lags.is_empty() {
            for (ip, lag) in &lags {
                eprintln!("[tv] measured lag {lag:.0} ms on {ip}");
                // Did the last hold make it later? If not, it won't.
                if let Some((_, before)) = held.iter().find(|(h, _)| h == ip) {
                    if lag - before < 100.0 {
                        *failed_holds.entry(ip.clone()).or_default() += 1;
                    }
                }
            }
            held.clear();
            let usable: Vec<(String, f64)> = lags.iter().filter(|(ip, _)| failed_holds.get(ip).copied().unwrap_or(0) < 2).cloned().collect();
            let (delay, holds) = plan_sync(if usable.is_empty() { &lags } else { &usable }, 150.0);
            let next = match applied {
                None => Some(delay),
                Some(d) => step_toward(d, delay),
            };
            if let Some(delay) = next.filter(|_| current() && load(app).auto_delay) {
                set_delay(app, delay.round() as u32);
                let msg = if ips.len() > 1 {
                    format!("On {} TVs (lag {:.1} s, matched automatically)", lags.len(), delay / 1000.0)
                } else {
                    format!("On the TV (picture lag {:.1} s, matched automatically)", delay / 1000.0)
                };
                set_status(app, |s| s.message = Some(msg));
                applied = Some(delay);
            }
            for (ip, ms) in holds {
                if failed_holds.get(&ip).copied().unwrap_or(0) >= 2 || ms > 8000 {
                    continue;
                }
                eprintln!("[tv] holding {ip} back {ms} ms");
                let before = lags.iter().find(|(i, _)| *i == ip).map(|(_, l)| *l).unwrap_or(0.0);
                if roku::input(&ip, &[("a", "hold"), ("ms", &ms.to_string())]).is_ok() {
                    // Its lag changes on purpose: start its average afresh.
                    history.remove(&ip);
                    held.push((ip, before));
                }
            }
        }
        // Re-check sooner after a hold.
        let wait = if held.is_empty() { 20 } else { 6 };
        for _ in 0..wait {
            if !current() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_tv_in_small_steps() {
        assert_eq!(step_toward(8000.0, 8030.0), None);
        assert_eq!(step_toward(8000.0, 8200.0), Some(8040.0));
        assert_eq!(step_toward(8000.0, 7800.0), Some(7960.0));
        assert_eq!(step_toward(8000.0, 9000.0), Some(9000.0));
        let mut h = LagHistory::default();
        assert_eq!(h.add(8000.0), 8000.0);
        assert_eq!(h.add(8200.0), 8100.0);
        // A rejoin: start over.
        assert_eq!(h.add(9500.0), 9500.0);
    }

    #[test]
    fn the_tv_position_counts_from_where_it_joined() {
        // Measured on a Roku TV: joined at segment 79 of 1 s segments.
        assert_eq!(stream_time(117039, Some((196, 117009)), 1000.0), 78991.0 + 117039.0);
        assert_eq!(stream_time(5000, None, 1000.0), 5000.0);
    }

    #[test]
    fn reads_the_ffmpeg_version() {
        assert_eq!(parse_major("ffmpeg version 9.1-full_build-www.gyan.dev Copyright"), 9);
        assert_eq!(parse_major("ffmpeg version n7.0.2 Copyright"), 7);
        assert_eq!(parse_major("ffmpeg version 6.1.1-3ubuntu5 Copyright"), 6);
        assert_eq!(parse_major("garbage"), 0);
        let log = vec!["a".to_string(), "x Guessed Channel Layout: stereo".to_string(), "b".to_string()];
        assert_eq!(log_tail(&log, 2), "a / b");
    }

    #[test]
    fn picks_an_encoder_this_ffmpeg_has() {
        assert_eq!(pick_h264(" V....D libx264 x\n V....D h264_nvenc x\n"), "h264_nvenc");
        assert_eq!(pick_h264(" V....D libx264rgb x\n V....D libopenh264 x\n V....D libx264 x\n"), "libx264");
        assert_eq!(pick_h264(" V....D libopenh264 OpenH264\n"), "libopenh264");
    }

    #[test]
    fn requests_need_the_token() {
        let p = "/t/abc123";
        assert_eq!(strip_token("/t/abc123/tv/live.m3u8", p), Some("/tv/live.m3u8"));
        assert_eq!(strip_token("/t/abc123/control?a=next", p), Some("/control?a=next"));
        assert_eq!(strip_token("/tv/live.m3u8", p), None);
        assert_eq!(strip_token("/t/abc1234/tv/live.m3u8", p), None, "a longer token isn't a match");
        assert_eq!(strip_token("/t/wrong/control?a=next", p), None);
    }

    #[test]
    fn faster_tvs_are_held_back_to_the_slowest() {
        let lags = vec![("a".to_string(), 4200.0), ("b".to_string(), 3000.0), ("c".to_string(), 4100.0)];
        let (lead, holds) = plan_sync(&lags, 150.0);
        assert_eq!(lead, 4200.0);
        assert_eq!(holds, vec![("b".to_string(), 1200)]);
    }

    #[test]
    fn old_single_tv_settings_still_load() {
        let s: TvSettings = serde_json::from_str(r#"{"ip":"10.0.0.5","name":"Bedroom","delay_ms":3500}"#).unwrap();
        assert_eq!(s.ip, "10.0.0.5");
        assert!(s.tvs.is_empty() && s.sound);
        let s: TvSettings = serde_json::from_str(r#"{"tvs":[{"ip":"10.0.0.5","name":"Bedroom","on":true}],"sound":false}"#).unwrap();
        assert_eq!(s.tvs[0].name, "Bedroom");
        assert!(!s.sound);
    }

    #[test]
    fn tokens_are_random() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}

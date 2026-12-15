//! The visualizer on a Roku TV.
//!
//! A hidden-away window (`index.html#tv`) draws the visualizer at 1080p a
//! few seconds ahead of the music and encodes it to H.264 (WebCodecs, on the
//! GPU). The chunks come here, ffmpeg cuts them into a live HLS stream, and
//! a small web server hands that to our Roku channel. The TV's remote talks
//! back through `/control`.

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct TvSettings {
    ip: String,
    name: String,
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
            ip: String::new(),
            name: String::new(),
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
pub struct TvSettingsView {
    ip: String,
    name: String,
    has_password: bool,
    delay_ms: u32,
}

fn settings_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(&app).map_err(err)?.join("tv.json"))
}

fn load(app: &AppHandle) -> TvSettings {
    let mut s: TvSettings = settings_path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mut changed = false;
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

fn password(s: &TvSettings) -> String {
    crate::secret::get(PASSWORD_KEY).unwrap_or_else(|| s.password.clone())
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
    t0_ms: Mutex<Option<f64>>,
    /// Segment number -> when the TV first asked for it (unix ms).
    seg_requests: Mutex<Vec<(u64, f64)>>,
    /// Segment length of the running stream (ms).
    seg_ms: std::sync::atomic::AtomicU64,
    /// Bumped per Send to TV so an older lag-measuring thread stops.
    measure_run: std::sync::atomic::AtomicU64,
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

fn has_nvenc(ffmpeg: &std::path::Path) -> bool {
    hidden(Command::new(ffmpeg).args(["-hide_banner", "-encoders"]))
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("h264_nvenc"))
}

/// Start ffmpeg. `input`: "h264" (already encoded: just cut into segments)
/// or "webm" (MediaRecorder output: re-encode, on the GPU if possible).
fn start_encoder(app: &AppHandle, input: &str, fps: u32, seg_ms: u32, list_size: u32) -> CmdResult<()> {
    let st = app.state::<TvState>();
    stop_encoder(&st);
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
                    "-i",
                    "pipe:0",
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
            args.extend(
                [
                    "-f", "webm", "-i", "pipe:0", "-r", &fps_s, "-pix_fmt", "yuv420p",
                ]
                .map(String::from),
            );
            if has_nvenc(&ffmpeg) {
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
                let tail = st
                    .log
                    .lock()
                    .unwrap()
                    .iter()
                    .rev()
                    .take(3)
                    .rev()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" / ");
                set_status(&app2, |s| {
                    s.error = Some(format!("The video encoder stopped. {tail}"))
                });
                break;
            }
        }
    });
    *st.encoder.lock().unwrap() = Some(Encoder { child, tx });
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

// ---- Commands ----

#[tauri::command]
pub fn tv_settings(app: AppHandle) -> TvSettingsView {
    let s = load(&app);
    let has_password = !password(&s).is_empty();
    TvSettingsView {
        has_password,
        ip: s.ip,
        name: s.name,
        delay_ms: s.delay_ms,
    }
}

#[tauri::command]
pub fn tv_set_settings(
    app: AppHandle,
    ip: Option<String>,
    name: Option<String>,
    password: Option<String>,
    delay_ms: Option<u32>,
) -> CmdResult<()> {
    let mut s = load(&app);
    if let Some(v) = ip {
        s.ip = v.trim().to_string();
    }
    if let Some(v) = name {
        s.name = v;
    }
    if let Some(v) = password {
        crate::secret::set(PASSWORD_KEY, &v)?;
        s.password.clear();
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

/// Put the visualizer app on the TV (developer mode).
#[tauri::command]
pub async fn tv_install(app: AppHandle) -> CmdResult<String> {
    let mut s = load(&app);
    if s.ip.is_empty() {
        return Err("Pick your TV first.".into());
    }
    if password(&s).is_empty() {
        return Err("Enter the TV's developer password first.".into());
    }
    let server = server_url(&app, &s.ip)?;
    s.build += 1;
    let zip = roku::channel_zip(&server, s.build).map_err(err)?;
    let (ip, pass) = (s.ip.clone(), password(&s));
    let msg = tauri::async_runtime::spawn_blocking(move || roku::install(&ip, &pass, &zip))
        .await
        .map_err(err)?
        .map_err(err)?;
    save(&app, &s)?;
    Ok(msg)
}

/// Start drawing for the TV, then wake the TV and open the app on it.
#[tauri::command]
pub async fn tv_send(app: AppHandle) -> CmdResult<()> {
    let s = load(&app);
    if s.ip.is_empty() {
        return Err("Pick your TV first.".into());
    }
    let server = server_url(&app, &s.ip)?;
    if app.get_webview_window("tv").is_none() {
        // Segments left from an earlier run would make the TV start on a
        // stream that's about to vanish (seconds of buffering, extra lag).
        let _ = std::fs::remove_dir_all(hls_dir());
        app.state::<TvState>().seg_requests.lock().unwrap().clear();
    }
    open_window(&app)?;
    set_status(&app, |st| {
        st.message = Some("Waking the TV...".into());
        st.error = None;
    });
    let ip = s.ip.clone();
    let srv = server.clone();
    let r = tauri::async_runtime::spawn_blocking(move || roku::wake_and_launch(&ip, &srv))
        .await
        .map_err(err)?;
    match r {
        Ok(()) => {
            set_status(&app, |st| st.message = Some("On the TV".into()));
            let (app2, ip) = (app.clone(), s.ip.clone());
            let run = app.state::<TvState>().measure_run.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            std::thread::spawn(move || measure_lag(&app2, &ip, run));
            Ok(())
        }
        Err(e) if e.to_string().contains("isn't installed") && !password(&s).is_empty() => {
            set_status(&app, |st| {
                st.message = Some("Installing the app on the TV...".into())
            });
            // Installing opens it too.
            tv_install(app.clone()).await?;
            set_status(&app, |st| st.message = Some("On the TV".into()));
            Ok(())
        }
        Err(e) => {
            let msg = e.to_string();
            set_status(&app, |st| st.error = Some(msg.clone()));
            Err(msg)
        }
    }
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
    start_encoder(&app, &input, fps, seg_ms, list_size)?;
    let delay = delay_ms(&app);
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
            let tail = st.log.lock().unwrap().iter().rev().take(2).rev().cloned().collect::<Vec<_>>().join(" / ");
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
    eprintln!("[tv] first frame drawn at {t0:.0}");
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
fn sample_lag(st: &TvState, ip: &str, n: usize) -> Option<f64> {
    let t0 = (*st.t0_ms.lock().unwrap())?;
    let mut lags = Vec::new();
    for _ in 0..n {
        let a = now_ms();
        let m = roku::media_player(ip);
        let b = now_ms();
        if let Ok(roku::MediaPlayer { state, position_ms: Some(pos) }) = m {
            if state == "play" {
                lags.push((a + b) / 2.0 - (t0 + pos as f64) + DISPLAY_MS);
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

/// Keep the drawing lead matched to the TV's actual lag: measure once it
/// plays, then re-check every 20 s (a rebuffer adds seconds).
fn measure_lag(app: &AppHandle, ip: &str, run: u64) {
    let st = app.state::<TvState>();
    let current = || st.measure_run.load(std::sync::atomic::Ordering::Relaxed) == run && st.status.lock().unwrap().active;
    let start = std::time::Instant::now();
    // Wait for the TV to start playing this stream (it has fetched one of
    // the new segments).
    loop {
        if start.elapsed() > std::time::Duration::from_secs(60) {
            eprintln!("[tv] lag: the TV never started playing");
            return;
        }
        let fetched = !st.seg_requests.lock().unwrap().is_empty() && st.t0_ms.lock().unwrap().is_some();
        if fetched && roku::media_player(ip).is_ok_and(|m| m.state == "play" && m.position_ms.is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    std::thread::sleep(std::time::Duration::from_secs(3));
    let mut applied: Option<f64> = None;
    while current() {
        let n = if applied.is_none() { 24 } else { 12 };
        if let Some(lag) = sample_lag(&st, ip, n) {
            let delay = lag.clamp(0.0, 12_000.0);
            eprintln!("[tv] measured TV lag {delay:.0} ms");
            if applied.is_none_or(|d| (d - delay).abs() > 150.0) && current() && load(app).auto_delay {
                set_delay(app, delay.round() as u32);
                set_status(app, |s| s.message = Some(format!("On the TV (picture lag {:.1} s, matched automatically)", delay / 1000.0)));
                applied = Some(delay);
            }
        }
        for _ in 0..20 {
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
    fn requests_need_the_token() {
        let p = "/t/abc123";
        assert_eq!(strip_token("/t/abc123/tv/live.m3u8", p), Some("/tv/live.m3u8"));
        assert_eq!(strip_token("/t/abc123/control?a=next", p), Some("/control?a=next"));
        assert_eq!(strip_token("/tv/live.m3u8", p), None);
        assert_eq!(strip_token("/t/abc1234/tv/live.m3u8", p), None, "a longer token isn't a match");
        assert_eq!(strip_token("/t/wrong/control?a=next", p), None);
    }

    #[test]
    fn tokens_are_random() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}

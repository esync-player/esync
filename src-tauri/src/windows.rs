//! eSync's windows on the computer, Winamp style: the main window plus small
//! windows of their own for the visualizer, CD ripping, the iPod, skins and
//! settings, and a mini player.
//!
//! The windows have no system title bar (the page draws one), so moving them
//! happens here: they snap to each other and to the screen's edges, windows
//! stuck to the main one move with it, and resizing one pushes the windows
//! stuck to its edge along.
//!
//! Positions are in "desk" units: physical pixels on Windows and Linux, and
//! points on a Mac, whose windows and mouse would otherwise be measured with
//! the scale of different screens.
//!
//! Never hold one of the locks here while calling a window: that can run the
//! window's own events (see `changed`) before it returns.

use crate::{err, CmdResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Snap when an edge comes this close (at 100% scale).
const SNAP: f64 = 13.0;
/// Edges this close count as stuck together.
const TOUCH: f64 = 2.5;
const MINI: &str = "mini";

struct Tool {
    id: &'static str,
    title: &'static str,
    /// Logical size, and the smallest it can be made.
    size: (f64, f64),
    min: (f64, f64),
    /// Open again at the next start if it was open when eSync closed.
    reopen: bool,
}

const TOOLS: [Tool; 5] = [
    Tool { id: "vis", title: "eSync Visualizer settings", size: (840.0, 680.0), min: (620.0, 420.0), reopen: true },
    Tool { id: "rip", title: "eSync Rip CD", size: (760.0, 680.0), min: (560.0, 420.0), reopen: true },
    Tool { id: "ipod", title: "eSync iPod", size: (800.0, 680.0), min: (600.0, 420.0), reopen: true },
    Tool { id: "set", title: "eSync Settings", size: (720.0, 640.0), min: (480.0, 360.0), reopen: false },
    Tool { id: "skin", title: "eSync Skins", size: (880.0, 640.0), min: (640.0, 420.0), reopen: false },
];

fn label(id: &str) -> String {
    format!("win-{id}")
}

/// Windows that snap and dock (the mini player floats free).
fn is_deck(label: &str) -> bool {
    label == "main" || label.starts_with("win-")
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn right(&self) -> f64 {
        self.x + self.w
    }
    fn bottom(&self) -> f64 {
        self.y + self.h
    }
    /// Side by side with something in common vertically (or the other way round).
    fn touches(&self, o: &Rect) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= TOUCH;
        let vertical = self.y < o.bottom() && o.y < self.bottom();
        let horizontal = self.x < o.right() && o.x < self.right();
        (vertical && (near(self.right(), o.x) || near(o.right(), self.x))) || (horizontal && (near(self.bottom(), o.y) || near(o.bottom(), self.y)))
    }
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// Every window stuck to `from`, directly or through others (`from` included).
fn docked(from: &str, all: &[(String, Rect)]) -> Vec<String> {
    let mut out = vec![from.to_string()];
    let mut i = 0;
    while i < out.len() {
        if let Some((_, a)) = all.iter().find(|(l, _)| *l == out[i]) {
            for (l, b) in all {
                if !out.contains(l) && a.touches(b) {
                    out.push(l.clone());
                }
            }
        }
        i += 1;
    }
    out
}

/// The nearest line to put either edge of `at..at+size` on, or `at` when none is near.
fn snap(at: f64, size: f64, lines: impl Iterator<Item = f64>, within: f64) -> f64 {
    let mut best = within;
    let mut out = at;
    for line in lines {
        for p in [line, line - size] {
            let d = (p - at).abs();
            if d < best {
                best = d;
                out = p;
            }
        }
    }
    out
}

/// Where a window dragged to `r` lands, next to `others` and on `screens`.
fn snapped(r: Rect, others: &[Rect], screens: &[Rect], within: f64) -> (f64, f64) {
    let close = |a0: f64, a1: f64, b0: f64, b1: f64| a0 < b1 + within && b0 < a1 + within;
    let xs = others.iter().chain(screens).filter(|o| close(r.y, r.bottom(), o.y, o.bottom())).flat_map(|o| [o.x, o.right()]);
    let x = snap(r.x, r.w, xs, within);
    let ys = others.iter().chain(screens).filter(|o| close(x, x + r.w, o.x, o.right())).flat_map(|o| [o.y, o.bottom()]);
    (x, snap(r.y, r.h, ys, within))
}

struct Drag {
    label: String,
    /// Where in the window the pointer holds it, in logical pixels.
    grab: (f64, f64),
    /// The windows moving along, and how far each is from the dragged one (logical pixels).
    along: Vec<(String, f64, f64)>,
    snap: bool,
}

/// Where a window was left: position in desk units, size in logical pixels.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Place {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// `windows.json`: the arrangement, for the next start.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    places: HashMap<String, Place>,
    maximized: bool,
    open: Vec<String>,
}

#[derive(Default)]
pub struct Windows {
    drag: Mutex<Option<Drag>>,
    /// Each window as last seen, with its scale, to tell what a resize changed.
    last: Mutex<HashMap<String, (Rect, f64)>>,
    /// Rolled-up windows: the size to unroll to (logical pixels).
    rolled: Mutex<HashMap<String, (f64, f64)>>,
    saved: Mutex<Saved>,
}

// ------------------------------------------------------------- desk units

/// Desk units per logical pixel for this window.
fn scale(w: &WebviewWindow) -> f64 {
    if cfg!(target_os = "macos") {
        1.0
    } else {
        w.scale_factor().unwrap_or(1.0)
    }
}

/// The window as it looks (Windows keeps invisible resize borders around it,
/// which the outer size includes).
fn rect(w: &WebviewWindow) -> Option<Rect> {
    let p = w.inner_position().ok()?;
    let s = w.inner_size().ok()?;
    let k = if cfg!(target_os = "macos") { w.scale_factor().ok()? } else { 1.0 };
    Some(Rect { x: p.x as f64 / k, y: p.y as f64 / k, w: s.width as f64 / k, h: s.height as f64 / k })
}

/// Move the window so that what's visible starts at x, y.
fn place(w: &WebviewWindow, x: f64, y: f64) {
    if cfg!(target_os = "macos") {
        let _ = w.set_position(tauri::LogicalPosition::new(x, y));
        return;
    }
    let border = match (w.inner_position(), w.outer_position()) {
        (Ok(i), Ok(o)) => (i.x - o.x, i.y - o.y),
        _ => (0, 0),
    };
    let _ = w.set_position(tauri::PhysicalPosition::new(x.round() as i32 - border.0, y.round() as i32 - border.1));
}

fn cursor(w: &WebviewWindow) -> Option<(f64, f64)> {
    let c = w.cursor_position().ok()?;
    let k = if cfg!(target_os = "macos") { w.primary_monitor().ok()??.scale_factor() } else { 1.0 };
    Some((c.x / k, c.y / k))
}

/// Each screen's usable area (without the taskbar), and its desk units per logical pixel.
fn screens(w: &WebviewWindow) -> Vec<(Rect, f64)> {
    w.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let a = m.work_area();
            let s = m.scale_factor();
            let (k, unit) = if cfg!(target_os = "macos") { (s, 1.0) } else { (1.0, s) };
            (Rect { x: a.position.x as f64 / k, y: a.position.y as f64 / k, w: a.size.width as f64 / k, h: a.size.height as f64 / k }, unit)
        })
        .collect()
}

/// The screen a window is mostly on.
fn screen_of(r: &Rect, all: &[(Rect, f64)]) -> Option<(Rect, f64)> {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    all.iter().find(|(m, _)| m.contains(cx, cy)).or_else(|| all.first()).copied()
}

fn plain(w: &WebviewWindow) -> bool {
    w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) && !w.is_maximized().unwrap_or(false) && !w.is_fullscreen().unwrap_or(false)
}

/// The windows that can stick together right now.
fn deck(app: &AppHandle) -> Vec<(String, Rect)> {
    app.webview_windows().into_iter().filter(|(l, w)| is_deck(l) && plain(w)).filter_map(|(l, w)| Some((l, rect(&w)?))).collect()
}

// ---------------------------------------------------------------- dragging

/// On Wayland (most Linux desktops) a program can't see or set where its
/// windows are: the desktop itself moves them, so nothing here snaps or docks.
fn wayland(w: &WebviewWindow) -> bool {
    #[cfg(target_os = "linux")]
    {
        use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
        w.display_handle().is_ok_and(|d| matches!(d.as_raw(), RawDisplayHandle::Wayland(_)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = w;
        false
    }
}

/// A window's title strip is being dragged. `x` and `y` are where the pointer
/// went down on the window, as a share of its size. True when the system
/// moves the window from here on.
#[tauri::command]
pub fn win_drag(app: AppHandle, window: WebviewWindow, st: State<'_, Windows>, x: f64, y: f64, snap: bool, dock: bool) -> CmdResult<bool> {
    if wayland(&window) {
        return window.start_dragging().map(|_| true).map_err(err);
    }
    let name = window.label().to_string();
    let at = cursor(&window).ok_or("no pointer")?;
    let full = window.is_maximized().unwrap_or(false);
    if full {
        // Pull it off the top of the screen, still under the pointer.
        let big = rect(&window).ok_or("no window")?;
        let across = ((at.0 - big.x) / big.w).clamp(0.0, 1.0);
        window.unmaximize().map_err(err)?;
        let r = rect(&window).ok_or("no window")?;
        place(&window, at.0 - across * r.w, at.1 - (at.1 - big.y).min(30.0));
    }
    let r = rect(&window).ok_or("no window")?;
    let k = scale(&window);
    let all = deck(&app);
    let along = if name == "main" && dock {
        docked(&name, &all)
            .into_iter()
            .filter(|l| *l != name)
            .filter_map(|l| all.iter().find(|(o, _)| *o == l).map(|(_, o)| (l, (o.x - r.x) / k, (o.y - r.y) / k)))
            .collect()
    } else {
        Vec::new()
    };
    // The pointer has moved on since it went down.
    let grab = if full { ((at.0 - r.x) / k, (at.1 - r.y) / k) } else { (x * r.w / k, y * r.h / k) };
    *st.drag.lock().unwrap() = Some(Drag { snap: snap && is_deck(&name), label: name, grab, along });
    Ok(false)
}

/// The pointer moved: the window follows it.
#[tauri::command]
pub fn win_drag_move(app: AppHandle, window: WebviewWindow, st: State<'_, Windows>) {
    let Some((grab, along, sticky)) = st.drag.lock().unwrap().as_ref().filter(|d| d.label == window.label()).map(|d| (d.grab, d.along.clone(), d.snap)) else {
        return;
    };
    let (Some(at), Some(now)) = (cursor(&window), rect(&window)) else { return };
    // The scale changes on the way to a screen with another one.
    let k = scale(&window);
    let mut to = Rect { x: at.0 - grab.0 * k, y: at.1 - grab.1 * k, ..now };
    if sticky {
        let others: Vec<Rect> = deck(&app).into_iter().filter(|(l, _)| l != window.label() && !along.iter().any(|(a, ..)| a == l)).map(|(_, r)| r).collect();
        let areas: Vec<Rect> = screens(&window).into_iter().map(|(r, _)| r).collect();
        (to.x, to.y) = snapped(to, &others, &areas, SNAP * k);
    }
    place(&window, to.x, to.y);
    for (l, dx, dy) in along {
        if let Some(w) = app.get_webview_window(&l) {
            place(&w, to.x + dx * k, to.y + dy * k);
        }
    }
}

#[tauri::command]
pub fn win_drag_end(app: AppHandle, st: State<'_, Windows>) {
    let ended = st.drag.lock().unwrap().take().is_some();
    if ended {
        let seen: Vec<_> = app.webview_windows().into_iter().filter_map(|(l, w)| Some((l, (rect(&w)?, scale(&w))))).collect();
        st.last.lock().unwrap().extend(seen);
        save(&app);
    }
}

/// A window moved or changed size. When its edge moved because it was
/// resized, the windows stuck to that edge go along.
pub fn changed(app: &AppHandle, name: &str) {
    let (Some(st), Some(w)) = (app.try_state::<Windows>(), app.get_webview_window(name)) else { return };
    if !is_deck(name) || !plain(&w) {
        return;
    }
    let Some(now) = rect(&w) else { return };
    let k = scale(&w);
    let before = st.last.lock().unwrap().insert(name.to_string(), (now, k));
    let dragging = st.drag.lock().unwrap().is_some();
    let Some((was, was_k)) = before else { return };
    if dragging || was_k != k || ((was.w - now.w).abs() < 0.5 && (was.h - now.h).abs() < 0.5) {
        return;
    }
    let all: Vec<(String, Rect)> = deck(app).into_iter().map(|(l, r)| if l == name { (l, was) } else { (l, r) }).collect();
    let areas = screens(&w);
    for (l, dx, dy) in pushes(name, was, now, &all) {
        let (Some((_, r)), Some(o)) = (all.iter().find(|(x, _)| *x == l), app.get_webview_window(&l)) else { continue };
        // Not off every screen (maximizing by dragging to an edge, say).
        let to = Rect { x: r.x + dx, y: r.y + dy, ..*r };
        if areas.iter().any(|(m, _)| m.contains(to.x + to.w / 2.0, to.y + 20.0)) {
            place(&o, to.x, to.y);
        }
    }
}

/// How far each window moves when `name` goes from `was` to `now` (all rects as they were before).
fn pushes(name: &str, was: Rect, now: Rect, all: &[(String, Rect)]) -> Vec<(String, f64, f64)> {
    let near = |a: f64, b: f64| (a - b).abs() <= TOUCH;
    let rest: Vec<(String, Rect)> = all.iter().filter(|(l, _)| l != name).cloned().collect();
    let mut out: Vec<(String, f64, f64)> = Vec::new();
    for (l, r) in &rest {
        let vertical = was.y < r.bottom() && r.y < was.bottom();
        let horizontal = was.x < r.right() && r.x < was.right();
        let (dx, dy) = if vertical && near(r.x, was.right()) {
            (now.right() - was.right(), 0.0)
        } else if vertical && near(r.right(), was.x) {
            (now.x - was.x, 0.0)
        } else if horizontal && near(r.y, was.bottom()) {
            (0.0, now.bottom() - was.bottom())
        } else if horizontal && near(r.bottom(), was.y) {
            (0.0, now.y - was.y)
        } else {
            continue;
        };
        if dx == 0.0 && dy == 0.0 {
            continue;
        }
        // Whatever hangs on that window comes too, unless it's stuck to the resized one itself.
        for m in docked(l, &rest) {
            let own = all.iter().find(|(x, _)| *x == m).is_some_and(|(_, r)| m != *l && was.touches(r));
            if !own && !out.iter().any(|(x, ..)| *x == m) {
                out.push((m, dx, dy));
            }
        }
    }
    out
}

// ------------------------------------------------------- opening and closing

#[derive(Clone, Serialize)]
pub struct Open {
    /// Open windows: "vis", "rip", "ipod", "set", "skin", "mini".
    open: Vec<String>,
    /// The visualizer is up in its full-screen window.
    playing: bool,
}

fn open_now(app: &AppHandle, closing: Option<&str>) -> Open {
    let mut open: Vec<String> = app
        .webview_windows()
        .into_keys()
        .filter(|l| Some(l.as_str()) != closing)
        .filter_map(|l| if l == MINI { Some(l) } else { l.strip_prefix("win-").map(str::to_string) })
        .collect();
    open.sort();
    Open { open, playing: app.get_webview_window("vis").is_some() }
}

/// Tells every window which ones are open (the menu lights them up).
fn announce(app: &AppHandle, closing: Option<&str>) {
    let _ = app.emit("windows-open", open_now(app, closing));
}

#[tauri::command]
pub fn win_list(app: AppHandle) -> Open {
    open_now(&app, None)
}

/// `#rrggbb`, so a new window starts in the skin's colour instead of white.
fn color(hex: Option<&str>) -> tauri::window::Color {
    let v = hex.and_then(|h| h.strip_prefix('#')).filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0x0A0A0C);
    tauri::window::Color((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
}

/// Where a tool window goes the first time: beside the main window when
/// there's room, else over it, below the menu, each a little further down.
fn first_place(main: Rect, size: (f64, f64), area: Rect, k: f64, already: usize) -> (f64, f64) {
    let (w, h) = (size.0 * k, size.1 * k);
    let y = main.y.min(area.bottom() - h).max(area.y);
    if main.right() + w <= area.right() {
        return (main.right(), y);
    }
    if main.x - w >= area.x {
        return (main.x - w, y);
    }
    let step = already as f64 * 30.0 * k;
    let x = (main.x + (main.w - w) / 2.0 + step).min(area.right() - w).max(area.x);
    let y = (main.y + 94.0 * k + step).min(area.bottom() - h).max(area.y);
    (x, y)
}

/// Open one of eSync's windows, or bring it to the front.
#[tauri::command]
pub async fn win_open(app: AppHandle, id: String, bg: Option<String>) -> CmdResult<()> {
    open(&app, &id, bg.as_deref()).await
}

async fn open(app: &AppHandle, id: &str, bg: Option<&str>) -> CmdResult<()> {
    let tool = TOOLS.iter().find(|t| t.id == id).ok_or("no such window")?;
    let name = label(id);
    if let Some(w) = app.get_webview_window(&name) {
        let _ = w.unminimize();
        return w.set_focus().map_err(err);
    }
    let main = app.get_webview_window("main").ok_or("no main window")?;
    let b = WebviewWindowBuilder::new(app, &name, WebviewUrl::App(format!("index.html#win={id}").into()))
        .title(tool.title)
        .inner_size(tool.size.0, tool.size.1)
        .min_inner_size(tool.min.0, tool.min.1)
        .decorations(false)
        .background_color(color(bg))
        // Every window has to start the browser with the same options.
        .additional_browser_args(crate::tv::BROWSER_ARGS)
        .visible(false);
    // Stays above the main window and goes to the taskbar with it. (On a
    // Mac this would also make the system move it with the main window.)
    #[cfg(windows)]
    let b = b.owner(&main).map_err(err)?;
    #[cfg(target_os = "linux")]
    let b = b.transient_for(&main).map_err(err)?;
    let w = b.build().map_err(err)?;

    let areas = screens(&main);
    let left = app.state::<Windows>().saved.lock().unwrap().places.get(&name).copied();
    if !left.is_some_and(|p| put_back(&w, p, &areas, tool.min)) {
        if let Some(r) = rect(&main) {
            if let Some((area, k)) = screen_of(&r, &areas) {
                // Not taller than the screen.
                let h = tool.size.1.min(area.h / k - 16.0);
                let already = app.webview_windows().keys().filter(|l| l.starts_with("win-") && **l != name).count();
                let (x, y) = first_place(r, (tool.size.0, h), area, k, already);
                place(&w, x, y);
                let _ = w.set_size(LogicalSize::new(tool.size.0, h));
            }
        }
    }
    w.show().map_err(err)?;
    let _ = w.set_focus();
    announce(app, None);
    save(app);
    Ok(())
}

/// Put a window where it was left, if that's still on a screen.
fn put_back(w: &WebviewWindow, p: Place, areas: &[(Rect, f64)], min: (f64, f64)) -> bool {
    // Its title strip has to be reachable.
    let Some((_, k)) = areas.iter().find(|(m, k)| m.contains(p.x + p.w * k / 2.0, p.y + 10.0)) else { return false };
    let _ = k;
    // Onto that screen first: the size is in its scale.
    place(w, p.x, p.y);
    let _ = w.set_size(LogicalSize::new(p.w.max(min.0), p.h.max(min.1)));
    place(w, p.x, p.y);
    true
}

#[tauri::command]
pub fn win_close(app: AppHandle, id: String) -> CmdResult<()> {
    let name = if id == MINI { id } else { label(&id) };
    match app.get_webview_window(&name) {
        Some(w) => {
            save(&app);
            w.close().map_err(err)
        }
        None => Ok(()),
    }
}

/// Roll a window up to `height` logical pixels, or back down (`None`).
#[tauri::command]
pub fn win_roll(app: AppHandle, window: WebviewWindow, st: State<'_, Windows>, height: Option<f64>) -> CmdResult<()> {
    let name = window.label().to_string();
    let min = TOOLS.iter().find(|t| label(t.id) == name).map(|t| t.min).unwrap_or(MAIN_MIN);
    match height {
        Some(h) => {
            if window.is_maximized().unwrap_or(false) {
                window.unmaximize().map_err(err)?;
            }
            let size = window.inner_size().map_err(err)?.to_logical::<f64>(window.scale_factor().map_err(err)?);
            let first = !st.rolled.lock().unwrap().contains_key(&name);
            if first {
                save(&app);
                st.rolled.lock().unwrap().insert(name, (size.width, size.height));
            }
            window.set_min_size(Some(LogicalSize::new(min.0, h))).map_err(err)?;
            window.set_size(LogicalSize::new(size.width, h)).map_err(err)?;
            // Only its width can change while it's rolled up.
            window.set_max_size(Some(LogicalSize::new(10_000.0, h))).map_err(err)
        }
        None => {
            let full = st.rolled.lock().unwrap().remove(&name);
            window.set_max_size(None::<LogicalSize<f64>>).map_err(err)?;
            if let Some((_, h)) = full {
                let w = window.inner_size().map_err(err)?.to_logical::<f64>(window.scale_factor().map_err(err)?).width;
                window.set_size(LogicalSize::new(w, h)).map_err(err)?;
            }
            window.set_min_size(Some(LogicalSize::new(min.0, min.1))).map_err(err)
        }
    }
}

/// Fill the screen, or go back.
#[tauri::command]
pub fn win_fill(window: WebviewWindow) -> CmdResult<()> {
    if window.is_maximized().map_err(err)? { window.unmaximize() } else { window.maximize() }.map_err(err)
}

#[tauri::command]
pub fn win_minimize(window: WebviewWindow) -> CmdResult<()> {
    window.minimize().map_err(err)
}

// -------------------------------------------------------------- mini player

/// Open the mini player (`width` by `height` logical pixels, see-through
/// around its shape). `alone`: the main window hides, and comes back from
/// the mini player's own button.
#[tauri::command]
pub async fn win_mini(app: AppHandle, width: f64, height: f64, alone: bool) -> CmdResult<()> {
    let main = app.get_webview_window("main").ok_or("no main window")?;
    if app.get_webview_window(MINI).is_none() {
        let w = WebviewWindowBuilder::new(&app, MINI, WebviewUrl::App("index.html#win=mini".into()))
            .title("eSync mini player")
            .inner_size(width, height)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .maximizable(false)
            .always_on_top(true)
            .additional_browser_args(crate::tv::BROWSER_ARGS)
            .visible(false)
            .build()
            .map_err(err)?;
        let areas = screens(&main);
        let left = app.state::<Windows>().saved.lock().unwrap().places.get(MINI).copied();
        if !left.is_some_and(|p| put_back(&w, Place { w: width, h: height, ..p }, &areas, (0.0, 0.0))) {
            if let Some((area, k)) = rect(&main).and_then(|r| screen_of(&r, &areas)) {
                place(&w, area.right() - (width + 28.0) * k, area.bottom() - (height + 28.0) * k);
            }
        }
        w.show().map_err(err)?;
        announce(&app, None);
    }
    if alone {
        save(&app);
        main.hide().map_err(err)?;
        let _ = app.emit("main-hidden", true);
    }
    Ok(())
}

/// The mini player changed shape: resize it around its middle.
#[tauri::command]
pub fn win_mini_size(window: WebviewWindow, width: f64, height: f64) -> CmdResult<()> {
    if window.label() != MINI {
        return Ok(());
    }
    let r = rect(&window).ok_or("no window")?;
    let k = scale(&window);
    if (r.w - width * k).abs() < 1.0 && (r.h - height * k).abs() < 1.0 {
        return Ok(());
    }
    window.set_size(LogicalSize::new(width, height)).map_err(err)?;
    place(&window, r.x + (r.w - width * k) / 2.0, r.y + (r.h - height * k) / 2.0);
    Ok(())
}

/// Bring the main window back (and put the mini player away, if it stood in for it).
pub fn show_main(app: &AppHandle) {
    let Some(main) = app.get_webview_window("main") else { return };
    let was_hidden = !main.is_visible().unwrap_or(true);
    let _ = main.unminimize();
    let _ = main.show();
    let _ = main.set_focus();
    if was_hidden {
        let _ = app.emit("main-hidden", false);
        if let Some(m) = app.get_webview_window(MINI) {
            save(app);
            let _ = m.close();
        }
    }
}

#[tauri::command]
pub fn win_main(app: AppHandle) {
    show_main(&app);
}

/// Close eSync (through the main window, which waits for a running sync).
#[tauri::command]
pub fn win_quit(app: AppHandle) -> CmdResult<()> {
    save(&app);
    app.get_webview_window("main").ok_or("no main window")?.close().map_err(err)
}

/// One of the windows here is gone.
pub fn closed(app: &AppHandle, name: &str) {
    if name == "main" {
        for (l, w) in app.webview_windows() {
            if l != "main" {
                let _ = w.close();
            }
        }
        return;
    }
    if !is_deck(name) && name != MINI {
        return;
    }
    if let Some(st) = app.try_state::<Windows>() {
        st.last.lock().unwrap().remove(name);
        st.rolled.lock().unwrap().remove(name);
    }
    announce(app, Some(name));
    // The mini player was closed from the taskbar while it stood in for the
    // main window: don't leave eSync running with nothing on screen.
    if name == MINI && app.get_webview_window("main").is_some_and(|m| !m.is_visible().unwrap_or(true)) {
        let _ = win_quit(app.clone());
    }
}

// ------------------------------------------------------------- arrangement

/// The main window's smallest size (also in the tauri.<system>.conf.json files).
const MAIN_MIN: (f64, f64) = if cfg!(target_os = "linux") { (700.0, 480.0) } else { (800.0, 480.0) };

fn saved_path(app: &AppHandle) -> CmdResult<std::path::PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("windows.json"))
}

/// Remember where the windows are, for the next start.
fn save(app: &AppHandle) {
    let Some(st) = app.try_state::<Windows>() else { return };
    let rolled = st.rolled.lock().unwrap().clone();
    let mut places = Vec::new();
    for (l, w) in app.webview_windows() {
        if (!is_deck(&l) && l != MINI) || !plain(&w) {
            continue;
        }
        if let Some(r) = rect(&w) {
            let k = scale(&w);
            let h = rolled.get(&l).map_or(r.h / k, |(_, h)| *h);
            places.push((l, Place { x: r.x, y: r.y, w: r.w / k, h }));
        }
    }
    let maximized = app.get_webview_window("main").filter(|m| m.is_visible().unwrap_or(false)).map(|m| m.is_maximized().unwrap_or(false));
    let saved = {
        let mut s = st.saved.lock().unwrap();
        s.places.extend(places);
        if let Some(m) = maximized {
            s.maximized = m;
        }
        s.clone()
    };
    write(app, &saved);
}

fn write(app: &AppHandle, saved: &Saved) {
    if let (Ok(p), Ok(text)) = (saved_path(app), serde_json::to_string_pretty(saved)) {
        let _ = std::fs::write(p, text);
    }
}

/// eSync is closing: also remember which windows were open.
pub fn leaving(app: &AppHandle) {
    save(app);
    let Some(st) = app.try_state::<Windows>() else { return };
    let open = open_now(app, None).open;
    let saved = {
        let mut s = st.saved.lock().unwrap();
        s.open = open.into_iter().filter(|id| TOOLS.iter().any(|t| t.id == *id && t.reopen)).collect();
        s.clone()
    };
    write(app, &saved);
}

/// At start-up: put the main window back where it was and show it. It
/// starts hidden (see the tauri.<system>.conf.json files) so it doesn't jump.
pub fn start(app: &AppHandle) {
    let saved: Saved = saved_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    app.manage(Windows { saved: Mutex::new(saved.clone()), ..Default::default() });
    let Some(main) = app.get_webview_window("main") else { return };
    if let Some(p) = saved.places.get("main") {
        put_back(&main, *p, &screens(&main), MAIN_MIN);
    }
    // The first time, on a screen it doesn't fit (a small tablet): fill it.
    let too_big = !saved.places.contains_key("main")
        && main.inner_size().is_ok_and(|s| {
            let areas = screens(&main);
            !areas.is_empty() && areas.iter().all(|(a, _)| a.w < s.width as f64 || a.h < s.height as f64)
        });
    if saved.maximized || too_big {
        let _ = main.maximize();
    }
    let _ = main.show();
    let _ = main.set_focus();
}

/// The main window's page is up: open the windows that were open last time.
#[tauri::command]
pub async fn win_reopen(app: AppHandle, bg: Option<String>) {
    let ids = std::mem::take(&mut app.state::<Windows>().saved.lock().unwrap().open);
    for id in ids {
        if let Err(e) = open(&app, &id, bg.as_deref()).await {
            eprintln!("couldn't reopen {id}: {e}");
        }
    }
}

// -------------------------------------------------------------- skin files

const SKIN_EXT: &str = "esyncskin";
/// Skins are a few hundred bytes; anything big isn't one.
const SKIN_MAX: u64 = 64 * 1024;

fn is_skin_path(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(SKIN_EXT))
}

/// Write a skin to share, where the save dialog said. Returns the path used.
#[tauri::command]
pub fn skin_write(path: String, text: String) -> CmdResult<String> {
    let mut p = std::path::PathBuf::from(path);
    if !is_skin_path(&p) {
        let mut name = p.file_name().ok_or("Choose a file name.")?.to_os_string();
        name.push(".");
        name.push(SKIN_EXT);
        p.set_file_name(name);
    }
    if text.len() as u64 > SKIN_MAX {
        return Err("That skin is too big.".into());
    }
    std::fs::write(&p, text).map_err(err)?;
    Ok(p.display().to_string())
}

#[tauri::command]
pub fn skin_read(path: String) -> CmdResult<String> {
    let p = std::path::PathBuf::from(path);
    if !is_skin_path(&p) || std::fs::metadata(&p).map_err(err)?.len() > SKIN_MAX {
        return Err("That file isn't an eSync skin.".into());
    }
    std::fs::read_to_string(&p).map_err(|_| "That file isn't an eSync skin.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    fn named(v: &[(&str, Rect)]) -> Vec<(String, Rect)> {
        v.iter().map(|(l, r)| (l.to_string(), *r)).collect()
    }

    #[test]
    fn snaps_to_windows_and_screen_edges() {
        let screen = [r(0.0, 0.0, 1920.0, 1040.0)];
        let main = [r(100.0, 100.0, 800.0, 600.0)];
        // Near the main window's right side, and its top.
        assert_eq!(snapped(r(908.0, 95.0, 400.0, 300.0), &main, &screen, 13.0), (900.0, 100.0));
        // Too far away to snap to anything.
        assert_eq!(snapped(r(940.0, 130.0, 400.0, 300.0), &main, &screen, 13.0), (940.0, 130.0));
        // The bottom right corner of the screen.
        assert_eq!(snapped(r(1515.0, 745.0, 400.0, 300.0), &[], &screen, 13.0), (1520.0, 740.0));
        // A window it isn't beside doesn't pull.
        assert_eq!(snapped(r(905.0, 750.0, 300.0, 200.0), &main, &[], 13.0), (905.0, 750.0));
    }

    #[test]
    fn windows_stuck_together_go_along() {
        let all = named(&[
            ("main", r(0.0, 0.0, 800.0, 600.0)),
            ("win-vis", r(800.0, 0.0, 400.0, 300.0)),
            ("win-rip", r(1200.0, 100.0, 300.0, 300.0)),
            ("win-skin", r(1600.0, 0.0, 300.0, 300.0)),
        ]);
        assert_eq!(docked("main", &all), ["main", "win-vis", "win-rip"]);
        assert_eq!(docked("win-skin", &all), ["win-skin"]);
    }

    #[test]
    fn resizing_pushes_what_is_stuck_to_that_edge() {
        let was = r(100.0, 100.0, 800.0, 600.0);
        let all = named(&[
            ("main", was),
            ("win-vis", r(900.0, 100.0, 400.0, 300.0)),
            ("win-rip", r(1300.0, 100.0, 300.0, 300.0)),
            ("win-set", r(100.0, 700.0, 400.0, 200.0)),
        ]);
        // Wider: the one on the right moves, and the one hanging on it. Not the one below.
        assert_eq!(pushes("main", was, r(100.0, 100.0, 850.0, 600.0), &all), [("win-vis".to_string(), 50.0, 0.0), ("win-rip".to_string(), 50.0, 0.0)]);
        // Rolled up: the one below comes up.
        assert_eq!(pushes("main", was, r(100.0, 100.0, 800.0, 150.0), &all), [("win-set".to_string(), 0.0, -450.0)]);
    }

    #[test]
    fn a_new_window_opens_beside_the_main_one_when_there_is_room() {
        let area = r(0.0, 0.0, 1920.0, 1040.0);
        assert_eq!(first_place(r(0.0, 0.0, 1000.0, 700.0), (800.0, 600.0), area, 1.0, 0), (1000.0, 0.0));
        assert_eq!(first_place(r(900.0, 200.0, 1000.0, 700.0), (800.0, 600.0), area, 1.0, 0), (100.0, 200.0));
        // No room on either side: over it, below the menu, and always on screen.
        assert_eq!(first_place(r(400.0, 100.0, 1200.0, 800.0), (800.0, 600.0), area, 1.0, 0), (600.0, 194.0));
        let (x, y) = first_place(area, (800.0, 600.0), area, 1.0, 20);
        assert!(x + 800.0 <= 1920.0 && y + 600.0 <= 1040.0);
    }

    #[test]
    fn skin_files() {
        let dir = std::env::temp_dir().join(format!("esync-skin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The ending is added when the listener leaves it out.
        let p = skin_write(dir.join("v1.5 night").display().to_string(), "{}".into()).unwrap();
        assert!(p.ends_with("v1.5 night.esyncskin"));
        assert_eq!(skin_read(p).unwrap(), "{}");
        let other = dir.join("secret.txt");
        std::fs::write(&other, "x").unwrap();
        assert!(skin_read(other.display().to_string()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

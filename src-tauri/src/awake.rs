//! Linux: keep the computer awake while music plays.
//!
//! GNOME puts an idle computer to sleep after a while (15 minutes on
//! battery), music or not, unless the program playing it asks it not to.
//! The screen may still go dark, except under a full-screen visualizer.
//!
//! The desktop drops the request by itself if eSync goes away.

use crate::player::PlayerState;
use rbsync_player::engine::PlayState;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use zbus::blocking::{Connection, Proxy};

const SUSPEND: u32 = 4;
/// The screen going dark and locking.
const IDLE: u32 = 8;

/// What the desktop should hold off right now.
fn wanted(playing: bool, full_visualizer: bool) -> u32 {
    match (playing, full_visualizer) {
        (false, _) => 0,
        (true, false) => SUSPEND,
        (true, true) => SUSPEND | IDLE,
    }
}

fn session(bus: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(bus, "org.gnome.SessionManager", "/org/gnome/SessionManager", "org.gnome.SessionManager")
}

fn inhibit(bus: &Connection, flags: u32) -> zbus::Result<u32> {
    session(bus)?.call("Inhibit", &("eSync", 0u32, "Music is playing", flags))
}

fn release(bus: &Connection, cookie: u32) -> zbus::Result<()> {
    session(bus)?.call("Uninhibit", &(cookie,))
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new().name("awake".into()).spawn(move || {
        let Ok(bus) = Connection::session() else { return };
        // The request the desktop holds now: its flags and number.
        let mut held: Option<(u32, u32)> = None;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let playing = app.state::<PlayerState>().player().status().state == PlayState::Playing;
            let full = playing && app.get_webview_window("vis").is_some_and(|w| w.is_fullscreen().unwrap_or(false));
            let flags = wanted(playing, full);
            if held.map_or(0, |h| h.0) == flags {
                continue;
            }
            // The new request first, so there's no gap between the two.
            let new = if flags == 0 {
                None
            } else {
                match inhibit(&bus, flags) {
                    Ok(cookie) => Some((flags, cookie)),
                    // Another desktop, without this service: nothing to do.
                    Err(e) => {
                        eprintln!("[awake] {e}");
                        return;
                    }
                }
            };
            if let Some((_, cookie)) = std::mem::replace(&mut held, new) {
                let _ = release(&bus, cookie);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_screen_visualizer_keeps_the_screen_on() {
        assert_eq!(wanted(false, true), 0);
        assert_eq!(wanted(true, false), SUSPEND);
        assert_eq!(wanted(true, true), SUSPEND | IDLE);
    }

    /// Needs a desktop session (or a stand-in for its session manager).
    #[test]
    #[ignore]
    fn asks_the_desktop() {
        let bus = Connection::session().unwrap();
        let cookie = inhibit(&bus, SUSPEND).unwrap();
        release(&bus, cookie).unwrap();
    }
}

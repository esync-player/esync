//! Pausing cloud backup apps (Google Drive, OneDrive, Dropbox) while eSync
//! renames and retags a lot of files, then starting them again.
//!
//! A backup app that mirrors the music folder can upload a song halfway
//! through a rename, or bring back an old name it saw a moment earlier.
//! None of these apps has a "pause" command another program can use, so
//! eSync closes the app (as its own Quit menu does) and opens it again when
//! the work is done. The apps pick up where they left off when they start.

use std::path::PathBuf;
#[allow(unused_imports)]
use std::time::Duration;

/// A backup app that was running and was closed, with how to start it
/// again.
#[derive(Debug, Clone)]
pub struct Paused {
    pub name: &'static str,
    #[allow(dead_code)]
    relaunch: Relaunch,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
enum Relaunch {
    Exe(PathBuf),
    MacApp(&'static str),
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;

    /// (shown name, process image).
    const APPS: [(&str, &str); 3] = [("Google Drive", "GoogleDriveFS.exe"), ("OneDrive", "OneDrive.exe"), ("Dropbox", "Dropbox.exe")];

    fn cmd(program: &str) -> std::process::Command {
        let mut c = std::process::Command::new(program);
        c.creation_flags(CREATE_NO_WINDOW);
        c
    }

    /// Where the running app's program file is, so it can be started again.
    fn exe_path(image: &str) -> Option<PathBuf> {
        let stem = image.trim_end_matches(".exe");
        let out = cmd("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &format!("(Get-Process -Name '{stem}' -ErrorAction SilentlyContinue | Where-Object Path | Select-Object -First 1).Path")])
            .output()
            .ok()?;
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!p.is_empty()).then(|| PathBuf::from(p))
    }

    fn running(image: &str) -> bool {
        cmd("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {image}"), "/NH"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&image.to_lowercase()))
            .unwrap_or(false)
    }

    pub fn pause() -> Vec<Paused> {
        let mut out = Vec::new();
        for (name, image) in APPS {
            if !running(image) {
                continue;
            }
            let Some(exe) = exe_path(image) else { continue };
            if image == "OneDrive.exe" {
                // OneDrive has its own clean way to quit.
                let _ = cmd(&exe.to_string_lossy()).arg("/shutdown").output();
            } else {
                // Ask it to close first, like its Quit menu; then make sure.
                let _ = cmd("taskkill").args(["/IM", image, "/T"]).output();
            }
            for _ in 0..6 {
                if !running(image) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            if running(image) {
                let _ = cmd("taskkill").args(["/IM", image, "/T", "/F"]).output();
                std::thread::sleep(Duration::from_secs(1));
            }
            if !running(image) {
                out.push(Paused { name, relaunch: Relaunch::Exe(exe) });
            }
        }
        out
    }

    pub fn resume(paused: &[Paused]) {
        for p in paused {
            if let Relaunch::Exe(exe) = &p.relaunch {
                let mut c = if p.name == "OneDrive" {
                    // OneDrive needs /background so it stays in the tray instead of opening Explorer.
                    let mut cmd = std::process::Command::new(exe);
                    cmd.arg("/background");
                    cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
                    cmd
                } else {
                    // Through Explorer, like the Start menu: started as eSync's
                    // own child it would go down with whatever closes eSync's
                    // process group (an app update, a remote session ending).
                    let mut cmd = std::process::Command::new("explorer.exe");
                    cmd.arg(exe);
                    cmd.creation_flags(DETACHED_PROCESS);
                    cmd
                };
                if let Err(e) = c.spawn() {
                    eprintln!("[cloud] couldn't start {} again: {e}", p.name);
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    const APPS: [&str; 3] = ["Google Drive", "OneDrive", "Dropbox"];

    fn running(app: &str) -> bool {
        std::process::Command::new("osascript")
            .args(["-e", &format!("application \"{app}\" is running")])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "true")
            .unwrap_or(false)
    }

    pub fn pause() -> Vec<Paused> {
        let mut out = Vec::new();
        for app in APPS {
            if !running(app) {
                continue;
            }
            let _ = std::process::Command::new("osascript").args(["-e", &format!("quit app \"{app}\"")]).output();
            for _ in 0..20 {
                if !running(app) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            if !running(app) {
                out.push(Paused { name: app, relaunch: Relaunch::MacApp(app) });
            }
        }
        out
    }

    pub fn resume(paused: &[Paused]) {
        for p in paused {
            if let Relaunch::MacApp(app) = p.relaunch {
                let _ = std::process::Command::new("open").args(["-g", "-a", app]).status();
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::*;
    pub fn pause() -> Vec<Paused> {
        Vec::new()
    }
    pub fn resume(_: &[Paused]) {}
}

/// Resumes paused cloud apps automatically when dropped (including on early return or panic).
pub struct Guard(Vec<Paused>);

impl Guard {
    pub fn names(&self) -> Vec<String> {
        self.0.iter().map(|p| p.name.to_string()).collect()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            imp::resume(&self.0);
        }
    }
}

/// Close the cloud backup apps that are running, resuming them when the guard drops.
pub fn pause_guarded() -> Guard {
    Guard(imp::pause())
}

/// Close the cloud backup apps that are running. Returns the ones closed.
#[allow(dead_code)]
pub fn pause() -> Vec<Paused> {
    imp::pause()
}

/// Start again the apps [`pause`] closed.
#[allow(dead_code)]
pub fn resume(paused: &[Paused]) {
    imp::resume(paused)
}

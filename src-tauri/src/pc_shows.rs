// Each platform uses its own half.
#![allow(dead_code)]
//! DJ shows the computer records for the phone. The phone can't run the
//! studio voice (it needs a graphics card and gigabytes of models), so with
//! "Share with eSync on my phone" on, the PC records a show about once a day
//! (its intros in the DJ's own voice) into the library's `.esync` folder,
//! which Google Drive for desktop carries to Drive:
//!
//! - `dj-show-<made>.json`: the show (sets, songs, intros) and which clip
//!   speaks which line;
//! - `dj-<hash>.wav`: the spoken lines, named after their text.
//!
//! The phone brings the newest few down with its Drive check and plays one
//! it hasn't played yet; its own voice covers any line without a clip.

use crate::{err, CmdResult};
use rbsync_core::dj::Show;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

pub const SHOW_PREFIX: &str = "dj-show-";
/// Shows kept on each side.
pub const KEEP: usize = 3;
/// A show older than this isn't offered any more (its news is stale).
pub const MAX_AGE_SECS: i64 = 4 * 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clip {
    /// The line as written in the show.
    pub text: String,
    /// The clip's file name in the `.esync` folder.
    pub file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcShow {
    /// When the PC made it (seconds since 1970).
    pub made: i64,
    /// "studio" or "classic": which of the PC's voices spoke it.
    pub voice: String,
    pub show: Show,
    pub clips: Vec<Clip>,
}

/// A clip's file name, from the line it speaks.
pub fn clip_file(text: &str) -> String {
    format!("dj-{}.wav", &blake3::hash(text.trim().as_bytes()).to_hex()[..12])
}

pub fn show_file(made: i64) -> String {
    format!("{SHOW_PREFIX}{made}.json")
}

/// When a show file was made, from its name.
pub fn made_of(name: &str) -> Option<i64> {
    name.strip_prefix(SHOW_PREFIX)?.strip_suffix(".json")?.parse().ok()
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Write `bytes` beside `to` and swap it in, so Drive never uploads half a file.
fn write_whole(to: &Path, bytes: &[u8]) -> CmdResult<()> {
    let tmp = to.with_extension("partial");
    std::fs::write(&tmp, bytes).map_err(err)?;
    std::fs::rename(&tmp, to).map_err(err)
}

// ------------------------------------------------------------- the PC's side

/// A line in `pc-shows.log` (the app has no console to print to).
#[cfg(desktop)]
pub fn note(app: &AppHandle, msg: &str) {
    use std::io::Write;
    let Ok(dir) = crate::dirs::data(app) else { return };
    let p = dir.join("pc-shows.log");
    // Keep it small: start over past 64 KB.
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::remove_file(&p);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{} {msg}", now());
    }
}

/// Record a new show into `dir` (the `.esync` folder) when the newest one is
/// a day old (or there is none), and tidy old ones away. Only with the DJ's
/// voice set up: otherwise the phone's own voice is as good.
#[cfg(desktop)]
pub fn record_if_due(app: &AppHandle, dir: &Path) -> CmdResult<()> {
    use tauri::Manager;
    if !crate::voice::ready(app) {
        note(app, "skipped: the DJ's voice isn't set up or is turned off");
        return Ok(());
    }
    let newest = list(dir).into_iter().map(|(m, _)| m).max().unwrap_or(0);
    if now() - newest < 20 * 3600 {
        return Ok(());
    }
    // (The DJ loads the library itself when no page has yet.)
    let st = app.state::<crate::player::PlayerState>();
    let show = crate::dj::later_show(app, &st)?;
    note(app, &format!("recording a show: {} sets", show.sets.len()));
    let Some((opener, intros)) = crate::voice::speak_show(app, &show) else {
        note(app, "skipped: the voice spoke nothing");
        return Ok(());
    };
    let mut clips = Vec::new();
    let lines = std::iter::once((&show.opener, opener)).chain(show.sets.iter().map(|s| &s.intro).zip(intros));
    for (text, clip) in lines {
        let Some(clip) = clip else { continue };
        let file = clip_file(text);
        let to = dir.join(&file);
        if !to.is_file() {
            write_whole(&to, &std::fs::read(&clip).map_err(err)?)?;
        }
        clips.push(Clip { text: text.clone(), file });
    }
    let made = now();
    let pc = PcShow { made, voice: crate::voice::voice_kind(app), show, clips };
    write_whole(&dir.join(show_file(made)), &serde_json::to_vec_pretty(&pc).map_err(err)?)?;
    tidy(dir);
    note(app, &format!("recorded {} ({} spoken lines)", show_file(made), pc.clips.len()));
    Ok(())
}

/// The shows in a folder: (made, path), newest first.
fn list(dir: &Path) -> Vec<(i64, PathBuf)> {
    let mut v: Vec<(i64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| made_of(&e.file_name().to_string_lossy()).map(|m| (m, e.path())))
        .collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.0));
    v
}

fn read(p: &Path) -> Option<PcShow> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// Keep the newest few shows and the clips they use.
fn tidy(dir: &Path) {
    let mut used = std::collections::HashSet::new();
    for (k, (made, p)) in list(dir).into_iter().enumerate() {
        if k >= KEEP || now() - made > MAX_AGE_SECS {
            let _ = std::fs::remove_file(&p);
        } else if let Some(s) = read(&p) {
            used.extend(s.clips.into_iter().map(|c| c.file));
        }
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("dj-") && name.ends_with(".wav") && !used.contains(&name) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

// ----------------------------------------------------------- the phone's side

/// Where the phone keeps the shows it brought down.
pub fn local_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    let d = crate::dirs::data(app).map_err(err)?.join("pc-shows");
    std::fs::create_dir_all(&d).map_err(err)?;
    Ok(d)
}

/// Shows already played on the phone (by seed).
fn played_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(local_dir(app)?.join("played.json"))
}

fn played(app: &AppHandle) -> Vec<u64> {
    played_path(app).ok().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Note that `show` was played, if it's one of the PC's. (Matched by its
/// words: the page hands the seed back through JavaScript, which can round
/// a number this big.)
pub fn mark_played(app: &AppHandle, show: &Show) {
    let same = |s: &Show| s.opener == show.opener && s.sets.len() == show.sets.len() && s.sets.iter().zip(&show.sets).all(|(a, b)| a.intro == b.intro);
    let Some(seed) = local_shows(app).into_iter().find(|s| same(&s.show)).map(|s| s.show.seed) else { return };
    let mut p = played(app);
    if !p.contains(&seed) {
        p.push(seed);
        let keep = p.len().saturating_sub(20);
        p.drain(..keep);
        if let Ok(path) = played_path(app) {
            let _ = std::fs::write(path, serde_json::to_vec(&p).unwrap_or_default());
        }
    }
}

/// The shows on the phone with every clip present, newest first.
fn local_shows(app: &AppHandle) -> Vec<PcShow> {
    let Ok(dir) = local_dir(app) else { return vec![] };
    list(&dir).into_iter().filter_map(|(_, p)| read(&p)).filter(|s| s.clips.iter().all(|c| dir.join(&c.file).is_file())).collect()
}

/// The newest recorded show the phone hasn't played, if it's fresh enough.
pub fn next_show(app: &AppHandle) -> Option<PcShow> {
    let done = played(app);
    local_shows(app).into_iter().find(|s| !done.contains(&s.show.seed) && now() - s.made <= MAX_AGE_SECS)
}

/// Whether `p` is one of the PC's recorded lines.
pub fn is_clip(app: &AppHandle, p: &Path) -> bool {
    local_dir(app).is_ok_and(|d| p.starts_with(d))
}

/// The PC's recording of a line, if the phone has it.
pub fn clip_for(app: &AppHandle, text: &str) -> Option<PathBuf> {
    let p = local_dir(app).ok()?.join(clip_file(text));
    p.is_file().then_some(p)
}

/// After the phone's Drive check: what it should have, given the `.esync`
/// folder's files (name, size). Returns the shows to read and the files to
/// fetch; removes local files no longer wanted.
pub fn wanted<'a>(app: &AppHandle, remote: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut shows: Vec<(i64, &str)> = remote.filter_map(|n| made_of(n).map(|m| (m, n))).filter(|(m, _)| now() - m <= MAX_AGE_SECS).collect();
    shows.sort_by_key(|a| std::cmp::Reverse(a.0));
    shows.truncate(KEEP);
    let names: Vec<String> = shows.into_iter().map(|(_, n)| n.to_string()).collect();
    if let Ok(dir) = local_dir(app) {
        for (_, p) in list(&dir) {
            if !names.iter().any(|n| p.file_name().is_some_and(|f| f.to_string_lossy() == *n)) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    names
}

/// Remove clips no kept show uses.
pub fn tidy_local(app: &AppHandle) {
    if let Ok(dir) = local_dir(app) {
        tidy(&dir);
    }
}

#[derive(Serialize)]
pub struct PcShowView {
    made: i64,
    voice: String,
    show: Show,
}

/// For the DJ page on the phone: the PC's newest show not yet played.
#[tauri::command]
pub fn dj_pc_show(app: AppHandle) -> Option<PcShowView> {
    next_show(&app).map(|s| PcShowView { made: s.made, voice: s.voice, show: s.show })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(made_of(&show_file(1_765_000_000)), Some(1_765_000_000));
        assert_eq!(made_of("phone-library.db"), None);
        assert_eq!(clip_file(" Hello there "), clip_file("Hello there"));
        assert!(clip_file("x").starts_with("dj-") && clip_file("x").ends_with(".wav"));
    }
}

//! Optional transcoding through ffmpeg.
//!
//! The iPod Classic's DAC tops out at 16-bit/48 kHz, so hi-res FLAC can be
//! shrunk to CD quality (16-bit/44.1 kHz FLAC, roughly half the size or
//! less) with no audible loss on the device. A "portable" profile converts
//! lossless files to MP3 or Opus instead. Lossy sources are never
//! re-encoded.
//!
//! Output is cached on the PC under a key derived from the source's path,
//! size, modified time and the profile, so a file is only encoded once.

use crate::{Error, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// Copy files unchanged.
    #[default]
    Off,
    /// Hi-res FLAC/WAV/AIFF → 16-bit/44.1 kHz FLAC. CD-quality files are copied.
    FlacCd,
    /// Lossless → MP3 V0 (about 245 kbps).
    Mp3,
    /// Lossless → Opus 160 kbps.
    Opus,
}

impl Profile {
    pub fn output_ext(self) -> Option<&'static str> {
        match self {
            Profile::Off => None,
            Profile::FlacCd => Some("flac"),
            Profile::Mp3 => Some("mp3"),
            Profile::Opus => Some("opus"),
        }
    }
}

const LOSSLESS: &[&str] = &["flac", "wav", "aiff", "aif", "wv", "ape", "alac"];

fn ext_of(rel: &str) -> String {
    rel.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// Audio properties needed to decide whether to transcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AudioProps {
    pub bit_depth: Option<u8>,
    pub sample_rate: Option<u32>,
    pub duration_secs: u64,
}

pub fn probe(path: &Path) -> Option<AudioProps> {
    use lofty::file::AudioFile;
    let f = lofty::read_from_path(path).ok()?;
    let p = f.properties();
    Some(AudioProps { bit_depth: p.bit_depth(), sample_rate: p.sample_rate(), duration_secs: p.duration().as_secs() })
}

/// Whether `rel` should be transcoded under `profile`, given its properties.
pub fn needs_transcode(profile: Profile, rel: &str, props: Option<AudioProps>) -> bool {
    let ext = ext_of(rel);
    if !LOSSLESS.contains(&ext.as_str()) {
        return false; // never re-encode lossy files (or ALAC-in-.m4a; see below)
    }
    match profile {
        Profile::Off => false,
        Profile::Mp3 | Profile::Opus => true,
        Profile::FlacCd => match props {
            Some(p) => p.bit_depth.unwrap_or(16) > 16 || p.sample_rate.unwrap_or(44_100) > 48_000 || ext != "flac",
            None => ext != "flac",
        },
    }
}

/// Device-side extension for a transcoded file, if it changes.
pub fn target_ext(profile: Profile, rel: &str, props: Option<AudioProps>) -> Option<&'static str> {
    needs_transcode(profile, rel, props).then(|| profile.output_ext()).flatten()
}

/// Rough size of the output, for the preview's space estimate.
pub fn estimate_size(profile: Profile, src_size: u64, props: Option<AudioProps>) -> u64 {
    let p = props.unwrap_or_default();
    match profile {
        Profile::Off => src_size,
        Profile::FlacCd => {
            let depth = p.bit_depth.unwrap_or(16).max(16) as u64;
            let rate = p.sample_rate.unwrap_or(44_100).max(44_100) as u64;
            src_size * 16 * 44_100 / (depth * rate)
        }
        Profile::Mp3 => p.duration_secs * 245_000 / 8,
        Profile::Opus => p.duration_secs * 160_000 / 8,
    }
}

pub fn ffmpeg_args(profile: Profile, src: &Path, dst: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"].map(String::from).to_vec();
    a.push(src.display().to_string());
    a.extend(["-map_metadata", "0", "-map", "0:a:0"].map(String::from));
    match profile {
        Profile::FlacCd => a.extend(
            [
                "-map", "0:v?", "-c:v", "copy", "-c:a", "flac", "-compression_level", "8", "-sample_fmt", "s16", "-ar",
                "44100", "-af", "aresample=dither_method=triangular",
            ]
            .map(String::from),
        ),
        Profile::Mp3 => a.extend(["-map", "0:v?", "-c:v", "copy", "-c:a", "libmp3lame", "-q:a", "0", "-id3v2_version", "3"].map(String::from)),
        Profile::Opus => a.extend(["-vn", "-c:a", "libopus", "-b:a", "160k"].map(String::from)),
        Profile::Off => {}
    }
    a.extend(["-f", match profile {
        Profile::FlacCd => "flac",
        Profile::Mp3 => "mp3",
        Profile::Opus => "opus",
        Profile::Off => "null",
    }]
    .map(String::from));
    a.push(dst.display().to_string());
    a
}

/// Locate ffmpeg: on PATH, or where `winget` (Windows) or Homebrew (Mac)
/// puts it. Mac apps opened from the Dock don't get the Terminal's PATH, so
/// Homebrew's folders are checked by name.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Microsoft").join("WinGet").join("Links"));
    }
    if cfg!(target_os = "macos") {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file())
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Install ffmpeg with winget (Windows) or Homebrew (Mac, if it's
/// installed). Blocks until the installer exits.
pub fn install_ffmpeg() -> Result<()> {
    if cfg!(target_os = "macos") {
        let brew = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().map(PathBuf::from).find(|p| p.is_file());
        let Some(brew) = brew else {
            return Err(Error::Other("Install Homebrew (brew.sh) first, then try again; or install ffmpeg yourself.".into()));
        };
        let out = Command::new(brew).args(["install", "ffmpeg"]).env("HOMEBREW_NO_AUTO_UPDATE", "1").output()?;
        return if out.status.success() {
            Ok(())
        } else {
            Err(Error::Other(format!("Homebrew failed: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("").trim())))
        };
    }
    if !cfg!(windows) {
        return Err(Error::Other("Install ffmpeg with your package manager.".into()));
    }
    let out = hidden(&mut Command::new("winget"))
        .args(["install", "--id", "Gyan.FFmpeg", "-e", "--silent", "--accept-source-agreements", "--accept-package-agreements"])
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::Other(format!("winget failed: {}", String::from_utf8_lossy(&out.stdout).trim())))
    }
}

pub fn cache_key(src: &Path, profile: Profile) -> Result<String> {
    let meta = std::fs::metadata(src)?;
    let s = format!("{}|{}|{}|{:?}", src.display(), meta.len(), crate::scan::mtime_secs(&meta), profile);
    Ok(blake3::hash(s.as_bytes()).to_hex()[..24].to_string())
}

/// Encode `src` into the cache (if not already there) and return the
/// cached file's path.
pub fn transcode_cached(ffmpeg: &Path, profile: Profile, src: &Path, cache_dir: &Path) -> Result<PathBuf> {
    transcode_cached_cancellable(ffmpeg, profile, src, cache_dir, &|| false)
}

/// [`transcode_cached`], stopping ffmpeg part-way if `cancelled` turns true
/// (checked every 100 ms), so Cancel doesn't wait for a long encode.
pub fn transcode_cached_cancellable(ffmpeg: &Path, profile: Profile, src: &Path, cache_dir: &Path, cancelled: &dyn Fn() -> bool) -> Result<PathBuf> {
    use std::io::Read;
    let ext = profile.output_ext().ok_or_else(|| Error::Other("transcoding is off".into()))?;
    let out = cache_dir.join(format!("{}.{ext}", cache_key(src, profile)?));
    if out.exists() {
        return Ok(out);
    }
    std::fs::create_dir_all(cache_dir)?;
    let tmp = out.with_extension(format!("{ext}.part"));
    let mut child = hidden(&mut Command::new(ffmpeg))
        .args(ffmpeg_args(profile, src, &tmp))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // Drain stderr on a thread so a chatty ffmpeg can't block on a full pipe.
    let mut stderr = child.stderr.take().expect("piped");
    let log = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = log.join();
            let _ = std::fs::remove_file(&tmp);
            return Err(Error::Cancelled);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let log = log.join().unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::Other(format!("ffmpeg couldn't convert {}: {}", src.display(), log.trim())));
    }
    std::fs::rename(&tmp, &out)?;
    Ok(out)
}

/// Encode many files using every CPU core. `on_done` gets (finished, total).
/// Returns one result per input, in order.
pub fn transcode_all(
    ffmpeg: &Path,
    profile: Profile,
    sources: &[PathBuf],
    cache_dir: &Path,
    on_done: &(dyn Fn(usize, usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Vec<Result<PathBuf>> {
    let done = AtomicUsize::new(0);
    let total = sources.len();
    sources
        .par_iter()
        .map(|s| {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let r = transcode_cached(ffmpeg, profile, s, cache_dir);
            on_done(done.fetch_add(1, Ordering::SeqCst) + 1, total);
            r
        })
        .collect()
}

/// Decide which library files to transcode under `profile`, reading each
/// lossless file's properties in parallel.
pub fn plan_encodes(library_root: &Path, files: &[crate::scan::FileEntry], profile: Profile) -> std::collections::HashMap<String, crate::plan::Encode> {
    if profile == Profile::Off {
        return Default::default();
    }
    files
        .par_iter()
        .filter(|f| LOSSLESS.contains(&ext_of(&f.rel).as_str()))
        .filter_map(|f| {
            let path = f.rel.split('/').fold(library_root.to_path_buf(), |p, c| p.join(c));
            let props = probe(&path);
            needs_transcode(profile, &f.rel, props)
                .then(|| (f.rel.clone(), crate::plan::Encode { profile, est_size: estimate_size(profile, f.size, props) }))
        })
        .collect()
}

/// Delete cached encodes, oldest first, until the cache fits `max_bytes`.
pub fn trim_cache(cache_dir: &Path, max_bytes: u64) -> Result<u64> {
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(cache_dir)?
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            let used = m.accessed().or_else(|_| m.modified()).ok()?;
            Some((used, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    let mut freed = 0;
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        std::fs::remove_file(path)?;
        total -= len;
        freed += len;
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(bits: u8, rate: u32) -> Option<AudioProps> {
        Some(AudioProps { bit_depth: Some(bits), sample_rate: Some(rate), duration_secs: 200 })
    }

    #[test]
    fn decides_what_to_transcode() {
        assert!(needs_transcode(Profile::FlacCd, "a.flac", props(24, 96_000)));
        assert!(needs_transcode(Profile::FlacCd, "a.flac", props(24, 44_100)));
        assert!(!needs_transcode(Profile::FlacCd, "a.flac", props(16, 44_100)));
        assert!(needs_transcode(Profile::FlacCd, "a.wav", props(16, 44_100)));
        assert!(!needs_transcode(Profile::FlacCd, "a.mp3", None));
        assert!(needs_transcode(Profile::Mp3, "a.flac", props(16, 44_100)));
        assert!(!needs_transcode(Profile::Mp3, "a.ogg", None));
        assert!(!needs_transcode(Profile::Off, "a.flac", props(24, 192_000)));
        assert_eq!(target_ext(Profile::Opus, "x/a.FLAC", props(16, 44_100)), Some("opus"));
    }

    #[test]
    fn estimates() {
        assert_eq!(estimate_size(Profile::FlacCd, 300_000_000, props(24, 96_000)), 300_000_000 * 16 * 44_100 / (24 * 96_000));
        assert_eq!(estimate_size(Profile::Opus, 1, props(16, 44_100)), 200 * 20_000);
    }

    #[test]
    fn real_ffmpeg_round_trip() {
        let Some(ffmpeg) = find_ffmpeg() else {
            eprintln!("ffmpeg not installed; skipping");
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("hires.flac");
        let ok = Command::new(&ffmpeg)
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=2:sample_rate=96000", "-c:a", "flac", "-sample_fmt", "s32", "-y"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());
        let before = probe(&src).unwrap();
        assert_eq!(before.sample_rate, Some(96_000));
        assert!(needs_transcode(Profile::FlacCd, "hires.flac", Some(before)));

        let cache = d.path().join("cache");
        let results = transcode_all(&ffmpeg, Profile::FlacCd, std::slice::from_ref(&src), &cache, &|_, _| {}, &|| false);
        let out = results.into_iter().next().unwrap().unwrap();
        let after = probe(&out).unwrap();
        assert_eq!((after.bit_depth, after.sample_rate), (Some(16), Some(44_100)));
        // Second call hits the cache.
        assert_eq!(transcode_cached(&ffmpeg, Profile::FlacCd, &src, &cache).unwrap(), out);
    }
}

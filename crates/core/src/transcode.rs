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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// Copy files unchanged.
    #[default]
    Off,
    /// Hi-res FLAC/WAV/AIFF → 16-bit/44.1 kHz FLAC. CD-quality files are copied.
    FlacCd,
    /// Lossless → MP3 320 kbps (constant).
    #[serde(rename = "mp3_320")]
    Mp3_320,
    /// Lossless → MP3 V0 (about 245 kbps).
    Mp3,
    /// Lossless → MP3 V2 (about 190 kbps).
    Mp3V2,
    /// Lossless → MP3 V5 (about 130 kbps).
    Mp3V5,
    /// Lossless → MP3 V7 (about 100 kbps).
    Mp3V7,
    /// Lossless → AAC 256 kbps (.m4a).
    #[serde(rename = "aac_256")]
    Aac256,
    /// Lossless → AAC 192 kbps (.m4a).
    #[serde(rename = "aac_192")]
    Aac192,
    /// Lossless → AAC 128 kbps (.m4a).
    #[serde(rename = "aac_128")]
    Aac128,
    /// Lossless → Opus 160 kbps.
    Opus,
    /// Lossless → Opus 128 kbps.
    #[serde(rename = "opus_128")]
    Opus128,
    /// Lossless → Opus 96 kbps.
    #[serde(rename = "opus_96")]
    Opus96,
    /// Lossless → Opus 64 kbps.
    #[serde(rename = "opus_64")]
    Opus64,
}

/// Which encoder a lossy profile uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Mp3,
    Aac,
    Opus,
}

impl Profile {
    pub const ALL: [Profile; 14] = [
        Profile::Off,
        Profile::FlacCd,
        Profile::Mp3_320,
        Profile::Mp3,
        Profile::Mp3V2,
        Profile::Mp3V5,
        Profile::Mp3V7,
        Profile::Aac256,
        Profile::Aac192,
        Profile::Aac128,
        Profile::Opus,
        Profile::Opus128,
        Profile::Opus96,
        Profile::Opus64,
    ];

    pub fn output_ext(self) -> Option<&'static str> {
        match self {
            Profile::Off => None,
            Profile::FlacCd => Some("flac"),
            _ => self.codec().map(|c| match c {
                Codec::Mp3 => "mp3",
                Codec::Aac => "m4a",
                Codec::Opus => "opus",
            }),
        }
    }

    /// The lossy encoder, or `None` for copying and CD-quality FLAC.
    pub fn codec(self) -> Option<Codec> {
        match self {
            Profile::Off | Profile::FlacCd => None,
            Profile::Mp3_320 | Profile::Mp3 | Profile::Mp3V2 | Profile::Mp3V5 | Profile::Mp3V7 => Some(Codec::Mp3),
            Profile::Aac256 | Profile::Aac192 | Profile::Aac128 => Some(Codec::Aac),
            Profile::Opus | Profile::Opus128 | Profile::Opus96 | Profile::Opus64 => Some(Codec::Opus),
        }
    }

    /// Average bit rate of a lossy profile in kbps (VBR MP3s are typical
    /// averages for music, used for the space estimate).
    pub fn kbps(self) -> Option<u64> {
        Some(match self {
            Profile::Off | Profile::FlacCd => return None,
            Profile::Mp3_320 => 320,
            Profile::Mp3 => 245,
            Profile::Mp3V2 => 190,
            Profile::Mp3V5 => 130,
            Profile::Mp3V7 => 100,
            Profile::Aac256 => 256,
            Profile::Aac192 => 192,
            Profile::Aac128 => 128,
            Profile::Opus => 160,
            Profile::Opus128 => 128,
            Profile::Opus96 => 96,
            Profile::Opus64 => 64,
        })
    }

    /// The encoder settings for ffmpeg.
    fn encoder_args(self) -> Vec<&'static str> {
        match self {
            Profile::Off => vec![],
            Profile::FlacCd => vec![
                "-map", "0:v?", "-c:v", "copy", "-c:a", "flac", "-compression_level", "8", "-sample_fmt", "s16", "-ar", "44100", "-af",
                "aresample=dither_method=triangular",
            ],
            Profile::Mp3_320 => vec!["-map", "0:v?", "-c:v", "copy", "-c:a", "libmp3lame", "-b:a", "320k", "-id3v2_version", "3"],
            Profile::Mp3 => vec!["-map", "0:v?", "-c:v", "copy", "-c:a", "libmp3lame", "-q:a", "0", "-id3v2_version", "3"],
            Profile::Mp3V2 => vec!["-map", "0:v?", "-c:v", "copy", "-c:a", "libmp3lame", "-q:a", "2", "-id3v2_version", "3"],
            Profile::Mp3V5 => vec!["-map", "0:v?", "-c:v", "copy", "-c:a", "libmp3lame", "-q:a", "5", "-id3v2_version", "3"],
            Profile::Mp3V7 => vec!["-map", "0:v?", "-c:v", "copy", "-c:a", "libmp3lame", "-q:a", "7", "-id3v2_version", "3"],
            // Rockbox plays AAC-LC up to 48 kHz; cover art comes from the
            // album's cover.jpg, so the .m4a carries audio only.
            Profile::Aac256 => vec!["-vn", "-c:a", "aac", "-b:a", "256k", "-ar", "44100", "-movflags", "+faststart"],
            Profile::Aac192 => vec!["-vn", "-c:a", "aac", "-b:a", "192k", "-ar", "44100", "-movflags", "+faststart"],
            Profile::Aac128 => vec!["-vn", "-c:a", "aac", "-b:a", "128k", "-ar", "44100", "-movflags", "+faststart"],
            Profile::Opus => vec!["-vn", "-c:a", "libopus", "-b:a", "160k"],
            Profile::Opus128 => vec!["-vn", "-c:a", "libopus", "-b:a", "128k"],
            Profile::Opus96 => vec!["-vn", "-c:a", "libopus", "-b:a", "96k"],
            Profile::Opus64 => vec!["-vn", "-c:a", "libopus", "-b:a", "64k"],
        }
    }

    fn muxer(self) -> &'static str {
        match (self, self.codec()) {
            (Profile::FlacCd, _) => "flac",
            (_, Some(Codec::Mp3)) => "mp3",
            (_, Some(Codec::Aac)) => "ipod",
            (_, Some(Codec::Opus)) => "opus",
            _ => "null",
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
        Profile::FlacCd => match props {
            Some(p) => p.bit_depth.unwrap_or(16) > 16 || p.sample_rate.unwrap_or(44_100) > 48_000 || ext != "flac",
            None => ext != "flac",
        },
        _ => true,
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
        lossy => p.duration_secs * lossy.kbps().unwrap_or(0) * 1000 / 8,
    }
}

pub fn ffmpeg_args(profile: Profile, src: &Path, dst: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"].map(String::from).to_vec();
    a.push(src.display().to_string());
    a.extend(["-map_metadata", "0", "-map", "0:a:0"].map(String::from));
    a.extend(profile.encoder_args().into_iter().map(String::from));
    a.extend(["-f", profile.muxer()].map(String::from));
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

/// Install ffmpeg with winget (Windows), Homebrew (Mac, if it's
/// installed) or dnf (Fedora). Blocks until the installer exits.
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
    if cfg!(target_os = "linux") && Path::new("/usr/bin/dnf").is_file() {
        // Fedora: asks for the password in a window of the system's own.
        let out = Command::new("pkexec").args(["dnf", "install", "-y", "ffmpeg-free"]).output()?;
        return if out.status.success() {
            Ok(())
        } else {
            Err(Error::Other(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("the installer stopped").trim().to_string()))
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
    fn profile_names_are_stable() {
        // Saved settings and manifest variants use these names.
        let names: Vec<String> = Profile::ALL.iter().map(|p| serde_json::to_value(p).unwrap().as_str().unwrap().to_string()).collect();
        assert_eq!(
            names,
            [
                "off", "flac_cd", "mp3_320", "mp3", "mp3_v2", "mp3_v5", "mp3_v7", "aac_256", "aac_192", "aac_128", "opus", "opus_128", "opus_96",
                "opus_64"
            ]
        );
        assert_eq!(estimate_size(Profile::Aac128, 1, props(16, 44_100)), 200 * 16_000);
        assert_eq!(target_ext(Profile::Aac192, "a.flac", props(16, 44_100)), Some("m4a"));
        assert!(!needs_transcode(Profile::Opus64, "a.mp3", None));
    }

    #[test]
    fn real_ffmpeg_every_lossy_profile() {
        let Some(ffmpeg) = find_ffmpeg() else {
            eprintln!("ffmpeg not installed; skipping");
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("hires.flac");
        let ok = Command::new(&ffmpeg)
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=3:sample_rate=96000", "-c:a", "flac", "-sample_fmt", "s32"])
            .args(["-metadata", "title=Tone", "-metadata", "artist=Tester", "-metadata", "track=3", "-y"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());
        let cache = d.path().join("cache");
        for p in Profile::ALL.into_iter().filter(|p| p.codec().is_some()) {
            let out = transcode_cached(&ffmpeg, p, &src, &cache).unwrap_or_else(|e| panic!("{p:?}: {e}"));
            assert_eq!(out.extension().unwrap(), p.output_ext().unwrap());
            use lofty::file::TaggedFileExt;
            use lofty::tag::Accessor;
            let f = lofty::read_from_path(&out).unwrap_or_else(|e| panic!("{p:?}: {e}"));
            let tag = f.primary_tag().or_else(|| f.first_tag()).unwrap_or_else(|| panic!("{p:?}: no tags"));
            assert_eq!(tag.title().as_deref(), Some("Tone"), "{p:?}");
            assert_eq!(tag.artist().as_deref(), Some("Tester"), "{p:?}");
            assert_eq!(tag.track(), Some(3), "{p:?}");
            let props = probe(&out).unwrap();
            assert!(props.sample_rate.unwrap() <= 48_000, "{p:?}");
            assert!(props.duration_secs >= 2, "{p:?}");
        }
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

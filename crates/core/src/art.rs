//! Album art for Rockbox.
//!
//! Rockbox looks for `cover.jpg` in each track's folder. It decodes baseline
//! (non-progressive) JPEG only, and big images are slow to scale on the iPod,
//! so every cover is re-encoded as a baseline JPEG no larger than
//! `max_size` pixels on its longest side.
//!
//! Art comes from an image in the library folder (`cover.jpg`, `folder.png`,
//! ...), or from the parent folder for multi-disc albums, or failing that
//! from the first track's embedded picture. The library itself is never
//! modified: covers are rendered into a cache on the PC and copied to the
//! device.

use crate::manifest::{Manifest, Mapping};
use crate::sync::copy_atomic;
use crate::{Error, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use lofty::file::TaggedFileExt;
use lofty::picture::PictureType;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const COVER_NAME: &str = "cover.jpg";

/// Image files in an album folder, in order of preference.
const FOLDER_ART: &[&str] = &[
    "cover.jpg", "cover.jpeg", "cover.png", "folder.jpg", "folder.jpeg", "folder.png", "front.jpg", "front.jpeg",
    "front.png", "album.jpg", "album.png", "albumart.jpg", "cover.webp", "folder.webp",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArtOptions {
    /// Longest side in pixels. 300 fills the Classic's album art area in
    /// most themes; Rockbox scales down further if a theme asks for less.
    pub max_size: u32,
    pub quality: u8,
}

impl Default for ArtOptions {
    fn default() -> Self {
        Self { max_size: 300, quality: 90 }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArtSource {
    File { path: PathBuf },
    Embedded { path: PathBuf },
}

impl ArtSource {
    fn path(&self) -> &Path {
        match self {
            ArtSource::File { path } | ArtSource::Embedded { path } => path,
        }
    }
}

fn find_folder_art(dir: &Path) -> Option<PathBuf> {
    let entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.path()))
        .collect();
    FOLDER_ART.iter().find_map(|want| entries.iter().find(|(n, _)| n == want).map(|(_, p)| p.clone()))
}

/// Priority index if `name` is a recognized folder cover image (smaller is preferred).
pub fn folder_art_priority(name: &str) -> Option<usize> {
    let lower = name.to_lowercase();
    FOLDER_ART.iter().position(|want| *want == lower)
}

fn looks_like_disc_folder(dir: &Path) -> bool {
    let name = dir.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = name.trim();
    ["cd", "disc", "disk"].iter().any(|p| name.starts_with(p) && name[p.len()..].trim_start_matches([' ', '_', '-']).chars().next().is_some_and(|c| c.is_ascii_digit()))
}

/// Whether a library-relative folder path names a disc subfolder (e.g. `Artist/Album/Disc 1`).
pub fn is_disc_folder_name(dir_rel: &str) -> bool {
    looks_like_disc_folder(Path::new(dir_rel))
}

/// Pick the art for an album folder. `tracks` are that folder's audio files.
pub fn find_source(dir: &Path, tracks: &[PathBuf]) -> Option<ArtSource> {
    if let Some(path) = find_folder_art(dir) {
        return Some(ArtSource::File { path });
    }
    if looks_like_disc_folder(dir) {
        if let Some(path) = dir.parent().and_then(find_folder_art) {
            return Some(ArtSource::File { path });
        }
    }
    tracks.iter().find(|t| embedded_picture(t).is_some()).map(|t| ArtSource::Embedded { path: t.clone() })
}

/// The front cover embedded in an audio file (or its first picture).
pub fn embedded_picture(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let mut fallback = None;
    for tag in tagged.tags() {
        for pic in tag.pictures() {
            if pic.pic_type() == PictureType::CoverFront {
                return Some(pic.data().to_vec());
            }
            fallback.get_or_insert_with(|| pic.data().to_vec());
        }
    }
    fallback
}

/// Album folders (library-relative) with no cover anywhere: no image in the
/// folder (or its parent, for disc folders) and none embedded in any song.
pub fn folders_without_art(root: &Path, rels: &[&str]) -> Vec<String> {
    use rayon::prelude::*;
    let mut by_dir: std::collections::BTreeMap<String, Vec<PathBuf>> = std::collections::BTreeMap::new();
    for rel in rels {
        let dir = rel.rsplit_once('/').map_or("", |(d, _)| d).to_string();
        let path = rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
        by_dir.entry(dir).or_default().push(path);
    }
    let dirs: Vec<(String, Vec<PathBuf>)> = by_dir.into_iter().collect();
    let mut out: Vec<String> = dirs
        .par_iter()
        .filter(|(dir, files)| {
            let abs = dir.split('/').filter(|p| !p.is_empty()).fold(root.to_path_buf(), |p, part| p.join(part));
            find_source(&abs, files).is_none()
        })
        .map(|(d, _)| d.clone())
        .collect();
    out.sort();
    out
}

/// Decode, shrink and re-encode as a baseline JPEG.
pub fn render(src: &ArtSource, opts: ArtOptions) -> Result<Vec<u8>> {
    let bytes = match src {
        ArtSource::File { path } => std::fs::read(path)?,
        ArtSource::Embedded { path } => {
            embedded_picture(path).ok_or_else(|| Error::Other(format!("no picture in {}", path.display())))?
        }
    };
    render_bytes(&bytes, opts)
}

pub fn render_bytes(bytes: &[u8], opts: ArtOptions) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes).map_err(|e| Error::Other(format!("can't read image: {e}")))?;
    let img = if img.width().max(img.height()) > opts.max_size {
        img.resize(opts.max_size, opts.max_size, FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Vec::new();
    // JpegEncoder writes baseline JPEG, which is what Rockbox can decode.
    JpegEncoder::new_with_quality(&mut out, opts.quality)
        .encode_image(&img.to_rgb8())
        .map_err(|e| Error::Other(format!("can't encode JPEG: {e}")))?;
    Ok(out)
}

/// A fingerprint of the art source and options, so unchanged covers are
/// skipped on later syncs.
fn signature(src: &ArtSource, opts: ArtOptions) -> Result<String> {
    let meta = std::fs::metadata(src.path())?;
    let s = format!(
        "{:?}|{}|{}|{}|{}",
        src,
        meta.len(),
        crate::scan::mtime_secs(&meta),
        opts.max_size,
        opts.quality
    );
    Ok(blake3::hash(s.as_bytes()).to_hex()[..20].to_string())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArtReport {
    pub written: usize,
    pub unchanged: usize,
    /// Album folders (library-relative) with no art anywhere.
    pub missing: Vec<String>,
    pub failed: Vec<(String, String)>,
}

/// Group synced tracks by album folder: library dir -> (device dir, tracks).
fn albums(mappings: &[Mapping]) -> BTreeMap<String, (String, Vec<String>)> {
    let mut out: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    let parent = |p: &str| p.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
    for m in mappings {
        let name = m.src_rel.rsplit('/').next().unwrap_or("").to_lowercase();
        if !crate::scan::is_audio(&name) {
            continue;
        }
        let entry = out.entry(parent(&m.src_rel)).or_insert_with(|| (parent(&m.dev_rel), Vec::new()));
        entry.1.push(m.src_rel.clone());
    }
    out
}

/// Write `cover.jpg` into every synced album folder on the device whose art
/// is missing or out of date. `cache_dir` holds rendered covers on the PC.
pub fn sync_art(
    library_root: &Path,
    device_root: &Path,
    manifest: &Manifest,
    cache_dir: &Path,
    opts: ArtOptions,
    cancelled: &dyn Fn() -> bool,
) -> Result<ArtReport> {
    std::fs::create_dir_all(cache_dir)?;
    let mut report = ArtReport::default();
    let join = |root: &Path, rel: &str| rel.split('/').filter(|c| !c.is_empty()).fold(root.to_path_buf(), |p, c| p.join(c));

    for (src_dir, (dev_dir, tracks)) in albums(&manifest.mappings()?) {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let lib_dir = join(library_root, &src_dir);
        let track_paths: Vec<PathBuf> = tracks.iter().map(|t| join(library_root, t)).collect();
        let Some(src) = find_source(&lib_dir, &track_paths) else {
            report.missing.push(src_dir);
            continue;
        };
        let result = (|| -> Result<bool> {
            let sig = signature(&src, opts)?;
            let key = format!("art:{}", crate::fatname::fat_key(&dev_dir));
            let dest = join(device_root, &dev_dir).join(COVER_NAME);
            if manifest.get_kv(&key)?.as_deref() == Some(sig.as_str()) && dest.exists() {
                return Ok(false);
            }
            let cached = cache_dir.join(format!("{sig}.jpg"));
            if !cached.exists() {
                let tmp = cache_dir.join(format!("{sig}.tmp"));
                std::fs::write(&tmp, render(&src, opts)?)?;
                std::fs::rename(&tmp, &cached)?;
            }
            copy_atomic(&cached, &dest, false, &mut |_| true)?;
            manifest.set_kv(&key, &sig)?;
            Ok(true)
        })();
        match result {
            Ok(true) => report.written += 1,
            Ok(false) => report.unchanged += 1,
            Err(e) => report.failed.push((src_dir, e.to_string())),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// SOF0 (0xFFC0) marks a baseline JPEG; SOF2 (0xFFC2) a progressive one.
    fn is_baseline(jpeg: &[u8]) -> bool {
        jpeg.windows(2).any(|w| w == [0xFF, 0xC0]) && !jpeg.windows(2).any(|w| w == [0xFF, 0xC2])
    }

    #[test]
    fn renders_small_baseline_jpeg() {
        let out = render_bytes(&png(1200, 1000), ArtOptions::default()).unwrap();
        assert!(is_baseline(&out));
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (300, 250));
    }

    #[test]
    fn finds_folders_without_art() {
        let lib = tempfile::tempdir().unwrap();
        for d in ["A/With", "A/Without", "B/Box/Disc 1"] {
            std::fs::create_dir_all(lib.path().join(d)).unwrap();
            std::fs::write(lib.path().join(d).join("01.flac"), b"x").unwrap();
        }
        std::fs::write(lib.path().join("A/With/folder.jpg"), b"x").unwrap();
        std::fs::write(lib.path().join("B/Box/cover.png"), b"x").unwrap();
        let got = folders_without_art(lib.path(), &["A/With/01.flac", "A/Without/01.flac", "B/Box/Disc 1/01.flac"]);
        assert_eq!(got, vec!["A/Without".to_string()]);
    }

    #[test]
    fn source_preference_and_disc_folders() {
        let d = tempfile::tempdir().unwrap();
        let album = d.path().join("Album");
        std::fs::create_dir_all(album.join("CD1")).unwrap();
        std::fs::write(album.join("Folder.PNG"), png(10, 10)).unwrap();
        assert_eq!(find_source(&album.join("CD1"), &[]), Some(ArtSource::File { path: album.join("Folder.PNG") }));
        std::fs::write(album.join("cover.jpg"), b"x").unwrap();
        assert_eq!(find_source(&album, &[]), Some(ArtSource::File { path: album.join("cover.jpg") }));
        assert!(looks_like_disc_folder(Path::new("Disc 2")));
        assert!(!looks_like_disc_folder(Path::new("Discovery")));
    }

    #[test]
    fn writes_covers_once() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("A/B")).unwrap();
        std::fs::write(lib.path().join("A/B/01.flac"), b"audio").unwrap();
        std::fs::write(lib.path().join("A/B/front.png"), png(800, 800)).unwrap();
        std::fs::create_dir_all(lib.path().join("A/NoArt")).unwrap();
        std::fs::write(lib.path().join("A/NoArt/01.flac"), b"audio").unwrap();
        let m = Manifest::in_memory().unwrap();
        for (s, d) in [("A/B/01.flac", "Music/A/B/01.flac"), ("A/NoArt/01.flac", "Music/A/NoArt/01.flac")] {
            m.upsert(&Mapping { src_rel: s.into(), dev_rel: d.into(), src_size: 5, src_mtime: 0, dev_size: 5, dev_mtime: 0, hash: None, variant: "copy".into() }).unwrap();
        }
        let r = sync_art(lib.path(), dev.path(), &m, cache.path(), ArtOptions::default(), &|| false).unwrap();
        assert_eq!(r.written, 1);
        assert_eq!(r.missing, vec!["A/NoArt".to_string()]);
        assert!(is_baseline(&std::fs::read(dev.path().join("Music/A/B/cover.jpg")).unwrap()));
        let r = sync_art(lib.path(), dev.path(), &m, cache.path(), ArtOptions::default(), &|| false).unwrap();
        assert_eq!((r.written, r.unchanged), (0, 1));
    }
}

/// The cover's strongest colours, as hues (0..1), most prominent first:
/// for lighting that matches the album. Pixels are weighed by how
/// colourful and bright they are, so grey and black barely count. None for
/// a cover with no real colour (black and white, or greys).
pub fn cover_hues(src: &ArtSource, max: usize) -> Option<Vec<f32>> {
    let bytes = match src {
        ArtSource::File { path } => std::fs::read(path).ok()?,
        ArtSource::Embedded { path } => embedded_picture(path)?,
    };
    let img = image::load_from_memory(&bytes).ok()?.thumbnail(48, 48).to_rgb8();
    hues_of(img.pixels().map(|p| p.0), max)
}

/// The colour-weighted hue histogram behind [`cover_hues`].
pub fn hues_of(pixels: impl Iterator<Item = [u8; 3]>, max: usize) -> Option<Vec<f32>> {
    const BINS: usize = 36;
    let mut hist = [0f32; BINS];
    let mut total = 0f32;
    for [r, g, b] in pixels {
        let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        let c = hi - lo;
        total += 1.0;
        if c < 0.12 || hi < 0.15 {
            continue;
        }
        let h = if hi == r {
            ((g - b) / c).rem_euclid(6.0)
        } else if hi == g {
            (b - r) / c + 2.0
        } else {
            (r - g) / c + 4.0
        } / 6.0;
        hist[((h * BINS as f32) as usize).min(BINS - 1)] += c * c * hi;
    }
    let colourful: f32 = hist.iter().sum();
    if total == 0.0 || colourful / total < 0.01 {
        return None;
    }
    // Smooth over neighbours, then take peaks at least 40 degrees apart.
    let sm: Vec<f32> = (0..BINS).map(|i| hist[(i + BINS - 1) % BINS] * 0.5 + hist[i] + hist[(i + 1) % BINS] * 0.5).collect();
    let mut order: Vec<usize> = (0..BINS).collect();
    order.sort_by(|a, b| sm[*b].total_cmp(&sm[*a]));
    let mut out: Vec<usize> = Vec::new();
    for i in order {
        if out.len() >= max || sm[i] < sm[out.first().copied().unwrap_or(i)] * 0.08 {
            break;
        }
        if out.iter().all(|&j| {
            let d = (i as i32 - j as i32).rem_euclid(BINS as i32);
            d.min(BINS as i32 - d) >= 4
        }) {
            out.push(i);
        }
    }
    Some(out.into_iter().map(|i| (i as f32 + 0.5) / BINS as f32).collect())
}

#[cfg(test)]
mod hue_tests {
    use super::hues_of;

    #[test]
    fn finds_the_main_colours_and_ignores_grey() {
        // Mostly red, some blue, lots of grey.
        let px = std::iter::repeat_n([220u8, 20, 30], 300)
            .chain(std::iter::repeat_n([20, 40, 230], 100))
            .chain(std::iter::repeat_n([128, 128, 128], 1000));
        let h = hues_of(px, 3).unwrap();
        assert!(h[0] < 0.03 || h[0] > 0.95, "{h:?}");
        assert!((h[1] - 0.64).abs() < 0.05, "{h:?}");
        assert!(hues_of(std::iter::repeat_n([90u8, 90, 90], 500), 3).is_none());
    }
}

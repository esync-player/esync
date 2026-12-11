//! Rockbox theme library: import, validate, install, activate, revert.
//!
//! A Rockbox theme is a tree under `.rockbox/`:
//!
//! ```text
//! .rockbox/themes/<name>.cfg      settings the theme applies (wps:, sbs:, font:, ...)
//! .rockbox/wps/<name>.wps|.sbs|.fms   skin files
//! .rockbox/wps/<name>/...         images the skins reference
//! .rockbox/fonts/*.fnt  .rockbox/icons/*.bmp  .rockbox/backdrops/*.bmp
//! ```
//!
//! Themes are kept in a library folder on the PC (one subfolder per
//! imported package, each holding its own `.rockbox/`). Installing copies
//! the tree onto the device; activating merges the theme's `.cfg` into
//! `config.cfg` after backing it up, so it can be reverted.

use crate::device::{rockbox_dir, RockboxConfig};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// iPod Classic (Rockbox target ipod6g) screen.
pub const SCREEN_W: u32 = 320;
pub const SCREEN_H: u32 = 240;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeInfo {
    /// The `.cfg` file's stem, which is what Rockbox shows.
    pub name: String,
    /// Package folder in the library (contains `.rockbox/`).
    pub package: PathBuf,
    pub issues: Vec<Issue>,
    /// Ships with the app (can't be removed from the library).
    #[serde(default)]
    pub builtin: bool,
    /// PNG thumbnail (from a preview image or the backdrop), if any.
    #[serde(skip)]
    pub preview_png: Option<Vec<u8>>,
    /// A second thumbnail of the menu screen (`preview-menu.png`), if any.
    #[serde(skip)]
    pub preview_menu_png: Option<Vec<u8>>,
}

impl ThemeInfo {
    pub fn cfg_path(&self) -> PathBuf {
        self.package.join(".rockbox").join("themes").join(format!("{}.cfg", self.name))
    }
    pub fn is_valid(&self) -> bool {
        !self.issues.iter().any(|i| i.severity == Severity::Error)
    }
}

/// Map a Rockbox absolute path (`/.rockbox/wps/x.wps`) onto a package or
/// device root.
fn resolve(root: &Path, rb_path: &str) -> PathBuf {
    rb_path.trim_start_matches('/').split('/').filter(|c| !c.is_empty()).fold(root.to_path_buf(), |p, c| p.join(c))
}

fn safe_name(s: &str) -> String {
    crate::fatname::sanitize_component(s)
}

/// Import a theme `.zip`. Returns the themes it contained.
pub fn import_zip(zip_path: &Path, library: &Path) -> Result<Vec<ThemeInfo>> {
    let file = std::fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| Error::Other(format!("not a valid zip: {e}")))?;
    let stem = zip_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "theme".into());
    let dest = unique_dir(library, &safe_name(&stem));
    std::fs::create_dir_all(&dest)?;

    // Some zips wrap everything in a top folder; find the `.rockbox` prefix.
    let names: Vec<String> = zip.file_names().map(str::to_string).collect();
    let prefix = names
        .iter()
        .find_map(|n| n.find(".rockbox/").map(|i| n[..i].to_string()))
        .ok_or_else(|| Error::Other("this zip has no .rockbox folder, so it isn't a Rockbox theme".into()))?;

    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| Error::Other(e.to_string()))?;
        // enclosed_name rejects absolute paths and `..` (zip-slip).
        let Some(rel) = entry.enclosed_name() else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let Some(inner) = rel.strip_prefix(&prefix) else { continue };
        if !inner.starts_with(".rockbox/") || entry.is_dir() {
            continue;
        }
        let out = resolve(&dest, inner);
        std::fs::create_dir_all(out.parent().expect("has parent"))?;
        let mut f = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut f)?;
    }
    // A preview image next to the .rockbox folder, if the zip has one.
    for n in &names {
        let lower = n.to_lowercase();
        if n.starts_with(&prefix) && !n[prefix.len()..].contains('/') && (lower.ends_with(".png") || lower.ends_with(".jpg")) {
            if let Ok(mut e) = zip.by_name(n) {
                let mut f = std::fs::File::create(dest.join("preview.img"))?;
                std::io::copy(&mut e, &mut f)?;
                break;
            }
        }
    }
    let themes = list_package(&dest)?;
    if themes.is_empty() {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(Error::Other("no theme .cfg found in .rockbox/themes".into()));
    }
    Ok(themes)
}

/// Import a theme folder (containing `.rockbox/`), e.g. one Claude generated.
pub fn import_folder(src: &Path, library: &Path) -> Result<Vec<ThemeInfo>> {
    let root = if src.join(".rockbox").is_dir() { src.to_path_buf() } else { return Err(Error::Other("folder has no .rockbox subfolder".into())) };
    let name = src.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "theme".into());
    let dest = unique_dir(library, &safe_name(&name));
    copy_tree(&root.join(".rockbox"), &dest.join(".rockbox"))?;
    for p in ["preview.png", "preview.jpg"] {
        if root.join(p).exists() {
            std::fs::copy(root.join(p), dest.join("preview.img"))?;
        }
    }
    list_package(&dest)
}

fn unique_dir(parent: &Path, name: &str) -> PathBuf {
    let mut p = parent.join(name);
    let mut n = 2;
    while p.exists() {
        p = parent.join(format!("{name} ({n})"));
        n += 1;
    }
    p
}

fn copy_tree(from: &Path, to: &Path) -> Result<Vec<PathBuf>> {
    let mut written = Vec::new();
    for e in walkdir::WalkDir::new(from).into_iter().flatten() {
        let rel = e.path().strip_prefix(from).expect("child of root");
        let dst = to.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&dst)?;
        } else if e.file_type().is_file() {
            std::fs::create_dir_all(dst.parent().expect("has parent"))?;
            std::fs::copy(e.path(), &dst)?;
            written.push(dst);
        }
    }
    Ok(written)
}

/// The themes that ship with the app (from the repository's
/// `firmware/themes/`), then the ones the person imported.
pub fn list_all(builtin: &Path, library: &Path, device_root: Option<&Path>) -> Result<Vec<ThemeInfo>> {
    let mut out = list(builtin, device_root)?;
    for t in &mut out {
        t.builtin = true;
    }
    out.extend(list(library, device_root)?);
    Ok(out)
}

/// All themes in the library.
pub fn list(library: &Path, device_root: Option<&Path>) -> Result<Vec<ThemeInfo>> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(library) {
        let mut pkgs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.join(".rockbox").is_dir()).collect();
        pkgs.sort();
        for p in pkgs {
            let mut themes = list_package(&p)?;
            if let Some(dev) = device_root {
                for t in &mut themes {
                    t.issues = validate(&t.package, &t.name, Some(dev));
                }
            }
            out.extend(themes);
        }
    }
    Ok(out)
}

fn list_package(package: &Path) -> Result<Vec<ThemeInfo>> {
    let dir = package.join(".rockbox").join("themes");
    let mut cfgs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cfg"))).collect())
        .unwrap_or_default();
    cfgs.sort();
    Ok(cfgs
        .into_iter()
        .map(|cfg| {
            let name = cfg.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            ThemeInfo {
                issues: validate(package, &name, None),
                preview_png: preview(package, &name),
                preview_menu_png: thumbnail(&package.join("preview-menu.png")),
                builtin: false,
                name,
                package: package.to_path_buf(),
            }
        })
        .collect())
}

/// `key: value` pairs from a theme cfg.
pub fn read_cfg(path: &Path) -> Result<Vec<(String, String)>> {
    let text = crate::playlist::decode(&std::fs::read(path)?);
    Ok(text
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .filter(|(k, _)| !k.is_empty())
        .collect())
}

/// Settings whose value is a file on the device.
const FILE_KEYS: &[&str] = &[
    "wps", "sbs", "fms", "rwps", "rsbs", "rfms", "font", "backdrop", "iconset", "viewers iconset", "remote iconset",
    "remote viewers iconset", "selector image", "glyphs",
];

/// Check a theme for problems on the iPod Classic. With `device_root`,
/// files the theme expects on the device (e.g. stock fonts) are looked for
/// there too.
pub fn validate(package: &Path, name: &str, device_root: Option<&Path>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let err = |m: String| Issue { severity: Severity::Error, message: m };
    let warn = |m: String| Issue { severity: Severity::Warning, message: m };
    let cfg = package.join(".rockbox").join("themes").join(format!("{name}.cfg"));
    let entries = match read_cfg(&cfg) {
        Ok(e) => e,
        Err(e) => return vec![err(format!("can't read {name}.cfg: {e}"))],
    };
    let exists = |rb: &str| resolve(package, rb).exists() || device_root.is_some_and(|d| resolve(d, rb).exists());

    for (k, v) in &entries {
        if !FILE_KEYS.contains(&k.as_str()) || v == "-" || v.is_empty() {
            continue;
        }
        if !v.starts_with("/.rockbox/") {
            issues.push(warn(format!("{k}: {v} is outside /.rockbox, so it may not be found")));
            continue;
        }
        if !exists(v) {
            let what = if k == "font" { "Font" } else if k.contains("iconset") { "Icon set" } else { "File" };
            issues.push(err(format!("{what} {v} is missing")));
        }
        if k == "backdrop" {
            if let Some((w, h)) = image_size(&resolve(package, v)) {
                if (w, h) != (SCREEN_W, SCREEN_H) {
                    issues.push(warn(format!("Backdrop is {w}×{h}; the iPod Classic screen is {SCREEN_W}×{SCREEN_H}")));
                }
            }
        }
    }

    for (k, v) in &entries {
        let is_skin = ["wps", "sbs", "fms"].contains(&k.as_str());
        if !is_skin || !v.starts_with("/.rockbox/") {
            continue;
        }
        let skin_path = resolve(package, v);
        let Ok(bytes) = std::fs::read(&skin_path) else { continue };
        let text = crate::playlist::decode(&bytes);
        let skin_stem = skin_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let image_dir = format!("/.rockbox/wps/{skin_stem}/");
        for issue in check_skin(&text, k) {
            issues.push(issue);
        }
        for img in skin_images(&text) {
            let rb = format!("{image_dir}{img}");
            if !exists(&rb) {
                issues.push(err(format!("{k} skin uses {img}, which is missing from {image_dir}")));
            } else if let Some((w, h)) = image_size(&resolve(package, &rb)) {
                if w > SCREEN_W || h > SCREEN_H * 64 {
                    issues.push(warn(format!("{img} is {w}×{h}, wider than the {SCREEN_W}px screen")));
                }
            }
        }
        for font in skin_fonts(&text) {
            let rb = format!("/.rockbox/fonts/{font}");
            if !exists(&rb) {
                issues.push(err(format!("{k} skin loads font {font}, which isn't in the theme or on the iPod")));
            }
        }
    }
    let mut seen = BTreeSet::new();
    issues.retain(|i| seen.insert(i.message.clone()));
    issues
}

/// Arguments of every `%tag(...)` occurrence in a skin.
fn tag_args<'a>(text: &'a str, tag: &str) -> Vec<Vec<&'a str>> {
    let needle = format!("%{tag}(");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(&needle) {
        // Skip escaped %%.
        let escaped = i > 0 && rest.as_bytes()[i - 1] == b'%';
        let after = &rest[i + needle.len()..];
        if let Some(end) = after.find(')') {
            if !escaped {
                out.push(after[..end].split(',').map(str::trim).collect());
            }
            rest = &after[end..];
        } else {
            break;
        }
    }
    out
}

/// Image files a skin loads: `%xl(id,file,...)`, `%X(file)`, `%x(id,file,...)`.
pub fn skin_images(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for tag in ["xl", "x"] {
        for a in tag_args(text, tag) {
            if let Some(f) = a.get(1).filter(|f| f.contains('.')) {
                out.insert(f.to_string());
            }
        }
    }
    for a in tag_args(text, "X") {
        if let Some(f) = a.first().filter(|f| f.contains('.') && **f != "-") {
            out.insert(f.to_string());
        }
    }
    out
}

/// Fonts a skin loads with `%Fl(id,file,...)`.
pub fn skin_fonts(text: &str) -> BTreeSet<String> {
    tag_args(text, "Fl").into_iter().filter_map(|a| a.get(1).map(|f| f.to_string())).collect()
}

/// Viewports must fit the screen: `%V(x,y,w,h,font)` / `%Vl(id,x,y,w,h,font)`.
fn check_skin(text: &str, kind: &str) -> Vec<Issue> {
    let mut issues = Vec::new();
    let num = |s: &str| s.parse::<i64>().ok();
    let mut check = |a: &[&str]| {
        if a.len() < 4 {
            return;
        }
        // Negative x/y count from the right/bottom edge.
        let from_edge = |v: i64, size: u32| if v < 0 { size as i64 + v } else { v };
        let (x, y) = (from_edge(num(a[0]).unwrap_or(0), SCREEN_W), from_edge(num(a[1]).unwrap_or(0), SCREEN_H));
        let w = if a[2] == "-" { Some(SCREEN_W as i64 - x) } else { num(a[2]) };
        let h = if a[3] == "-" { Some(SCREEN_H as i64 - y) } else { num(a[3]) };
        if x < 0 || y < 0 || w.is_some_and(|w| x + w > SCREEN_W as i64) || h.is_some_and(|h| y + h > SCREEN_H as i64) {
            issues.push(Issue {
                severity: Severity::Warning,
                message: format!("{kind} viewport ({}) goes past the {SCREEN_W}×{SCREEN_H} screen; this theme may be for another device", a[..4].join(",")),
            });
        }
    };
    for a in tag_args(text, "V") {
        check(&a);
    }
    for tag in ["Vl", "Vi"] {
        for a in tag_args(text, tag) {
            if a.len() > 1 {
                check(&a[1..]);
            }
        }
    }
    issues
}

fn image_size(p: &Path) -> Option<(u32, u32)> {
    image::image_dimensions(p).ok()
}

/// Thumbnail: a preview image if the package has one, else the backdrop.
pub fn preview(package: &Path, name: &str) -> Option<Vec<u8>> {
    let candidates = {
        let mut v = vec![package.join("preview.img"), package.join("preview.png")];
        if let Ok(cfg) = read_cfg(&package.join(".rockbox").join("themes").join(format!("{name}.cfg"))) {
            if let Some((_, b)) = cfg.iter().find(|(k, v)| k == "backdrop" && v != "-") {
                v.push(resolve(package, b));
            }
        }
        v
    };
    candidates.iter().find_map(|c| thumbnail(c))
}

fn thumbnail(path: &Path) -> Option<Vec<u8>> {
    let img = image::open(path).ok()?.thumbnail(SCREEN_W, SCREEN_H);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Copy the theme's files onto the device. Returns how many were written.
pub fn install(theme: &ThemeInfo, device_root: &Path) -> Result<usize> {
    if !crate::device::is_rockbox(device_root) {
        return Err(Error::NotRockbox(device_root.display().to_string()));
    }
    Ok(copy_tree(&theme.package.join(".rockbox"), &rockbox_dir(device_root))?.len())
}

const REVERT_FILE: &str = "theme-revert.txt";

/// Install, then apply the theme's settings to `config.cfg`. The previous
/// config is backed up first; [`revert`] restores it. Rockbox reads
/// `config.cfg` at boot, so the change shows after the iPod restarts.
pub fn activate(theme: &ThemeInfo, device_root: &Path) -> Result<()> {
    let issues = validate(&theme.package, &theme.name, Some(device_root));
    if let Some(i) = issues.iter().find(|i| i.severity == Severity::Error) {
        return Err(Error::Other(format!("{} can't be activated: {}", theme.name, i.message)));
    }
    install(theme, device_root)?;
    let mut cfg = RockboxConfig::load(device_root)?;
    for (k, v) in read_cfg(&theme.cfg_path())? {
        cfg.set(&k, &v);
    }
    let backup = cfg.save(device_root)?;
    let dir = rockbox_dir(device_root).join("rbsync-backup");
    std::fs::create_dir_all(&dir)?;
    // Only remember the config from before the first activation, so
    // "revert" goes back to the person's own setup, not the last theme.
    let revert = dir.join(REVERT_FILE);
    if let (Some(b), false) = (backup, revert.exists()) {
        std::fs::write(revert, b.display().to_string())?;
    }
    Ok(())
}

/// Restore `config.cfg` from before the first theme was activated.
pub fn revert(device_root: &Path) -> Result<()> {
    let dir = rockbox_dir(device_root).join("rbsync-backup");
    let marker = dir.join(REVERT_FILE);
    let backup = PathBuf::from(std::fs::read_to_string(&marker).map_err(|_| Error::Other("no theme change to revert".into()))?.trim());
    let text = std::fs::read_to_string(&backup)?;
    RockboxConfig::parse(&text).save(device_root)?;
    std::fs::remove_file(marker)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn bmp(path: &Path, w: u32, h: u32) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbImage::new(w, h).save(path).unwrap();
    }

    fn make_zip(dir: &Path) -> PathBuf {
        let zp = dir.join("Midnight.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        let mut add = |name: &str, data: &[u8]| {
            z.start_file(name, o).unwrap();
            z.write_all(data).unwrap();
        };
        add("Midnight/.rockbox/themes/Midnight.cfg", b"wps: /.rockbox/wps/Midnight.wps\nfont: /.rockbox/fonts/15-Adobe-Helvetica.fnt\nbackdrop: /.rockbox/backdrops/Midnight.bmp\nforeground color: FFFFFF\n");
        add("Midnight/.rockbox/wps/Midnight.wps", b"%X(bg.bmp)\n%xl(A,play.bmp,0,0)\n%V(0,0,320,240,1)\n%Fl(2,08-Rockfont.fnt)\n%V(10,200,400,-,-)\n");
        add("Midnight/.rockbox/wps/Midnight/play.bmp", &{
            let d = tempfile::tempdir().unwrap();
            let p = d.path().join("p.bmp");
            bmp(&p, 20, 20);
            std::fs::read(p).unwrap()
        });
        add("Midnight/.rockbox/backdrops/Midnight.bmp", &{
            let d = tempfile::tempdir().unwrap();
            let p = d.path().join("b.bmp");
            bmp(&p, 220, 176);
            std::fs::read(p).unwrap()
        });
        add("../evil.txt", b"zip slip");
        z.finish().unwrap();
        zp
    }

    #[test]
    fn imports_and_validates_zip() {
        let d = tempfile::tempdir().unwrap();
        let lib = d.path().join("lib");
        let themes = import_zip(&make_zip(d.path()), &lib).unwrap();
        assert_eq!(themes.len(), 1);
        let t = &themes[0];
        assert_eq!(t.name, "Midnight");
        assert!(!d.path().join("evil.txt").exists());
        assert!(t.preview_png.is_some());
        let msgs: Vec<&str> = t.issues.iter().map(|i| i.message.as_str()).collect();
        assert!(msgs.iter().any(|m| m.contains("15-Adobe-Helvetica.fnt is missing")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("bg.bmp")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("08-Rockfont.fnt")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("Backdrop is 220×176")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("viewport (10,200,400,-)")), "{msgs:?}");
        assert!(!t.is_valid());
    }

    #[test]
    fn activate_and_revert() {
        let d = tempfile::tempdir().unwrap();
        let dev = d.path().join("ipod");
        std::fs::create_dir_all(dev.join(".rockbox/fonts")).unwrap();
        std::fs::write(dev.join(".rockbox/config.cfg"), "volume: -10\nwps: /.rockbox/wps/cabbiev2.wps\n").unwrap();
        // Stock fonts already on the device satisfy the theme.
        std::fs::write(dev.join(".rockbox/fonts/15-Adobe-Helvetica.fnt"), b"f").unwrap();
        std::fs::write(dev.join(".rockbox/fonts/08-Rockfont.fnt"), b"f").unwrap();

        let pkg = d.path().join("src/Clean");
        std::fs::create_dir_all(pkg.join(".rockbox/themes")).unwrap();
        std::fs::write(pkg.join(".rockbox/themes/Clean.cfg"), "wps: /.rockbox/wps/Clean.wps\nfont: /.rockbox/fonts/15-Adobe-Helvetica.fnt\n").unwrap();
        std::fs::create_dir_all(pkg.join(".rockbox/wps")).unwrap();
        std::fs::write(pkg.join(".rockbox/wps/Clean.wps"), "%V(0,0,-,-,-)\n%s%?it<%it|%fn>\n").unwrap();

        let themes = import_folder(&pkg, &d.path().join("lib")).unwrap();
        let t = &list(&d.path().join("lib"), Some(&dev)).unwrap()[0];
        assert_eq!(t.name, themes[0].name);
        assert!(t.is_valid(), "{:?}", t.issues);
        activate(t, &dev).unwrap();
        let cfg = std::fs::read_to_string(dev.join(".rockbox/config.cfg")).unwrap();
        assert!(cfg.contains("wps: /.rockbox/wps/Clean.wps") && cfg.contains("volume: -10"));
        assert!(dev.join(".rockbox/wps/Clean.wps").exists());
        revert(&dev).unwrap();
        let cfg = std::fs::read_to_string(dev.join(".rockbox/config.cfg")).unwrap();
        assert!(cfg.contains("wps: /.rockbox/wps/cabbiev2.wps"));
    }

    /// The themes in the repository's firmware/themes folder (the ones the
    /// app ships) are complete: every font and image they use is included,
    /// they fit the screen, and each has a preview.
    #[test]
    fn shipped_themes_are_complete() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../firmware/themes");
        let lib = tempfile::tempdir().unwrap();
        let themes = list_all(&dir, lib.path(), None).unwrap();
        assert_eq!(themes.len(), 11, "{:?}", themes.iter().map(|t| &t.name).collect::<Vec<_>>());
        for t in &themes {
            assert!(t.builtin);
            assert!(t.issues.is_empty(), "{}: {:?}", t.name, t.issues);
            assert!(t.preview_png.is_some() && t.preview_menu_png.is_some(), "{} has no preview", t.name);
        }
    }
}

//! Rockbox firmware on the iPod: what's installed, checking a firmware
//! package, installing it with a backup, and restoring the backup.
//!
//! Only files under `.rockbox/` are ever written. The bootloader (in the
//! iPod's flash) is never touched, so a bad install can always be undone by
//! putting the backed-up files back (from Rockbox's USB mode or disk mode).
//!
//! A firmware package is either the `rockbox.zip` that `make zip` produces
//! (core + codecs + plugins, all under `.rockbox/`) or a bare `rockbox.ipod`.
//! Builds made by this repository's GitHub workflow also carry
//! `.rockbox/rbsync-firmware.json`, which names the build.

use crate::device::{rockbox_dir, RockboxConfig};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The Rockbox target this app supports (iPod Classic 6G/6.5G/7G).
pub const TARGET: &str = "ipod6g";
/// Model name and number in the `rockbox.ipod` header (tools/scramble.c).
const MODEL_NAME: &[u8; 4] = b"ip6g";
const MODEL_NUM: u32 = 71;
/// Written into `.rockbox/` by builds from this repo, and by the app on install.
pub const MARKER: &str = "rbsync-firmware.json";
const BACKUP_PREFIX: &str = "firmware-";

/// One entry of `firmware/builds.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub base: String,
    pub patches: Option<String>,
    /// gcc version the build must have been made with, if it matters.
    #[serde(default)]
    pub compiler: Option<String>,
    #[serde(default)]
    pub known_versions: Vec<String>,
}

#[derive(Deserialize)]
struct BuildsFile {
    builds: Vec<BuildDef>,
}

/// The builds this repository defines.
pub fn builds() -> Vec<BuildDef> {
    serde_json::from_str::<BuildsFile>(include_str!("../../../firmware/builds.json")).map(|b| b.builds).unwrap_or_default()
}

/// What `.rockbox/rbsync-firmware.json` holds.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Marker {
    /// Build id from builds.json (`custom`, `usbid`, `stock`), if known.
    #[serde(default)]
    pub build: Option<String>,
    /// Rockbox version string of the build (from rockbox-info.txt).
    #[serde(default)]
    pub version: Option<String>,
    /// Commit of this repository the build was made from.
    #[serde(default)]
    pub source_commit: Option<String>,
    #[serde(default)]
    pub built_at: Option<String>,
}

/// Fields of a `rockbox-info.txt`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RockboxInfo {
    pub target: Option<String>,
    pub version: Option<String>,
    pub binary_size: Option<u64>,
    /// The `gcc:` line, e.g. `arm-elf-eabi-gcc (GCC) 4.9.4`.
    pub gcc: Option<String>,
}

impl RockboxInfo {
    pub fn parse(text: &str) -> Self {
        let field = |name: &str| {
            text.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                (k.trim() == name).then(|| v.trim().to_string()).filter(|v| !v.is_empty())
            })
        };
        Self { target: field("Target"), version: field("Version"), binary_size: field("Binary size").and_then(|v| v.parse().ok()), gcc: field("gcc") }
    }
}

/// Which known build a version string / marker belongs to.
pub fn identify(version: Option<&str>, marker: Option<&Marker>) -> Option<BuildDef> {
    let all = builds();
    if let Some(id) = marker.and_then(|m| {
        // A marker only counts if it describes the binary that's there now
        // (someone may have replaced rockbox.ipod by hand since).
        let same = match (m.version.as_deref(), version) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        same.then_some(m.build.clone()).flatten()
    }) {
        if let Some(b) = all.iter().find(|b| b.id == id) {
            return Some(b.clone());
        }
    }
    let v = version?;
    all.into_iter().find(|b| b.known_versions.iter().any(|k| v == k || v.starts_with(&format!("{k}-"))))
}

/// Check a `rockbox.ipod` image: right model and a valid checksum.
pub fn check_ipod_image(bytes: &[u8]) -> Result<()> {
    if bytes.len() < 1024 {
        return Err(Error::Other("rockbox.ipod is too small to be a firmware file".into()));
    }
    let model = &bytes[4..8];
    if model != MODEL_NAME {
        let shown = String::from_utf8_lossy(model).into_owned();
        return Err(Error::Other(format!(
            "this firmware is for a different player (model \"{shown}\"), not the iPod Classic (\"ip6g\"). Installing it would stop the iPod from starting Rockbox."
        )));
    }
    let want = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let sum = bytes[8..].iter().fold(MODEL_NUM, |s, b| s.wrapping_add(*b as u32));
    if sum != want {
        return Err(Error::Other("rockbox.ipod is damaged (its checksum doesn't match). Download or build it again.".into()));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    /// A full `rockbox.zip` (core, codecs, plugins).
    Zip,
    /// Only `rockbox.ipod`.
    Binary,
}

/// A firmware package that has been checked and can be installed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageInfo {
    pub path: PathBuf,
    pub kind: PackageKind,
    pub version: Option<String>,
    /// Build id and name, if it's one of ours.
    pub build: Option<String>,
    pub build_name: Option<String>,
    /// Files it would write under `.rockbox/`.
    pub files: usize,
    pub bytes: u64,
    /// Things to tell the person before they install.
    pub notes: Vec<String>,
    #[serde(skip)]
    marker: Option<Marker>,
}

/// Files in `.rockbox/` that belong to the person, not to the firmware.
/// A package never overwrites these.
fn is_protected(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    lower.starts_with("rbsync-backup/")
        || name == "config.cfg"
        || name == "fixedsettings.cfg"
        || (name.starts_with("database") && (name.ends_with(".tcd") || name.ends_with(".txt")))
        || name == "playback.log"
        || name == "shuffle_radio.dat"
        || name == "nvram.bin"
        || name == "most-recent.bmark"
        || lower.starts_with("playlists/")
}

/// `.rockbox/...` entries of a zip, as (index, path relative to `.rockbox/`).
fn zip_entries(zip: &mut zip::ZipArchive<std::fs::File>) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let Ok(e) = zip.by_index(i) else { continue };
        if e.is_dir() {
            continue;
        }
        let Some(p) = e.enclosed_name() else { continue };
        let p = p.to_string_lossy().replace('\\', "/");
        if let Some(rel) = p.strip_prefix(".rockbox/") {
            if !rel.is_empty() {
                out.push((i, rel.to_string()));
            }
        }
    }
    out
}

fn read_zip_entry(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<Vec<u8>> {
    let mut e = zip.by_name(name).ok()?;
    let mut buf = Vec::with_capacity(e.size() as usize);
    e.read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    zip::ZipArchive::new(std::fs::File::open(path)?).map_err(|e| Error::Other(format!("not a valid zip: {e}")))
}

/// Check a firmware package (`rockbox.zip` or `rockbox.ipod`) before
/// installing it. Errors explain why it can't go on the iPod Classic.
pub fn inspect(path: &Path) -> Result<PackageInfo> {
    let is_zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let (kind, image, info, marker, files, bytes) = if is_zip {
        let mut zip = open_zip(path)?;
        let entries = zip_entries(&mut zip);
        if entries.is_empty() {
            return Err(Error::Other("this zip has no .rockbox folder, so it isn't a Rockbox firmware package".into()));
        }
        let image = read_zip_entry(&mut zip, ".rockbox/rockbox.ipod")
            .ok_or_else(|| Error::Other("this zip has no .rockbox/rockbox.ipod. Is it a firmware package for the iPod Classic?".into()))?;
        let info = read_zip_entry(&mut zip, ".rockbox/rockbox-info.txt").map(|b| RockboxInfo::parse(&String::from_utf8_lossy(&b)));
        let marker = read_zip_entry(&mut zip, &format!(".rockbox/{MARKER}")).and_then(|b| serde_json::from_slice::<Marker>(&b).ok());
        let mut bytes = 0;
        let mut files = 0;
        for (i, rel) in &entries {
            if is_protected(rel) {
                continue;
            }
            files += 1;
            bytes += zip.by_index(*i).map(|e| e.size()).unwrap_or(0);
        }
        (PackageKind::Zip, image, info, marker, files, bytes)
    } else {
        let image = std::fs::read(path)?;
        // A rockbox-info.txt next to the binary (as in a build folder).
        let info = path.parent().and_then(|d| std::fs::read_to_string(d.join("rockbox-info.txt")).ok()).map(|t| RockboxInfo::parse(&t));
        let len = image.len() as u64;
        (PackageKind::Binary, image, info, None, 1, len)
    };

    check_ipod_image(&image)?;
    if let Some(t) = info.as_ref().and_then(|i| i.target.as_deref()) {
        if t != TARGET {
            return Err(Error::Other(format!("this firmware was built for \"{t}\", not the iPod Classic ({TARGET})")));
        }
    }
    if let Some(sz) = info.as_ref().and_then(|i| i.binary_size) {
        if sz != image.len() as u64 {
            return Err(Error::Other("rockbox.ipod doesn't match its rockbox-info.txt (different size), so they're from different builds".into()));
        }
    }
    let version = info.as_ref().and_then(|i| i.version.clone()).or_else(|| marker.as_ref().and_then(|m| m.version.clone()));
    let build = identify(version.as_deref(), marker.as_ref());
    // Only offer a build made with the compiler it was tested with: the same
    // code built with gcc 9.5 gave no USB drive on the iPod.
    if let (Some(want), Some(gcc)) = (build.as_ref().and_then(|b| b.compiler.as_deref()), info.as_ref().and_then(|i| i.gcc.as_deref())) {
        if gcc.rsplit(' ').next() != Some(want) {
            return Err(Error::Other(format!(
                "this build was made with a different compiler ({gcc}) than the tested one (gcc {want}). Wait for the next build."
            )));
        }
    }
    let mut notes = Vec::new();
    if kind == PackageKind::Binary {
        notes.push(
            "This is only rockbox.ipod. If it's from a different Rockbox version than what's on the iPod, its plugins and codecs won't match. Use the full rockbox.zip when you can."
                .into(),
        );
    }
    Ok(PackageInfo {
        path: path.to_path_buf(),
        kind,
        version,
        build: build.as_ref().map(|b| b.id.clone()),
        build_name: build.map(|b| b.name),
        files,
        bytes,
        notes,
        marker,
    })
}

/// Firmware packages (`*.zip`) in a folder that pass [`inspect`], in the
/// order of builds.json (the custom build first).
pub fn available(dir: &Path) -> Vec<PackageInfo> {
    let order = builds();
    let rank = |p: &PackageInfo| order.iter().position(|b| Some(&b.id) == p.build.as_ref()).unwrap_or(usize::MAX);
    let mut out: Vec<PackageInfo> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
                .filter_map(|p| inspect(&p).ok())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|p| (rank(p), p.path.clone()));
    out
}

/// One backup made before an install.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Backup {
    pub dir: PathBuf,
    /// Seconds since 1970.
    pub created: u64,
    /// Version that was on the iPod before (what restoring brings back).
    pub version: Option<String>,
    pub build_name: Option<String>,
    /// Version that was installed over it.
    pub replaced_by: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BackupManifest {
    created: u64,
    version: Option<String>,
    build_name: Option<String>,
    replaced_by: Option<String>,
    /// Files (relative to `.rockbox/`) that the install created, which a
    /// restore removes. Files it overwrote are saved under `files/`.
    added: Vec<String>,
}

fn backups_dir(root: &Path) -> PathBuf {
    rockbox_dir(root).join("rbsync-backup")
}

/// Backups on the device, newest first.
pub fn list_backups(root: &Path) -> Vec<Backup> {
    let mut out: Vec<Backup> = std::fs::read_dir(backups_dir(root))
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with(BACKUP_PREFIX))
                .filter_map(|e| {
                    let m: BackupManifest = serde_json::from_slice(&std::fs::read(e.path().join("backup.json")).ok()?).ok()?;
                    Some(Backup { dir: e.path(), created: m.created, version: m.version, build_name: m.build_name, replaced_by: m.replaced_by })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|a| std::cmp::Reverse(a.created));
    out
}

/// What's on the iPod now.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Installed {
    pub version: Option<String>,
    pub target: Option<String>,
    pub build: Option<String>,
    pub build_name: Option<String>,
    pub build_description: Option<String>,
    /// Whether rockbox.ipod is present and passes its checksum.
    pub binary_ok: bool,
    pub warnings: Vec<String>,
    pub backups: Vec<Backup>,
}

pub fn installed(root: &Path) -> Result<Installed> {
    if !crate::device::is_rockbox(root) {
        return Err(Error::NotRockbox(root.display().to_string()));
    }
    let dir = rockbox_dir(root);
    let info = std::fs::read_to_string(dir.join("rockbox-info.txt")).map(|t| RockboxInfo::parse(&t)).unwrap_or_default();
    let marker = std::fs::read(dir.join(MARKER)).ok().and_then(|b| serde_json::from_slice::<Marker>(&b).ok());
    let build = identify(info.version.as_deref(), marker.as_ref());
    let binary_ok = std::fs::read(dir.join("rockbox.ipod")).map(|b| check_ipod_image(&b).is_ok()).unwrap_or(false);

    let mut warnings = Vec::new();
    if !binary_ok {
        warnings.push("rockbox.ipod is missing or damaged. The iPod won't start Rockbox until it's replaced; install a firmware package or restore a backup.".into());
    }
    if info.target.as_deref().is_some_and(|t| t != TARGET) {
        warnings.push(format!("This Rockbox is for \"{}\", not the iPod Classic. This app only manages iPod Classic firmware.", info.target.as_deref().unwrap_or("")));
    }
    let cfg = RockboxConfig::load(root)?;
    let custom = build.as_ref().is_some_and(|b| b.id == "custom");
    if cfg.get("tagcache_ram") == Some("on") {
        warnings.push(if custom {
            "Database \"Load to RAM\" is on. Your build skips it when the library is too big, but turning it off (Apply large-library settings) saves memory.".into()
        } else {
            "Database \"Load to RAM\" is on. With a library this size it can crash playback (\"OOM\") and make the iPod show \"No Media\" over USB. Use Apply large-library settings to turn it off.".into()
        });
    }
    let apple_id = build.as_ref().is_none_or(|b| b.id == "stock");
    if apple_id && cfg.get("usb hid") != Some("off") {
        warnings.push(
            "USB HID is on and this build uses Apple's USB ID, so Windows may load Apple's driver and show no drive (Code 10). Turn off Settings › General Settings › System › USB HID on the iPod, or install your custom build."
                .into(),
        );
    }
    Ok(Installed {
        version: info.version,
        target: info.target,
        build: build.as_ref().map(|b| b.id.clone()),
        build_name: build.as_ref().map(|b| b.name.clone()),
        build_description: build.map(|b| b.description),
        binary_ok,
        warnings,
        backups: list_backups(root),
    })
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').filter(|c| !c.is_empty() && *c != "." && *c != "..").fold(base.to_path_buf(), |p, c| p.join(c))
}

/// Write via a temp file and rename, so a pulled cable never leaves half a file.
fn write_atomic(dst: &Path, data: &[u8]) -> Result<()> {
    std::fs::create_dir_all(dst.parent().expect("has parent"))?;
    let tmp = dst.with_extension("rbsync-tmp");
    std::fs::write(&tmp, data)?;
    if dst.exists() {
        std::fs::remove_file(dst)?;
    }
    std::fs::rename(tmp, dst)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub version: Option<String>,
    pub build_name: Option<String>,
    pub files_written: usize,
    pub backup: PathBuf,
}

/// Install a checked package. Every file it replaces is saved first, and
/// `rockbox.ipod` is written last and read back to verify it.
pub fn install(pkg: &PackageInfo, root: &Path) -> Result<InstallReport> {
    let current = installed(root)?;
    if current.target.as_deref().is_some_and(|t| t != TARGET) {
        return Err(Error::Other(format!("the iPod reports Rockbox target \"{}\", so this iPod Classic firmware can't go on it", current.target.unwrap_or_default())));
    }
    // Re-check the file: it may have changed since it was inspected.
    let pkg = inspect(&pkg.path)?;
    let dir = rockbox_dir(root);

    // Gather what to write, rockbox.ipod last.
    let mut items: Vec<(String, Vec<u8>)> = Vec::new();
    match pkg.kind {
        PackageKind::Zip => {
            let mut zip = open_zip(&pkg.path)?;
            for (i, rel) in zip_entries(&mut zip) {
                if is_protected(&rel) {
                    continue;
                }
                let mut e = zip.by_index(i).map_err(|e| Error::Other(e.to_string()))?;
                let mut buf = Vec::with_capacity(e.size() as usize);
                e.read_to_end(&mut buf)?;
                items.push((rel, buf));
            }
        }
        PackageKind::Binary => {
            items.push(("rockbox.ipod".into(), std::fs::read(&pkg.path)?));
            if let Some(info) = pkg.path.parent().map(|d| d.join("rockbox-info.txt")).filter(|p| p.exists()) {
                items.push(("rockbox-info.txt".into(), std::fs::read(info)?));
            }
        }
    }
    // Name the build on the device, so the app can tell what's there later.
    let marker = Marker {
        build: pkg.build.clone(),
        version: pkg.version.clone(),
        ..pkg.marker.clone().unwrap_or_default()
    };
    items.retain(|(r, _)| r != MARKER);
    items.push((MARKER.into(), serde_json::to_vec_pretty(&marker)?));
    items.sort_by_key(|(r, _)| r == "rockbox.ipod");

    let needed: u64 = items.iter().map(|(_, b)| b.len() as u64).sum::<u64>() * 2;
    if fs2::available_space(root).is_ok_and(|free| free < needed) {
        return Err(Error::Other("there isn't enough free space on the iPod for the firmware and its backup".into()));
    }

    // Back up everything that will be overwritten.
    let ts = now();
    let backup = backups_dir(root).join(format!("{BACKUP_PREFIX}{ts}"));
    let saved = backup.join("files");
    std::fs::create_dir_all(&saved)?;
    let mut added = Vec::new();
    for (rel, _) in &items {
        let src = join_rel(&dir, rel);
        if src.is_file() {
            let dst = join_rel(&saved, rel);
            std::fs::create_dir_all(dst.parent().expect("has parent"))?;
            std::fs::copy(&src, &dst)?;
        } else {
            added.push(rel.clone());
        }
    }
    let manifest = BackupManifest {
        created: ts,
        version: current.version.clone(),
        build_name: current.build_name.clone(),
        replaced_by: pkg.version.clone(),
        added,
    };
    std::fs::write(backup.join("backup.json"), serde_json::to_vec_pretty(&manifest)?)?;

    for (rel, data) in &items {
        write_atomic(&join_rel(&dir, rel), data)?;
    }
    let (_, image) = items.iter().find(|(r, _)| r == "rockbox.ipod").expect("package has rockbox.ipod");
    let back = std::fs::read(dir.join("rockbox.ipod"))?;
    if blake3::hash(&back) != blake3::hash(image) {
        return Err(Error::Other(format!(
            "rockbox.ipod didn't read back correctly after copying. Don't restart the iPod yet: use Restore previous firmware (backup in {}).",
            backup.display()
        )));
    }
    Ok(InstallReport { version: pkg.version, build_name: pkg.build_name, files_written: items.len(), backup })
}

/// Put a backup back: restore the files it saved and remove the ones the
/// install added. The backup itself is kept.
pub fn restore(root: &Path, backup: &Path) -> Result<()> {
    let base = backups_dir(root);
    if !backup.starts_with(&base) || !backup.join("backup.json").is_file() {
        return Err(Error::Other("that isn't a firmware backup on this iPod".into()));
    }
    let manifest: BackupManifest = serde_json::from_slice(&std::fs::read(backup.join("backup.json"))?)?;
    let dir = rockbox_dir(root);
    let saved = backup.join("files");
    if !saved.join("rockbox.ipod").is_file() && !manifest.added.iter().any(|a| a == "rockbox.ipod") {
        return Err(Error::Other("this backup has no rockbox.ipod, so it can't bring the old firmware back".into()));
    }
    if let Ok(b) = std::fs::read(saved.join("rockbox.ipod")) {
        check_ipod_image(&b)?;
    }
    let mut files: Vec<(String, PathBuf)> = walkdir::WalkDir::new(&saved)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| (e.path().strip_prefix(&saved).expect("inside").to_string_lossy().replace('\\', "/"), e.path().to_path_buf()))
        .collect();
    files.sort_by_key(|(r, _)| r == "rockbox.ipod");
    let restoring: BTreeSet<&str> = files.iter().map(|(r, _)| r.as_str()).collect();
    for rel in &manifest.added {
        if !restoring.contains(rel.as_str()) && !is_protected(rel) {
            let _ = std::fs::remove_file(join_rel(&dir, rel));
        }
    }
    for (rel, src) in &files {
        write_atomic(&join_rel(&dir, rel), &std::fs::read(src)?)?;
    }
    Ok(())
}

/// How the iPod shows up on USB right now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UsbIdentity {
    /// e.g. `1209:0001`
    pub id: String,
    pub description: String,
    /// True for Apple's ROM disk mode (Rockbox isn't running).
    pub disk_mode: bool,
}

/// Interpret a Windows hardware id such as `USB\VID_05AC&PID_1261&REV_0001`.
pub fn usb_identity_from_hwid(hwid: &str) -> Option<UsbIdentity> {
    let up = hwid.to_ascii_uppercase();
    let grab = |key: &str| up.split(['\\', '&']).find_map(|p| p.strip_prefix(key)).map(|v| v.chars().take(4).collect::<String>());
    let (vid, pid) = (grab("VID_")?, grab("PID_")?);
    let rev = grab("REV_");
    let id = format!("{}:{}", vid.to_lowercase(), pid.to_lowercase());
    let (description, disk_mode) = match (vid.as_str(), pid.as_str(), rev.as_deref()) {
        ("1209", "0001", _) => ("Rockbox with your own USB ID, so car stereos see a plain USB drive".to_string(), false),
        ("05AC", "1261", Some("0001")) => (
            "Apple disk mode (started with Select + Play). Rockbox isn't running, so the firmware shown is what's on the disk".to_string(),
            true,
        ),
        ("05AC", "1261", _) => ("Rockbox with Apple's USB ID".to_string(), false),
        _ => return None,
    };
    Some(UsbIdentity { id, description, disk_mode })
}

/// Ask the system which iPod-like USB devices are plugged in (not on a Mac yet).
pub fn usb_identities() -> Vec<UsbIdentity> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = "Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match '^USB\\\\VID_(1209&PID_0001|05AC&PID_1261)\\\\' } | ForEach-Object { (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName DEVPKEY_Device_HardwareIds).Data[0] }";
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output();
        let mut seen = BTreeSet::new();
        return out
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| usb_identity_from_hwid(l.trim())).filter(|u| seen.insert(u.id.clone())).collect())
            .unwrap_or_default();
    }
    #[cfg(target_os = "linux")]
    {
        usb_identities_in(Path::new("/sys/bus/usb/devices"))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    Vec::new()
}

/// Linux lists each USB device as a folder with its ids in small files.
#[cfg(any(target_os = "linux", test))]
fn usb_identities_in(devices: &Path) -> Vec<UsbIdentity> {
    let mut seen = BTreeSet::new();
    std::fs::read_dir(devices)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = |f: &str| std::fs::read_to_string(e.path().join(f)).ok().map(|s| s.trim().to_string());
            let hwid = format!("USB\\VID_{}&PID_{}&REV_{}", id("idVendor")?, id("idProduct")?, id("bcdDevice").unwrap_or_default());
            usb_identity_from_hwid(&hwid)
        })
        .filter(|u| seen.insert(u.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_linux_usb_devices() {
        let d = tempfile::tempdir().unwrap();
        for (name, vid, pid, rev) in [("1-1", "05ac", "1261", "0001"), ("1-2", "8087", "0a2a", "0001")] {
            let dev = d.path().join(name);
            std::fs::create_dir(&dev).unwrap();
            for (f, v) in [("idVendor", vid), ("idProduct", pid), ("bcdDevice", rev)] {
                std::fs::write(dev.join(f), format!("{v}\n")).unwrap();
            }
        }
        // An interface of a device has no ids of its own.
        std::fs::create_dir(d.path().join("1-1:1.0")).unwrap();
        let found = usb_identities_in(d.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "05ac:1261");
        assert!(found[0].disk_mode);
    }

    fn image(payload: &[u8], model: &[u8; 4]) -> Vec<u8> {
        let sum = payload.iter().fold(MODEL_NUM, |s, b| s.wrapping_add(*b as u32));
        let mut v = sum.to_be_bytes().to_vec();
        v.extend_from_slice(model);
        v.extend_from_slice(payload);
        v
    }

    fn info(version: &str, size: usize) -> String {
        format!("Target: ipod6g\nTarget id: 71\nVersion: {version}\nBinary: rockbox.ipod\nBinary size: {size}\n")
    }

    fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, d) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
    }

    fn device(d: &Path, version: &str, img: &[u8]) -> PathBuf {
        let root = d.join("ipod");
        let rb = root.join(".rockbox");
        std::fs::create_dir_all(rb.join("rocks")).unwrap();
        std::fs::write(rb.join("rockbox.ipod"), img).unwrap();
        std::fs::write(rb.join("rockbox-info.txt"), info(version, img.len())).unwrap();
        std::fs::write(rb.join("rocks/old.rock"), b"old plugin").unwrap();
        std::fs::write(rb.join("config.cfg"), "usb hid: off\nvolume: -12\n").unwrap();
        std::fs::write(rb.join("database_0.tcd"), b"db").unwrap();
        root
    }

    #[test]
    fn checks_image_header() {
        let good = image(&[7u8; 2000], b"ip6g");
        check_ipod_image(&good).unwrap();
        let err = check_ipod_image(&image(&[7u8; 2000], b"ipvd")).unwrap_err().to_string();
        assert!(err.contains("different player"), "{err}");
        let mut bad = good.clone();
        bad[100] ^= 1;
        assert!(check_ipod_image(&bad).unwrap_err().to_string().contains("checksum"));
        // The installed custom build's header from the iPod, for reference:
        // 06 AB 84 85 'i' 'p' '6' 'g'.
        assert_eq!(&[0x69, 0x70, 0x36, 0x67], MODEL_NAME);
    }

    #[test]
    fn identifies_known_builds() {
        assert_eq!(identify(Some("93ffd49e77-261122"), None).unwrap().id, "custom");
        assert_eq!(identify(Some("94ec491e6b-251119"), None).unwrap().id, "usbid");
        assert!(identify(Some("abcdef1234-261201"), None).is_none());
        let m = Marker { build: Some("custom".into()), version: Some("abcdef1234-261201".into()), ..Default::default() };
        assert_eq!(identify(Some("abcdef1234-261201"), Some(&m)).unwrap().id, "custom");
        // A stale marker (binary replaced by hand) is ignored.
        assert!(identify(Some("0000000000-261201"), Some(&m)).is_none());
        assert!(builds().iter().any(|b| b.id == "custom" && b.patches.as_deref() == Some("patches/ipod6g-custom")));
    }

    #[test]
    fn reads_usb_ids() {
        assert!(usb_identity_from_hwid("USB\\VID_1209&PID_0001&REV_0100").unwrap().id == "1209:0001");
        assert!(usb_identity_from_hwid("USB\\VID_05AC&PID_1261&REV_0001").unwrap().disk_mode);
        assert!(!usb_identity_from_hwid("USB\\VID_05AC&PID_1261&REV_0100").unwrap().disk_mode);
        assert!(usb_identity_from_hwid("USB\\VID_046D&PID_C52B&REV_1211").is_none());
    }

    #[test]
    fn install_and_restore_zip() {
        let d = tempfile::tempdir().unwrap();
        let old = image(&[1u8; 4000], b"ip6g");
        let root = device(d.path(), "93ffd49e77-261122", &old);
        let before = installed(&root).unwrap();
        assert_eq!(before.build.as_deref(), Some("custom"));
        assert!(before.binary_ok && before.warnings.is_empty(), "{:?}", before.warnings);

        let new = image(&[2u8; 5000], b"ip6g");
        let pkg_path = d.path().join("rockbox.zip");
        let marker = br#"{"build":"custom","version":"aaaaaaaaaa-261130","source_commit":"abc"}"#;
        make_zip(
            &pkg_path,
            &[
                (".rockbox/rockbox.ipod", &new),
                (".rockbox/rockbox-info.txt", info("aaaaaaaaaa-261130", new.len()).as_bytes()),
                (".rockbox/rocks/new.rock", b"new plugin"),
                (".rockbox/rocks/old.rock", b"updated plugin"),
                (".rockbox/config.cfg", b"must not be copied"),
                (".rockbox/rbsync-firmware.json", marker),
                ("../evil.txt", b"zip slip"),
            ],
        );
        let found = available(d.path());
        assert_eq!(found.len(), 1);
        let pkg = inspect(&pkg_path).unwrap();
        assert_eq!(pkg.kind, PackageKind::Zip);
        assert_eq!(pkg.build.as_deref(), Some("custom"));
        assert_eq!(pkg.files, 5);

        let rep = install(&pkg, &root).unwrap();
        let rb = root.join(".rockbox");
        assert_eq!(std::fs::read(rb.join("rockbox.ipod")).unwrap(), new);
        assert_eq!(std::fs::read(rb.join("rocks/old.rock")).unwrap(), b"updated plugin");
        assert!(std::fs::read_to_string(rb.join("config.cfg")).unwrap().contains("volume: -12"));
        assert!(rb.join("database_0.tcd").exists());
        assert!(!d.path().join("evil.txt").exists());
        let now = installed(&root).unwrap();
        assert_eq!(now.version.as_deref(), Some("aaaaaaaaaa-261130"));
        assert_eq!(now.build.as_deref(), Some("custom"));
        assert_eq!(now.backups.len(), 1);
        assert_eq!(now.backups[0].version.as_deref(), Some("93ffd49e77-261122"));

        restore(&root, &rep.backup).unwrap();
        assert_eq!(std::fs::read(rb.join("rockbox.ipod")).unwrap(), old);
        assert_eq!(std::fs::read(rb.join("rocks/old.rock")).unwrap(), b"old plugin");
        assert!(!rb.join("rocks/new.rock").exists());
        assert_eq!(installed(&root).unwrap().build.as_deref(), Some("custom"));
        assert!(rb.join("database_0.tcd").exists());
    }

    #[test]
    fn refuses_wrong_packages() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("rockbox.zip");
        let other = image(&[3u8; 3000], b"ipvd");
        make_zip(&p, &[(".rockbox/rockbox.ipod", &other)]);
        assert!(inspect(&p).unwrap_err().to_string().contains("different player"));

        let img = image(&[3u8; 3000], b"ip6g");
        make_zip(&p, &[(".rockbox/rockbox.ipod", &img), (".rockbox/rockbox-info.txt", b"Target: ipodvideo\n")]);
        assert!(inspect(&p).unwrap_err().to_string().contains("ipodvideo"));

        make_zip(&p, &[("readme.txt", b"hi")]);
        assert!(inspect(&p).is_err());

        // A bare binary picks up rockbox-info.txt beside it.
        let b = d.path().join("build");
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("rockbox.ipod"), &img).unwrap();
        std::fs::write(b.join("rockbox-info.txt"), info("94ec491e6b-251119", img.len())).unwrap();
        let pkg = inspect(&b.join("rockbox.ipod")).unwrap();
        assert_eq!(pkg.kind, PackageKind::Binary);
        assert_eq!(pkg.build.as_deref(), Some("usbid"));
        assert!(!pkg.notes.is_empty());
    }

    #[test]
    fn refuses_untested_compiler() {
        let d = tempfile::tempdir().unwrap();
        let img = image(&[5u8; 3000], b"ip6g");
        let p = d.path().join("rockbox.zip");
        let marker = br#"{"build":"custom","version":"46148bedce-261201"}"#;
        let mk = |gcc: &str| {
            let info = format!("{}gcc: arm-elf-eabi-gcc (GCC) {gcc}\n", info("46148bedce-261201", img.len()));
            make_zip(&p, &[(".rockbox/rockbox.ipod", &img), (".rockbox/rockbox-info.txt", info.as_bytes()), (".rockbox/rbsync-firmware.json", marker)]);
        };
        mk("9.5.0");
        assert!(inspect(&p).unwrap_err().to_string().contains("different compiler"));
        mk("4.9.4");
        assert_eq!(inspect(&p).unwrap().build.as_deref(), Some("custom"));
    }

    #[test]
    fn warns_about_risky_settings() {
        let d = tempfile::tempdir().unwrap();
        let root = device(d.path(), "e094c599fa-251110", &image(&[1u8; 2000], b"ip6g"));
        std::fs::write(root.join(".rockbox/config.cfg"), "tagcache_ram: on\nusb hid: on\n").unwrap();
        let w = installed(&root).unwrap().warnings;
        assert!(w.iter().any(|m| m.contains("Load to RAM")), "{w:?}");
        assert!(w.iter().any(|m| m.contains("Code 10")), "{w:?}");
    }
}

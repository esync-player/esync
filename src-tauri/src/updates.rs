//! App updates and firmware downloads from GitHub.
//!
//! Both come from the public project on GitHub, through the contents API,
//! with no sign-in.
//!
//! - App updates: the Release workflow puts `latest.json` and the signed
//!   installer on the `app-updates` branch. The updater checks the signature
//!   against the public key in tauri.conf.json before installing anything.
//! - Firmware: the Firmware workflow puts the packages on the
//!   `firmware-builds` branch; they're mirrored into the app's data folder.
//!   Each installer also carries the firmware of its day (see
//!   `bundled_firmware_dir`), so a computer that's offline still has
//!   something to install.

// Phones use only the APK check below.
#![cfg_attr(mobile, allow(unused_imports, dead_code))]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::Update;
#[cfg(desktop)]
use tauri_plugin_updater::UpdaterExt;

use crate::{err, AppState, CmdResult};

const REPO: &str = "esync-player/esync";
const UPDATE_BRANCH: &str = "app-updates";
const FIRMWARE_BRANCH: &str = "firmware-builds";
const RAW: &str = "application/vnd.github.raw";

fn contents_url(path: &str, branch: &str) -> String {
    let sep = if path.is_empty() { "" } else { "/" };
    format!("https://api.github.com/repos/{REPO}/contents{sep}{path}?ref={branch}")
}

fn get(url: &str, accept: &str, secs: u64) -> Result<ureq::Response, String> {
    let req = ureq::get(url)
        .timeout(Duration::from_secs(secs))
        .set("Accept", accept)
        .set("User-Agent", "rockbox-sync")
        .set("X-GitHub-Api-Version", "2022-11-28");
    req.call().map_err(|e| match e {
        ureq::Error::Status(401 | 403 | 404, _) => {
            "The download isn't on GitHub (or GitHub refused it); try again later.".to_string()
        }
        e => format!("Couldn't reach GitHub: {e}"),
    })
}

// ---------------------------------------------------------------- app updates

#[derive(Default)]
pub struct UpdateState {
    pending: Mutex<Option<Update>>,
}

#[derive(Serialize)]
pub struct AppVersion {
    version: String,
    /// True for the copy installed with the installer (it can update itself);
    /// false for a build run from the code folder by Update and Run.
    installed: bool,
}

#[derive(Serialize)]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
    date: Option<String>,
    /// Phones: the new APK, opened in the browser to download and install.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

/// Builds made from the code folder have the version in tauri.conf.json
/// (0.1.0); the Release workflow stamps each installer with a higher one.
fn is_installed_build(app: &AppHandle) -> bool {
    let v = &app.package_info().version;
    (v.major, v.minor, v.patch) > (0, 1, 0)
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> AppVersion {
    AppVersion { version: app.package_info().version.to_string(), installed: is_installed_build(&app) }
}

/// Phones: `latest.json` names the newest APK under `android` (and the
/// iPhone/iPad app under `ios`). Android installs it from the browser's
/// download after the listener taps it; an iPhone shows where to get it.
#[cfg(mobile)]
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> CmdResult<Option<UpdateInfo>> {
    if !is_installed_build(&app) {
        return Err("This is a test build. Install a released APK to get updates.".into());
    }
    let feed: serde_json::Value = tauri::async_runtime::spawn_blocking(|| {
        get(&contents_url("latest.json", UPDATE_BRANCH), RAW, 30)?.into_json::<serde_json::Value>().map_err(|e| e.to_string())
    })
    .await
    .map_err(err)??;
    // iPhones and iPads get theirs as an .ipa (installed with Sideloadly).
    let key = if cfg!(target_os = "ios") { "ios" } else { "android" };
    let Some(a) = feed.get(key) else { return Ok(None) };
    let (Some(v), Some(url)) = (a["version"].as_str(), a["url"].as_str()) else { return Ok(None) };
    let newer = semver::Version::parse(v)
        .map(|v| v > app.package_info().version)
        .unwrap_or(false);
    Ok(newer.then(|| UpdateInfo {
        version: v.to_string(),
        notes: feed["notes"].as_str().map(str::to_string),
        date: feed["pub_date"].as_str().map(str::to_string),
        url: Some(url.to_string()),
    }))
}

#[cfg(mobile)]
#[tauri::command]
pub async fn install_update() -> CmdResult<()> {
    Err("On a phone, the update downloads in your browser.".into())
}

/// Look for a newer version. Returns None when this is the newest.
#[cfg(desktop)]
#[tauri::command]
pub async fn check_for_update(app: AppHandle, st: State<'_, UpdateState>) -> CmdResult<Option<UpdateInfo>> {
    if !is_installed_build(&app) {
        return Err("This copy runs from the code folder. Update and Run keeps it up to date.".into());
    }
    let found = find_update(&app).await?;
    let info = found.as_ref().map(|u| UpdateInfo { version: u.version.clone(), notes: u.body.clone(), date: u.date.map(|d| d.to_string()), url: None });
    *st.pending.lock().unwrap() = found;
    Ok(info)
}

/// Read `latest.json` for a version newer than this one.
#[cfg(desktop)]
async fn find_update(app: &AppHandle) -> Result<Option<Update>, String> {
    let b = app
        .updater_builder()
        .endpoints(vec![contents_url("latest.json", UPDATE_BRANCH).parse().map_err(err)?])
        .map_err(err)?
        // The same headers are sent for the installer download, which is also
        // read through the contents API.
        .header("Accept", RAW)
        .map_err(err)?
        .header("X-GitHub-Api-Version", "2022-11-28")
        .map_err(err)?
        .timeout(Duration::from_secs(300));
    match b.build().map_err(err)?.check().await {
        // The newest version has no build for this system (Mac builds are
        // made only now and then): nothing to install.
        Err(tauri_plugin_updater::Error::TargetNotFound(_) | tauri_plugin_updater::Error::TargetsNotFound(_)) => Ok(None),
        r => r,
    }
    .map_err(|e| format!("Couldn't check for updates: {e}"))
}

/// Download and install the update found by `check_for_update`. The installer
/// closes the app, updates it and opens it again.
#[cfg(desktop)]
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, AppState>, st: State<'_, UpdateState>) -> CmdResult<()> {
    if state.running.load(Ordering::SeqCst) {
        return Err("Wait for the sync to finish before updating.".into());
    }
    let known = st.pending.lock().unwrap().take().ok_or("Check for updates first.")?;
    // The check may be hours old. If a newer version came out since, the
    // installer at the feed's address can be the new one, which the older
    // version's signature refuses. So read the feed again first.
    let update = match find_update(&app).await {
        Ok(Some(newest)) => newest,
        _ => known,
    };
    let mut done = 0usize;
    let h = app.clone();
    let progress = move |chunk: usize, total: Option<u64>| {
        done += chunk;
        let _ = h.emit("update-progress", serde_json::json!({ "done": done, "total": total }));
    };
    #[cfg(not(target_os = "linux"))]
    let res = update.download_and_install(progress, || {}).await.map_err(err);
    #[cfg(target_os = "linux")]
    let res = match update.download(progress, || {}).await {
        Ok(package) => install_package(&app, package).await,
        Err(e) => Err(err(e)),
    };
    if let Err(e) = res {
        *st.pending.lock().unwrap() = Some(update);
        return Err(format!("The update couldn't be installed: {e}"));
    }
    // Windows: the installer has taken over and the app is exiting.
    app.restart();
}

/// Fedora: put the new package in with dnf (the system asks for the
/// password in its own window). The updater would use `rpm -U`, which Fedora
/// 45 refuses for packages without a signature in the system's list; this
/// package's own signature was checked when it was downloaded.
#[cfg(target_os = "linux")]
async fn install_package(app: &AppHandle, package: Vec<u8>) -> Result<(), String> {
    let dir = crate::dirs::cache(app).map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).map_err(err)?;
        let file = dir.join("eSync-update.rpm");
        std::fs::write(&file, package).map_err(err)?;
        let out = std::process::Command::new("pkexec").args(["dnf", "install", "-y"]).arg(&file).output();
        let _ = std::fs::remove_file(&file);
        let out = out.map_err(err)?;
        match out.status.code() {
            Some(0) => Ok(()),
            // pkexec: the password window was closed, or the password was wrong.
            Some(126 | 127) => Err("the password wasn't entered.".into()),
            _ => Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("dnf stopped.").trim().to_string()),
        }
    })
    .await
    .map_err(err)?
}

// ------------------------------------------------------------------- firmware

/// The firmware packages that came inside the installer.
pub fn bundled_firmware_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().resource_dir().ok().map(|d| d.join("firmware-bundled")).filter(|d| d.is_dir())
}

/// Where firmware packages from GitHub are kept.
pub fn firmware_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::data(app).map_err(err)?.join("firmware-builds"))
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    sha: String,
    #[serde(rename = "type")]
    kind: String,
}

/// Bring the firmware folder up to date with the firmware-builds branch.
/// Only files that changed are downloaded.
pub fn refresh_firmware(dir: &Path) -> Result<(), String> {
    let list: Vec<Entry> = get(&contents_url("", FIRMWARE_BRANCH), "application/vnd.github+json", 15)?
        .into_json()
        .map_err(err)?;
    std::fs::create_dir_all(dir).map_err(err)?;
    let shas = dir.join(".shas.json");
    let mut known: std::collections::BTreeMap<String, String> =
        std::fs::read(&shas).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let wanted: Vec<&Entry> = list
        .iter()
        .filter(|e| e.kind == "file" && (e.name.ends_with(".zip") || e.name.ends_with(".txt")) && !e.name.contains(['/', '\\']))
        .collect();
    for e in &wanted {
        let dest = dir.join(&e.name);
        if known.get(&e.name) == Some(&e.sha) && dest.exists() {
            continue;
        }
        let mut body = get(&contents_url(&e.name, FIRMWARE_BRANCH), RAW, 600)?.into_reader();
        let tmp = dir.join(format!("{}.part", e.name));
        let mut f = std::fs::File::create(&tmp).map_err(err)?;
        std::io::copy(&mut body, &mut f).map_err(err)?;
        drop(f);
        std::fs::rename(&tmp, &dest).map_err(err)?;
        known.insert(e.name.clone(), e.sha.clone());
        std::fs::write(&shas, serde_json::to_vec(&known).map_err(err)?).map_err(err)?;
    }
    // Packages no longer published are removed, like Update and Run's copy.
    for name in known.keys().cloned().collect::<Vec<_>>() {
        if !wanted.iter().any(|e| e.name == name) {
            let _ = std::fs::remove_file(dir.join(&name));
            known.remove(&name);
        }
    }
    std::fs::write(&shas, serde_json::to_vec(&known).map_err(err)?).map_err(err)?;
    Ok(())
}

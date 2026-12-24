//! Secrets kept in the operating system's credential store (Windows
//! Credential Manager, the Mac's Keychain, or the Linux desktop's keyring), not in the app's settings files.

/// The app's old name. Kept so passwords saved before the rename to eSync
/// are still found.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
const SERVICE: &str = "Rockbox Sync";

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
pub fn get(name: &str) -> Option<String> {
    keyring::Entry::new(SERVICE, name).ok()?.get_password().ok().filter(|p| !p.is_empty())
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
pub fn set(name: &str, value: &str) -> Result<(), String> {
    let e = keyring::Entry::new(SERVICE, name).map_err(|e| e.to_string())?;
    if value.is_empty() {
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    } else {
        e.set_password(value).map_err(|e| format!("Couldn't save the password in the system's password store: {e}"))
    }
}

/// Other systems: keep secrets in memory for this run.
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
static MEM: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> = std::sync::Mutex::new(None);

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn get(name: &str) -> Option<String> {
    MEM.lock().unwrap().as_ref()?.get(name).cloned()
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn set(name: &str, value: &str) -> Result<(), String> {
    let mut m = MEM.lock().unwrap();
    let m = m.get_or_insert_with(Default::default);
    if value.is_empty() {
        m.remove(name);
    } else {
        m.insert(name.to_string(), value.to_string());
    }
    Ok(())
}

//! Safe eject.
//!
//! On Windows this follows Microsoft's documented sequence for removable
//! media: flush buffers, lock the volume (which fails if any program still
//! has a file open on it), dismount, allow removal, then eject. Rockbox
//! leaves its USB screen when it receives the eject.

use crate::{Error, Result};
use std::path::Path;

#[cfg(windows)]
pub fn eject(root: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FlushFileBuffers, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Ioctl::{
        FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA, IOCTL_STORAGE_MEDIA_REMOVAL, PREVENT_MEDIA_REMOVAL,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let s = root.display().to_string();
    let letter = s.chars().next().filter(|c| c.is_ascii_alphabetic() && s.get(1..2) == Some(":")).ok_or_else(|| Error::Other(format!("{s} isn't a drive letter")))?;
    let device: Vec<u16> = std::ffi::OsStr::new(&format!("\\\\.\\{letter}:")).encode_wide().chain(Some(0)).collect();

    unsafe {
        let h = CreateFileW(device.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return Err(Error::Other(format!("can't open drive {letter}: ({})", std::io::Error::last_os_error())));
        }
        let ioctl = |code: u32, input: *const core::ffi::c_void, len: u32| -> bool {
            let mut ret = 0u32;
            DeviceIoControl(h, code, input, len, std::ptr::null_mut(), 0, &mut ret, std::ptr::null_mut()) != 0
        };
        let result = (|| {
            FlushFileBuffers(h);
            // Retry the lock briefly: Explorer or antivirus may be finishing up.
            let mut locked = false;
            for _ in 0..20 {
                if ioctl(FSCTL_LOCK_VOLUME, std::ptr::null(), 0) {
                    locked = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            if !locked {
                return Err(Error::Other(
                    "The iPod is still in use. Close any program or Explorer window that has files open on it, then try again.".into(),
                ));
            }
            if !ioctl(FSCTL_DISMOUNT_VOLUME, std::ptr::null(), 0) {
                return Err(Error::Other(format!("couldn't dismount {letter}: ({})", std::io::Error::last_os_error())));
            }
            let allow = PREVENT_MEDIA_REMOVAL { PreventMediaRemoval: 0 };
            ioctl(IOCTL_STORAGE_MEDIA_REMOVAL, &allow as *const _ as *const _, std::mem::size_of::<PREVENT_MEDIA_REMOVAL>() as u32);
            if !ioctl(IOCTL_STORAGE_EJECT_MEDIA, std::ptr::null(), 0) {
                return Err(Error::Other(format!("couldn't eject {letter}: ({})", std::io::Error::last_os_error())));
            }
            Ok(())
        })();
        CloseHandle(h);
        result
    }
}

#[cfg(target_os = "macos")]
pub fn eject(root: &Path) -> Result<()> {
    run("diskutil", &["eject", &root.display().to_string()])
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn eject(root: &Path) -> Result<()> {
    run("sync", &[])?;
    run("udisksctl", &["unmount", "--block-device", &mount_source(root)?]).or_else(|_| run("umount", &[&root.display().to_string()]))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn mount_source(root: &Path) -> Result<String> {
    let mounts = std::fs::read_to_string("/proc/mounts")?;
    let target = root.display().to_string();
    mounts
        .lines()
        .find_map(|l| {
            let mut f = l.split_whitespace();
            let src = f.next()?;
            (f.next()? == target.trim_end_matches('/')).then(|| src.to_string())
        })
        .ok_or_else(|| Error::Other(format!("{target} isn't mounted")))
}

#[cfg(unix)]
fn run(cmd: &str, args: &[&str]) -> Result<()> {
    let out = std::process::Command::new(cmd).args(args).output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::Other(String::from_utf8_lossy(&out.stderr).trim().to_string()))
    }
}

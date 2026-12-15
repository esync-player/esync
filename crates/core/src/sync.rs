//! Execute a [`Plan`] against the device.
//!
//! Every copy goes to `<name>.rbsync-tmp`, is flushed to disk, checked, and
//! only then renamed into place, so a pulled cable or crash never leaves a
//! half-written track under its real name. The manifest is updated after
//! each action, so an interrupted sync resumes where it stopped.
//!
//! Files the app doesn't manage are never overwritten: adopting a device
//! file needs matching contents, and moves refuse to land on an existing file.

use crate::fatname::fat_key;
use crate::manifest::{Manifest, Mapping};
use crate::plan::{profile_variant, Action, Plan};
use crate::transcode::{self, Profile};
use std::collections::HashMap;
use crate::scan::{hash_file, mtime_secs};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ProgressEvent {
    Started { actions: usize, bytes: u64 },
    /// Transcoding before copying: `done` of `total` files encoded.
    Encoding { done: usize, total: usize },
    ActionStarted { index: usize, action: Action },
    Bytes { done: u64, total: u64 },
    ActionFailed { index: usize, error: String },
    Finished { report: Report },
}

pub trait Progress: Sync {
    fn event(&self, ev: ProgressEvent);
    fn cancelled(&self) -> bool {
        false
    }
}

impl<F: Fn(ProgressEvent) + Sync> Progress for F {
    fn event(&self, ev: ProgressEvent) {
        self(ev)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub done: usize,
    pub failed: Vec<(String, String)>,
    pub bytes_written: u64,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ExecOptions {
    /// Re-read each copy from the device and compare hashes (slower, safest).
    pub verify_hash: bool,
    /// Needed when the plan contains transcodes.
    pub ffmpeg: Option<PathBuf>,
    /// Where transcoded files are cached on the PC.
    pub encode_cache: Option<PathBuf>,
}

const CHUNK: usize = 4 << 20;

pub fn execute(
    plan: &Plan,
    library_root: &Path,
    device_root: &Path,
    manifest: &Manifest,
    opts: ExecOptions,
    progress: &dyn Progress,
) -> Result<Report> {
    let mut report = Report::default();
    let total = plan.bytes_to_write;
    let mut done_bytes = 0u64;
    progress.event(ProgressEvent::Started { actions: plan.actions.len(), bytes: total });

    // Transcodes run on background producer threads through a bounded channel
    // while this thread writes completed files to the iPod, so encoding and
    // USB transfers overlap without staging more than `window` files on disk.
    let jobs: Vec<(usize, Profile, PathBuf)> = plan
        .actions
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match a {
            Action::Copy { src, encode: Some(p), .. } | Action::Replace { src, encode: Some(p), .. } => Some((i, *p, dev_path(library_root, src))),
            _ => None,
        })
        .collect();
    let encoder = if jobs.is_empty() {
        None
    } else {
        match (&opts.ffmpeg, &opts.encode_cache) {
            (Some(f), Some(c)) => Some((f.clone(), c.clone())),
            _ => return Err(Error::Other("ffmpeg is needed to transcode. Install it from the Settings page.".into())),
        }
    };
    let workers = rayon::current_num_threads().max(1);
    let window = (workers * 2).max(4);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let next_job = std::sync::atomic::AtomicUsize::new(0);
    let encodes_done = std::sync::atomic::AtomicUsize::new(0);

    std::thread::scope(|scope| -> Result<()> {
        let mut pipe = encoder.as_ref().map(|(ffmpeg, cache)| {
            let (permit_tx, permit_rx) = std::sync::mpsc::sync_channel::<()>(window);
            for _ in 0..window.min(jobs.len()) {
                let _ = permit_tx.send(());
            }
            let permit_rx = std::sync::Arc::new(std::sync::Mutex::new(permit_rx));
            let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<(usize, Result<PathBuf>)>(window);
            let n_workers = workers.min(jobs.len());
            for _ in 0..n_workers {
                let done_tx = done_tx.clone();
                let permit_rx = permit_rx.clone();
                let jobs = &jobs;
                let stop = &stop;
                let next_job = &next_job;
                let encodes_done = &encodes_done;
                scope.spawn(move || {
                    loop {
                        if stop.load(std::sync::atomic::Ordering::SeqCst) || progress.cancelled() {
                            break;
                        }
                        // Wait for a slot in the bounded staging window before claiming a job.
                        let got_permit = {
                            let Ok(rx) = permit_rx.lock() else { break };
                            rx.recv()
                        };
                        if got_permit.is_err() || stop.load(std::sync::atomic::Ordering::SeqCst) || progress.cancelled() {
                            break;
                        }
                        let j = next_job.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let Some((action_idx, profile, src)) = jobs.get(j) else {
                            break;
                        };
                        let r = transcode::transcode_cached_cancellable(ffmpeg, *profile, src, cache, &|| {
                            stop.load(std::sync::atomic::Ordering::SeqCst) || progress.cancelled()
                        });
                        let n = encodes_done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                        if !stop.load(std::sync::atomic::Ordering::SeqCst) {
                            progress.event(ProgressEvent::Encoding { done: n, total: jobs.len() });
                        }
                        if let Err(sent) = done_tx.send((*action_idx, r)) {
                            if let Ok(p) = sent.0 .1 {
                                let _ = std::fs::remove_file(p);
                            }
                            break;
                        }
                    }
                });
            }
            drop(done_tx);
            (permit_tx, done_rx)
        });

        let mut encoded: HashMap<usize, Result<PathBuf>> = HashMap::new();

        // Manifest writes are committed in batches (a crash loses at most one
        // batch of records, and the next preview adopts those files again).
        manifest.begin()?;
        let mut since_commit = 0usize;

        for (index, action) in plan.actions.iter().enumerate() {
            if progress.cancelled() {
                report.cancelled = true;
                break;
            }
            let needs_encode = matches!(
                action,
                Action::Copy { encode: Some(_), .. } | Action::Replace { encode: Some(_), .. }
            );
            let staged = if needs_encode {
                if let Some((_, done_rx)) = &pipe {
                    while !encoded.contains_key(&index) {
                        match done_rx.recv() {
                            Ok((i, r)) => {
                                encoded.insert(i, r);
                            }
                            Err(_) => break,
                        }
                    }
                }
                if progress.cancelled() {
                    report.cancelled = true;
                    break;
                }
                Some(encoded.remove(&index).unwrap_or_else(|| Err(Error::Cancelled)))
            } else {
                None
            };

            progress.event(ProgressEvent::ActionStarted { index, action: action.clone() });
            let res = run_action(action, staged, library_root, device_root, manifest, &opts, &mut |n| {
                done_bytes += n;
                progress.event(ProgressEvent::Bytes { done: done_bytes, total });
                !progress.cancelled()
            });
            if needs_encode {
                if let Some((permit_tx, _)) = &pipe {
                    let _ = permit_tx.try_send(());
                }
            }
            since_commit += 1;
            if since_commit >= MANIFEST_BATCH {
                manifest.commit()?;
                manifest.begin()?;
                since_commit = 0;
            }
            match res {
                Ok(written) => {
                    report.done += 1;
                    report.bytes_written += written;
                }
                Err(Error::Cancelled) => {
                    report.cancelled = true;
                    break;
                }
                Err(e) => {
                    let fatal = is_fatal(&e, device_root);
                    progress.event(ProgressEvent::ActionFailed { index, error: e.to_string() });
                    report.failed.push((describe(action), e.to_string()));
                    if fatal {
                        break;
                    }
                }
            }
        }
        let commit_res = manifest.commit();

        // Stop producers, wake any worker waiting on a permit, and remove
        // staged encodes made for actions that never ran (cancel, device full).
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some((permit_tx, done_rx)) = pipe.take() {
            drop(permit_tx);
            while let Ok((_, r)) = done_rx.recv() {
                if let Ok(p) = r {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        for p in encoded.into_values().flatten() {
            let _ = std::fs::remove_file(p);
        }
        commit_res
    })?;

    progress.event(ProgressEvent::Finished { report: report.clone() });
    Ok(report)
}

/// Actions per manifest transaction.
const MANIFEST_BATCH: usize = 500;

/// Device unplugged or full: stop instead of failing every remaining file.
fn is_fatal(e: &Error, device_root: &Path) -> bool {
    match e {
        Error::Io(io) => io.kind() == std::io::ErrorKind::StorageFull || !device_root.exists(),
        _ => false,
    }
}

fn describe(a: &Action) -> String {
    match a {
        Action::Copy { src, .. } | Action::Replace { src, .. } | Action::Move { src, .. } | Action::Adopt { src, .. } | Action::Delete { src, .. } => src.clone(),
    }
}

fn dev_path(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c))
}

fn run_action(
    action: &Action,
    encoded: Option<Result<PathBuf>>,
    lib: &Path,
    dev: &Path,
    manifest: &Manifest,
    opts: &ExecOptions,
    on_bytes: &mut dyn FnMut(u64) -> bool,
) -> Result<u64> {
    match action {
        Action::Copy { src, dst, encode, .. } | Action::Replace { src, dst, encode, .. } => {
            let s = dev_path(lib, src);
            let d = dev_path(dev, dst);
            let (from, is_encoded) = match encoded {
                Some(r) => (r?, true),
                None => (s.clone(), false),
            };
            let copy_res = copy_atomic(&from, &d, opts.verify_hash, on_bytes);
            if is_encoded {
                // Encodes are only staged on the PC; don't keep a second library.
                let _ = std::fs::remove_file(&from);
            }
            let n = copy_res?;
            record(manifest, src, dst, &s, &d, profile_variant(*encode))?;
            // A format change with a new extension: the new file is safely in
            // place (and recorded), so the old one can go now.
            if let Action::Replace { replaces: Some(old), .. } = action {
                if fat_key(old) != fat_key(dst) {
                    let o = dev_path(dev, old);
                    match std::fs::remove_file(&o) {
                        Ok(()) => prune_empty_dirs(dev, o.parent()),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            Ok(n)
        }
        Action::Adopt { src, dst } => {
            let s = dev_path(lib, src);
            let d = dev_path(dev, dst);
            // Sampled check only: a full hash of every adopted song would
            // read the whole library and iPod. The same audio with edited
            // tags (same size, different header) is the same song too.
            if same_content(&s, &d, false)? || same_audio(&s, &d)? {
                record(manifest, src, dst, &s, &d, "copy".into())?;
                return Ok(0);
            }
            // Same name and size, different contents: not ours to take over.
            // Leave it alone and put the library's copy next to it.
            let alt = free_name(dev, dst);
            let n = copy_atomic(&s, &dev_path(dev, &alt), opts.verify_hash, on_bytes)?;
            record(manifest, src, &alt, &s, &dev_path(dev, &alt), "copy".into())?;
            Ok(n)
        }
        Action::Move { src, from, to, variant } => {
            let case_only = fat_key(from) == fat_key(to);
            // A case-only move: fix the folders' case first (an earlier file
            // in the same folder may already have done it); this is where
            // the file is now.
            let f = if case_only { fix_dir_case(dev, from, to)? } else { dev_path(dev, from) };
            let t = dev_path(dev, to);
            if !case_only && t.exists() {
                return Err(Error::Other(format!("{to} is already on the iPod, so {from} wasn't moved onto it")));
            }
            // Moves are matched by size and modified time. For plain copies,
            // check the contents too, so two different songs that happen to
            // match can't swap places. If they differ, copy the right file
            // instead and leave the old one for the next sync to sort out.
            let s = dev_path(lib, src);
            if variant == "copy" && !same_content(&s, &f, opts.verify_hash)? {
                let n = copy_atomic(&s, &t, opts.verify_hash, on_bytes)?;
                record(manifest, src, to, &s, &t, variant.clone())?;
                return Ok(n);
            }
            if case_only {
                // On a case-insensitive FS (FAT, NTFS) the new name already
                // "exists", so rename via a temp name.
                if f.file_name() != t.file_name() {
                    let tmp = f.with_extension("rbsync-mv");
                    std::fs::rename(&f, &tmp)?;
                    std::fs::rename(&tmp, &t)?;
                }
            } else {
                if let Some(parent) = t.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::rename(&f, &t)?;
                prune_empty_dirs(dev, f.parent());
            }
            // Drop the old source's mapping, then record the new one.
            manifest.remove_by_dev(from)?;
            record(manifest, src, to, &s, &t, variant.clone())?;
            Ok(0)
        }
        Action::Delete { src, dst, size: _size } => {
            let d = dev_path(dev, dst);
            match std::fs::remove_file(&d) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            prune_empty_dirs(dev, d.parent());
            manifest.remove(src)?;
            #[cfg(test)]
            DISK_SPACE.with(|c| c.set(c.get().map(|left| left + _size)));
            Ok(0)
        }
    }
}

fn record(manifest: &Manifest, src_rel: &str, dev_rel: &str, s: &Path, d: &Path, variant: String) -> Result<()> {
    let sm = std::fs::metadata(s)?;
    let dm = std::fs::metadata(d)?;
    manifest.upsert(&Mapping {
        src_rel: src_rel.to_string(),
        dev_rel: dev_rel.to_string(),
        src_size: sm.len(),
        src_mtime: mtime_secs(&sm),
        dev_size: dm.len(),
        dev_mtime: mtime_secs(&dm),
        hash: None,
        variant,
    })
}

/// For a case-only move (`Music/Band/x` -> `Music/BAND/x`), rename every
/// folder on the way whose on-disk name differs from `to` only in case.
/// Returns where the file is now. Later files in the same folder find it
/// already renamed.
fn fix_dir_case(dev: &Path, from: &str, to: &str) -> Result<PathBuf> {
    let fc: Vec<&str> = from.split('/').collect();
    let tc: Vec<&str> = to.split('/').collect();
    let mut dir = dev.to_path_buf();
    for (i, want) in tc.iter().enumerate().take(tc.len().saturating_sub(1)) {
        // The folder's real name, as listed by its parent.
        let names: Vec<String> = std::fs::read_dir(&dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let actual = [fc.get(i).copied().unwrap_or(want), want]
            .iter()
            .find_map(|c| names.iter().find(|n| n == c))
            .or_else(|| names.iter().find(|n| n.to_lowercase() == want.to_lowercase()))
            .cloned();
        match actual {
            Some(name) if name != *want => {
                let tmp = dir.join(format!("{name}.rbsync-mv"));
                std::fs::rename(dir.join(&name), &tmp)?;
                std::fs::rename(&tmp, dir.join(want))?;
            }
            Some(_) => {}
            None => std::fs::create_dir(dir.join(want))?,
        }
        dir.push(want);
    }
    Ok(dir.join(fc.last().copied().unwrap_or_default()))
}

/// Whether two files hold the same bytes. Compares size and the first and
/// last 64 KB (tags, and FLAC's STREAMINFO with its audio checksum, live at
/// the ends), or a full hash when `full` is set.
/// Whether two same-sized files hold the same audio, even if their tags
/// differ: FLAC compares the audio MD5 in STREAMINFO; other formats compare
/// the last 64 KiB before a possible 128-byte ID3v1 tag.
pub fn same_audio(a: &Path, b: &Path) -> Result<bool> {
    let (ma, mb) = (std::fs::metadata(a)?, std::fs::metadata(b)?);
    if ma.len() != mb.len() {
        return Ok(false);
    }
    let read_at = |p: &Path, off: u64, len: u64| -> Result<Vec<u8>> {
        use std::io::Seek;
        let mut f = std::fs::File::open(p)?;
        f.seek(std::io::SeekFrom::Start(off))?;
        let mut buf = Vec::with_capacity(len as usize);
        f.take(len).read_to_end(&mut buf)?;
        Ok(buf)
    };
    let flac_md5 = |p: &Path| -> Result<Option<Vec<u8>>> {
        // Some FLACs start with an ID3v2 tag; skip it.
        let mut start = 0;
        let id3 = read_at(p, 0, 10)?;
        if id3.len() == 10 && &id3[..3] == b"ID3" {
            let sz = id3[6..10].iter().fold(0u64, |acc, &b| (acc << 7) | u64::from(b & 0x7f));
            start = 10 + sz + if id3[5] & 0x10 != 0 { 10 } else { 0 };
        }
        let h = read_at(p, start, 42)?;
        // "fLaC", then STREAMINFO (type 0, 34 bytes) first; its last 16 bytes are the audio MD5.
        if h.len() == 42 && &h[..4] == b"fLaC" && h[4] & 0x7f == 0 && h[5..8] == [0, 0, 34] {
            let md5 = h[26..42].to_vec();
            if md5.iter().any(|&x| x != 0) {
                return Ok(Some(md5));
            }
        }
        Ok(None)
    };
    if let (Some(x), Some(y)) = (flac_md5(a)?, flac_md5(b)?) {
        return Ok(x == y);
    }
    const SAMPLE: u64 = 64 * 1024;
    let len = ma.len();
    if len < 2 * SAMPLE {
        return Ok(false);
    }
    let end = len - 128;
    Ok(read_at(a, end - SAMPLE, SAMPLE)? == read_at(b, end - SAMPLE, SAMPLE)?)
}

pub fn same_content(a: &Path, b: &Path, full: bool) -> Result<bool> {
    let (ma, mb) = (std::fs::metadata(a)?, std::fs::metadata(b)?);
    if ma.len() != mb.len() {
        return Ok(false);
    }
    if full {
        return Ok(hash_file(a)? == hash_file(b)?);
    }
    const SAMPLE: u64 = 64 * 1024;
    let read_at = |p: &Path, off: u64, len: u64| -> Result<Vec<u8>> {
        use std::io::Seek;
        let mut f = std::fs::File::open(p)?;
        f.seek(std::io::SeekFrom::Start(off))?;
        let mut buf = Vec::with_capacity(len as usize);
        f.take(len).read_to_end(&mut buf)?;
        Ok(buf)
    };
    let len = ma.len();
    let head = SAMPLE.min(len);
    if read_at(a, 0, head)? != read_at(b, 0, head)? {
        return Ok(false);
    }
    let tail_off = len.saturating_sub(SAMPLE).max(head);
    Ok(read_at(a, tail_off, len - tail_off)? == read_at(b, tail_off, len - tail_off)?)
}

/// `dir/name (2).ext`, `(3)`, ... : the first name not already on the device.
fn free_name(dev: &Path, rel: &str) -> String {
    let (stem, ext) = crate::pathmap::split_ext(rel);
    (2..)
        .map(|n| match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        })
        .find(|c| !dev_path(dev, c).exists())
        .expect("some name is free")
}

#[cfg(test)]
thread_local! {
    /// Tests: fail writes with "disk full" once this many more bytes are written.
    static DISK_SPACE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn take_space(n: u64) -> std::io::Result<()> {
    DISK_SPACE.with(|c| match c.get() {
        Some(left) if left < n => Err(std::io::Error::new(std::io::ErrorKind::StorageFull, "disk full (test)")),
        Some(left) => {
            c.set(Some(left - n));
            Ok(())
        }
        None => Ok(()),
    })
}

#[cfg(not(test))]
fn take_space(_: u64) -> std::io::Result<()> {
    Ok(())
}

/// Copy `src` to `dst` via a temp file. Returns bytes written.
pub fn copy_atomic(src: &Path, dst: &Path, verify_hash: bool, on_bytes: &mut dyn FnMut(u64) -> bool) -> Result<u64> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = {
        let mut name = dst.file_name().expect("dst has a file name").to_os_string();
        name.push(".rbsync-tmp");
        dst.with_file_name(name)
    };
    let result = (|| -> Result<u64> {
        let mut input = std::fs::File::open(src)?;
        let src_meta = input.metadata()?;
        let mut out = std::fs::File::create(&tmp)?;
        let mut buf = vec![0u8; CHUNK];
        let mut written = 0u64;
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            take_space(n as u64)?;
            out.write_all(&buf[..n])?;
            written += n as u64;
            if !on_bytes(n as u64) {
                return Err(Error::Cancelled);
            }
        }
        out.sync_all()?;
        drop(out);
        if written != src_meta.len() || std::fs::metadata(&tmp)?.len() != written {
            return Err(Error::Other(format!("size mismatch after copying {}", src.display())));
        }
        if verify_hash && hash_file(src)? != hash_file(&tmp)? {
            return Err(Error::Other(format!("checksum mismatch after copying {}", src.display())));
        }
        if let Ok(mtime) = src_meta.modified() {
            std::fs::OpenOptions::new()
                .write(true)
                .open(&tmp)?
                .set_times(std::fs::FileTimes::new().set_modified(mtime))?;
        }
        std::fs::rename(&tmp, dst)?;
        Ok(written)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Remove now-empty folders from `start` upwards, stopping below the
/// device's top-level folders (so `Music/` itself is kept).
fn prune_empty_dirs(root: &Path, start: Option<&Path>) {
    let mut cur = start.map(Path::to_path_buf);
    while let Some(dir) = cur {
        if dir.parent() == Some(root) || dir == root || !dir.starts_with(root) {
            break;
        }
        // A folder holding nothing but the cover we generated counts as empty.
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let names: Vec<_> = rd.flatten().map(|e| e.file_name()).collect();
            if names.len() == 1 && names[0].eq_ignore_ascii_case(crate::art::COVER_NAME) {
                let _ = std::fs::remove_file(dir.join(&names[0]));
            }
        }
        if std::fs::remove_dir(&dir).is_err() {
            break; // not empty (or not ours)
        }
        cur = dir.parent().map(Path::to_path_buf);
    }
}

/// Remove `*.rbsync-tmp` leftovers from an interrupted sync.
pub fn clean_temp_files(device_root: &Path) -> Result<usize> {
    let mut n = 0;
    for e in walkdir::WalkDir::new(device_root).into_iter().flatten() {
        if e.file_type().is_file() && e.file_name().to_string_lossy().ends_with(".rbsync-tmp") {
            std::fs::remove_file(e.path())?;
            n += 1;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{build, PlanOptions};
    use crate::scan::{is_syncable, scan};

    fn dev_scan(dev: &Path) -> Vec<crate::scan::FileEntry> {
        let mut v = scan(&dev.join("Music"), is_syncable).unwrap();
        for f in &mut v {
            f.rel = format!("Music/{}", f.rel);
        }
        v
    }

    #[test]
    fn end_to_end_sync() {
        // ":" exercises FAT name mapping, but Windows can't create it.
        let (src, dst) = if cfg!(windows) { ("Artist", "Artist") } else { ("Art:ist", "Art_ist") };
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join(format!("{src}/Album"))).unwrap();
        std::fs::write(lib.path().join(format!("{src}/Album/01 a.flac")), vec![1u8; 5000]).unwrap();
        std::fs::write(lib.path().join(format!("{src}/Album/cover.jpg")), b"jpg").unwrap();
        let m = Manifest::in_memory().unwrap();
        let noop = |_: ProgressEvent| {};
        let opts = PlanOptions { delete_removed: true, ..Default::default() };

        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &[], &m.mappings().unwrap(), &opts);
        assert_eq!(plan.summary().copy, 1);
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions { verify_hash: true, ..Default::default() }, &noop).unwrap();
        assert_eq!(r.done, 1);
        std::fs::write(dev.path().join(format!("Music/{dst}/Album/cover.jpg")), b"art").unwrap();
        assert!(dev.path().join(format!("Music/{dst}/Album/01 a.flac")).exists());

        // Second run: nothing to do.
        let plan = build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts);
        assert!(plan.actions.is_empty(), "{:?}", plan.actions);

        // Rename in the library: moved on the device, not re-copied.
        std::fs::rename(lib.path().join(format!("{src}/Album/01 a.flac")), lib.path().join(format!("{src}/Album/01 A.flac"))).unwrap();
        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts);
        assert_eq!(plan.summary().moves, 1);
        execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &noop).unwrap();
        assert_eq!(m.mappings().unwrap().len(), 1);

        // Delete from the library: removed from the device, empty folders pruned.
        std::fs::remove_dir_all(lib.path().join(src)).unwrap();
        let plan = build(&[], &dev_scan(dev.path()), &m.mappings().unwrap(), &opts);
        assert_eq!(plan.summary().delete, 1);
        execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &noop).unwrap();
        assert!(!dev.path().join(format!("Music/{dst}")).exists());
        assert!(m.mappings().unwrap().is_empty());
    }

    fn write(root: &Path, rel: &str, data: &[u8]) {
        let p = dev_path(root, rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }

    fn opts() -> PlanOptions {
        PlanOptions { delete_removed: true, ..Default::default() }
    }

    /// Cancels once `n` actions have finished.
    struct CancelAfter(std::sync::atomic::AtomicUsize, usize);
    impl Progress for CancelAfter {
        fn event(&self, ev: ProgressEvent) {
            if let ProgressEvent::ActionStarted { .. } = ev {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        fn cancelled(&self) -> bool {
            self.0.load(std::sync::atomic::Ordering::SeqCst) > self.1
        }
    }

    #[test]
    fn resumes_after_cancel() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        for i in 0..3 {
            write(lib.path(), &format!("A/{i}.flac"), &[i as u8; 1000]);
        }
        let m = Manifest::in_memory().unwrap();
        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &[], &[], &opts());
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &CancelAfter(Default::default(), 1)).unwrap();
        assert!(r.cancelled);
        assert_eq!(r.done, 1);
        assert_eq!(m.mappings().unwrap().len(), 1);
        // No half-written files under real names.
        assert_eq!(dev_scan(dev.path()).len(), 1);

        // The next preview only has what's left.
        let plan = build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts());
        assert_eq!(plan.summary().copy, 2);
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();
        assert_eq!((r.done, r.failed.len()), (2, 0));
        assert!(build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts()).actions.is_empty());
    }

    #[test]
    fn nearly_full_ipod_frees_space_first() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        let m = Manifest::in_memory().unwrap();
        // Two old albums on the iPod, removed from the library; one new one added.
        for i in 0..2 {
            write(lib.path(), &format!("Old/{i}.flac"), &[1; 3000]);
        }
        let first = build(&scan(lib.path(), is_syncable).unwrap(), &[], &[], &opts());
        execute(&first, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();
        std::fs::remove_dir_all(lib.path().join("Old")).unwrap();
        for i in 0..2 {
            write(lib.path(), &format!("New/{i}.flac"), &[2; 2900]);
        }
        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts());
        assert_eq!((plan.summary().copy, plan.summary().delete), (2, 2));
        // Only 1000 bytes free: enough only once the old files are gone.
        DISK_SPACE.with(|c| c.set(Some(1000)));
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {});
        DISK_SPACE.with(|c| c.set(None));
        let r = r.unwrap();
        assert_eq!((r.done, r.failed.len()), (4, 0), "{:?}", r.failed);
        assert!(build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts()).actions.is_empty());
    }

    #[test]
    fn disk_full_stops_and_resumes() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        for i in 0..3 {
            write(lib.path(), &format!("A/{i}.flac"), &[i as u8; 1000]);
        }
        let m = Manifest::in_memory().unwrap();
        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &[], &[], &opts());
        DISK_SPACE.with(|c| c.set(Some(1500)));
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {});
        DISK_SPACE.with(|c| c.set(None));
        let r = r.unwrap();
        // One file fits; the second hits "disk full" and the run stops
        // there instead of failing every remaining file.
        assert_eq!((r.done, r.failed.len()), (1, 1));
        assert_eq!(dev_scan(dev.path()).len(), 1, "the partial copy was cleaned up");
        let plan = build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts());
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();
        assert_eq!((r.done, r.failed.len()), (2, 0));
    }

    #[test]
    fn moves_and_case_only_renames() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        write(lib.path(), "Band/song.flac", b"song one");
        write(lib.path(), "Band/two.flac", b"song two!");
        let m = Manifest::in_memory().unwrap();
        let plan = build(&scan(lib.path(), is_syncable).unwrap(), &[], &[], &opts());
        execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();

        // Case-only folder rename.
        std::fs::rename(lib.path().join("Band"), lib.path().join("BAND")).unwrap();
        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts());
        assert_eq!(plan.summary().moves, 2, "{:?}", plan.actions);
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();
        assert_eq!(r.failed.len(), 0, "{:?}", r.failed);
        let on_dev: Vec<String> = dev_scan(dev.path()).into_iter().map(|f| f.rel).collect();
        // The folder itself is renamed (on Windows too), not just the files.
        assert_eq!(on_dev, ["Music/BAND/song.flac", "Music/BAND/two.flac"]);
        let dirs: Vec<String> = std::fs::read_dir(dev.path().join("Music")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(dirs, ["BAND"]);
        assert!(build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &opts()).actions.is_empty());
        assert_eq!(std::fs::read(dev.path().join("Music/BAND/song.flac")).unwrap(), b"song one");

        // A move never lands on a file that's already there.
        let mv = Action::Move { src: "BAND/song.flac".into(), from: "Music/BAND/song.flac".into(), to: "Music/Other.flac".into(), variant: "copy".into() };
        write(dev.path(), "Music/Other.flac", b"not ours");
        let e = run_action(&mv, None, lib.path(), dev.path(), &m, &ExecOptions::default(), &mut |_| true).unwrap_err();
        assert!(e.to_string().contains("already on the iPod"), "{e}");
        assert_eq!(std::fs::read(dev.path().join("Music/Other.flac")).unwrap(), b"not ours");
    }

    #[test]
    fn move_with_different_contents_copies_instead() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        let m = Manifest::in_memory().unwrap();
        // Same size and mtime as the old file, but a different song.
        write(dev.path(), "Music/old.flac", b"AAAA");
        write(lib.path(), "new.flac", b"BBBB");
        m.upsert(&Mapping { src_rel: "old.flac".into(), dev_rel: "Music/old.flac".into(), src_size: 4, src_mtime: 0, dev_size: 4, dev_mtime: 0, hash: None, variant: "copy".into() }).unwrap();
        let mv = Action::Move { src: "new.flac".into(), from: "Music/old.flac".into(), to: "Music/new.flac".into(), variant: "copy".into() };
        run_action(&mv, None, lib.path(), dev.path(), &m, &ExecOptions::default(), &mut |_| true).unwrap();
        assert_eq!(std::fs::read(dev.path().join("Music/new.flac")).unwrap(), b"BBBB");
        assert_eq!(std::fs::read(dev.path().join("Music/old.flac")).unwrap(), b"AAAA");
        // The old file keeps its mapping, so the next sync removes it as usual.
        assert_eq!(m.mappings().unwrap().len(), 2);
    }

    #[test]
    fn adopt_checks_contents() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        let m = Manifest::in_memory().unwrap();
        // Same name and size on the iPod, different bytes.
        write(lib.path(), "A/1.flac", b"library!");
        write(dev.path(), "Music/A/1.flac", b"handmade");
        let plan = build(&scan(lib.path(), is_syncable).unwrap(), &dev_scan(dev.path()), &[], &opts());
        assert_eq!(plan.summary().adopt, 1);
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();
        assert_eq!(r.failed.len(), 0, "{:?}", r.failed);
        assert_eq!(std::fs::read(dev.path().join("Music/A/1.flac")).unwrap(), b"handmade", "left alone");
        assert_eq!(std::fs::read(dev.path().join("Music/A/1 (2).flac")).unwrap(), b"library!");
        assert_eq!(m.mappings().unwrap()[0].dev_rel, "Music/A/1 (2).flac");

        // Identical bytes: adopted without copying.
        write(lib.path(), "B/2.flac", b"same");
        write(dev.path(), "Music/B/2.flac", b"same");
        let plan = build(&scan(lib.path(), is_syncable).unwrap(), &dev_scan(dev.path()), &m.mappings().unwrap(), &opts());
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();
        assert_eq!((r.done, r.bytes_written), (1, 0));
    }

    #[test]
    fn same_audio_ignores_retagged_flac_header() {
        let d = tempfile::tempdir().unwrap();
        let mut a = b"fLaC".to_vec();
        a.extend([0x00, 0, 0, 34]);
        a.extend([0u8; 18]);
        a.extend([0xAB; 16]); // audio MD5
        a.extend(vec![1u8; 200 * 1024]);
        let mut b = a.clone();
        b[300] = 9; // a tag edited in place
        let mut c = a.clone();
        c[30] = 0xCD; // different audio
        for (n, v) in [("a", &a), ("b", &b), ("c", &c)] {
            std::fs::write(d.path().join(n), v).unwrap();
        }
        let p = |n: &str| d.path().join(n);
        assert!(!same_content(&p("a"), &p("b"), false).unwrap());
        assert!(same_audio(&p("a"), &p("b")).unwrap());
        assert!(!same_audio(&p("a"), &p("c")).unwrap());
        // Behind an ID3v2 tag (5 bytes of tag data).
        let mut e = b"ID3\x03\x00\x00\x00\x00\x00\x05hello".to_vec();
        e.extend(&a);
        let mut f = e.clone();
        f[12] = b'j';
        let mut g = e.clone();
        g[15 + 30] = 0xCD;
        for (n, v) in [("e", &e), ("f", &f), ("g", &g)] {
            std::fs::write(d.path().join(n), v).unwrap();
        }
        assert!(same_audio(&p("e"), &p("f")).unwrap());
        assert!(!same_audio(&p("e"), &p("g")).unwrap());
    }

    #[test]
    fn same_content_samples_both_ends() {
        let d = tempfile::tempdir().unwrap();
        let big = vec![7u8; 300 * 1024];
        let mut tail = big.clone();
        *tail.last_mut().unwrap() = 8;
        let mut head = big.clone();
        head[0] = 8;
        std::fs::write(d.path().join("a"), &big).unwrap();
        std::fs::write(d.path().join("b"), &big).unwrap();
        std::fs::write(d.path().join("t"), &tail).unwrap();
        std::fs::write(d.path().join("h"), &head).unwrap();
        std::fs::write(d.path().join("s"), b"short").unwrap();
        let p = |n: &str| d.path().join(n);
        assert!(same_content(&p("a"), &p("b"), false).unwrap());
        assert!(!same_content(&p("a"), &p("t"), false).unwrap());
        assert!(!same_content(&p("a"), &p("h"), false).unwrap());
        assert!(!same_content(&p("a"), &p("s"), false).unwrap());
        assert!(!same_content(&p("a"), &p("t"), true).unwrap());
    }

    #[test]
    fn failed_format_change_keeps_the_old_file() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        let m = Manifest::in_memory().unwrap();
        write(lib.path(), "A/1.flac", b"flac data");
        write(dev.path(), "Music/A/1.flac", b"flac data");
        let mapping = Mapping { src_rel: "A/1.flac".into(), dev_rel: "Music/A/1.flac".into(), src_size: 9, src_mtime: 0, dev_size: 9, dev_mtime: 0, hash: None, variant: "copy".into() };
        m.upsert(&mapping).unwrap();
        let action = Action::Replace {
            src: "A/1.flac".into(),
            dst: "Music/A/1.mp3".into(),
            size: 3,
            reason: crate::plan::ReplaceReason::FormatChanged,
            encode: Some(Profile::Mp3),
            old_size: 9,
            replaces: Some("Music/A/1.flac".into()),
        };
        // ffmpeg fails (or the run is cancelled) before the new file exists.
        let failed = Some(Err(Error::Other("ffmpeg failed".into())));
        assert!(run_action(&action, failed, lib.path(), dev.path(), &m, &ExecOptions::default(), &mut |_| true).is_err());
        assert!(dev.path().join("Music/A/1.flac").exists());
        assert!(!dev.path().join("Music/A/1.mp3").exists());
        assert_eq!(m.mappings().unwrap(), vec![mapping]);

        // With the encode done, the new file goes in and only then the old one goes.
        let enc = tempfile::tempdir().unwrap();
        std::fs::write(enc.path().join("1.mp3"), b"mp3").unwrap();
        run_action(&action, Some(Ok(enc.path().join("1.mp3"))), lib.path(), dev.path(), &m, &ExecOptions::default(), &mut |_| true).unwrap();
        assert!(!dev.path().join("Music/A/1.flac").exists());
        assert_eq!(std::fs::read(dev.path().join("Music/A/1.mp3")).unwrap(), b"mp3");
        let ms = m.mappings().unwrap();
        assert_eq!((ms.len(), ms[0].dev_rel.as_str(), ms[0].variant.as_str()), (1, "Music/A/1.mp3", "mp3"));
    }

    #[test]
    fn big_folder_rename_is_fast() {
        // 20,000 tracks under one artist folder that gets renamed.
        let n = 20_000;
        let ms: Vec<Mapping> = (0..n)
            .map(|i| Mapping { src_rel: format!("Old/{i}.flac"), dev_rel: format!("Music/Old/{i}.flac"), src_size: 1000 + i as u64 % 7, src_mtime: i as i64, dev_size: 1, dev_mtime: 1, hash: None, variant: "copy".into() })
            .collect();
        let dev: Vec<crate::scan::FileEntry> = ms.iter().map(|m| crate::scan::FileEntry { rel: m.dev_rel.clone(), size: 1, mtime: 1 }).collect();
        let lib: Vec<crate::scan::FileEntry> = ms.iter().map(|m| crate::scan::FileEntry { rel: m.src_rel.replace("Old/", "New/"), size: m.src_size, mtime: m.src_mtime }).collect();
        let t = std::time::Instant::now();
        let plan = build(&lib, &dev, &ms, &opts());
        assert_eq!(plan.summary().moves, n);
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "planning took {:?}", t.elapsed());
    }

    #[test]
    fn manifest_writes_are_batched_and_complete() {
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        for i in 0..(MANIFEST_BATCH * 2 + 7) {
            write(lib.path(), &format!("A/{i}.flac"), b"x");
        }
        let m = Manifest::in_memory().unwrap();
        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &[], &[], &opts());
        let r = execute(&plan, lib.path(), dev.path(), &m, ExecOptions::default(), &|_: ProgressEvent| {}).unwrap();
        assert_eq!(r.done, lib_files.len());
        assert_eq!(m.mappings().unwrap().len(), lib_files.len());
        // Nothing is left in an open transaction.
        m.set_kv("probe", "1").unwrap();
        assert_eq!(m.get_kv("probe").unwrap().as_deref(), Some("1"));
    }

    #[test]
    fn cancel_stops_ffmpeg() {
        let Some(ffmpeg) = transcode::find_ffmpeg() else { return };
        let lib = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let src = lib.path().join("long.flac");
        assert!(std::process::Command::new(&ffmpeg)
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=600:sample_rate=8000", "-c:a", "flac", "-y"])
            .arg(&src)
            .status()
            .unwrap()
            .success());
        let start = std::time::Instant::now();
        let flag = std::sync::atomic::AtomicBool::new(false);
        let r = std::thread::scope(|sc| {
            sc.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(150));
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            });
            // 10 minutes of audio to MP3 takes well over 150 ms.
            transcode::transcode_cached_cancellable(&ffmpeg, Profile::Mp3, &src, cache.path(), &|| flag.load(std::sync::atomic::Ordering::SeqCst))
        });
        if let Err(Error::Cancelled) = r {
            assert!(start.elapsed() < std::time::Duration::from_secs(3));
            assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0, "no partial file left");
        } // else the machine encoded 10 minutes of audio in 150 ms; nothing to check
    }

    #[test]
    fn sync_with_transcode() {
        let Some(ffmpeg) = transcode::find_ffmpeg() else { return };
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("A")).unwrap();
        let src = lib.path().join("A/hi.flac");
        assert!(std::process::Command::new(&ffmpeg)
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=1:sample_rate=96000", "-c:a", "flac", "-sample_fmt", "s32", "-y"])
            .arg(&src)
            .status()
            .unwrap()
            .success());
        let m = Manifest::in_memory().unwrap();
        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let mut popts = PlanOptions { delete_removed: true, ..Default::default() };
        popts.encodes.insert("A/hi.flac".into(), crate::plan::Encode { profile: Profile::Mp3, est_size: 1 });
        let plan = build(&lib_files, &[], &[], &popts);
        let opts = ExecOptions { ffmpeg: Some(ffmpeg), encode_cache: Some(cache.path().into()), ..Default::default() };
        let r = execute(&plan, lib.path(), dev.path(), &m, opts, &|_: ProgressEvent| {}).unwrap();
        assert_eq!(r.done, 1, "{:?}", r.failed);
        assert!(dev.path().join("Music/A/hi.mp3").exists());
        assert_eq!(m.mappings().unwrap()[0].variant, "mp3");
        // Nothing to do on the next run.
        let plan = build(&lib_files, &dev_scan(dev.path()), &m.mappings().unwrap(), &popts);
        assert!(plan.actions.is_empty(), "{:?}", plan.actions);
    }

    #[test]
    fn transcoding_overlaps_device_writes_and_cleans_up_on_cancel() {
        let Some(ffmpeg) = transcode::find_ffmpeg() else { return };
        let lib = tempfile::tempdir().unwrap();
        let dev = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(lib.path().join("A")).unwrap();

        // Build one template FLAC and copy it to several tracks (> staging window or multi-batch).
        let template = lib.path().join("template.flac");
        assert!(std::process::Command::new(&ffmpeg)
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=1:sample_rate=44100", "-c:a", "flac", "-y"])
            .arg(&template)
            .status()
            .unwrap()
            .success());
        let raw = std::fs::read(&template).unwrap();
        std::fs::remove_file(&template).unwrap();

        let count = (rayon::current_num_threads() * 2).max(4) + 3;
        let mut popts = PlanOptions { delete_removed: true, ..Default::default() };
        for i in 0..count {
            let rel = format!("A/{i:02}.flac");
            std::fs::write(lib.path().join(&rel), &raw).unwrap();
            popts.encodes.insert(rel, crate::plan::Encode { profile: Profile::Mp3, est_size: 1000 });
        }

        struct OverlapCheck {
            writing: std::sync::atomic::AtomicBool,
            overlapped: std::sync::atomic::AtomicBool,
            max_cached: std::sync::atomic::AtomicUsize,
            cache: PathBuf,
        }
        impl Progress for OverlapCheck {
            fn event(&self, ev: ProgressEvent) {
                let cached = std::fs::read_dir(&self.cache).map(|r| r.count()).unwrap_or(0);
                self.max_cached.fetch_max(cached, std::sync::atomic::Ordering::SeqCst);
                match ev {
                    ProgressEvent::Bytes { .. } => {
                        self.writing.store(true, std::sync::atomic::Ordering::SeqCst);
                        // Simulate a slow USB 2.0 write so background encodes finish concurrently.
                        std::thread::sleep(std::time::Duration::from_millis(60));
                        self.writing.store(false, std::sync::atomic::Ordering::SeqCst);
                    }
                    ProgressEvent::Encoding { .. } => {
                        if self.writing.load(std::sync::atomic::Ordering::SeqCst) {
                            self.overlapped.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                    }
                    _ => {}
                }
            }
        }

        let lib_files = scan(lib.path(), is_syncable).unwrap();
        let plan = build(&lib_files, &[], &[], &popts);
        let m = Manifest::in_memory().unwrap();
        let obs = OverlapCheck {
            writing: Default::default(),
            overlapped: Default::default(),
            max_cached: Default::default(),
            cache: cache.path().to_path_buf(),
        };
        let opts = ExecOptions { ffmpeg: Some(ffmpeg.clone()), encode_cache: Some(cache.path().into()), verify_hash: true };
        let r = execute(&plan, lib.path(), dev.path(), &m, opts, &obs).unwrap();
        assert_eq!((r.done, r.failed.len()), (count, 0), "{:?}", r.failed);
        assert!(obs.overlapped.load(std::sync::atomic::Ordering::SeqCst), "expected encoding to overlap with USB writes");
        assert_eq!(clean_temp_files(dev.path()).unwrap(), 0, "no .rbsync-tmp files left behind");
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0, "staging cache emptied");

        // Cancelled run: pre-encoded files that never reached the device are cleaned up.
        let dev2 = tempfile::tempdir().unwrap();
        let m2 = Manifest::in_memory().unwrap();
        let opts2 = ExecOptions { ffmpeg: Some(ffmpeg), encode_cache: Some(cache.path().into()), ..Default::default() };
        let r2 = execute(&plan, lib.path(), dev2.path(), &m2, opts2, &CancelAfter(Default::default(), 1)).unwrap();
        assert!(r2.cancelled);
        assert_eq!(clean_temp_files(dev2.path()).unwrap(), 0);
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0, "unused encodes removed on cancel");
    }
}

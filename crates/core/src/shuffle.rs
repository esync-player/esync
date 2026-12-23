//! Filling an iPod shuffle.
//!
//! A shuffle runs Apple's software, which plays the songs listed in
//! `iPod_Control/iTunes/iTunesSD`, in that order (or shuffled). eSync copies
//! songs into `iPod_Control/Music/Fnn/`, converting what the shuffle can't
//! play (FLAC and the like) to MP3, and writes that list. Two layouts:
//!
//! - 1st and 2nd generation: a header and one 558-byte entry per song, all
//!   numbers 3-byte big-endian.
//! - 3rd and 4th generation: "bdhs" / "hths" / "rths" / "hphs" / "lphs"
//!   records, little-endian, with a master playlist of every song.
//!
//! eSync keeps a note of the songs it put there (`iTunes/eSync-shuffle.json`),
//! so the next fill only copies what changed and removes only its own songs.
//! Songs another program put there stay in the list.

use crate::transcode::{self, Profile};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Which iTunesSD layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// iPod shuffle 1st and 2nd generation.
    Old,
    /// iPod shuffle 3rd and 4th generation.
    New,
}

impl Layout {
    pub fn for_family(f: crate::ipod::Family) -> Layout {
        use crate::ipod::Family::*;
        match f {
            Shuffle3 | Shuffle4 => Layout::New,
            _ => Layout::Old,
        }
    }
}

/// One song in the shuffle's list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// "/iPod_Control/Music/F03/ES000123.mp3"
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track: u32,
    pub duration_ms: u64,
}

/// 1 = MP3, 2 = AAC, 4 = WAV.
fn file_type(path: &str) -> u32 {
    match path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("m4a" | "m4b" | "aac" | "m4p") => 2,
        Some("wav") => 4,
        _ => 1,
    }
}

fn put24(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes()[1..]);
}

/// The 1st/2nd generation iTunesSD.
pub fn write_old(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(18 + entries.len() * 558);
    put24(&mut out, entries.len() as u32);
    put24(&mut out, 0x010600);
    put24(&mut out, 0x12);
    out.extend_from_slice(&[0; 9]);
    for e in entries {
        put24(&mut out, 0x22e);
        put24(&mut out, 0x5aa501);
        put24(&mut out, 0); // start time
        put24(&mut out, 0);
        put24(&mut out, 0);
        put24(&mut out, 0); // stop time: the end
        put24(&mut out, 0);
        put24(&mut out, 0);
        put24(&mut out, 0x64); // volume: as is
        put24(&mut out, file_type(&e.path));
        put24(&mut out, 0x200);
        let mut name = [0u8; 522];
        for (i, u) in e.path.encode_utf16().take(261).enumerate() {
            name[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&name);
        out.push(1); // plays in shuffle mode
        out.push(0); // no bookmark
        out.push(0);
    }
    out
}

/// The 3rd/4th generation iTunesSD.
pub fn write_new(entries: &[Entry]) -> Vec<u8> {
    write_new_with_raw(entries, &HashMap::new())
}

/// The 3rd/4th generation iTunesSD, preserving original `rths` track records
/// (duration, album/artist ids, VoiceOver id) for songs eSync did not manage.
fn write_new_with_raw(entries: &[Entry], raw_rths: &HashMap<String, Vec<u8>>) -> Vec<u8> {
    const TRACK: usize = 0x174;
    let n = entries.len();
    let le = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    let track_header_len = 20 + 4 * n;
    let tracks_at = 64 + track_header_len;
    let playlists_at = tracks_at + n * TRACK;

    let mut out = Vec::with_capacity(playlists_at + 64 + 4 * n);
    out.extend_from_slice(b"bdhs");
    le(&mut out, 0x0200_0003);
    le(&mut out, 64);
    le(&mut out, n as u32);
    le(&mut out, 1); // playlists: the master list
    out.extend_from_slice(&[0; 8]);
    out.push(0); // max volume: no limit
    out.push(0); // VoiceOver off
    out.extend_from_slice(&[0; 2]);
    le(&mut out, n as u32); // songs that aren't podcasts
    le(&mut out, 64); // where the song list starts
    le(&mut out, playlists_at as u32);
    out.extend_from_slice(&[0; 20]);
    debug_assert_eq!(out.len(), 64);

    out.extend_from_slice(b"hths");
    le(&mut out, track_header_len as u32);
    le(&mut out, n as u32);
    out.extend_from_slice(&[0; 8]);
    for i in 0..n {
        le(&mut out, (tracks_at + i * TRACK) as u32);
    }

    // Offset new album/artist ids above any preserved raw rths records so they don't collide.
    let mut next_album_id = 0u32;
    let mut next_artist_id = 0u32;
    for e in entries {
        if let Some(raw) = raw_rths.get(&e.path.to_ascii_lowercase()) {
            if raw.len() == TRACK {
                let alb = u32::from_le_bytes(raw[0x130..0x134].try_into().unwrap());
                let art = u32::from_le_bytes(raw[0x150..0x154].try_into().unwrap());
                next_album_id = next_album_id.max(alb.saturating_add(1));
                next_artist_id = next_artist_id.max(art.saturating_add(1));
            }
        }
    }

    // Albums and artists are numbered in order of first appearance.
    let mut albums: HashMap<&str, u32> = HashMap::new();
    let mut artists: HashMap<&str, u32> = HashMap::new();
    for e in entries {
        if let Some(raw) = raw_rths.get(&e.path.to_ascii_lowercase()).filter(|r| r.len() == TRACK) {
            out.extend_from_slice(raw);
            continue;
        }
        let start = out.len();
        out.extend_from_slice(b"rths");
        le(&mut out, TRACK as u32);
        le(&mut out, 0); // start
        le(&mut out, e.duration_ms as u32); // stop
        le(&mut out, 0); // volume gain
        le(&mut out, file_type(&e.path));
        let mut name = [0u8; 256];
        let bytes = e.path.as_bytes();
        let len = bytes.len().min(255);
        name[..len].copy_from_slice(&bytes[..len]);
        out.extend_from_slice(&name);
        le(&mut out, 0); // bookmark
        out.extend_from_slice(&[1, 0, 0, 0]); // don't skip in shuffle, no bookmark, not in an "intact album", -
        le(&mut out, 0x200); // pregap
        le(&mut out, 0x200); // postgap
        le(&mut out, 0); // samples
        le(&mut out, 0);
        le(&mut out, 0); // gapless
        le(&mut out, 0);
        let alb_id = *albums.entry(e.album.as_str()).or_insert_with(|| {
            let id = next_album_id;
            next_album_id += 1;
            id
        });
        le(&mut out, alb_id);
        out.extend_from_slice(&(e.track.min(u16::MAX as u32) as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // disc
        out.extend_from_slice(&[0; 8]);
        // A stable id for the song (VoiceOver would use it to find its clip).
        let id = blake3::hash(format!("{}|{}", e.title, e.artist).as_bytes());
        out.extend_from_slice(&id.as_bytes()[..8]);
        let art_id = *artists.entry(e.artist.as_str()).or_insert_with(|| {
            let id = next_artist_id;
            next_artist_id += 1;
            id
        });
        le(&mut out, art_id);
        out.extend_from_slice(&[0; 32]);
        debug_assert_eq!(out.len() - start, TRACK);
    }

    debug_assert_eq!(out.len(), playlists_at);
    out.extend_from_slice(b"hphs");
    le(&mut out, 0x14 + 4);
    le(&mut out, 1);
    out.extend_from_slice(&[0xff, 0xff]); // non-podcast lists: all
    out.extend_from_slice(&[1, 0]); // master lists
    out.extend_from_slice(&[0xff, 0xff]); // non-audiobook lists: all
    out.extend_from_slice(&[0; 2]);
    le(&mut out, (playlists_at + 0x14 + 4) as u32);
    out.extend_from_slice(b"lphs");
    le(&mut out, (44 + 4 * n) as u32);
    le(&mut out, n as u32);
    le(&mut out, n as u32);
    out.extend_from_slice(&[0; 8]); // id: the built-in "All songs"
    le(&mut out, 1); // the master list
    out.extend_from_slice(&[0; 16]);
    for i in 0..n {
        le(&mut out, i as u32);
    }
    out
}

/// Extract raw 3rd/4th-gen `rths` track records keyed by lower-cased path.
fn read_raw_rths(data: &[u8]) -> HashMap<String, Vec<u8>> {
    const TRACK: usize = 0x174;
    let mut out = HashMap::new();
    if !data.starts_with(b"bdhs") {
        return out;
    }
    let u32_at = |o: usize| data.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let Some(n) = u32_at(64 + 8) else { return out };
    for i in 0..n.min(100_000) {
        let Some(at) = u32_at(64 + 20 + 4 * i) else { break };
        let Some(rec) = data.get(at..at + TRACK) else { break };
        if &rec[0..4] != b"rths" {
            continue;
        }
        let name = &rec[24..24 + 256];
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        let path = String::from_utf8_lossy(&name[..end]).into_owned();
        if !path.is_empty() {
            out.insert(path.to_ascii_lowercase(), rec.to_vec());
        }
    }
    out
}

/// The song paths in an existing iTunesSD (either layout).
pub fn read_paths(data: &[u8]) -> Vec<String> {
    if data.starts_with(b"bdhs") {
        let u32_at = |o: usize| data.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
        let Some(n) = u32_at(64 + 8) else { return Vec::new() };
        let mut out = Vec::new();
        for i in 0..n.min(100_000) {
            let Some(at) = u32_at(64 + 20 + 4 * i) else { break };
            let Some(name) = data.get(at + 24..at + 24 + 256) else { break };
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            out.push(String::from_utf8_lossy(&name[..end]).into_owned());
        }
        out
    } else {
        let u24 = |o: usize| data.get(o..o + 3).map(|b| u32::from_be_bytes([0, b[0], b[1], b[2]]) as usize);
        let (Some(n), Some(head)) = (u24(0), u24(6)) else { return Vec::new() };
        let mut out = Vec::new();
        for i in 0..n.min(100_000) {
            let at = head + i * 0x22e;
            let Some(name) = data.get(at + 0x21..at + 0x21 + 522) else { break };
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
            out.push(String::from_utf16_lossy(&units));
        }
        out
    }
}

// ---------------------------------------------------------------- filling

/// A song eSync put on the shuffle.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    /// The song in the library.
    rel: String,
    /// Where it is on the shuffle ("/iPod_Control/Music/F03/ES000123.mp3").
    path: String,
    /// The library file's size and change time when it was copied.
    src_size: u64,
    src_mtime: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Note {
    songs: Vec<Kept>,
    next_id: u64,
}

fn note_path(root: &Path) -> PathBuf {
    root.join("iPod_Control").join("iTunes").join("eSync-shuffle.json")
}

fn load_note(root: &Path) -> Note {
    std::fs::read(note_path(root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// A song to put on the shuffle, in the order wanted (most wanted first).
#[derive(Debug, Clone)]
pub struct Want {
    pub rel: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track: u32,
    pub duration_ms: u64,
    pub size: u64,
    pub mtime: i64,
    pub codec: String,
    pub sample_rate: u32,
    pub bits: u8,
}

/// Plays as is on a shuffle based on extension alone (prefer [`playable_want`]).
pub fn playable(rel: &str) -> bool {
    matches!(rel.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref(), Some("mp3" | "m4a" | "aac" | "wav"))
}

/// Plays as is on a shuffle without transcoding (ALAC `.m4a` and hi-res `.wav` become MP3).
pub fn playable_want(w: &Want) -> bool {
    match w.rel.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("mp3" | "aac") => true,
        Some("m4a") => !w.codec.eq_ignore_ascii_case("ALAC") && (w.sample_rate == 0 || w.sample_rate <= 48_000),
        Some("wav") => (w.sample_rate == 0 || w.sample_rate <= 48_000) && (w.bits == 0 || w.bits <= 16),
        _ => false,
    }
}

/// How big a song will be on the shuffle (MP3 V0 is about 245 kbps).
fn size_on_shuffle(w: &Want) -> u64 {
    if playable_want(w) {
        w.size
    } else {
        (w.duration_ms * 245 / 8).max(1) * 102 / 100 + 64 * 1024
    }
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Preview {
    /// Songs that will be on the shuffle afterwards (eSync's).
    pub songs: usize,
    /// Of those, already there.
    pub kept: usize,
    /// To copy (and of those, to convert to MP3).
    pub copy: usize,
    pub convert: usize,
    /// eSync's songs to take off.
    pub remove: usize,
    /// Wanted songs that don't fit.
    pub left_out: usize,
    /// Songs another program put there (kept).
    pub others: usize,
    /// Bytes of music eSync's songs will take.
    pub bytes: u64,
    pub capacity: u64,
}

struct Plan {
    keep: Vec<(Want, Kept)>,
    copy: Vec<Want>,
    remove: Vec<Kept>,
    others: Vec<String>,
    existing_sd: Vec<u8>,
}

fn device_file(root: &Path, ipod_path: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    for part in ipod_path.trim_start_matches('/').split('/') {
        p.push(part);
    }
    p
}

fn safe_device_file(root: &Path, ipod_path: &str) -> Option<PathBuf> {
    let rel = ipod_path.trim_start_matches('/');
    crate::pathmap::is_safe_rel(rel).then(|| device_file(root, rel))
}

fn plan(root: &Path, want: &[Want]) -> Result<(Plan, Preview)> {
    let note = load_note(root);
    let ours: HashMap<&str, &Kept> = note.songs.iter().map(|k| (k.rel.as_str(), k)).collect();
    let our_paths: HashSet<String> = note.songs.iter().map(|k| k.path.to_ascii_lowercase()).collect();
    // Space: what's free now plus what eSync's own songs take.
    let free = fs2::available_space(root)?;
    let total = fs2::total_space(root)?;
    let ours_bytes: u64 = note
        .songs
        .iter()
        .filter_map(|k| safe_device_file(root, &k.path))
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    // Keep a little room: the shuffle writes its own play counts.
    let budget = (free + ours_bytes).saturating_sub((total / 100).max(8 << 20));

    let mut used = 0u64;
    let mut keep = Vec::new();
    let mut copy = Vec::new();
    let mut left_out = 0;
    let mut wanted = HashSet::new();
    for w in want {
        if !wanted.insert(w.rel.as_str()) {
            continue;
        }
        let still = ours
            .get(w.rel.as_str())
            .filter(|k| k.src_size == w.size && k.src_mtime == w.mtime && safe_device_file(root, &k.path).is_some_and(|p| p.is_file()));
        let size = match still {
            Some(k) => safe_device_file(root, &k.path).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0),
            None => size_on_shuffle(w),
        };
        if used + size > budget {
            left_out += 1;
            continue;
        }
        used += size;
        match still {
            Some(k) => keep.push((w.clone(), (*k).clone())),
            None => copy.push(w.clone()),
        }
    }
    let kept_rels: HashSet<&str> = keep.iter().map(|(w, _)| w.rel.as_str()).collect();
    let remove: Vec<Kept> = note.songs.iter().filter(|k| !kept_rels.contains(k.rel.as_str())).cloned().collect();
    let existing_sd = std::fs::read(root.join("iPod_Control").join("iTunes").join("iTunesSD")).unwrap_or_default();
    let others: Vec<String> = read_paths(&existing_sd)
        .into_iter()
        .filter(|p| !our_paths.contains(&p.to_ascii_lowercase()) && safe_device_file(root, p).is_some_and(|f| f.is_file()))
        .collect();
    let preview = Preview {
        songs: keep.len() + copy.len(),
        kept: keep.len(),
        copy: copy.len(),
        convert: copy.iter().filter(|w| !playable_want(w)).count(),
        remove: remove.len(),
        left_out,
        others: others.len(),
        bytes: used,
        capacity: total,
    };
    Ok((Plan { keep, copy, remove, others, existing_sd }, preview))
}

/// What a fill would do, without changing anything.
pub fn preview(root: &Path, want: &[Want]) -> Result<Preview> {
    plan(root, want).map(|(_, p)| p)
}

/// Fill the shuffle with `want` (most wanted first, as many as fit).
/// `library_root` is where the songs are, `cache_dir` where MP3s are kept
/// between fills. `progress(done, total, song)` after each copy; return
/// true from `cancelled` to stop.
#[allow(clippy::too_many_arguments)]
pub fn fill(
    root: &Path,
    layout: Layout,
    library_root: &Path,
    want: &[Want],
    ffmpeg: Option<&Path>,
    cache_dir: &Path,
    progress: &mut dyn FnMut(usize, usize, &str),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Preview> {
    let (plan, mut preview) = plan(root, want)?;
    let encode_indices: Vec<usize> = plan.copy.iter().enumerate().filter(|(_, w)| !playable_want(w)).map(|(i, _)| i).collect();
    if !encode_indices.is_empty() && ffmpeg.is_none() {
        return Err(Error::Other("Some songs need converting to MP3 for the shuffle, and that needs ffmpeg.".into()));
    }
    let itunes = root.join("iPod_Control").join("iTunes");
    std::fs::create_dir_all(&itunes)?;
    let mut note = load_note(root);

    // Take off eSync's songs that are no longer wanted.
    for k in &plan.remove {
        if let Some(p) = safe_device_file(root, &k.path) {
            let _ = std::fs::remove_file(p);
        }
    }
    let gone: HashSet<&str> = plan.remove.iter().map(|k| k.rel.as_str()).collect();
    note.songs.retain(|k| !gone.contains(k.rel.as_str()));
    let save_note = |note: &Note| -> Result<()> {
        let tmp = note_path(root).with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(note)?)?;
        std::fs::rename(&tmp, note_path(root))?;
        Ok(())
    };
    save_note(&note)?;

    let total = plan.copy.len();
    let mut copied: Vec<(Want, Kept)> = Vec::new();
    let mut failed = 0;
    // What went wrong writing to the shuffle; its song list is still brought up
    // to date with what's there before this is reported.
    let mut broke = None;

    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| -> Result<()> {
        let mut encoded: HashMap<usize, Result<PathBuf>> = HashMap::new();
        let mut pipe = None;
        if let Some(ff) = ffmpeg.filter(|_| encode_indices.len() > 1) {
            let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4).min(encode_indices.len());
            let (permit_tx, permit_rx) = std::sync::mpsc::sync_channel::<()>(workers * 2);
            let (job_tx, job_rx) = std::sync::mpsc::channel::<usize>();
            let (done_tx, done_rx) = std::sync::mpsc::channel::<(usize, Result<PathBuf>)>();
            let permit_rx = std::sync::Arc::new(std::sync::Mutex::new(permit_rx));
            let job_rx = std::sync::Arc::new(std::sync::Mutex::new(job_rx));
            for i in encode_indices {
                let _ = job_tx.send(i);
            }
            drop(job_tx);
            for _ in 0..(workers * 2) {
                let _ = permit_tx.try_send(());
            }
            let stop_ref = &stop;
            let copy_ref = &plan.copy;
            for _ in 0..workers {
                let job_rx = job_rx.clone();
                let permit_rx = permit_rx.clone();
                let done_tx = done_tx.clone();
                scope.spawn(move || loop {
                    if stop_ref.load(std::sync::atomic::Ordering::SeqCst) || cancelled() {
                        break;
                    }
                    if permit_rx.lock().unwrap().recv().is_err() {
                        break;
                    }
                    if stop_ref.load(std::sync::atomic::Ordering::SeqCst) || cancelled() {
                        break;
                    }
                    let Ok(idx) = job_rx.lock().unwrap().recv() else { break };
                    let src = library_root.join(copy_ref[idx].rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                    let res = transcode::transcode_cached_cancellable(ff, Profile::Mp3, &src, cache_dir, &|| stop_ref.load(std::sync::atomic::Ordering::SeqCst) || cancelled());
                    if done_tx.send((idx, res)).is_err() {
                        break;
                    }
                });
            }
            drop(done_tx);
            pipe = Some((permit_tx, done_rx));
        }

        for (i, w) in plan.copy.iter().enumerate() {
            if cancelled() {
                break;
            }
            progress(i, total, &w.title);
            let src = library_root.join(w.rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            let from = if playable_want(w) {
                // Moved or deleted since the library was read: go on without it.
                if !src.is_file() {
                    failed += 1;
                    continue;
                }
                src.clone()
            } else if let Some((_, done_rx)) = &pipe {
                while !encoded.contains_key(&i) {
                    match done_rx.recv() {
                        Ok((idx, r)) => {
                            encoded.insert(idx, r);
                        }
                        Err(_) => break,
                    }
                }
                // Hand the worker its slot back as soon as this result is
                // taken, whether it worked or not: a failed conversion that
                // kept its slot would, after a few, leave every worker
                // waiting and the sync stuck for good.
                if let Some((permit_tx, _)) = &pipe {
                    let _ = permit_tx.try_send(());
                }
                if cancelled() {
                    break;
                }
                match encoded.remove(&i).unwrap_or(Err(Error::Cancelled)) {
                    Ok(p) => p,
                    Err(Error::Cancelled) => break,
                    Err(_) => {
                        failed += 1;
                        continue;
                    }
                }
            } else {
                match transcode::transcode_cached_cancellable(ffmpeg.expect("checked above"), Profile::Mp3, &src, cache_dir, cancelled) {
                    Ok(p) => p,
                    Err(Error::Cancelled) => break,
                    Err(_) => {
                        failed += 1;
                        continue;
                    }
                }
            };
            let ext = from.extension().and_then(|e| e.to_str()).unwrap_or("mp3").to_ascii_lowercase();
            let id = note.next_id;
            note.next_id += 1;
            let path = format!("/iPod_Control/Music/F{:02}/ES{:06}.{ext}", id % 20, id);
            let dst = device_file(root, &path);
            match crate::sync::copy_atomic(&from, &dst, false, &mut |_| !cancelled()) {
                Ok(_) => {}
                Err(Error::Cancelled) => break,
                Err(e) => {
                    // A full or failing drive: stop and write the list of what made it.
                    if matches!(&e, Error::Io(io) if io.kind() == std::io::ErrorKind::StorageFull) {
                        preview.left_out += plan.copy.len() - i;
                        break;
                    }
                    broke = Some(e);
                    break;
                }
            }
            let kept = Kept { rel: w.rel.clone(), path, src_size: w.size, src_mtime: w.mtime };
            note.songs.push(kept.clone());
            copied.push((w.clone(), kept));
            // Note it as it goes, so a pulled cable leaves nothing unaccounted for.
            if copied.len().is_multiple_of(25) {
                save_note(&note)?;
            }
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some((permit_tx, done_rx)) = pipe.take() {
            drop(permit_tx);
            while done_rx.recv().is_ok() {}
        }
        Ok(())
    })?;
    save_note(&note)?;
    progress(total, total, "");

    // The list: wanted order (kept and new songs), then other programs' songs.
    let mut ours: HashMap<&str, &Kept> = plan.keep.iter().map(|(w, k)| (w.rel.as_str(), k)).collect();
    ours.extend(copied.iter().map(|(w, k)| (w.rel.as_str(), k)));
    let mut entries: Vec<Entry> = Vec::new();
    let mut seen = HashSet::new();
    for w in want {
        if let Some(k) = ours.get(w.rel.as_str()) {
            if seen.insert(w.rel.as_str()) {
                entries.push(Entry { path: k.path.clone(), title: w.title.clone(), artist: w.artist.clone(), album: w.album.clone(), track: w.track, duration_ms: w.duration_ms });
            }
        }
    }
    for p in &plan.others {
        let name = p.rsplit('/').next().unwrap_or(p).to_string();
        entries.push(Entry { path: p.clone(), title: name, artist: String::new(), album: String::new(), track: 0, duration_ms: 0 });
    }
    let data = match layout {
        Layout::Old => write_old(&entries),
        Layout::New => write_new_with_raw(&entries, &read_raw_rths(&plan.existing_sd)),
    };
    let sd = itunes.join("iTunesSD");
    if sd.is_file() && !itunes.join("iTunesSD.before-eSync").exists() {
        std::fs::copy(&sd, itunes.join("iTunesSD.before-eSync"))?;
    }
    let tmp = itunes.join("iTunesSD.esync-tmp");
    std::fs::write(&tmp, &data)?;
    std::fs::rename(&tmp, &sd)?;
    // The shuffle's play counts and shuffle order refer to the old list by
    // position: let it start them afresh (as iTunes does).
    for stale in ["iTunesStats", "iTunesShuffle"] {
        let _ = std::fs::remove_file(itunes.join(stale));
    }

    preview.kept = plan.keep.len();
    preview.copy = copied.len();
    preview.songs = plan.keep.len() + copied.len();
    preview.left_out += failed;
    preview.others = plan.others.len();
    match broke {
        Some(e) => Err(e),
        None => Ok(preview),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(i: u32) -> Entry {
        Entry { path: format!("/iPod_Control/Music/F0{}/ES00000{i}.mp3", i % 10), title: format!("Song {i}"), artist: "Artist".into(), album: format!("Album {}", i / 2), track: i, duration_ms: 180_000 }
    }

    #[test]
    fn old_layout_round_trips() {
        let e: Vec<Entry> = (0..3).map(entry).collect();
        let d = write_old(&e);
        assert_eq!(d.len(), 18 + 3 * 558);
        assert_eq!(&d[0..3], &[0, 0, 3]);
        assert_eq!(&d[18..21], &[0, 2, 0x2e]);
        assert_eq!(&d[18 + 0x1b..18 + 0x1e], &[0, 0, 1]);
        assert_eq!(read_paths(&d), e.iter().map(|e| e.path.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn new_layout_round_trips() {
        let e: Vec<Entry> = (0..4).map(entry).collect();
        let d = write_new(&e);
        assert_eq!(&d[0..4], b"bdhs");
        assert_eq!(&d[64..68], b"hths");
        let tracks_at = 64 + 20 + 16;
        assert_eq!(&d[tracks_at..tracks_at + 4], b"rths");
        let pl = u32::from_le_bytes(d[40..44].try_into().unwrap()) as usize;
        assert_eq!(pl, tracks_at + 4 * 0x174);
        assert_eq!(&d[pl..pl + 4], b"hphs");
        assert_eq!(&d[pl + 24..pl + 28], b"lphs");
        assert_eq!(d.len(), pl + 24 + 44 + 16);
        assert_eq!(read_paths(&d), e.iter().map(|e| e.path.clone()).collect::<Vec<_>>());
    }

    fn want(dir: &Path, name: &str, bytes: usize) -> Want {
        let p = dir.join(name);
        std::fs::write(&p, vec![7u8; bytes]).unwrap();
        let m = std::fs::metadata(&p).unwrap();
        Want { rel: name.into(), title: name.into(), artist: "A".into(), album: "B".into(), track: 1, duration_ms: 1000, size: m.len(), mtime: crate::scan::mtime_secs(&m), codec: String::new(), sample_rate: 44_100, bits: 16 }
    }

    #[test]
    fn a_song_that_went_missing_is_left_out() {
        let lib = tempfile::tempdir().unwrap();
        let ipod = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let a = want(lib.path(), "a.mp3", 1000);
        let b = want(lib.path(), "b.mp3", 2000);
        std::fs::remove_file(lib.path().join("a.mp3")).unwrap();
        let p = fill(ipod.path(), Layout::New, lib.path(), &[a, b], None, cache.path(), &mut |_, _, _| {}, &|| false).unwrap();
        assert_eq!((p.songs, p.left_out), (1, 1));
        let sd = std::fs::read(ipod.path().join("iPod_Control/iTunes/iTunesSD")).unwrap();
        assert_eq!(read_paths(&sd).len(), 1);
    }

    #[test]
    fn fills_then_updates_only_what_changed() {
        let lib = tempfile::tempdir().unwrap();
        let ipod = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(ipod.path().join("iPod_Control/iTunes")).unwrap();
        // A song iTunes put there stays.
        std::fs::create_dir_all(ipod.path().join("iPod_Control/Music/F01")).unwrap();
        std::fs::write(ipod.path().join("iPod_Control/Music/F01/ABCD.mp3"), b"x").unwrap();
        std::fs::write(ipod.path().join("iPod_Control/iTunes/iTunesSD"), write_old(&[Entry { path: "/iPod_Control/Music/F01/ABCD.mp3".into(), title: String::new(), artist: String::new(), album: String::new(), track: 0, duration_ms: 0 }])).unwrap();
        let a = want(lib.path(), "a.mp3", 1000);
        let b = want(lib.path(), "b.mp3", 2000);
        let cache = tempfile::tempdir().unwrap();
        let p = fill(ipod.path(), Layout::Old, lib.path(), &[a.clone(), b.clone()], None, cache.path(), &mut |_, _, _| {}, &|| false).unwrap();
        assert_eq!((p.copy, p.others), (2, 1));
        let sd = std::fs::read(ipod.path().join("iPod_Control/iTunes/iTunesSD")).unwrap();
        let paths = read_paths(&sd);
        assert_eq!(paths.len(), 3);
        assert!(paths[2].ends_with("ABCD.mp3"));
        assert!(device_file(ipod.path(), &paths[0]).is_file());
        // Second fill: b dropped, a kept, nothing copied.
        let p = fill(ipod.path(), Layout::New, lib.path(), std::slice::from_ref(&a), None, cache.path(), &mut |_, _, _| {}, &|| false).unwrap();
        assert_eq!((p.kept, p.copy, p.songs), (1, 0, 1));
        assert!(!device_file(ipod.path(), &paths[1]).exists());
        let sd = std::fs::read(ipod.path().join("iPod_Control/iTunes/iTunesSD")).unwrap();
        assert_eq!(read_paths(&sd), vec![paths[0].clone(), paths[2].clone()]);
        // FLAC needs ffmpeg.
        let f = want(lib.path(), "c.flac", 10);
        assert!(fill(ipod.path(), Layout::New, lib.path(), &[f], None, cache.path(), &mut |_, _, _| {}, &|| false).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn many_failed_conversions_do_not_hang() {
        // `false` stands in for an ffmpeg that fails on every song.
        let lib = tempfile::tempdir().unwrap();
        let ipod = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let songs: Vec<Want> = (0..20).map(|i| want(lib.path(), &format!("s{i}.flac"), 100)).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        let (ipod_p, lib_p, cache_p) = (ipod.path().to_path_buf(), lib.path().to_path_buf(), cache.path().to_path_buf());
        std::thread::spawn(move || {
            let r = fill(&ipod_p, Layout::New, &lib_p, &songs, Some(Path::new("false")), &cache_p, &mut |_, _, _| {}, &|| false);
            let _ = tx.send(r.map(|p| p.songs));
        });
        let r = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("the fill got stuck");
        assert_eq!(r.unwrap(), 0);
    }

    #[test]
    fn checks_alac_hires_wav_safe_paths_and_preserves_rths() {
        let lib = tempfile::tempdir().unwrap();
        let mut alac = want(lib.path(), "a.m4a", 100);
        alac.codec = "ALAC".into();
        assert!(!playable_want(&alac));
        let mut aac = want(lib.path(), "b.m4a", 100);
        aac.codec = "AAC".into();
        assert!(playable_want(&aac));
        let mut wav24 = want(lib.path(), "c.wav", 100);
        wav24.bits = 24;
        assert!(!playable_want(&wav24));
        let mut wav96 = want(lib.path(), "d.wav", 100);
        wav96.sample_rate = 96_000;
        assert!(!playable_want(&wav96));

        let ipod = tempfile::tempdir().unwrap();
        assert!(safe_device_file(ipod.path(), "/../escape.mp3").is_none());
        assert!(safe_device_file(ipod.path(), "/iPod_Control/Music/F00/ES000001.mp3").is_some());

        let orig = Entry { path: "/iPod_Control/Music/F01/KEEP.mp3".into(), title: "Keep".into(), artist: "Art".into(), album: "Alb".into(), track: 2, duration_ms: 215_000 };
        let existing_sd = write_new(&[orig]);
        let raw = read_raw_rths(&existing_sd);
        assert_eq!(raw.len(), 1);
        let new_song = Entry { path: "/iPod_Control/Music/F00/NEW.mp3".into(), title: "New".into(), artist: "Art2".into(), album: "Alb2".into(), track: 1, duration_ms: 100_000 };
        let placeholder_other = Entry { path: "/iPod_Control/Music/F01/KEEP.mp3".into(), title: "KEEP.mp3".into(), artist: String::new(), album: String::new(), track: 0, duration_ms: 0 };
        let merged = write_new_with_raw(&[new_song, placeholder_other], &raw);
        let merged_raw = read_raw_rths(&merged);
        assert_eq!(merged_raw["/ipod_control/music/f01/keep.mp3"], raw["/ipod_control/music/f01/keep.mp3"]);
    }
}

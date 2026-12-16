//! Healing an album after a new CD rip.
//!
//! The usual story: an album folder holds a downloaded copy (often a
//! deluxe edition), and the listener rips their CD into the same folder.
//! The folder then has two copies of some songs, numbers that clash, the
//! ripper's file names ("1 - Artist - Title.flac"), tags that disagree, and
//! no small cover for the iPod. This module works out the fix:
//!
//! - The rip log is read to tell whether the rip is clean ([`crate::riplog`]).
//! - The CD tracks are found (from the log, or else from the playlist the
//!   ripper saved) and numbered first, in CD order.
//! - A downloaded song that is also on the CD is set aside: the CD copy wins.
//!   Songs only on the download (deluxe bonus tracks) stay, numbered after
//!   the CD tracks. The result is one album numbered straight through.
//! - Files are renamed "01 - Title.flac"; album, album artist, year, genre,
//!   disc and total-track tags are made the same across the album; the
//!   ripper's extra ID3 block is taken out of FLAC files; a cover is embedded.
//! - A 1000x1000 `cover.jpg` is made from the scan (the scan is kept), and the
//!   album's playlist file is rebuilt.
//! - Ratings and play counts of set-aside or already-removed copies carry
//!   over to the CD copy.
//!
//! Nothing here touches rip logs, and nothing is deleted: set-aside files go
//! to a folder outside the library, under the same relative path.
//!
//! [`plan`] is pure (it only looks at a [`FolderView`]), so the preview the
//! listener approves is exactly what [`crate::rip`]'s callers apply.

use crate::library::{fold, Track};
use crate::riplog::{self, RipLog, Verdict};
use crate::standard::{match_key, split_number, standard_name};
use crate::tags::{Change, Field};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Longest side of the `cover.jpg` made for the album (and embedded).
pub const COVER_SIZE: u32 = 1000;

// ----- What the folder holds -----

/// Per-song facts the library index doesn't keep.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongExtra {
    /// A FLAC file with an ID3 block in front of it (EAC adds one).
    pub id3_block: bool,
    pub picture: bool,
    /// TOTALTRACKS / TRACKTOTAL values as written.
    pub total_tracks: Vec<String>,
    /// TOTALDISCS / DISCTOTAL values as written.
    pub total_discs: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FolderView {
    /// Library-relative folder, `/`-separated.
    pub folder: String,
    /// The songs in the folder, freshly read.
    pub songs: Vec<Track>,
    pub extras: HashMap<String, SongExtra>,
    /// Rip logs in the folder: (file name, parsed log).
    pub logs: Vec<(String, RipLog)>,
    /// Playlist files: (file name, text).
    pub playlists: Vec<(String, String)>,
    /// Images: (file name, width, height).
    pub images: Vec<(String, u32, u32)>,
    /// Songs that used to be in this folder and still have ratings, play
    /// counts or listens recorded (deleted or replaced outside the app).
    pub orphans: Vec<String>,
    /// Newest modified time of any song in the folder.
    pub newest: i64,
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn stem(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 5 => s,
        _ => name,
    }
}

fn join(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|p| !p.is_empty())
        .fold(root.to_path_buf(), |p, c| p.join(c))
}

fn lower_ext(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

/// Does a FLAC file start with an ID3 block instead of "fLaC"?
pub fn has_id3_block(path: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 3];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut b))
        .is_ok()
        && &b == b"ID3"
}

fn read_extra(path: &Path) -> SongExtra {
    use lofty::file::TaggedFileExt;
    use lofty::tag::ItemKey;
    let mut x = SongExtra {
        id3_block: lower_ext(&path.to_string_lossy()) == "flac" && has_id3_block(path),
        ..Default::default()
    };
    if lower_ext(&path.to_string_lossy()) == "flac" {
        // Raw Vorbis keys: lofty folds TOTALTRACKS and TRACKTOTAL together.
        // A picture only in the ID3 block doesn't count: that block goes.
        if let Ok(f) = flac_file(path) {
            x.picture = !lofty::ogg::OggPictureStorage::pictures(&f).is_empty();
            if let Some(vc) = f.vorbis_comments() {
                x.picture |= !lofty::ogg::OggPictureStorage::pictures(vc).is_empty();
                for k in ["TOTALTRACKS", "TRACKTOTAL"] {
                    x.total_tracks.extend(vc.get_all(k).map(str::to_string));
                }
                for k in ["TOTALDISCS", "DISCTOTAL"] {
                    x.total_discs.extend(vc.get_all(k).map(str::to_string));
                }
            }
            return x;
        }
    }
    if let Ok(tagged) = lofty::read_from_path(path) {
        x.picture = tagged.tags().iter().any(|t| !t.pictures().is_empty());
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            x.total_tracks
                .extend(tag.get_string(&ItemKey::TrackTotal).map(str::to_string));
            x.total_discs
                .extend(tag.get_string(&ItemKey::DiscTotal).map(str::to_string));
        }
    }
    x
}

fn flac_file(path: &Path) -> Result<lofty::flac::FlacFile> {
    use lofty::config::ParseOptions;
    use lofty::file::AudioFile;
    let mut f = std::fs::File::open(path)?;
    lofty::flac::FlacFile::read_from(&mut f, ParseOptions::new())
        .map_err(|e| Error::Other(format!("can't read {}: {e}", path.display())))
}

/// Read everything [`plan`] needs about one library folder. `songs` are the
/// folder's songs as just indexed; `orphans` the folder's paths that still
/// have listening history but no file.
pub fn gather(root: &Path, folder: &str, songs: Vec<Track>, orphans: Vec<String>) -> FolderView {
    let dir = join(root, folder);
    let mut v = FolderView {
        folder: folder.to_string(),
        orphans,
        ..Default::default()
    };
    let Ok(rd) = std::fs::read_dir(&dir) else {
        v.songs = songs;
        return v;
    };
    let mut entries: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    entries.sort();
    for (name, path) in &entries {
        match lower_ext(name).as_str() {
            "log" => {
                if let Ok(bytes) = std::fs::read(path) {
                    let text = riplog::decode(&bytes);
                    if riplog::looks_like_rip_log(&text) {
                        v.logs.push((name.clone(), riplog::parse(&text)));
                    }
                }
            }
            "m3u" | "m3u8" => {
                if let Ok(bytes) = std::fs::read(path) {
                    let text = match String::from_utf8(bytes) {
                        Ok(s) => s,
                        Err(e) => encoding_rs::WINDOWS_1252
                            .decode(e.as_bytes())
                            .0
                            .into_owned(),
                    };
                    v.playlists.push((name.clone(), text));
                }
            }
            "jpg" | "jpeg" | "png" => {
                if let Ok((w, h)) = image::image_dimensions(path) {
                    v.images.push((name.clone(), w, h));
                }
            }
            _ => {}
        }
    }
    for t in &songs {
        v.extras
            .insert(t.rel.clone(), read_extra(&join(root, &t.rel)));
        v.newest = v.newest.max(t.mtime);
    }
    v.songs = songs;
    v
}

// ----- Matching songs -----

/// A title with the parts that differ between releases of the same
/// recording taken off: featured artists and remaster notes.
fn core_title(title: &str) -> String {
    let mut t = title.trim().to_string();
    // Bracketed notes: "(feat. X)", "[Remastered 2009]".
    loop {
        let lower = t.to_lowercase();
        let found = ['(', '['].iter().find_map(|&open| {
            let close = if open == '(' { ')' } else { ']' };
            let mut from = 0;
            while let Some(i) = lower[from..].find(open).map(|i| i + from) {
                let Some(j) = lower[i..].find(close).map(|j| j + i) else {
                    break;
                };
                let inner = &lower[i + 1..j];
                if [
                    "feat",
                    "ft.",
                    "featuring",
                    "with ",
                    "remaster",
                    "explicit",
                    "album version",
                    "bonus track",
                ]
                .iter()
                .any(|w| inner.trim_start().starts_with(w) || inner.contains("remaster"))
                {
                    return Some((i, j + close.len_utf8()));
                }
                from = j + 1;
            }
            None
        });
        match found {
            Some((i, j)) => t = format!("{}{}", &t[..i], &t[j..]).trim().to_string(),
            None => break,
        }
    }
    // Trailing " feat. X" and " - 2009 Remaster".
    let lower = t.to_lowercase();
    for sep in [" feat. ", " ft. ", " featuring "] {
        if let Some(i) = lower.find(sep) {
            t.truncate(i);
            break;
        }
    }
    let lower = t.to_lowercase();
    if let Some(i) = lower.rfind(" - ") {
        if lower[i..].contains("remaster") {
            t.truncate(i);
        }
    }
    t.trim().to_string()
}

fn title_of(t: &Track) -> String {
    if !t.title.trim().is_empty() {
        return t.title.clone();
    }
    split_number(stem(file_name(&t.rel))).2.to_string()
}

fn title_key(t: &Track) -> String {
    match_key(&core_title(&title_of(t)))
}

/// The key of an old file name: "02 - Did It Again.flac" -> "diditagain".
/// Ripper names ("2 - Artist - Title") keep only the part after the artist.
fn name_key(name: &str, artist_keys: &HashSet<String>) -> String {
    let rest = split_number(stem(name)).2;
    let rest = match rest.split_once(" - ") {
        Some((a, t)) if artist_keys.contains(&match_key(a)) => t,
        _ => rest,
    };
    match_key(&core_title(rest))
}

fn most_common<'a>(values: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut count: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (i, v) in values.enumerate() {
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        let e = count.entry(v.to_string()).or_insert((0, usize::MAX - i));
        e.0 += 1;
    }
    // Most votes; on a tie, the value seen first.
    count
        .into_iter()
        .max_by_key(|(_, (n, first))| (*n, *first))
        .map(|(v, _)| v)
}

// ----- The plan -----

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealSong {
    /// Where the song is now.
    pub rel: String,
    pub title: String,
    pub artist: String,
    /// From the new CD rip (false: a download-only bonus track).
    pub from_cd: bool,
    pub old_track: Option<u32>,
    pub new_track: u32,
    /// The new path, if it gets renamed.
    pub to: Option<String>,
    pub duration_ms: u64,
    /// Plain-language tag changes, for the preview.
    pub changes: Vec<String>,
}

impl HealSong {
    pub fn final_rel(&self) -> &str {
        self.to.as_deref().unwrap_or(&self.rel)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetAside {
    pub rel: String,
    pub title: String,
    /// The CD copy that replaces it (its path after the fix).
    pub replaced_by: String,
}

/// Changes to a file beyond the ordinary tag fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFix {
    pub strip_id3: bool,
    pub total_tracks: Option<u32>,
    pub total_discs: Option<u32>,
    pub embed_cover: bool,
}

impl FileFix {
    pub fn any(&self) -> bool {
        self.strip_id3
            || self.total_tracks.is_some()
            || self.total_discs.is_some()
            || self.embed_cover
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverPlan {
    /// The image file it's made from, or "" for a song's embedded picture.
    pub from: String,
    /// The song whose embedded picture is used, when `from` is "".
    pub from_song: String,
    /// Size of the source image.
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogCheck {
    pub name: String,
    pub verdict: Verdict,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealPlan {
    pub folder: String,
    pub artist: String,
    pub album: String,
    /// Rip logs and what they say. Empty when the rip has no log.
    pub logs: Vec<LogCheck>,
    pub cd_tracks: usize,
    pub bonus_tracks: usize,
    /// The album after the fix, in order.
    pub songs: Vec<HealSong>,
    pub set_aside: Vec<SetAside>,
    /// Tag field edits (journaled and undoable).
    pub tag_changes: Vec<Change>,
    /// Other per-file fixes, by current path.
    pub file_fixes: BTreeMap<String, FileFix>,
    /// A `cover.jpg` to make, if the folder has none.
    pub cover: Option<CoverPlan>,
    /// Playlist files in the folder to rebuild.
    pub playlists: Vec<String>,
    /// Listening history to move to the CD copy: (old path, new path).
    pub carry: Vec<(String, String)>,
    /// Things worth knowing that don't stop the fix.
    pub warnings: Vec<String>,
    /// Reasons the fix can't be done now. Empty when it can.
    pub blockers: Vec<String>,
    /// Identifies this exact plan, so apply does what the preview showed.
    pub fingerprint: String,
}

impl HealPlan {
    /// Anything to do at all?
    pub fn has_work(&self) -> bool {
        !self.set_aside.is_empty()
            || !self.tag_changes.is_empty()
            || self.file_fixes.values().any(FileFix::any)
            || self.songs.iter().any(|s| s.to.is_some())
            || self.cover.is_some()
            || !self.playlists.is_empty()
            || !self.carry.is_empty()
    }

    /// Safe to do without asking: every rip log says the rip is good,
    /// nothing leaves the album, and nothing unusual turned up. Only names,
    /// tags, numbering, the cover and the playlist change (all undoable).
    pub fn routine(&self) -> bool {
        self.blockers.is_empty()
            && !self.logs.is_empty()
            && self
                .logs
                .iter()
                .all(|l| matches!(l.verdict, Verdict::Verified | Verdict::Clean))
            && self.set_aside.is_empty()
            && self.carry.is_empty()
            && self.warnings.iter().all(|w| w == NO_GENRE || w == NO_COVER)
    }
}

/// Warnings that don't need the listener's say.
const NO_GENRE: &str =
    "No song in the album has a genre. You can add one with Edit info afterwards.";
const NO_COVER: &str = "There's no cover art in the folder or in the songs.";

/// The songs of the newest rip in the folder, in CD order, with the log
/// each came from. Falls back to the playlist the ripper saved when there's
/// no log.
fn find_rip<'a>(
    v: &'a FolderView,
    warnings: &mut Vec<String>,
    blockers: &mut Vec<String>,
) -> Vec<&'a Track> {
    let by_stem: HashMap<String, &Track> = v
        .songs
        .iter()
        .map(|t| (fold(stem(file_name(&t.rel))), t))
        .collect();
    let by_key: HashMap<String, Vec<&Track>> = v.songs.iter().fold(HashMap::new(), |mut m, t| {
        m.entry(match_key(stem(file_name(&t.rel))))
            .or_default()
            .push(t);
        m
    });
    let find = |s: &str| -> Option<&Track> {
        by_stem.get(&fold(s)).copied().or_else(|| {
            match by_key.get(&match_key(s)).map(Vec::as_slice) {
                Some([t]) => Some(*t),
                _ => None,
            }
        })
    };

    // Logs whose tracks are (still) here under the ripper's names.
    let mut found: Vec<(Option<u32>, &str, Vec<&Track>)> = Vec::new();
    for (name, log) in &v.logs {
        let tracks: Vec<&Track> = log.tracks.iter().filter_map(|lt| find(&lt.stem)).collect();
        if tracks.is_empty() {
            continue; // an older rip, already renamed
        }
        if log.range {
            blockers.push(format!(
                "{name} is a rip of the whole CD as one file. Rip it again as separate tracks."
            ));
            continue;
        }
        if !log.complete {
            blockers.push("The rip isn't finished yet (its log isn't complete).".into());
            continue;
        }
        let missing: Vec<String> = log
            .tracks
            .iter()
            .filter(|lt| find(&lt.stem).is_none())
            .map(|lt| lt.number.to_string())
            .collect();
        if !missing.is_empty() {
            warnings.push(format!(
                "The rip log lists track{} {} but {} not in the folder.",
                if missing.len() == 1 { "" } else { "s" },
                missing.join(", "),
                if missing.len() == 1 {
                    "it's"
                } else {
                    "they're"
                }
            ));
        }
        let disc = tracks.iter().filter_map(|t| t.disc).min();
        found.push((disc, name, tracks));
    }
    if !found.is_empty() {
        // Several discs ripped into one folder: disc order, then log name.
        found.sort_by(|a, b| a.0.unwrap_or(1).cmp(&b.0.unwrap_or(1)).then(a.1.cmp(b.1)));
        return found.into_iter().flat_map(|f| f.2).collect();
    }
    if !blockers.is_empty() {
        return Vec::new();
    }

    // No log: the ripper's playlist, when its songs are newer than the rest.
    for (name, text) in v.playlists.iter().rev() {
        let listed: Vec<&Track> = text
            .lines()
            .map(|l| l.trim().trim_start_matches('\u{feff}'))
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| find(stem(l.rsplit(['/', '\\']).next().unwrap_or(l))))
            .collect();
        if listed.is_empty() {
            continue;
        }
        let set: HashSet<&str> = listed.iter().map(|t| t.rel.as_str()).collect();
        let oldest_listed = listed.iter().map(|t| t.mtime).min().unwrap_or(0);
        let newest_other = v
            .songs
            .iter()
            .filter(|t| !set.contains(t.rel.as_str()))
            .map(|t| t.mtime)
            .max()
            .unwrap_or(i64::MIN);
        // The ripper's own names ("1 - Artist - Title"), or files newer
        // than the rest of the folder. An album already put right lists
        // every song under its standard name, and isn't a new rip.
        let ripper_named = listed.iter().all(|t| {
            let (_, n, rest) = split_number(stem(file_name(&t.rel)));
            n.is_some()
                && rest.split_once(" - ").is_some_and(|(a, _)| {
                    !t.artist.is_empty() && match_key(a) == match_key(&t.artist)
                })
        });
        if ripper_named || (oldest_listed > newest_other && set.len() < v.songs.len()) {
            warnings.push(format!("There's no rip log, so eSync can't tell whether the rip is error-free. The CD tracks were taken from {name}."));
            let mut listed = listed;
            listed.dedup_by(|a, b| a.rel == b.rel);
            return listed;
        }
    }
    Vec::new()
}

/// Work out the fix for one folder. `cover_rel` and friends come from `v`.
pub fn plan<'a>(v: &'a FolderView) -> HealPlan {
    let mut warnings = Vec::new();
    let mut blockers = Vec::new();
    let logs: Vec<LogCheck> = v
        .logs
        .iter()
        .map(|(n, l)| LogCheck {
            name: n.clone(),
            verdict: l.verdict(),
            summary: l.summary(),
        })
        .collect();
    let mut cd = find_rip(v, &mut warnings, &mut blockers);
    if cd.is_empty() && blockers.is_empty() {
        blockers.push(if v.logs.is_empty() {
            "No new CD rip found in this folder.".into()
        } else {
            "This CD rip has already been fixed: its songs have their album names now.".into()
        });
    }
    if logs.iter().any(|l| l.verdict == Verdict::Problems) {
        warnings.push("The rip log reports read errors. The fix can still go ahead, but you may want to rip the CD again.".into());
    }
    // Old copies of songs that are on the CD: (songs not from the CD, and
    // which CD song each old copy is a copy of).
    let pair_up = |cd: &[&'a Track]| -> (Vec<&'a Track>, HashMap<&'a str, &'a Track>) {
        let cd_set: HashSet<&str> = cd.iter().map(|t| t.rel.as_str()).collect();
        let others: Vec<&Track> = v
            .songs
            .iter()
            .filter(|t| !cd_set.contains(t.rel.as_str()))
            .collect();
        let mut dup_of: HashMap<&str, &Track> = HashMap::new();
        for o in &others {
            let k = title_key(o);
            let cands: Vec<&Track> = cd.iter().copied().filter(|c| title_key(c) == k).collect();
            let pick = match cands.as_slice() {
                [] => None,
                [c] => Some(*c),
                many => {
                    // Same title twice on the CD (a remix or duet): the same
                    // artist, then the closest length.
                    let same_artist: Vec<&Track> = many
                        .iter()
                        .copied()
                        .filter(|c| match_key(&c.artist) == match_key(&o.artist))
                        .collect();
                    let pool = if same_artist.is_empty() {
                        many.to_vec()
                    } else {
                        same_artist
                    };
                    pool.into_iter()
                        .min_by_key(|c| c.duration_ms.abs_diff(o.duration_ms))
                }
            };
            if let Some(c) = pick {
                dup_of.insert(o.rel.as_str(), c);
            }
        }
        (others, dup_of)
    };
    let (mut others, mut dup_of) = pair_up(&cd);

    // A CD track the rip log says didn't read cleanly doesn't replace a
    // good older copy: the older copy keeps its place and the CD copy is
    // set aside instead.
    let bad_stems: HashSet<String> = v
        .logs
        .iter()
        .flat_map(|(_, l)| l.tracks.iter())
        .filter(|lt| lt.errors || lt.crc_match == Some(false))
        .map(|lt| fold(&lt.stem))
        .collect();
    let mut kept: Vec<String> = Vec::new();
    if !bad_stems.is_empty() {
        let mut cd2 = cd.clone();
        for slot in cd2.iter_mut() {
            if !bad_stems.contains(&fold(stem(file_name(&slot.rel)))) {
                continue;
            }
            let older = others
                .iter()
                .copied()
                .filter(|o| dup_of.get(o.rel.as_str()).is_some_and(|c| c.rel == slot.rel))
                .min_by_key(|o| o.rel.clone());
            if let Some(o) = older {
                kept.push(title_of(o));
                *slot = o;
            }
        }
        if !kept.is_empty() {
            cd = cd2;
            (others, dup_of) = pair_up(&cd);
        }
    }
    if !kept.is_empty() {
        warnings.push(format!(
            "{} didn't rip cleanly, so the older {} kept and the CD {} set aside instead: {}.",
            if kept.len() == 1 { "One song" } else { "Some songs" },
            if kept.len() == 1 { "copy is" } else { "copies are" },
            if kept.len() == 1 { "copy is" } else { "copies are" },
            kept.join(", ")
        ));
    }
    let mut bonus: Vec<&Track> = others
        .iter()
        .copied()
        .filter(|o| !dup_of.contains_key(o.rel.as_str()))
        .collect();
    bonus.sort_by(|a, b| {
        a.disc
            .unwrap_or(1)
            .cmp(&b.disc.unwrap_or(1))
            .then(
                a.track
                    .unwrap_or(u32::MAX)
                    .cmp(&b.track.unwrap_or(u32::MAX)),
            )
            .then(a.rel.cmp(&b.rel))
    });
    let ordered: Vec<(&Track, bool)> = cd
        .iter()
        .map(|t| (*t, true))
        .chain(bonus.iter().map(|t| (*t, false)))
        .collect();
    let total = ordered.len() as u32;

    // One set of album-wide values.
    let folder_name = file_name(&v.folder);
    let album = ordered
        .iter()
        .map(|(t, _)| t.album.as_str())
        .find(|a| !a.is_empty() && fold(a) == fold(folder_name))
        .map(str::to_string)
        .or_else(|| most_common(cd.iter().map(|t| t.album.as_str())))
        .or_else(|| most_common(ordered.iter().map(|(t, _)| t.album.as_str())))
        .unwrap_or_default();
    let album_artist = most_common(ordered.iter().map(|(t, _)| t.album_artist.as_str()))
        .or_else(|| most_common(cd.iter().map(|t| t.artist.as_str())))
        .unwrap_or_default();
    let year = most_common(
        cd.iter()
            .filter_map(|t| t.year)
            .map(|y| y.to_string())
            .collect::<Vec<_>>()
            .iter()
            .map(String::as_str),
    )
    .or_else(|| {
        most_common(
            ordered
                .iter()
                .filter_map(|(t, _)| t.year)
                .map(|y| y.to_string())
                .collect::<Vec<_>>()
                .iter()
                .map(String::as_str),
        )
    });
    let genre = most_common(ordered.iter().map(|(t, _)| t.genre.as_str())).or_else(|| {
        most_common(
            dup_of
                .keys()
                .filter_map(|r| v.songs.iter().find(|t| t.rel == *r))
                .map(|t| t.genre.as_str()),
        )
    });
    if genre.is_none() {
        warnings.push(NO_GENRE.into());
    }

    // Cover: keep a cover.jpg that's there, else make one from the largest
    // image, else from a song's embedded picture.
    let has_cover_jpg = v
        .images
        .iter()
        .any(|(n, _, _)| n.eq_ignore_ascii_case("cover.jpg"));
    let cover = if has_cover_jpg {
        None
    } else if let Some((n, w, h)) = v
        .images
        .iter()
        .max_by_key(|(_, w, h)| u64::from(*w) * u64::from(*h))
    {
        Some(CoverPlan {
            from: n.clone(),
            from_song: String::new(),
            width: *w,
            height: *h,
        })
    } else {
        ordered
            .iter()
            .find(|(t, _)| v.extras.get(&t.rel).is_some_and(|x| x.picture))
            .map(|(t, _)| CoverPlan {
                from: String::new(),
                from_song: t.rel.clone(),
                width: 0,
                height: 0,
            })
    };
    let cover_available = has_cover_jpg || cover.is_some();
    if !cover_available {
        warnings.push(NO_COVER.into());
    }

    // Songs: numbers, names, tags.
    let mut songs = Vec::new();
    let mut tag_changes = Vec::new();
    let mut file_fixes = BTreeMap::new();
    let mut claimed: HashSet<String> = HashSet::new();
    for (i, (t, from_cd)) in ordered.iter().enumerate() {
        let n = i as u32 + 1;
        let mut changes = Vec::new();
        let mut set = |field: Field, new: String, label: &str| {
            let old = field.get(t);
            let same = match field {
                Field::Year | Field::Track | Field::Disc => {
                    old.parse::<u32>().ok() == new.parse::<u32>().ok()
                }
                _ => old == new,
            };
            if !same && !new.is_empty() {
                changes.push(if old.is_empty() {
                    format!("{label}: {new}")
                } else {
                    format!("{label}: {old} → {new}")
                });
                tag_changes.push(Change {
                    rel: t.rel.clone(),
                    field,
                    old,
                    new,
                });
            }
        };
        set(Field::Track, n.to_string(), "track");
        set(Field::Disc, "1".into(), "disc");
        set(Field::Album, album.clone(), "album");
        set(Field::AlbumArtist, album_artist.clone(), "album artist");
        if let Some(y) = &year {
            set(Field::Year, y.clone(), "year");
        }
        if let Some(g) = &genre {
            set(Field::Genre, g.clone(), "genre");
        }
        let x = v.extras.get(&t.rel).cloned().unwrap_or_default();
        let want_tracks = total.to_string();
        let fix = FileFix {
            strip_id3: x.id3_block,
            total_tracks: (x.total_tracks.is_empty()
                || x.total_tracks
                    .iter()
                    .any(|s| s.trim().parse::<u32>().ok() != Some(total)))
            .then_some(total),
            total_discs: (x.total_discs.is_empty()
                || x.total_discs
                    .iter()
                    .any(|s| s.trim().parse::<u32>().ok() != Some(1)))
            .then_some(1),
            embed_cover: !x.picture && cover_available,
        };
        if fix.total_tracks.is_some() {
            changes.push(format!("total tracks: {want_tracks}"));
        }
        if fix.strip_id3 {
            changes.push("remove the ripper's extra ID3 block".into());
        }
        if fix.embed_cover {
            changes.push("embed the cover".into());
        }
        if fix.any() {
            file_fixes.insert(t.rel.clone(), fix);
        }
        // The name, from the title and the new number.
        let named = Track {
            title: title_of(t),
            ..(*t).clone()
        };
        let want = format!(
            "{}/{}",
            v.folder,
            standard_name(&named, Some(n), None, false, false)
        );
        let (ws, we) = (
            stem(&want).to_string(),
            want.rsplit_once('.')
                .map(|(_, e)| e.to_string())
                .unwrap_or_default(),
        );
        let mut cand = want.clone();
        let mut k = 2;
        while claimed.contains(&cand.to_lowercase()) {
            cand = format!("{ws} ({k}).{we}");
            k += 1;
        }
        claimed.insert(cand.to_lowercase());
        let to = (cand != t.rel).then_some(cand);
        songs.push(HealSong {
            rel: t.rel.clone(),
            title: title_of(t),
            artist: t.artist.clone(),
            from_cd: *from_cd,
            old_track: t.track,
            new_track: n,
            to,
            duration_ms: t.duration_ms,
            changes,
        });
    }

    let final_of = |rel: &str| {
        songs
            .iter()
            .find(|s| s.rel == rel)
            .map(|s| s.final_rel().to_string())
            .unwrap_or_else(|| rel.to_string())
    };
    let mut set_aside: Vec<SetAside> = others
        .iter()
        .filter_map(|o| {
            dup_of.get(o.rel.as_str()).map(|c| SetAside {
                rel: o.rel.clone(),
                title: title_of(o),
                replaced_by: final_of(&c.rel),
            })
        })
        .collect();
    set_aside.sort_by(|a, b| a.rel.cmp(&b.rel));

    // Listening history: set-aside copies, and copies already gone.
    let mut carry: Vec<(String, String)> = set_aside
        .iter()
        .map(|s| (s.rel.clone(), s.replaced_by.clone()))
        .collect();
    let artist_keys: HashSet<String> = v
        .songs
        .iter()
        .flat_map(|t| [match_key(&t.artist), match_key(&t.album_artist)])
        .filter(|k| !k.is_empty())
        .collect();
    for o in &v.orphans {
        let k = name_key(file_name(o), &artist_keys);
        if k.is_empty() {
            continue;
        }
        let cands: Vec<&HealSong> = songs
            .iter()
            .filter(|s| s.from_cd && match_key(&core_title(&s.title)) == k)
            .collect();
        let cands: Vec<&HealSong> = if cands.is_empty() {
            songs
                .iter()
                .filter(|s| match_key(&core_title(&s.title)) == k)
                .collect()
        } else {
            cands
        };
        let pick = match cands.as_slice() {
            [s] => Some(*s),
            [] => None,
            many => {
                // Same title twice: the one with the old file's number.
                let n = split_number(stem(file_name(o))).1;
                let m: Vec<&&HealSong> = many
                    .iter()
                    .filter(|s| Some(s.new_track) == n || s.old_track == n)
                    .collect();
                match m.as_slice() {
                    [s] => Some(**s),
                    _ => None,
                }
            }
        };
        if let Some(s) = pick {
            carry.push((o.clone(), s.final_rel().to_string()));
        }
    }

    // Playlists that list songs of this album.
    let names: HashSet<String> = v
        .songs
        .iter()
        .map(|t| fold(stem(file_name(&t.rel))))
        .collect();
    let playlists: Vec<String> = v
        .playlists
        .iter()
        .filter(|(_, text)| {
            text.lines().any(|l| {
                names.contains(&fold(stem(
                    l.trim()
                        .trim_start_matches('\u{feff}')
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or(""),
                )))
            })
        })
        .filter(|(_, text)| *text != playlist_text(&songs, text))
        .map(|(n, _)| n.clone())
        .collect();

    let artist = album_artist.clone();
    let mut p = HealPlan {
        folder: v.folder.clone(),
        artist,
        album,
        logs,
        cd_tracks: cd.len(),
        bonus_tracks: bonus.len(),
        songs: if cd.is_empty() { Vec::new() } else { songs },
        set_aside: if cd.is_empty() { Vec::new() } else { set_aside },
        tag_changes: if cd.is_empty() {
            Vec::new()
        } else {
            tag_changes
        },
        file_fixes: if cd.is_empty() {
            BTreeMap::new()
        } else {
            file_fixes
        },
        cover: if cd.is_empty() { None } else { cover },
        playlists: if cd.is_empty() { Vec::new() } else { playlists },
        carry: if cd.is_empty() { Vec::new() } else { carry },
        warnings,
        blockers,
        fingerprint: String::new(),
    };
    p.fingerprint = fingerprint(&p);
    p
}

fn fingerprint(p: &HealPlan) -> String {
    let body = serde_json::to_string(&(
        &p.songs,
        &p.set_aside,
        &p.tag_changes,
        &p.file_fixes,
        &p.cover,
        &p.playlists,
        &p.carry,
    ))
    .unwrap_or_default();
    blake3::hash(body.as_bytes()).to_hex()[..16].to_string()
}

/// The album's playlist, rebuilt for the songs after the fix. Keeps the
/// original's byte-order mark and line endings.
pub fn playlist_text(songs: &[HealSong], old: &str) -> String {
    let eol = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let bom = if old.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let mut out = format!("{bom}#EXTM3U{eol}");
    for s in songs {
        // Seconds from the old #EXTINF when the song is listed there.
        let secs = extinf_secs(old, &s.rel).unwrap_or(((s.duration_ms + 500) / 1000) as i64);
        out.push_str(&format!(
            "#EXTINF:{secs},{} - {}{eol}{}{eol}",
            s.artist,
            s.title,
            file_name(s.final_rel())
        ));
    }
    out
}

fn extinf_secs(text: &str, rel: &str) -> Option<i64> {
    let name = file_name(rel);
    let mut last: Option<i64> = None;
    for l in text.lines() {
        let l = l.trim().trim_start_matches('\u{feff}');
        if let Some(info) = l.strip_prefix("#EXTINF:") {
            last = info.split(',').next().and_then(|s| s.trim().parse().ok());
        } else if !l.is_empty() && !l.starts_with('#') {
            if l.rsplit(['/', '\\']).next() == Some(name) {
                return last;
            }
            last = None;
        }
    }
    None
}

// ----- Applying -----

/// Where a set-aside song goes: the same relative path under `aside_root`,
/// with " (2)" added if something is already there.
pub fn set_aside_path(aside_root: &Path, rel: &str) -> PathBuf {
    let p = join(aside_root, rel);
    if !p.exists() {
        return p;
    }
    let name = file_name(rel);
    let (s, e) = name.rsplit_once('.').unwrap_or((name, ""));
    (2..)
        .map(|k| {
            p.with_file_name(if e.is_empty() {
                format!("{s} ({k})")
            } else {
                format!("{s} ({k}).{e}")
            })
        })
        .find(|c| !c.exists())
        .expect("a free name")
}

/// Move one file out of the library to `dest`. Across drives it is copied,
/// checked, and only then removed from the library.
pub fn move_out(src: &Path, dest: &Path) -> Result<()> {
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    if dest.exists() {
        return Err(Error::Other(format!("{} already exists", dest.display())));
    }
    if std::fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    let len = std::fs::metadata(src)?.len();
    if let Err(e) = std::fs::copy(src, dest) {
        // A half-written copy would block the next try ("already exists").
        let _ = std::fs::remove_file(dest);
        return Err(e.into());
    }
    if std::fs::metadata(dest)?.len() != len {
        let _ = std::fs::remove_file(dest);
        return Err(Error::Other(format!(
            "copying {} to the set-aside folder didn't check out",
            src.display()
        )));
    }
    if let Err(e) = std::fs::remove_file(src) {
        // Still in the library (open in another program?): don't leave a
        // second copy set aside too.
        let _ = std::fs::remove_file(dest);
        return Err(e.into());
    }
    Ok(())
}

fn vorbis_key(f: Field) -> &'static str {
    match f {
        Field::Title => "TITLE",
        Field::Artist => "ARTIST",
        Field::Album => "ALBUM",
        Field::AlbumArtist => "ALBUMARTIST",
        Field::Genre => "GENRE",
        Field::Year => "DATE",
        Field::Track => "TRACKNUMBER",
        Field::Disc => "DISCNUMBER",
    }
}

/// Copy `src` to `dst` without a leading ID3 block.
fn copy_without_id3(src: &Path, dst: &Path) -> Result<()> {
    let bytes = std::fs::read(src)?;
    let start = if bytes.len() > 10 && &bytes[..3] == b"ID3" {
        // Size: four 7-bit bytes, plus the 10-byte header and a footer.
        let size = bytes[6..10]
            .iter()
            .fold(0usize, |a, &b| (a << 7) | (b & 0x7F) as usize);
        let footer = if bytes[5] & 0x10 != 0 { 10 } else { 0 };
        let mut at = 10 + size + footer;
        // Some writers get the size wrong: look for the FLAC marker nearby.
        if bytes.get(at..at + 4) != Some(b"fLaC") {
            at = bytes.windows(4).position(|w| w == b"fLaC").ok_or_else(|| {
                Error::Other("couldn't find the FLAC audio after the ID3 block".into())
            })?;
        }
        at
    } else {
        0
    };
    std::fs::write(dst, &bytes[start..])?;
    Ok(())
}

/// Write `fields` and `fix` into one song. Works on a hidden copy that is
/// read back and checked (same audio length, values in place) before it
/// replaces the original, like [`crate::tags`].
pub fn fix_file(
    path: &Path,
    fields: &[(Field, String)],
    fix: &FileFix,
    cover: Option<&[u8]>,
) -> Result<()> {
    let tmp = path.with_file_name(format!(
        ".~esync-heal-{}",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    let r = fix_via_copy(path, &tmp, fields, fix, cover);
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

fn picture(bytes: &[u8]) -> lofty::picture::Picture {
    use lofty::picture::{MimeType, Picture, PictureType};
    let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        MimeType::Png
    } else {
        MimeType::Jpeg
    };
    Picture::new_unchecked(PictureType::CoverFront, Some(mime), None, bytes.to_vec())
}

fn fix_via_copy(
    path: &Path,
    tmp: &Path,
    fields: &[(Field, String)],
    fix: &FileFix,
    cover: Option<&[u8]>,
) -> Result<()> {
    use lofty::config::WriteOptions;
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::tag::{Accessor, ItemKey, Tag, TagExt};

    let (_, before_ms, before_rate) = crate::tags::read_values(path)?;
    let is_flac = lower_ext(&path.to_string_lossy()) == "flac";
    if is_flac && fix.strip_id3 {
        copy_without_id3(path, tmp)?;
    } else {
        std::fs::copy(path, tmp)?;
    }
    let werr = |e: lofty::error::LoftyError| Error::Other(format!("can't write tags: {e}"));
    if is_flac {
        let mut f = flac_file(tmp)?;
        if f.vorbis_comments().is_none() {
            f.set_vorbis_comments(lofty::ogg::VorbisComments::default());
        }
        let vc = f.vorbis_comments_mut().expect("just set");
        for (field, val) in fields {
            vc.insert(vorbis_key(*field).to_string(), val.trim().to_string());
        }
        if let Some(n) = fix.total_tracks {
            vc.insert("TOTALTRACKS".into(), n.to_string());
            if vc.get("TRACKTOTAL").is_some() {
                vc.insert("TRACKTOTAL".into(), n.to_string());
            }
        }
        if let Some(n) = fix.total_discs {
            vc.insert("TOTALDISCS".into(), n.to_string());
            if vc.get("DISCTOTAL").is_some() {
                vc.insert("DISCTOTAL".into(), n.to_string());
            }
        }
        if fix.embed_cover {
            if let Some(c) = cover {
                use lofty::ogg::OggPictureStorage;
                f.insert_picture(picture(c), None).map_err(werr)?;
            }
        }
        f.save_to_path(tmp, WriteOptions::default()).map_err(werr)?;
    } else {
        let mut tagged = lofty::read_from_path(tmp)
            .map_err(|e| Error::Other(format!("can't read tags: {e}")))?;
        if tagged.primary_tag().is_none() {
            let tt = tagged.primary_tag_type();
            tagged.insert_tag(Tag::new(tt));
        }
        let tag = tagged
            .primary_tag_mut()
            .ok_or_else(|| Error::Other("this file type can't hold song info".into()))?;
        for (field, val) in fields {
            let v = val.trim();
            let num = v.parse::<u32>().ok();
            match field {
                Field::Title => tag.set_title(v.to_string()),
                Field::Artist => tag.set_artist(v.to_string()),
                Field::Album => tag.set_album(v.to_string()),
                Field::Genre => tag.set_genre(v.to_string()),
                Field::AlbumArtist => {
                    tag.insert_text(ItemKey::AlbumArtist, v.to_string());
                }
                Field::Year => {
                    if let Some(n) = num {
                        tag.set_year(n)
                    }
                }
                Field::Track => {
                    if let Some(n) = num {
                        tag.set_track(n)
                    }
                }
                Field::Disc => {
                    if let Some(n) = num {
                        tag.set_disk(n)
                    }
                }
            }
        }
        if let Some(n) = fix.total_tracks {
            tag.set_track_total(n);
        }
        if let Some(n) = fix.total_discs {
            tag.set_disk_total(n);
        }
        if fix.embed_cover {
            if let Some(c) = cover {
                tag.push_picture(picture(c));
            }
        }
        tag.save_to_path(tmp, WriteOptions::default())
            .map_err(werr)?;
    }

    // Read the copy back before it replaces the original.
    let (after, after_ms, after_rate) = crate::tags::read_values(tmp)?;
    if after_rate != before_rate || after_ms.abs_diff(before_ms) > 50 {
        return Err(Error::Other("the fixed copy didn't check out (audio length changed), so the song was left as it was".into()));
    }
    for (f, v) in fields {
        let got = after.get(f).cloned().unwrap_or_default();
        let ok = match f {
            Field::Year | Field::Track | Field::Disc => {
                got.parse::<u32>().ok() == v.trim().parse::<u32>().ok()
            }
            _ => got == v.trim(),
        };
        if !ok {
            return Err(Error::Other(format!("a tag didn't save (read back \"{got}\" instead of \"{v}\"), so the song was left as it was")));
        }
    }
    if is_flac && has_id3_block(tmp) {
        return Err(Error::Other(
            "the ID3 block didn't come out, so the song was left as it was".into(),
        ));
    }
    std::fs::rename(tmp, path).map_err(|e| {
        Error::Other(format!(
            "couldn't replace the song (is it open in another program?): {e}"
        ))
    })
}

/// The cover image to embed and save as `cover.jpg`: at most
/// [`COVER_SIZE`] pixels on its longest side.
pub fn make_cover(root: &Path, folder: &str, plan: &CoverPlan) -> Result<Vec<u8>> {
    let opts = crate::art::ArtOptions {
        max_size: COVER_SIZE,
        quality: 92,
    };
    let bytes = if plan.from.is_empty() {
        crate::art::embedded_picture(&join(root, &plan.from_song))
            .ok_or_else(|| Error::Other("the song's picture couldn't be read".into()))?
    } else {
        std::fs::read(join(root, &format!("{folder}/{}", plan.from)))?
    };
    crate::art::render_bytes(&bytes, opts)
}

/// What [`apply_files`] did.
#[derive(Debug, Default)]
pub struct FilesOutcome {
    /// Older copies moved out of the library.
    pub set_aside: Vec<String>,
    /// Songs whose tags or file were fixed.
    pub written: Vec<String>,
    /// The tag field edits that were written (for the undo journal).
    pub changes: Vec<Change>,
    pub cover_made: bool,
    pub skipped: Vec<(String, String)>,
}

/// The file part of a fix, before renaming: set aside older copies, make
/// `cover.jpg`, and write tags, totals, the embedded cover and the ID3
/// clean-up into each song. `index` is the folder as just indexed; a song
/// that changed on disk since is skipped.
pub fn apply_files(
    root: &Path,
    aside_root: &Path,
    plan: &HealPlan,
    index: &[Track],
) -> Result<FilesOutcome> {
    let mut out = FilesOutcome::default();
    for s in &plan.set_aside {
        let dest = set_aside_path(aside_root, &s.rel);
        match move_out(&join(root, &s.rel), &dest) {
            Ok(()) => out.set_aside.push(s.rel.clone()),
            Err(e) => out.skipped.push((s.rel.clone(), e.to_string())),
        }
    }
    let cover_path = join(root, &format!("{}/cover.jpg", plan.folder));
    let cover_bytes: Option<Vec<u8>> = match &plan.cover {
        Some(c) => match make_cover(root, &plan.folder, c) {
            Ok(b) => {
                if !cover_path.exists() {
                    std::fs::write(&cover_path, &b)?;
                    out.cover_made = true;
                }
                Some(b)
            }
            Err(e) => {
                out.skipped
                    .push((format!("{}/cover.jpg", plan.folder), e.to_string()));
                None
            }
        },
        None => std::fs::read(&cover_path).ok(),
    };
    let by_rel: HashMap<&str, &Track> = index.iter().map(|t| (t.rel.as_str(), t)).collect();
    for s in &plan.songs {
        let changes: Vec<&Change> = plan.tag_changes.iter().filter(|c| c.rel == s.rel).collect();
        let fix = plan.file_fixes.get(&s.rel).cloned().unwrap_or_default();
        if changes.is_empty() && !fix.any() {
            continue;
        }
        let path = join(root, &s.rel);
        let unchanged = by_rel.get(s.rel.as_str()).is_some_and(|t| {
            std::fs::metadata(&path)
                .ok()
                .is_some_and(|m| m.len() == t.size && crate::scan::mtime_secs(&m) == t.mtime)
        });
        if !unchanged {
            out.skipped.push((
                s.rel.clone(),
                "changed on disk while the fix was being applied".into(),
            ));
            continue;
        }
        let fields: Vec<(Field, String)> =
            changes.iter().map(|c| (c.field, c.new.clone())).collect();
        match fix_file(&path, &fields, &fix, cover_bytes.as_deref()) {
            Ok(()) => {
                out.written.push(s.rel.clone());
                out.changes.extend(changes.into_iter().cloned());
            }
            Err(e) => out.skipped.push((s.rel.clone(), e.to_string())),
        }
    }
    Ok(out)
}

/// Rebuild the album's playlist files after the renames. The old ones are
/// kept in the set-aside folder. Returns how many were rewritten, and
/// problems.
pub fn rewrite_playlists(
    root: &Path,
    aside_root: &Path,
    plan: &HealPlan,
) -> (usize, Vec<(String, String)>) {
    let mut n = 0;
    let mut skipped = Vec::new();
    for name in &plan.playlists {
        let rel = format!("{}/{name}", plan.folder);
        let path = join(root, &rel);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let old = String::from_utf8_lossy(&bytes).into_owned();
        let new = playlist_text(&plan.songs, &old);
        let backup = set_aside_path(aside_root, &rel);
        let saved = backup
            .parent()
            .map(std::fs::create_dir_all)
            .transpose()
            .and_then(|_| std::fs::write(&backup, &bytes));
        if let Err(e) = saved {
            skipped.push((
                rel,
                format!("couldn't keep a copy of the old playlist, so it wasn't changed: {e}"),
            ));
            continue;
        }
        match std::fs::write(&path, new) {
            Ok(()) => n += 1,
            Err(e) => skipped.push((rel, e.to_string())),
        }
    }
    (n, skipped)
}

// ----- Finding new rips -----

/// A rip log (or, failing that, a ripper's playlist) that appeared in the
/// library since `since`, with its modified time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RipMark {
    /// Library-relative folder.
    pub folder: String,
    /// The log or playlist file name.
    pub file: String,
    pub mtime: i64,
}

/// Look through the library for folders with a rip log or ripper playlist
/// newer than `since`. Hidden folders are skipped.
pub fn find_new(root: &Path, since: i64) -> Vec<RipMark> {
    let mut out: Vec<RipMark> = Vec::new();
    let walker = walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'));
    for e in walker.flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let ext = lower_ext(&name);
        if ext != "log" && ext != "m3u8" && ext != "m3u" {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        let mtime = crate::scan::mtime_secs(&meta);
        if mtime <= since {
            continue;
        }
        if ext == "log" {
            let Ok(bytes) = std::fs::read(e.path()) else {
                continue;
            };
            if !riplog::looks_like_rip_log(&riplog::decode(&bytes)) {
                continue;
            }
        } else if !lists_ripper_names(e.path()) {
            // A playlist that was only rewritten (an album already put
            // right lists "01 - Title" names): not a new rip.
            continue;
        }
        let Ok(rel) = e.path().strip_prefix(root) else {
            continue;
        };
        let folder = rel
            .parent()
            .map(|p| {
                p.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_default();
        if folder.is_empty() {
            continue;
        }
        // One mark per folder; a log wins over a playlist.
        match out.iter_mut().find(|m| m.folder == folder) {
            Some(m) => {
                if ext == "log" && !m.file.to_lowercase().ends_with(".log")
                    || mtime > m.mtime && (ext == "log") == m.file.to_lowercase().ends_with(".log")
                {
                    *m = RipMark {
                        folder,
                        file: name,
                        mtime,
                    };
                }
            }
            None => out.push(RipMark {
                folder,
                file: name,
                mtime,
            }),
        }
    }
    // Rips with a log first: they're the ones most likely to need a fix.
    out.sort_by(|a, b| {
        let log = |m: &RipMark| !m.file.to_lowercase().ends_with(".log");
        log(a).cmp(&log(b)).then(a.folder.cmp(&b.folder))
    });
    out
}

/// Does a playlist list songs in its folder under a ripper's names
/// ("1 - Artist - Title.flac")? Only file names are looked at, so this is
/// quick even for thousands of playlists.
fn lists_ripper_names(path: &Path) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.rsplit(['/', '\\']).next().unwrap_or(l))
        .any(|name| {
            let (_, n, rest) = split_number(stem(name));
            n.is_some() && rest.contains(" - ") && dir.join(name).is_file()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(
        rel: &str,
        title: &str,
        artist: &str,
        album: &str,
        track: u32,
        mtime: i64,
        secs: u64,
    ) -> Track {
        Track {
            rel: rel.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: "Shakira".into(),
            year: Some(2009),
            track: Some(track),
            disc: Some(1),
            duration_ms: secs * 1000,
            mtime,
            ..Default::default()
        }
    }

    const F: &str = "Shakira/She Wolf (Expanded Edition)";

    /// The She Wolf case: a 16-track CD ripped over a deluxe download.
    fn she_wolf() -> FolderView {
        let cd: Vec<(&str, &str, u64)> = vec![
            ("She Wolf", "Shakira", 189),
            ("Did It Again", "Shakira", 194),
            ("Long Time", "Shakira", 176),
            ("Why Wait", "Shakira", 223),
            ("Good Stuff", "Shakira", 197),
            ("Men in This Town", "Shakira", 215),
            ("Gypsy", "Shakira", 199),
            ("Spy", "Shakira feat. Wyclef Jean", 208),
            ("Mon amour", "Shakira", 247),
            ("Loba", "Shakira", 190),
            ("Lo hecho está hecho", "Shakira", 194),
            ("Años luz", "Shakira", 223),
            ("Give It Up to Me", "Shakira feat. Lil Wayne", 185),
            ("Did It Again", "Shakira & Kid Cudi", 228),
            ("Gypsy (live)", "Shakira", 209),
            ("She Wolf (live)", "Shakira", 190),
        ];
        let mut songs: Vec<Track> = cd
            .iter()
            .enumerate()
            .map(|(i, (t, a, s))| {
                let mut x = tr(
                    &format!("{F}/{} - {a} - {t}.flac", i + 1),
                    t,
                    a,
                    "She Wolf",
                    i as u32 + 1,
                    2000 + i as i64,
                    *s,
                );
                x.genre = String::new();
                x
            })
            .collect();
        let mut gitana = tr(
            &format!("{F}/15 - Gitana.flac"),
            "Gitana",
            "Shakira",
            "She Wolf (Expanded Edition)",
            15,
            1000,
            214,
        );
        gitana.genre = "Pop".into();
        let mut lhe = tr(
            &format!("{F}/16 - Lo Hecho Está Hecho.flac"),
            "Lo Hecho Está Hecho",
            "Shakira, Pitbull",
            "She Wolf (Expanded Edition)",
            16,
            1000,
            193,
        );
        lhe.genre = "Rock".into();
        songs.push(gitana);
        songs.push(lhe);
        let mut extras = HashMap::new();
        for s in &songs {
            let cdfile = s.mtime >= 2000;
            extras.insert(
                s.rel.clone(),
                SongExtra {
                    id3_block: cdfile,
                    picture: !cdfile,
                    total_tracks: vec![if cdfile { "17" } else { "18" }.into()],
                    total_discs: vec!["1".into()],
                },
            );
        }
        let log_text = {
            let mut t = String::from("Exact Audio Copy V1.8\n\nEAC extraction logfile from 10. December 2026\n\nShakira / She Wolf\n\n");
            for (i, (title, a, _)) in cd.iter().enumerate() {
                t.push_str(&format!(
                    "Track {:>2}\n\n     Filename D:\\Music\\{}\\{} - {a} - {title}.wav\n\n     Test CRC 1\n     Copy CRC 1\n     Accurately ripped (confidence 20)  [x]  (AR v2)\n     Copy OK\n\n",
                    i + 1,
                    F.replace('/', "\\"),
                    i + 1
                ));
            }
            t.push_str(
                "All tracks accurately ripped\n\nNo errors occurred\n\nEnd of status report\n",
            );
            t
        };
        let playlist = {
            let mut t = String::from("\u{feff}#EXTM3U\r\n");
            for (i, (title, a, s)) in cd.iter().enumerate() {
                t.push_str(&format!(
                    "#EXTINF:{s},{a} - {title}\r\n{} - {a} - {title}.flac\r\n",
                    i + 1
                ));
            }
            t
        };
        FolderView {
            folder: F.into(),
            songs,
            extras,
            logs: vec![("Shakira - She Wolf.log".into(), riplog::parse(&log_text))],
            playlists: vec![("Shakira - She Wolf.m3u8".into(), playlist)],
            images: vec![("Shakira - She Wolf.jpg".into(), 1400, 1400)],
            orphans: vec![
                format!("{F}/02 - Did It Again.flac"),
                format!("{F}/01 - She Wolf.flac"),
            ],
            newest: 2015,
        }
    }

    #[test]
    fn she_wolf_becomes_one_album() {
        let p = plan(&she_wolf());
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        assert_eq!(p.cd_tracks, 16);
        assert_eq!(p.bonus_tracks, 1);
        assert_eq!(p.songs.len(), 17);
        // Both "Did It Again"s are CD tracks, not duplicates.
        assert_eq!(
            p.songs[1].to.as_deref(),
            Some(format!("{F}/02 - Did It Again.flac").as_str())
        );
        assert_eq!(
            p.songs[13].to.as_deref(),
            Some(format!("{F}/14 - Did It Again.flac").as_str())
        );
        // The download of Lo hecho está hecho (tagged with the wrong artist)
        // is set aside for the CD copy.
        assert_eq!(p.set_aside.len(), 1);
        assert!(p.set_aside[0]
            .rel
            .ends_with("16 - Lo Hecho Está Hecho.flac"));
        assert_eq!(
            p.set_aside[0].replaced_by,
            format!("{F}/11 - Lo hecho está hecho.flac")
        );
        // Gitana, only on the download, comes after the CD as 17.
        assert_eq!(p.songs[16].title, "Gitana");
        assert_eq!(
            p.songs[16].to.as_deref(),
            Some(format!("{F}/17 - Gitana.flac").as_str())
        );
        // The album name that matches the folder wins; the genre fills in.
        assert_eq!(p.album, "She Wolf (Expanded Edition)");
        assert!(p.tag_changes.iter().any(|c| c.field == Field::Genre
            && c.new == "Pop"
            && c.rel.contains("1 - Shakira - She Wolf")));
        // EAC's ID3 block comes out and the cover goes in, on CD files.
        let fx = &p.file_fixes[&format!("{F}/1 - Shakira - She Wolf.flac")];
        assert!(fx.strip_id3 && fx.embed_cover && fx.total_tracks.is_none());
        assert_eq!(
            p.file_fixes[&format!("{F}/15 - Gitana.flac")].total_tracks,
            Some(17)
        );
        assert_eq!(
            p.cover.as_ref().map(|c| c.from.as_str()),
            Some("Shakira - She Wolf.jpg")
        );
        assert_eq!(p.playlists, vec!["Shakira - She Wolf.m3u8".to_string()]);
        // History: the set-aside copy and the deleted downloads.
        assert!(p.carry.contains(&(
            format!("{F}/16 - Lo Hecho Está Hecho.flac"),
            format!("{F}/11 - Lo hecho está hecho.flac")
        )));
        assert!(p.carry.contains(&(
            format!("{F}/02 - Did It Again.flac"),
            format!("{F}/02 - Did It Again.flac")
        )));
        assert!(p.carry.contains(&(
            format!("{F}/01 - She Wolf.flac"),
            format!("{F}/01 - She Wolf.flac")
        )));
        assert!(p.has_work());
    }

    #[test]
    fn oral_fixation_bonus_renumbered_after_cd() {
        // An 11-track CD over a download whose track 3 isn't on the CD.
        const O: &str = "Shakira/Oral Fixation, Vol. 2";
        let cd = ["How Do You Do", "Don't Bother", "Illegal"];
        let mut songs: Vec<Track> = cd
            .iter()
            .enumerate()
            .map(|(i, t)| {
                tr(
                    &format!("{O}/{} - Shakira - {t}.flac", i + 1),
                    t,
                    "Shakira",
                    "Oral Fixation, Vol. 2",
                    i as u32 + 1,
                    2000,
                    200,
                )
            })
            .collect();
        let y = |t: &mut Track| t.year = Some(2025);
        let mut hdl = tr(
            &format!("{O}/03 - Hips Don't Lie.flac"),
            "Hips Don't Lie (feat. Wyclef Jean)",
            "Shakira",
            "Oral Fixation, Vol. 2",
            3,
            1000,
            218,
        );
        y(&mut hdl);
        let mut old = tr(
            &format!("{O}/01 - How Do You Do.flac"),
            "How Do You Do",
            "Shakira",
            "Oral Fixation, Vol. 2",
            1,
            1000,
            226,
        );
        y(&mut old);
        let mut bonus = tr(
            &format!("{O}/13 - La tortura (alternate version).flac"),
            "La tortura (alternate version)",
            "Shakira",
            "Oral Fixation, Vol. 2",
            13,
            1000,
            213,
        );
        y(&mut bonus);
        songs.extend([hdl, old, bonus]);
        let log = format!(
            "Exact Audio Copy V1.8\n{}All tracks accurately ripped\nEnd of status report\n",
            cd.iter().enumerate().map(|(i, t)| format!("Track  {}\n Filename E:\\x\\{} - Shakira - {t}.wav\n Accurately ripped (confidence 5)\n", i + 1, i + 1)).collect::<String>()
        );
        let v = FolderView {
            folder: O.into(),
            songs,
            logs: vec![("x.log".into(), riplog::parse(&log))],
            ..Default::default()
        };
        let p = plan(&v);
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        let order: Vec<(&str, u32)> = p
            .songs
            .iter()
            .map(|s| (s.title.as_str(), s.new_track))
            .collect();
        assert_eq!(
            order,
            vec![
                ("How Do You Do", 1),
                ("Don't Bother", 2),
                ("Illegal", 3),
                ("Hips Don't Lie (feat. Wyclef Jean)", 4),
                ("La tortura (alternate version)", 5)
            ]
        );
        assert_eq!(p.set_aside.len(), 1);
        assert!(p.set_aside[0].rel.ends_with("01 - How Do You Do.flac"));
        // The download's year 2025 becomes the CD's 2009.
        assert!(p
            .tag_changes
            .iter()
            .any(|c| c.field == Field::Year && c.old == "2025" && c.new == "2009"));
        // An old file in the way of a new name: the old one is set aside
        // first, so the CD copy can take "01 - How Do You Do.flac".
        assert_eq!(
            p.songs[0].to.as_deref(),
            Some(format!("{O}/01 - How Do You Do.flac").as_str())
        );
    }

    #[test]
    fn only_a_plain_good_rip_is_fixed_without_asking() {
        // Older copies would be set aside: ask first.
        assert!(!plan(&she_wolf()).routine());
        // A good rip into a folder of its own: just tidy it.
        let mut v = she_wolf();
        v.songs.retain(|s| s.mtime >= 2000);
        v.extras.retain(|r, _| r.contains(" - Shakira"));
        v.orphans.clear();
        let p = plan(&v);
        assert!(p.has_work());
        assert!(
            p.set_aside.is_empty() && p.carry.is_empty(),
            "{:?}",
            p.carry
        );
        assert!(p.routine(), "{:?}", p.warnings);
        // ...but not when the log reports problems, or there's no log.
        let mut bad = v.clone();
        bad.logs[0].1 = riplog::parse(
            "Exact Audio Copy V1.8\n\nTrack  1\n\n     Filename D:\\x\\1 - Shakira - She Wolf.wav\n\n     Suspicious position 0:01:02\n     Copy CRC 1\n\nThere were errors\n\nEnd of status report\n",
        );
        let bp = plan(&bad);
        assert_eq!(bp.logs[0].verdict, Verdict::Problems);
        assert!(!bp.routine());
        let mut none = v;
        none.logs.clear();
        assert!(!plan(&none).routine());
    }

    #[test]
    fn unfinished_rip_waits() {
        let mut v = she_wolf();
        v.logs[0].1.complete = false;
        let p = plan(&v);
        assert!(!p.blockers.is_empty());
        assert!(!p.has_work());
    }

    #[test]
    fn rip_without_a_log_uses_its_playlist() {
        let mut v = she_wolf();
        v.logs.clear();
        let p = plan(&v);
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        assert_eq!(p.cd_tracks, 16);
        assert!(p.warnings.iter().any(|w| w.contains("no rip log")));
    }

    #[test]
    fn an_album_already_put_right_is_left_alone() {
        let v = she_wolf();
        let p = plan(&v);
        // The folder as it is after the fix: standard names, the old log.
        let songs: Vec<Track> = p
            .songs
            .iter()
            .map(|s| {
                let t = v.songs.iter().find(|t| t.rel == s.rel).unwrap();
                Track {
                    rel: s.final_rel().to_string(),
                    track: Some(s.new_track),
                    ..t.clone()
                }
            })
            .collect();
        let playlist = playlist_text(&p.songs, &v.playlists[0].1);
        let after = FolderView {
            songs,
            playlists: vec![("Shakira - She Wolf.m3u8".into(), playlist)],
            images: vec![],
            extras: HashMap::new(),
            orphans: vec![],
            ..v
        };
        let p2 = plan(&after);
        assert!(!p2.blockers.is_empty());
        assert!(!p2.has_work());
    }

    #[test]
    fn titles_match_across_releases() {
        assert_eq!(
            core_title("Hips Don't Lie (feat. Wyclef Jean)"),
            "Hips Don't Lie"
        );
        assert_eq!(core_title("Spy [Remastered 2009]"), "Spy");
        assert_eq!(core_title("Loba - 2019 Remaster"), "Loba");
        assert_eq!(core_title("Gypsy (live)"), "Gypsy (live)");
        assert_eq!(
            match_key(&core_title("Lo Hecho Está Hecho")),
            match_key("Lo hecho está hecho")
        );
    }

    #[test]
    fn playlist_is_rebuilt_in_album_order() {
        let v = she_wolf();
        let p = plan(&v);
        let text = playlist_text(&p.songs, &v.playlists[0].1);
        assert!(text.starts_with(
            "\u{feff}#EXTM3U\r\n#EXTINF:189,Shakira - She Wolf\r\n01 - She Wolf.flac\r\n"
        ));
        assert!(text.contains("17 - Gitana.flac"));
        assert!(!text.contains("Lo Hecho Está Hecho.flac"));
    }

    #[test]
    fn fixes_a_real_flac_with_an_id3_block() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("1 - A - B.flac");
        // An ID3v2 header (size 20) and padding in front of the FLAC.
        let mut bytes = vec![b'I', b'D', b'3', 3, 0, 0, 0, 0, 0, 20];
        bytes.extend([0u8; 20]);
        bytes.extend_from_slice(include_bytes!("../testdata/tone.flac"));
        std::fs::write(&p, &bytes).unwrap();
        assert!(has_id3_block(&p));
        let cover = crate::art::render_bytes(
            &{
                let img = image::RgbImage::from_pixel(1200, 1200, image::Rgb([200, 30, 30]));
                let mut out = std::io::Cursor::new(Vec::new());
                img.write_to(&mut out, image::ImageFormat::Png).unwrap();
                out.into_inner()
            },
            crate::art::ArtOptions {
                max_size: COVER_SIZE,
                quality: 90,
            },
        )
        .unwrap();
        let fix = FileFix {
            strip_id3: true,
            total_tracks: Some(17),
            total_discs: Some(1),
            embed_cover: true,
        };
        fix_file(
            &p,
            &[(Field::Track, "1".into()), (Field::Genre, "Pop".into())],
            &fix,
            Some(&cover),
        )
        .unwrap();
        assert!(!has_id3_block(&p));
        let x = read_extra(&p);
        assert!(x.picture);
        assert_eq!(x.total_tracks, vec!["17".to_string()]);
        let (vals, _, _) = crate::tags::read_values(&p).unwrap();
        assert_eq!(vals[&Field::Genre], "Pop");
        assert_eq!(image::load_from_memory(&cover).unwrap().width(), 1000);
    }

    #[test]
    fn new_rips_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("A/B");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("x.log"),
            "Exact Audio Copy V1.8\nEnd of status report\n",
        )
        .unwrap();
        std::fs::write(d.join("notes.log"), "something else").unwrap();
        std::fs::create_dir_all(dir.path().join(".hidden")).unwrap();
        std::fs::write(dir.path().join(".hidden/y.log"), "Exact Audio Copy").unwrap();
        let found = find_new(dir.path(), 0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].folder, "A/B");
        assert_eq!(found[0].file, "x.log");
        assert!(find_new(dir.path(), i64::MAX - 1).is_empty());
        // A rewritten playlist of an album already put right isn't a rip;
        // a ripper's playlist is.
        let c = dir.path().join("C/D");
        std::fs::create_dir_all(&c).unwrap();
        std::fs::write(c.join("01 - Song.flac"), b"x").unwrap();
        std::fs::write(c.join("x.m3u8"), "#EXTM3U\n01 - Song.flac\n").unwrap();
        assert_eq!(find_new(dir.path(), 0).len(), 1);
        std::fs::write(c.join("1 - Band - Song.flac"), b"x").unwrap();
        std::fs::write(c.join("x.m3u8"), "#EXTM3U\n1 - Band - Song.flac\n").unwrap();
        let found = find_new(dir.path(), 0);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].folder, "A/B", "logs come first");
    }

    #[test]
    fn a_badly_ripped_track_keeps_the_older_copy() {
        const O: &str = "Shakira/Oral Fixation, Vol. 2";
        let cd = ["How Do You Do", "Don't Bother"];
        let mut songs: Vec<Track> = cd
            .iter()
            .enumerate()
            .map(|(i, t)| tr(&format!("{O}/{} - Shakira - {t}.flac", i + 1), t, "Shakira", "Oral Fixation, Vol. 2", i as u32 + 1, 2000, 200))
            .collect();
        songs.push(tr(&format!("{O}/01 - How Do You Do.flac"), "How Do You Do", "Shakira", "Oral Fixation, Vol. 2", 1, 1000, 226));
        // Track 1 never matched the database; track 2 is fine.
        let log = format!(
            "eSync 1.0 CD ripper\n\neSync extraction logfile from x\n\nShakira / Oral Fixation, Vol. 2\n\n\
             Track  1\n     Filename 1 - Shakira - How Do You Do.flac\n     Suspicious position 0:00:00 (whole track): never matched\n     Copy CRC 0000000A\n\n\
             Track  2\n     Filename 2 - Shakira - Don't Bother.flac\n     Test CRC 0000000B\n     Copy CRC 0000000B\n\nThere were errors\n\nEnd of status report\n"
        );
        let v = FolderView { folder: O.into(), songs, logs: vec![("x.log".into(), riplog::parse(&log))], ..Default::default() };
        let p = plan(&v);
        assert!(p.blockers.is_empty(), "{:?}", p.blockers);
        let order: Vec<&str> = p.songs.iter().map(|s| s.rel.as_str()).collect();
        assert_eq!(order[0], format!("{O}/01 - How Do You Do.flac"));
        assert_eq!(order[1], format!("{O}/2 - Shakira - Don't Bother.flac"));
        assert_eq!(p.set_aside.len(), 1);
        assert_eq!(p.set_aside[0].rel, format!("{O}/1 - Shakira - How Do You Do.flac"));
        assert!(p.warnings.iter().any(|w| w.contains("didn't rip cleanly")), "{:?}", p.warnings);
    }

    #[test]
    fn an_already_fixed_rip_says_so() {
        const O: &str = "A/B";
        let songs = vec![tr(&format!("{O}/01 - Song.flac"), "Song", "A", "B", 1, 1000, 200)];
        let log = "Exact Audio Copy V1.8\nTrack  1\n Filename E:\\x\\1 - A - Song.wav\n Accurately ripped (confidence 5)\nEnd of status report\n";
        let v = FolderView { folder: O.into(), songs, logs: vec![("x.log".into(), riplog::parse(log))], ..Default::default() };
        let p = plan(&v);
        assert!(p.blockers.iter().any(|b| b.contains("already been fixed")), "{:?}", p.blockers);
    }
}

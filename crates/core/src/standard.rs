//! Checking album folders against the library standard and planning fixes.
//!
//! The library standard:
//!
//! - Every song has a track number, and no two songs on the same disc share
//!   one.
//! - File names come from the tags: `01 - Title.flac`, or `1-01 - Title.flac`
//!   when the folder holds more than one disc.
//! - `Singles` folders use `Artist - Title.flac`, never `01 Title.flac`.
//! - Rip logs (`.log`) are never touched. Playlist files saved with a rip
//!   (`.m3u8`, `.m3u`) are updated to the new file names.
//!
//! When track numbers are missing or collide (an album where every song is
//! "01"), the right order is recovered from, in turn: a playlist or cue
//! sheet saved in the album folder, the older copies of the album on the
//! iPod, and the numbers in the file names. If none of them gives a complete,
//! clean order, the album is reported and the person can number it by hand
//! in the preview.
//!
//! Nothing here writes anything. The fixes are applied with the journaled
//! (undoable) tag edits in [`crate::tags`] and moves in [`crate::organize`].

use crate::library::{fold, Track};
use crate::organize::clean_component;
use crate::tags::{Change, Field};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Where an album's track order came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderSource {
    /// The tags were already fine.
    Tags,
    /// A playlist or cue sheet in the album folder.
    Playlist,
    /// The older copies of the album on the iPod.
    Device,
    /// The numbers in the file names.
    FileNames,
    /// Numbers typed in by the person.
    Manual,
    /// Nothing usable: the album needs numbering by hand.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongFix {
    pub rel: String,
    pub title: String,
    pub old_track: Option<u32>,
    pub new_track: Option<u32>,
    pub old_disc: Option<u32>,
    pub new_disc: Option<u32>,
    /// The new path, if the file gets renamed.
    pub to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumFix {
    /// Library-relative folder, `/`-separated.
    pub folder: String,
    pub artist: String,
    pub album: String,
    /// Plain-language list of what breaks the standard.
    pub problems: Vec<String>,
    /// Track numbers are missing or repeated (the serious kind of problem).
    pub numbering: bool,
    pub source: OrderSource,
    /// Which file the order came from, for the preview.
    pub source_detail: String,
    pub songs: Vec<SongFix>,
    /// Playlist files in the folder whose entries are updated to new names.
    pub playlists: Vec<String>,
    /// True when applying would leave the album meeting the standard.
    pub fixable: bool,
}

impl AlbumFix {
    pub fn changes(&self) -> usize {
        self.songs.iter().filter(|s| s.to.is_some() || s.new_track != s.old_track || s.new_disc != s.old_disc).count()
    }
}

// ----- Names -----

/// A leading track number in a file name: `01 Title`, `01 - Title`,
/// `01. Title`, `1-01 Title` (disc 1, track 1). Returns (disc, track, rest).
pub fn split_number(stem: &str) -> (Option<u32>, Option<u32>, &str) {
    let b = stem.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let d1 = digits(0);
    if d1 == 0 || d1 > 3 {
        return (None, None, stem);
    }
    let n1: u32 = stem[..d1].parse().unwrap_or(0);
    // Disc-track: digits, a hyphen, digits, with no spaces around the hyphen.
    if d1 <= 2 && b.get(d1) == Some(&b'-') {
        let d2 = digits(d1 + 1);
        if (1..=3).contains(&d2) {
            let end = d1 + 1 + d2;
            let rest = stem[end..].trim_start_matches([' ', '.', '-', '_']);
            if end == stem.len() || matches!(b[end], b' ' | b'.' | b'_') {
                let n2: u32 = stem[d1 + 1..end].parse().unwrap_or(0);
                return (Some(n1), Some(n2), rest);
            }
        }
    }
    match b.get(d1) {
        Some(b' ' | b'.' | b'-' | b'_') => (None, Some(n1), stem[d1..].trim_start_matches([' ', '.', '-', '_'])),
        _ => (None, None, stem),
    }
}

/// A name reduced to its letters and digits, for matching names that were
/// shortened, re-spaced or re-punctuated.
pub fn match_key(s: &str) -> String {
    let k: String = fold(s).chars().filter(|c| c.is_alphanumeric()).collect();
    // A name made only of symbols (a song called "†") keeps its symbols.
    if k.is_empty() {
        fold(s.trim())
    } else {
        k
    }
}

/// Drop a " (2)" style suffix added to avoid a name clash.
fn drop_copy_suffix(s: &str) -> &str {
    let t = s.trim_end();
    if let Some(open) = t.rfind(" (") {
        let inner = &t[open + 2..];
        if inner.ends_with(')') && inner.len() > 1 && inner[..inner.len() - 1].chars().all(|c| c.is_ascii_digit()) {
            return &t[..open];
        }
    }
    t
}

fn stem_ext(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 5 => (s, e),
        _ => (name, ""),
    }
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Keys a song can be recognised by: its file name without the number, and
/// its title tag.
fn song_keys(t: &Track) -> Vec<String> {
    let (stem, _) = stem_ext(file_name(&t.rel));
    let (_, _, rest) = split_number(stem);
    let mut keys = vec![match_key(drop_copy_suffix(rest))];
    keys_push(&mut keys, match_key(&t.title));
    // The whole name too, for a title that starts with a number ("10 10"
    // read as track 10, title "10").
    keys_push(&mut keys, match_key(drop_copy_suffix(stem)));
    keys
}

pub fn is_singles_folder(folder: &str) -> bool {
    file_name(folder).eq_ignore_ascii_case("singles")
}

/// A disc subfolder such as `Disc 1` or `CD2`.
fn is_disc_folder(folder: &str) -> bool {
    let f = file_name(folder).to_lowercase();
    let rest = f.strip_prefix("disc").or_else(|| f.strip_prefix("disk")).or_else(|| f.strip_prefix("cd"));
    rest.is_some_and(|r| {
        let r = r.trim();
        !r.is_empty() && r.chars().all(|c| c.is_ascii_digit())
    })
}

/// The standard file name for a song (no folder).
pub fn standard_name(t: &Track, track: Option<u32>, disc: Option<u32>, multi_disc: bool, singles: bool) -> String {
    let (stem, ext) = stem_ext(file_name(&t.rel));
    let ext = ext.to_lowercase();
    let title = if t.title.trim().is_empty() { split_number(stem).2.to_string() } else { t.title.clone() };
    let base = if singles {
        let artist = t.artist.trim();
        // Keep the title alone if it already starts with the artist.
        if artist.is_empty() || fold(&title).starts_with(&format!("{} - ", fold(artist))) {
            title
        } else {
            format!("{artist} - {title}")
        }
    } else {
        match (multi_disc, disc, track) {
            (true, Some(d), Some(n)) => format!("{d}-{n:02} - {title}"),
            (_, _, Some(n)) => format!("{n:02} - {title}"),
            _ => title,
        }
    };
    let name = clean_component(&base);
    if ext.is_empty() {
        name
    } else {
        format!("{name}.{ext}")
    }
}

// ----- Order sources -----

/// One song as an outside source lists it.
#[derive(Debug, Clone)]
struct Listed {
    keys: Vec<String>,
    disc: Option<u32>,
    track: u32,
}

/// Entries of an `.m3u`/`.m3u8` playlist, in order.
fn parse_m3u(text: &str) -> Vec<Listed> {
    let mut out = Vec::new();
    let mut extinf: Option<String> = None;
    let mut pos = 0;
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            extinf = info.split_once(',').map(|(_, t)| t.trim().to_string());
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let name = line.rsplit(['/', '\\']).next().unwrap_or(line);
        if !crate::scan::is_audio(name) {
            extinf = None;
            continue;
        }
        pos += 1;
        let (stem, _) = stem_ext(name);
        let (disc, track, rest) = split_number(stem);
        let mut keys = vec![match_key(drop_copy_suffix(rest))];
        if let Some(info) = extinf.take() {
            // "Artist - Title": the title is everything after the first " - ".
            let title = info.split_once(" - ").map_or(info.as_str(), |(_, t)| t);
            keys.push(match_key(title));
        }
        keys.retain(|k| !k.is_empty());
        out.push(Listed { keys, disc, track: track.unwrap_or(pos) });
    }
    out
}

/// Tracks of a cue sheet: `TRACK nn AUDIO` with its `TITLE`.
fn parse_cue(text: &str) -> Vec<Listed> {
    let mut out: Vec<Listed> = Vec::new();
    let mut file_key: Option<String> = None;
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        let unquote = |s: &str| s.trim().trim_matches('"').to_string();
        if let Some(rest) = line.strip_prefix("FILE ") {
            let name = rest.rsplit_once(' ').map_or(rest, |(n, _)| n);
            let name = unquote(name);
            let (stem, _) = stem_ext(name.rsplit(['/', '\\']).next().unwrap_or(&name));
            file_key = Some(match_key(drop_copy_suffix(split_number(stem).2)));
        } else if let Some(rest) = line.strip_prefix("TRACK ") {
            if let Some(n) = rest.split_whitespace().next().and_then(|n| n.parse::<u32>().ok()) {
                let mut keys = Vec::new();
                if let Some(k) = file_key.take() {
                    keys.push(k);
                }
                out.push(Listed { keys, disc: None, track: n });
            }
        } else if let Some(rest) = line.strip_prefix("TITLE ") {
            if let Some(last) = out.last_mut() {
                keys_push(&mut last.keys, match_key(&unquote(rest)));
            }
        }
    }
    out.retain(|l| !l.keys.is_empty());
    out
}

fn keys_push(keys: &mut Vec<String>, k: String) {
    if !k.is_empty() && !keys.contains(&k) {
        keys.push(k);
    }
}

/// Numbers for every song from one listing, or None if any song can't be
/// matched to exactly one entry, or the numbers would still repeat.
fn order_from_listing(songs: &[&Track], listing: &[Listed]) -> Option<HashMap<String, (Option<u32>, u32)>> {
    let mut out = HashMap::new();
    let mut used: HashSet<usize> = HashSet::new();
    for t in songs {
        let keys = song_keys(t);
        let hits: Vec<usize> = listing.iter().enumerate().filter(|(_, l)| l.keys.iter().any(|k| keys.contains(k))).map(|(i, _)| i).collect();
        let free: Vec<usize> = hits.into_iter().filter(|i| !used.contains(i)).collect();
        let &[i] = free.as_slice() else { return None };
        used.insert(i);
        out.insert(t.rel.clone(), (listing[i].disc, listing[i].track));
    }
    clean_order(&out).then_some(out)
}

/// Numbers for every song from the file names of the album's copy on the
/// iPod. The iPod may hold both an older, correctly numbered copy and a newer
/// copy with the same wrong number as the PC; the wrong one is ignored.
fn order_from_device(songs: &[&Track], names: &[String]) -> Option<HashMap<String, (Option<u32>, u32)>> {
    let mut by_key: HashMap<String, HashSet<(Option<u32>, u32)>> = HashMap::new();
    for n in names {
        if !crate::scan::is_audio(n) {
            continue;
        }
        let (stem, _) = stem_ext(n);
        let (disc, track, rest) = split_number(stem);
        let Some(track) = track else { continue };
        by_key.entry(match_key(drop_copy_suffix(rest))).or_default().insert((disc, track));
    }
    let mut out = HashMap::new();
    for t in songs {
        let mut found: HashSet<(Option<u32>, u32)> = HashSet::new();
        for k in song_keys(t) {
            if let Some(v) = by_key.get(&k) {
                found.extend(v.iter().copied());
            }
        }
        // The PC's own (wrong) number shows up again on the copy the sync
        // just made; drop it when there is another candidate.
        if found.len() > 1 {
            if let Some(cur) = t.track {
                found.retain(|&(_, n)| n != cur);
            }
        }
        // A disc-less "07" and a "1-07" for the same song agree.
        let tracks: HashSet<u32> = found.iter().map(|&(_, n)| n).collect();
        let &[n] = tracks.iter().copied().collect::<Vec<_>>().as_slice() else { return None };
        let disc = found.iter().find_map(|&(d, m)| (m == n).then_some(d).flatten());
        out.insert(t.rel.clone(), (disc, n));
    }
    clean_order(&out).then_some(out)
}

fn order_from_file_names(songs: &[&Track]) -> Option<HashMap<String, (Option<u32>, u32)>> {
    let mut out = HashMap::new();
    for t in songs {
        let (stem, _) = stem_ext(file_name(&t.rel));
        let (disc, track, _) = split_number(stem);
        out.insert(t.rel.clone(), (disc, track?));
    }
    clean_order(&out).then_some(out)
}

/// Keep the tag numbers that are fine and fill the missing ones from the
/// file names.
fn order_fill_gaps(songs: &[&Track]) -> Option<HashMap<String, (Option<u32>, u32)>> {
    let mut out = HashMap::new();
    for t in songs {
        match t.track {
            Some(n) if n > 0 => {
                out.insert(t.rel.clone(), (t.disc, n));
            }
            _ => {
                let (stem, _) = stem_ext(file_name(&t.rel));
                let (disc, track, _) = split_number(stem);
                out.insert(t.rel.clone(), (t.disc.or(disc), track?));
            }
        }
    }
    clean_order(&out).then_some(out)
}

/// Songs that are in the folder more than once: the same file name in two
/// formats (`x.flac` and `x.wav`), or the same title twice.
fn duplicates(songs: &[&Track]) -> usize {
    let mut stems: HashMap<String, usize> = HashMap::new();
    let mut titles: HashMap<String, usize> = HashMap::new();
    for t in songs {
        *stems.entry(stem_ext(file_name(&t.rel)).0.to_lowercase()).or_default() += 1;
        let (stem, _) = stem_ext(file_name(&t.rel));
        let title = if t.title.trim().is_empty() || t.title == stem { split_number(stem).2.to_string() } else { t.title.clone() };
        *titles.entry(match_key(drop_copy_suffix(&title))).or_default() += 1;
    }
    let by_stem: usize = stems.values().filter(|&&n| n > 1).map(|n| n - 1).sum();
    let by_title: usize = titles.values().filter(|&&n| n > 1).map(|n| n - 1).sum();
    by_stem.max(by_title)
}

/// No number used twice on the same disc, and no zero.
fn clean_order(order: &HashMap<String, (Option<u32>, u32)>) -> bool {
    let mut seen = HashSet::new();
    order.values().all(|&(d, n)| n > 0 && seen.insert((d.unwrap_or(1), n)))
}

/// Numbers that collide or are missing.
fn numbering_problems(songs: &[&Track]) -> (usize, usize) {
    let mut count: HashMap<(u32, u32), usize> = HashMap::new();
    let mut missing = 0;
    for t in songs {
        match t.track {
            Some(n) if n > 0 => *count.entry((t.disc.unwrap_or(1), n)).or_default() += 1,
            _ => missing += 1,
        }
    }
    let repeated = count.values().filter(|&&c| c > 1).sum();
    (repeated, missing)
}

// ----- Checking -----

/// What the checker can see beyond the library index.
pub trait Sources {
    /// Playlist and cue files in a library folder, with their text.
    fn folder_playlists(&self, folder: &str) -> Vec<(String, String)>;
    /// File names in the iPod's copy of a library folder, if connected.
    fn device_names(&self, folder: &str) -> Vec<String>;
}

/// Reads playlists from the library folder and names from the iPod.
pub struct DiskSources<'a> {
    pub root: &'a Path,
    /// Library folder -> the iPod folder holding its songs.
    pub device_dirs: HashMap<String, std::path::PathBuf>,
}

impl Sources for DiskSources<'_> {
    fn folder_playlists(&self, folder: &str) -> Vec<(String, String)> {
        let dir = folder.split('/').filter(|p| !p.is_empty()).fold(self.root.to_path_buf(), |p, c| p.join(c));
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut out: Vec<(String, String)> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let lower = name.to_lowercase();
                if !(lower.ends_with(".m3u8") || lower.ends_with(".m3u") || lower.ends_with(".cue")) {
                    return None;
                }
                let bytes = std::fs::read(e.path()).ok()?;
                let text = match String::from_utf8(bytes) {
                    Ok(s) => s,
                    Err(e) => encoding_rs::WINDOWS_1252.decode(e.as_bytes()).0.into_owned(),
                };
                Some((name, text))
            })
            .collect();
        out.sort();
        out
    }

    fn device_names(&self, folder: &str) -> Vec<String> {
        let Some(dir) = self.device_dirs.get(folder) else { return Vec::new() };
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }
}

/// Check every album folder that holds any of `rels` (all folders if empty).
/// `overrides` are track numbers typed in by the person, by song.
pub fn check(all: &[Track], rels: &[String], sources: &dyn Sources, overrides: &HashMap<String, u32>) -> Vec<AlbumFix> {
    let wanted: HashSet<&str> = rels.iter().map(|r| folder_of(r)).collect();
    let mut folders: BTreeMap<&str, Vec<&Track>> = BTreeMap::new();
    for t in all {
        let f = folder_of(&t.rel);
        if wanted.is_empty() || wanted.contains(f) {
            folders.entry(f).or_default().push(t);
        }
    }
    let taken: HashSet<String> = all.iter().map(|t| t.rel.to_lowercase()).collect();
    folders.into_iter().filter_map(|(f, songs)| check_folder(f, songs, sources, overrides, &taken)).collect()
}

fn check_folder(folder: &str, mut songs: Vec<&Track>, sources: &dyn Sources, overrides: &HashMap<String, u32>, taken: &HashSet<String>) -> Option<AlbumFix> {
    if folder.is_empty() || folder.starts_with('.') {
        return None;
    }
    songs.sort_by(|a, b| a.rel.cmp(&b.rel));
    let singles = is_singles_folder(folder);
    let mut problems = Vec::new();
    let mut order: Option<HashMap<String, (Option<u32>, u32)>> = None;
    let mut source = OrderSource::Tags;
    let mut source_detail = String::new();
    let mut numbering = false;

    // Extra copies have to be dealt with first (with Duplicates): fixing
    // numbers or names around them would only make a mess.
    let dupes = if singles { 0 } else { duplicates(&songs) };
    if dupes > 0 {
        problems.push(format!(
            "{dupes} {} in this folder twice (set the extra copies aside with Duplicates first)",
            if dupes == 1 { "song is" } else { "songs are" }
        ));
    }

    // Singles folders are a collection of one-song releases: their numbers
    // don't need to be unique.
    if dupes == 0 && !singles && songs.len() > 1 {
        let (repeated, missing) = numbering_problems(&songs);
        if repeated > 0 || missing > 0 {
            numbering = true;
            if repeated > 0 {
                let one = songs.iter().filter(|t| t.track == Some(1)).count();
                problems.push(if one == songs.len() {
                    format!("Every song is numbered 01 ({} songs)", songs.len())
                } else {
                    format!("{repeated} songs share a track number with another song")
                });
            }
            if missing > 0 {
                problems.push(format!("{missing} {} no track number", if missing == 1 { "song has" } else { "songs have" }));
            }
            source = OrderSource::Unknown;
            for (name, text) in sources.folder_playlists(folder) {
                let listing = if name.to_lowercase().ends_with(".cue") { parse_cue(&text) } else { parse_m3u(&text) };
                if let Some(o) = order_from_listing(&songs, &listing) {
                    order = Some(o);
                    source = OrderSource::Playlist;
                    source_detail = name;
                    break;
                }
            }
            if order.is_none() {
                let names = sources.device_names(folder);
                if let Some(o) = order_from_device(&songs, &names) {
                    order = Some(o);
                    source = OrderSource::Device;
                    source_detail = "older copies on the iPod".into();
                }
            }
            if order.is_none() && missing > 0 && repeated == 0 {
                if let Some(o) = order_fill_gaps(&songs) {
                    order = Some(o);
                    source = OrderSource::FileNames;
                    source_detail = "numbers in the file names".into();
                }
            }
            if order.is_none() {
                if let Some(o) = order_from_file_names(&songs) {
                    order = Some(o);
                    source = OrderSource::FileNames;
                    source_detail = "numbers in the file names".into();
                }
            }
        }
    }

    // Numbers typed in by hand win over everything.
    let manual: Vec<&&Track> = songs.iter().filter(|t| overrides.contains_key(&t.rel)).collect();
    if !manual.is_empty() {
        let mut o = order.clone().unwrap_or_default();
        for t in &songs {
            if let Some(&n) = overrides.get(&t.rel) {
                o.insert(t.rel.clone(), (t.disc, n));
            } else if !o.contains_key(&t.rel) {
                if let Some(n) = t.track {
                    o.insert(t.rel.clone(), (t.disc, n));
                }
            }
        }
        order = Some(o);
        source = OrderSource::Manual;
        source_detail = "numbers you entered".into();
    }

    let new_nums = |t: &Track| -> (Option<u32>, Option<u32>) {
        match order.as_ref().and_then(|o| o.get(&t.rel)) {
            // A disc number from a source only fills a gap; it never
            // overrides the disc tag.
            Some(&(d, n)) => (Some(n), t.disc.or(d)),
            None => (t.track, t.disc),
        }
    };

    // Is the numbering clean after the fix?
    let fixed_ok = {
        let mut seen = HashSet::new();
        dupes == 0 && (singles || songs.len() < 2 || songs.iter().all(|t| matches!(new_nums(t), (Some(n), d) if n > 0 && seen.insert((d.unwrap_or(1), n)))))
    };
    let discs: HashSet<u32> = songs.iter().map(|t| new_nums(t).1.unwrap_or(1)).collect();
    let multi = discs.len() > 1 && !is_disc_folder(folder);

    // File names. Only rename when the numbers are clean; otherwise the
    // names would just repeat the problem.
    let mut renames = 0;
    let mut song_fixes = Vec::new();
    let moving: HashSet<String> = songs.iter().map(|t| t.rel.to_lowercase()).collect();
    let mut claimed: HashSet<String> = HashSet::new();
    for t in &songs {
        let (nt, nd) = new_nums(t);
        let mut to = None;
        if fixed_ok {
            let want = standard_name(t, nt, nd, multi, singles);
            let cur = file_name(&t.rel);
            if want != cur {
                let (stem, ext) = stem_ext(&want);
                let mut cand = format!("{folder}/{want}");
                let mut k = 2;
                // Never land on a file that stays, or on one another song in
                // this album is moving to.
                while (taken.contains(&cand.to_lowercase()) && !moving.contains(&cand.to_lowercase()) && cand.to_lowercase() != t.rel.to_lowercase())
                    || claimed.contains(&cand.to_lowercase())
                {
                    cand = format!("{folder}/{stem} ({k}).{ext}");
                    k += 1;
                }
                if cand != t.rel {
                    renames += 1;
                    to = Some(cand);
                }
            }
            claimed.insert(to.as_deref().unwrap_or(&t.rel).to_lowercase());
        }
        song_fixes.push(SongFix {
            rel: t.rel.clone(),
            title: t.title.clone(),
            old_track: t.track,
            new_track: nt,
            old_disc: t.disc,
            new_disc: nd,
            to,
        });
    }
    // Two songs swapping names (or a new name equal to another song's old
    // name) is handled by the apply step through temporary names.
    if renames > 0 {
        problems.push(if singles {
            format!("{renames} {} not named \"Artist - Title\"", if renames == 1 { "file is" } else { "files are" })
        } else if multi {
            format!("{renames} {} not named \"1-01 - Title\"", if renames == 1 { "file is" } else { "files are" })
        } else {
            format!("{renames} {} not named \"01 - Title\"", if renames == 1 { "file is" } else { "files are" })
        });
    }
    if problems.is_empty() {
        return None;
    }
    let playlists = sources
        .folder_playlists(folder)
        .into_iter()
        .map(|(n, _)| n)
        .filter(|n| {
            let l = n.to_lowercase();
            l.ends_with(".m3u8") || l.ends_with(".m3u")
        })
        .collect();
    let (artist, album) = songs
        .first()
        .map(|t| (if t.album_artist.is_empty() { t.artist.clone() } else { t.album_artist.clone() }, t.album.clone()))
        .unwrap_or_default();
    Some(AlbumFix {
        folder: folder.to_string(),
        artist,
        album,
        problems,
        numbering,
        source: if numbering || source == OrderSource::Manual { source } else { OrderSource::Tags },
        source_detail,
        songs: song_fixes,
        playlists,
        fixable: fixed_ok,
    })
}

/// The tag edits a fix needs.
pub fn tag_changes(fixes: &[AlbumFix]) -> Vec<Change> {
    let mut out = Vec::new();
    for a in fixes.iter().filter(|a| a.fixable) {
        for s in &a.songs {
            let n = |v: Option<u32>| v.map(|n| n.to_string()).unwrap_or_default();
            if s.new_track != s.old_track && s.new_track.is_some() {
                out.push(Change { rel: s.rel.clone(), field: Field::Track, old: n(s.old_track), new: n(s.new_track) });
            }
            if s.new_disc != s.old_disc && s.new_disc.is_some() {
                out.push(Change { rel: s.rel.clone(), field: Field::Disc, old: n(s.old_disc), new: n(s.new_disc) });
            }
        }
    }
    out
}

/// Point a folder playlist's entries at renamed files. `renames` maps old
/// file names to new ones (both without folder). Returns the new text, or
/// None if nothing changed. Entries that name a file that no longer exists
/// (an older rename) are matched by song name too.
pub fn rewrite_playlist(text: &str, renames: &[(String, String)]) -> Option<String> {
    let by_name: HashMap<String, &str> = renames.iter().map(|(o, n)| (o.to_lowercase(), n.as_str())).collect();
    let mut by_key: HashMap<String, Option<&str>> = HashMap::new();
    for (o, n) in renames {
        let (stem, _) = stem_ext(o);
        let k = match_key(drop_copy_suffix(split_number(stem).2));
        // Ambiguous keys are not used.
        by_key.entry(k).and_modify(|v| *v = None).or_insert(Some(n.as_str()));
    }
    let new_names: HashSet<String> = renames.iter().map(|(_, n)| n.to_lowercase()).collect();
    let mut changed = false;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out: Vec<String> = Vec::new();
    for line in text.split(eol) {
        let bare = line.trim_start_matches('\u{feff}');
        if bare.trim().is_empty() || bare.starts_with('#') || bare.contains('/') || bare.contains('\\') || !crate::scan::is_audio(bare.trim()) {
            out.push(line.to_string());
            continue;
        }
        let name = bare.trim();
        let lower = name.to_lowercase();
        let new = by_name.get(&lower).copied().or_else(|| {
            if new_names.contains(&lower) {
                return None;
            }
            let (stem, _) = stem_ext(name);
            by_key.get(&match_key(drop_copy_suffix(split_number(stem).2))).copied().flatten()
        });
        match new {
            Some(n) if n != name => {
                changed = true;
                let bom = if line.starts_with('\u{feff}') { "\u{feff}" } else { "" };
                out.push(format!("{bom}{n}"));
            }
            _ => out.push(line.to_string()),
        }
    }
    changed.then(|| out.join(eol))
}

/// Order renames so none lands on a file that hasn't moved away yet. Moves
/// that go round in a circle (two songs swapping names) are left out and
/// returned separately.
pub fn order_moves(moves: Vec<crate::organize::Move>) -> (Vec<crate::organize::Move>, Vec<crate::organize::Move>) {
    let mut pending = moves;
    let mut out = Vec::new();
    loop {
        let sources: HashSet<String> = pending.iter().map(|m| m.from.to_lowercase()).collect();
        let (ready, wait): (Vec<_>, Vec<_>) =
            pending.into_iter().partition(|m| !sources.contains(&m.to.to_lowercase()) || m.to.to_lowercase() == m.from.to_lowercase());
        if ready.is_empty() {
            return (out, wait);
        }
        out.extend(ready);
        pending = wait;
        if pending.is_empty() {
            return (out, Vec::new());
        }
    }
}

/// Update `.m3u8`/`.m3u` files in the folders of same-folder renames so
/// their entries name the new files. Rip logs and cue sheets are never
/// touched. Returns the playlist files changed.
pub fn update_folder_playlists(root: &Path, moves: &[crate::organize::Move]) -> Vec<String> {
    let mut by_folder: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for m in moves {
        if folder_of(&m.from) == folder_of(&m.to) {
            by_folder.entry(folder_of(&m.from)).or_default().push((file_name(&m.from).to_string(), file_name(&m.to).to_string()));
        }
    }
    let mut changed = Vec::new();
    for (folder, renames) in by_folder {
        let dir = folder.split('/').filter(|p| !p.is_empty()).fold(root.to_path_buf(), |p, c| p.join(c));
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if !(lower.ends_with(".m3u8") || lower.ends_with(".m3u")) {
                continue;
            }
            let Ok(bytes) = std::fs::read(e.path()) else { continue };
            // Only rewrite playlists that are valid UTF-8, so nothing in an
            // older encoding is mangled.
            let Ok(text) = String::from_utf8(bytes) else { continue };
            if let Some(new) = rewrite_playlist(&text, &renames) {
                let tmp = dir.join(format!(".~rbsync-{name}"));
                if std::fs::write(&tmp, new.as_bytes()).is_ok() && std::fs::rename(&tmp, e.path()).is_ok() {
                    changed.push(if folder.is_empty() { name } else { format!("{folder}/{name}") });
                } else {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(rel: &str, title: &str, track: Option<u32>) -> Track {
        Track { rel: rel.into(), title: title.into(), artist: "A".into(), album: "Al".into(), album_artist: "A".into(), track, disc: Some(1), ..Default::default() }
    }

    struct Fake {
        playlists: Vec<(String, String)>,
        device: Vec<String>,
    }
    impl Sources for Fake {
        fn folder_playlists(&self, _: &str) -> Vec<(String, String)> {
            self.playlists.clone()
        }
        fn device_names(&self, _: &str) -> Vec<String> {
            self.device.clone()
        }
    }

    #[test]
    fn numbers_in_names() {
        assert_eq!(split_number("01 Title"), (None, Some(1), "Title"));
        assert_eq!(split_number("01 - Title"), (None, Some(1), "Title"));
        assert_eq!(split_number("03. Rihanna Umbrella"), (None, Some(3), "Rihanna Umbrella"));
        assert_eq!(split_number("1-01 - Title"), (Some(1), Some(1), "Title"));
        assert_eq!(split_number("01-01 STILLBIRTH"), (Some(1), Some(1), "STILLBIRTH"));
        assert_eq!(split_number("1 - Beyoncé - Love on Top"), (None, Some(1), "Beyoncé - Love on Top"));
        assert_eq!(split_number("3121"), (None, None, "3121"));
        assert_eq!(split_number("Title"), (None, None, "Title"));
        assert_eq!(split_number("01  (Part I)"), (None, Some(1), "(Part I)"));
    }

    #[test]
    fn all_ones_fixed_from_rip_playlist() {
        let songs = vec![tr("C/N/01 Gabrielle.flac", "Gabrielle", Some(1)), tr("C/N/01 Nemesis.flac", "Nemesis", Some(1)), tr("C/N/01 Satyriasis.flac", "Satyriasis", Some(1))];
        let m3u = "\u{feff}#EXTM3U\n#EXTINF:102,C - Satyriasis\n01 Satyriasis.flac\n#EXTINF:1,C - Nemesis\n03 Nemesis.flac\n#EXTINF:1,C - Gabrielle\n04 Gabrielle.flac\n";
        let src = Fake { playlists: vec![("N.m3u8".into(), m3u.into()), ("N.log".into(), String::new())], device: vec![] };
        let fixes = check(&songs, &[], &src, &HashMap::new());
        assert_eq!(fixes.len(), 1);
        let a = &fixes[0];
        assert!(a.fixable && a.numbering);
        assert_eq!(a.source, OrderSource::Playlist);
        let get = |r: &str| a.songs.iter().find(|s| s.rel == r).unwrap();
        assert_eq!(get("C/N/01 Nemesis.flac").new_track, Some(3));
        assert_eq!(get("C/N/01 Nemesis.flac").to.as_deref(), Some("C/N/03 - Nemesis.flac"));
        assert_eq!(get("C/N/01 Satyriasis.flac").to.as_deref(), Some("C/N/01 - Satyriasis.flac"));
        let tc = tag_changes(&fixes);
        assert_eq!(tc.len(), 2); // Satyriasis is already 1
    }

    #[test]
    fn all_ones_fixed_from_ipod_copies() {
        let songs = vec![
            tr("AG/X/01 Blood Oath.flac", "Blood Oath", Some(1)),
            tr("AG/X/01 Without Love.flac", "Without Love", Some(1)),
            tr("AG/X/01 The Altar.flac", "The Altar", Some(1)),
        ];
        let dev = ["01 Blood Oath.flac", "01 Without Love (2).flac", "01 Without Love.flac", "01 The Altar.flac", "05 Blood Oath.flac", "06 The Altar.flac", "x.jpg"];
        let src = Fake { playlists: vec![], device: dev.iter().map(|s| s.to_string()).collect() };
        let a = &check(&songs, &[], &src, &HashMap::new())[0];
        assert_eq!(a.source, OrderSource::Device);
        let nums: Vec<_> = a.songs.iter().map(|s| (s.title.as_str(), s.new_track)).collect();
        assert!(nums.contains(&("Blood Oath", Some(5))));
        assert!(nums.contains(&("Without Love", Some(1))));
        assert!(nums.contains(&("The Altar", Some(6))));
    }

    #[test]
    fn title_that_starts_with_a_number() {
        // A bad retag read "10 10" (track 1) as track 10, title "10".
        let songs = vec![tr("C/S/10 10.flac", "10", Some(10)), tr("C/S/01 SUCK.flac", "SUCK", Some(1)), tr("C/S/01 MANIC.flac", "MANIC", Some(1))];
        let dev = ["01 10 10.flac", "10 10.flac", "04 SUCK.flac", "01 SUCK.flac", "06 MANIC.flac"];
        let src = Fake { playlists: vec![], device: dev.iter().map(|s| s.to_string()).collect() };
        let a = &check(&songs, &[], &src, &HashMap::new())[0];
        assert_eq!(a.source, OrderSource::Device);
        assert_eq!(a.songs.iter().find(|s| s.title == "10").unwrap().new_track, Some(1));
    }

    #[test]
    fn unknown_order_is_reported_and_left_alone() {
        let songs = vec![tr("B/Q/01 Wet.flac", "Wet", Some(1)), tr("B/Q/01 Chalice.flac", "Chalice", Some(1))];
        let src = Fake { playlists: vec![], device: vec!["Basal Jones - Wet.flac".into()] };
        let a = &check(&songs, &[], &src, &HashMap::new())[0];
        assert_eq!(a.source, OrderSource::Unknown);
        assert!(!a.fixable);
        assert!(a.songs.iter().all(|s| s.to.is_none()));
        assert!(tag_changes(std::slice::from_ref(a)).is_empty());
        // Numbering by hand makes it fixable.
        let ov = HashMap::from([("B/Q/01 Wet.flac".to_string(), 2), ("B/Q/01 Chalice.flac".to_string(), 1)]);
        let a = &check(&songs, &[], &src, &ov)[0];
        assert!(a.fixable);
        assert_eq!(a.source, OrderSource::Manual);
        assert_eq!(a.songs.iter().find(|s| s.title == "Wet").unwrap().to.as_deref(), Some("B/Q/02 - Wet.flac"));
    }

    #[test]
    fn missing_numbers_come_from_file_names() {
        let mut songs = vec![tr("Ace/Sign/01 All That She Wants.flac", "All That She Wants", None), tr("Ace/Sign/02 Don't Turn Around.flac", "Don't Turn Around", None)];
        songs[0].disc = None;
        songs[1].disc = None;
        let src = Fake { playlists: vec![], device: vec![] };
        let a = &check(&songs, &[], &src, &HashMap::new())[0];
        assert_eq!(a.source, OrderSource::FileNames);
        assert_eq!(a.songs[0].new_track, Some(1));
        assert_eq!(a.songs[0].to.as_deref(), Some("Ace/Sign/01 - All That She Wants.flac"));
    }

    #[test]
    fn good_albums_pass_and_names_only_are_flagged() {
        let src = Fake { playlists: vec![], device: vec![] };
        let good = vec![tr("A/B/01 - One.flac", "One", Some(1)), tr("A/B/02 - Two.flac", "Two", Some(2))];
        assert!(check(&good, &[], &src, &HashMap::new()).is_empty());
        let names = vec![tr("A/B/1 - One.flac", "One", Some(1)), tr("A/B/02 Two.flac", "Two", Some(2))];
        let a = &check(&names, &[], &src, &HashMap::new())[0];
        assert!(!a.numbering && a.fixable);
        assert_eq!(a.songs.iter().find(|s| s.title == "One").unwrap().to.as_deref(), Some("A/B/01 - One.flac"));
    }

    #[test]
    fn multi_disc_and_singles_names() {
        let src = Fake { playlists: vec![], device: vec![] };
        let mut s = vec![tr("A/B/01 One.flac", "One", Some(1)), tr("A/B/01 Uno.flac", "Uno", Some(1))];
        s[1].disc = Some(2);
        let a = &check(&s, &[], &src, &HashMap::new())[0];
        assert_eq!(a.songs[1].to.as_deref(), Some("A/B/2-01 - Uno.flac"));
        let singles = vec![tr("A/Singles/01 Hit.flac", "Hit", Some(1)), tr("A/Singles/01 Song.flac", "Song", Some(1))];
        let a = &check(&singles, &[], &src, &HashMap::new())[0];
        assert!(!a.numbering);
        assert_eq!(a.songs[0].to.as_deref(), Some("A/Singles/A - Hit.flac"));
    }

    #[test]
    fn cue_sheets_give_order() {
        let cue = "FILE \"x.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Second\"\n  TRACK 02 AUDIO\n    TITLE \"First\"\n";
        let l = parse_cue(cue);
        assert_eq!(l.len(), 2);
        assert_eq!(l[1].track, 2);
        assert!(l[1].keys.contains(&"first".to_string()));
    }

    #[test]
    fn moves_are_ordered_around_each_other() {
        use crate::organize::Move;
        let mv = |a: &str, b: &str| Move { from: a.into(), to: b.into() };
        let (ok, stuck) = order_moves(vec![mv("a/02 - X.flac", "a/03 - X.flac"), mv("a/01 Y.flac", "a/02 - X.flac")]);
        assert!(stuck.is_empty());
        assert_eq!(ok[0].from, "a/02 - X.flac");
        let (ok, stuck) = order_moves(vec![mv("a/1.flac", "a/2.flac"), mv("a/2.flac", "a/1.flac")]);
        assert!(ok.is_empty());
        assert_eq!(stuck.len(), 2);
    }

    #[test]
    fn playlist_files_on_disk_follow_renames() {
        use crate::organize::Move;
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("A/B")).unwrap();
        std::fs::write(dir.path().join("A/B/x.m3u8"), "\u{feff}#EXTM3U\r\n#EXTINF:1,A - One\r\n01 One.flac\r\n").unwrap();
        std::fs::write(dir.path().join("A/B/x.log"), "01 One.flac").unwrap();
        let changed = update_folder_playlists(dir.path(), &[Move { from: "A/B/01 One.flac".into(), to: "A/B/01 - One.flac".into() }]);
        assert_eq!(changed, vec!["A/B/x.m3u8".to_string()]);
        assert_eq!(std::fs::read_to_string(dir.path().join("A/B/x.m3u8")).unwrap(), "\u{feff}#EXTM3U\r\n#EXTINF:1,A - One\r\n01 - One.flac\r\n");
        assert_eq!(std::fs::read_to_string(dir.path().join("A/B/x.log")).unwrap(), "01 One.flac");
    }

    #[test]
    fn playlists_follow_renames() {
        let text = "#EXTM3U\r\n#EXTINF:1,A - One\r\n01 One.flac\r\n#EXTINF:1,A - Two\r\n02 Two.flac\r\n";
        let renames = vec![("01 One.flac".to_string(), "01 - One.flac".to_string()), ("01 Two.flac".to_string(), "02 - Two.flac".to_string())];
        let out = rewrite_playlist(text, &renames).unwrap();
        assert_eq!(out, "#EXTM3U\r\n#EXTINF:1,A - One\r\n01 - One.flac\r\n#EXTINF:1,A - Two\r\n02 - Two.flac\r\n");
        assert!(rewrite_playlist(&out, &renames).is_none());
    }
}

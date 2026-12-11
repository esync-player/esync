//! Smart playlists, iTunes style: rules over song info, ratings and plays,
//! "match all" or "any", and an optional limit ("50 songs, most played").
//!
//! They live in the app (a JSON file), are worked out from the library
//! whenever they're shown, and are written to the iPod as ordinary playlists
//! on each sync. They sync one way: the iPod copy is replaced every time.

use crate::fatname::sanitize_component;
use crate::library::{fold, Track};
use crate::pathmap::{to_rockbox_abs, PathMap, DEVICE_PLAYLIST_DIR};
use crate::playlist::{self, Entry, Playlist, Style};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SField {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Genre,
    Year,
    Rating,
    Plays,
    LastPlayed,
    Added,
    /// Seconds.
    Duration,
    /// "FLAC", "MP3", ...
    Format,
    /// kHz, e.g. 96.
    SampleRate,
    Bits,
    /// Library-relative folder path.
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Is,
    IsNot,
    Contains,
    NotContains,
    StartsWith,
    Gt,
    Lt,
    Between,
    /// Date within the last N days.
    InLast,
    /// Date not within the last N days (or never).
    NotInLast,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub field: SField,
    pub op: Op,
    #[serde(default)]
    pub value: String,
    /// Upper bound for `between`.
    #[serde(default)]
    pub value2: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitUnit {
    Songs,
    Minutes,
    Hours,
    Gb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitBy {
    Random,
    MostPlayed,
    LeastPlayed,
    HighestRated,
    LowestRated,
    RecentlyAdded,
    LeastRecentlyAdded,
    RecentlyPlayed,
    LeastRecentlyPlayed,
    Album,
    Artist,
    Title,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    pub count: u32,
    pub unit: LimitUnit,
    pub by: LimitBy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Smart {
    pub id: String,
    pub name: String,
    /// true = every rule must match; false = any rule.
    pub match_all: bool,
    pub rules: Vec<Rule>,
    pub limit: Option<Limit>,
    /// Put it on the iPod at each sync.
    #[serde(default = "yes")]
    pub sync: bool,
}

fn yes() -> bool {
    true
}

/// A library song plus what the rules need beyond its tags.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub track: &'a Track,
    /// 0–5 stars.
    pub rating: u8,
    pub plays: u32,
    /// Unix time.
    pub last_played: Option<i64>,
}

enum Val {
    Text(String),
    Num(Option<f64>),
    /// Unix time.
    Date(Option<i64>),
}

fn value_of(f: &Facts, field: SField) -> Val {
    let t = f.track;
    match field {
        SField::Title => Val::Text(t.title.clone()),
        SField::Artist => Val::Text(t.artist.clone()),
        SField::Album => Val::Text(t.album.clone()),
        SField::AlbumArtist => Val::Text(if t.album_artist.is_empty() { t.artist.clone() } else { t.album_artist.clone() }),
        SField::Genre => Val::Text(t.genre.clone()),
        SField::Format => Val::Text(t.codec.clone()),
        SField::Folder => Val::Text(t.rel.rsplit_once('/').map_or("", |(d, _)| d).to_string()),
        SField::Year => Val::Num(t.year.map(f64::from)),
        SField::Rating => Val::Num(Some(f.rating as f64)),
        SField::Plays => Val::Num(Some(f.plays as f64)),
        SField::Duration => Val::Num(Some(t.duration_ms as f64 / 1000.0)),
        SField::SampleRate => Val::Num((t.sample_rate > 0).then(|| t.sample_rate as f64 / 1000.0)),
        SField::Bits => Val::Num((t.bits > 0).then_some(t.bits as f64)),
        SField::LastPlayed => Val::Date(f.last_played),
        SField::Added => Val::Date(Some(t.added)),
    }
}

/// Dates in rules are "YYYY-MM-DD" (start of that day, UTC).
fn parse_date(s: &str) -> Option<i64> {
    let mut it = s.trim().split('-');
    let (y, m, d): (i64, i64, i64) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400)
}

fn num(s: &str) -> Option<f64> {
    s.trim().parse().ok()
}

fn rule_matches(r: &Rule, f: &Facts, now: i64) -> bool {
    match value_of(f, r.field) {
        Val::Text(v) => {
            let (v, want) = (fold(v.trim()), fold(r.value.trim()));
            match r.op {
                Op::Is => v == want,
                Op::IsNot => v != want,
                Op::Contains => v.contains(&want),
                Op::NotContains => !v.contains(&want),
                Op::StartsWith => v.starts_with(&want),
                _ => false,
            }
        }
        Val::Num(v) => {
            let (a, b) = (num(&r.value), num(&r.value2));
            match (r.op, v) {
                (Op::Is, Some(v)) => a.is_some_and(|a| (v - a).abs() < 1e-6),
                (Op::Is, None) => r.value.trim().is_empty(),
                (Op::IsNot, Some(v)) => a.is_none_or(|a| (v - a).abs() >= 1e-6),
                (Op::IsNot, None) => !r.value.trim().is_empty(),
                (Op::Gt, Some(v)) => a.is_some_and(|a| v > a),
                (Op::Lt, Some(v)) => a.is_some_and(|a| v < a),
                (Op::Between, Some(v)) => match (a, b) {
                    (Some(a), Some(b)) => v >= a.min(b) && v <= a.max(b),
                    _ => false,
                },
                _ => false,
            }
        }
        Val::Date(v) => {
            let days = num(&r.value).map(|d| (d * 86400.0) as i64);
            match r.op {
                Op::InLast => matches!((v, days), (Some(t), Some(d)) if t >= now - d),
                Op::NotInLast => match (v, days) {
                    (Some(t), Some(d)) => t < now - d,
                    (None, Some(_)) => true,
                    _ => false,
                },
                Op::Gt => matches!((v, parse_date(&r.value)), (Some(t), Some(d)) if t >= d + 86400),
                Op::Lt => matches!((v, parse_date(&r.value)), (Some(t), Some(d)) if t < d),
                Op::Is => matches!((v, parse_date(&r.value)), (Some(t), Some(d)) if t >= d && t < d + 86400),
                Op::Between => match (v, parse_date(&r.value), parse_date(&r.value2)) {
                    (Some(t), Some(a), Some(b)) => t >= a.min(b) && t < a.max(b) + 86400,
                    _ => false,
                },
                _ => false,
            }
        }
    }
}

/// Check a smart playlist before saving it.
pub fn validate(s: &Smart) -> Result<()> {
    if s.name.trim().is_empty() {
        return Err(Error::Other("Give the smart playlist a name.".into()));
    }
    if s.rules.is_empty() && s.limit.is_none() {
        return Err(Error::Other("Add at least one rule or a limit, or it would hold your whole library.".into()));
    }
    if let Some(l) = &s.limit {
        if l.count == 0 {
            return Err(Error::Other("The limit must be more than 0.".into()));
        }
    }
    Ok(())
}

/// Small deterministic shuffle key, so "random" picks stay the same for a
/// day instead of changing every time the list is drawn.
fn shuffle_key(seed: &str, rel: &str) -> u64 {
    let h = blake3::hash(format!("{seed}\u{0}{rel}").as_bytes());
    u64::from_le_bytes(h.as_bytes()[..8].try_into().expect("8 bytes"))
}

/// The songs in a smart playlist, as library-relative paths, in play order.
/// `facts` should be in library order (album shelf order).
pub fn evaluate(s: &Smart, facts: &[Facts], now: i64) -> Vec<String> {
    let mut hits: Vec<&Facts> = facts
        .iter()
        .filter(|f| {
            if s.rules.is_empty() {
                return true;
            }
            if s.match_all {
                s.rules.iter().all(|r| rule_matches(r, f, now))
            } else {
                s.rules.iter().any(|r| rule_matches(r, f, now))
            }
        })
        .collect();
    let Some(limit) = &s.limit else {
        return hits.into_iter().map(|f| f.track.rel.clone()).collect();
    };
    let seed = format!("{}:{}", s.id, now / 86400);
    let lp = |f: &Facts| f.last_played.unwrap_or(0);
    match limit.by {
        LimitBy::Random => hits.sort_by_cached_key(|f| shuffle_key(&seed, &f.track.rel)),
        LimitBy::MostPlayed => hits.sort_by_key(|f| (std::cmp::Reverse(f.plays), std::cmp::Reverse(lp(f)))),
        LimitBy::LeastPlayed => hits.sort_by_key(|f| (f.plays, lp(f))),
        LimitBy::HighestRated => hits.sort_by_key(|f| (std::cmp::Reverse(f.rating), std::cmp::Reverse(f.plays))),
        LimitBy::LowestRated => hits.sort_by_key(|f| (f.rating, f.plays)),
        LimitBy::RecentlyAdded => hits.sort_by_key(|f| std::cmp::Reverse(f.track.added)),
        LimitBy::LeastRecentlyAdded => hits.sort_by_key(|f| f.track.added),
        LimitBy::RecentlyPlayed => hits.sort_by_key(|f| std::cmp::Reverse(lp(f))),
        LimitBy::LeastRecentlyPlayed => hits.sort_by_key(|f| lp(f)),
        LimitBy::Album => {} // already in album order
        LimitBy::Artist => hits.sort_by_cached_key(|f| fold(&f.track.artist)),
        LimitBy::Title => hits.sort_by_cached_key(|f| fold(&f.track.title)),
    }
    let cap = match limit.unit {
        LimitUnit::Songs => limit.count as f64,
        LimitUnit::Minutes => limit.count as f64 * 60_000.0,
        LimitUnit::Hours => limit.count as f64 * 3_600_000.0,
        LimitUnit::Gb => limit.count as f64 * 1e9,
    };
    let mut used = 0.0;
    let mut out = Vec::new();
    for f in hits {
        let size = match limit.unit {
            LimitUnit::Songs => 1.0,
            LimitUnit::Minutes | LimitUnit::Hours => f.track.duration_ms as f64,
            LimitUnit::Gb => f.track.size as f64,
        };
        if used + size > cap {
            if limit.unit == LimitUnit::Songs {
                break;
            }
            continue; // a shorter song may still fit
        }
        used += size;
        out.push(f.track.rel.clone());
    }
    out
}

pub fn load(path: &Path) -> Vec<Smart> {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save(path: &Path, list: &[Smart]) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(list)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

pub fn device_path(device_root: &Path, name: &str) -> PathBuf {
    device_root.join(DEVICE_PLAYLIST_DIR).join(format!("{}.m3u8", sanitize_component(name)))
}

/// A playlist entry that is already a path on the iPod (not a library song),
/// such as one of the DJ's spoken intros: `"@device:DJ/Shows/x.wav"`.
pub const ON_DEVICE: &str = "@device:";

/// Write the smart playlists to the iPod, and remove the ones written by an
/// earlier sync that no longer exist (`previous` names). Songs not on the
/// iPod are left out. Returns the names now on the iPod.
pub fn write_to_device(device_root: &Path, lists: &[(String, Vec<String>)], previous: &[String], pm: &PathMap) -> Result<Vec<String>> {
    let mut written = Vec::new();
    for (name, rels) in lists {
        let entries = rels
            .iter()
            .filter_map(|r| r.strip_prefix(ON_DEVICE).or_else(|| pm.dev_for(r)))
            .map(|d| Entry { path: to_rockbox_abs(d), duration_secs: None, title: None })
            .collect();
        let path = device_path(device_root, name);
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        playlist::write(&path, &Playlist { entries }, Style::Rockbox)?;
        written.push(name.clone());
    }
    for old in previous {
        let gone = !lists.iter().any(|(n, _)| sanitize_component(n).eq_ignore_ascii_case(&sanitize_component(old)));
        let p = device_path(device_root, old);
        if gone && p.exists() {
            std::fs::remove_file(p)?;
        }
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rel: &str, genre: &str, year: u32, added: i64, ms: u64) -> Track {
        Track { rel: rel.into(), title: rel.into(), artist: "A".into(), genre: genre.into(), year: Some(year), added, duration_ms: ms, codec: "FLAC".into(), sample_rate: 96000, bits: 24, ..Default::default() }
    }

    const DAY: i64 = 86400;
    const NOW: i64 = 1_800_000_000;

    fn rule(field: SField, op: Op, v: &str) -> Rule {
        Rule { field, op, value: v.into(), value2: String::new() }
    }

    fn smart(rules: Vec<Rule>, all: bool, limit: Option<Limit>) -> Smart {
        Smart { id: "x".into(), name: "x".into(), match_all: all, rules, limit, sync: true }
    }

    #[test]
    fn rules_and_matching() {
        let ts = [t("a", "Shoegaze", 1991, NOW - 2 * DAY, 300_000), t("b", "Dream Pop", 1984, NOW - 40 * DAY, 200_000), t("c", "", 2020, NOW, 100_000)];
        let fs = [
            Facts { track: &ts[0], rating: 5, plays: 10, last_played: Some(NOW - DAY) },
            Facts { track: &ts[1], rating: 4, plays: 0, last_played: None },
            Facts { track: &ts[2], rating: 0, plays: 3, last_played: Some(NOW - 90 * DAY) },
        ];
        let run = |s: Smart| evaluate(&s, &fs, NOW);
        assert_eq!(run(smart(vec![rule(SField::Rating, Op::Gt, "3")], true, None)), ["a", "b"]);
        assert_eq!(run(smart(vec![rule(SField::Genre, Op::Contains, "POP")], true, None)), ["b"]);
        assert_eq!(run(smart(vec![rule(SField::Genre, Op::Is, "")], true, None)), ["c"]);
        assert_eq!(run(smart(vec![rule(SField::Added, Op::InLast, "7")], true, None)), ["a", "c"]);
        // Never played counts as "not played in the last 30 days".
        assert_eq!(run(smart(vec![rule(SField::LastPlayed, Op::NotInLast, "30")], true, None)), ["b", "c"]);
        assert_eq!(run(smart(vec![Rule { field: SField::Year, op: Op::Between, value: "1980".into(), value2: "1989".into() }], true, None)), ["b"]);
        assert_eq!(run(smart(vec![rule(SField::Genre, Op::Is, "Shoegaze"), rule(SField::Year, Op::Gt, "2000")], false, None)), ["a", "c"]);
        assert_eq!(run(smart(vec![rule(SField::Genre, Op::Is, "Shoegaze"), rule(SField::Year, Op::Gt, "2000")], true, None)), Vec::<String>::new());
        assert_eq!(run(smart(vec![rule(SField::SampleRate, Op::Is, "96")], true, None)).len(), 3);
        assert_eq!(run(smart(vec![rule(SField::Added, Op::Lt, "2020-01-01")], true, None)), Vec::<String>::new());
        assert_eq!(parse_date("1970-01-02"), Some(DAY));
    }

    #[test]
    fn limits() {
        let ts: Vec<Track> = (0..10).map(|i| t(&format!("s{i}"), "", 2000, i, 60_000 * (i as u64 + 1))).collect();
        let fs: Vec<Facts> = ts.iter().enumerate().map(|(i, t)| Facts { track: t, rating: (i % 6) as u8, plays: i as u32, last_played: None }).collect();
        let lim = |count, unit, by| Some(Limit { count, unit, by });
        assert_eq!(evaluate(&smart(vec![], true, lim(3, LimitUnit::Songs, LimitBy::MostPlayed)), &fs, NOW), ["s9", "s8", "s7"]);
        assert_eq!(evaluate(&smart(vec![], true, lim(2, LimitUnit::Songs, LimitBy::RecentlyAdded)), &fs, NOW), ["s9", "s8"]);
        // 10 minutes, least played first: 1+2+3+4 = 10.
        assert_eq!(evaluate(&smart(vec![], true, lim(10, LimitUnit::Minutes, LimitBy::LeastPlayed)), &fs, NOW), ["s0", "s1", "s2", "s3"]);
        let r1 = evaluate(&smart(vec![], true, lim(5, LimitUnit::Songs, LimitBy::Random)), &fs, NOW);
        let r2 = evaluate(&smart(vec![], true, lim(5, LimitUnit::Songs, LimitBy::Random)), &fs, NOW);
        assert_eq!(r1, r2, "same picks within a day");
        assert_eq!(r1.len(), 5);
        assert!(validate(&smart(vec![], true, None)).is_err());
    }

    #[test]
    fn writes_and_cleans_up_on_device() {
        let dev = tempfile::tempdir().unwrap();
        let mut pm = PathMap::default();
        pm.allocate("A/1.flac", None);
        let lists = vec![("Top rated".to_string(), vec!["@device:DJ/Shows/hi.wav".to_string(), "A/1.flac".to_string(), "Not/synced.flac".to_string()])];
        let w = write_to_device(dev.path(), &lists, &["Old smart".into()], &pm).unwrap();
        assert_eq!(w, ["Top rated"]);
        let text = std::fs::read_to_string(device_path(dev.path(), "Top rated")).unwrap();
        assert_eq!(text, "/DJ/Shows/hi.wav\n/Music/A/1.flac\n");
        std::fs::write(device_path(dev.path(), "Gone"), "x").unwrap();
        write_to_device(dev.path(), &[], &["Gone".into(), "Top rated".into()], &pm).unwrap();
        assert!(!device_path(dev.path(), "Gone").exists());
        assert!(!device_path(dev.path(), "Top rated").exists());
    }
}

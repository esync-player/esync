//! The DJ: stations and shows built only from your own listening.
//!
//! Nothing here is pushed from outside. Every pick comes from play counts,
//! ratings, the Liked playlist, when songs were added, and skips, and every
//! pick carries a plain reason ("Favorite artist · played twice").
//!
//! * **Stations** are long lists of one kind: Deep cuts, Rediscover, Heavy
//!   rotation, Forgotten favorites and Fresh arrivals.
//! * **Shows** are made of short sets of 3 to 5 songs. Each set has a theme
//!   ("Three from 1997", "Deep cuts: Radiohead") and a short DJ intro. Sets
//!   rotate between something familiar, something to rediscover and a
//!   wildcard, so a show feels picked rather than shuffled.
//!
//! Shows don't go stale. The DJ remembers the shows it played (see
//! [`History`]): a song comes back after three weeks (three days for
//! favorites), a theme or story after three weeks, an artist spotlight after
//! ten days, and a favorites set after two. Artists heard in the last few
//! days, the kinds of set in the last show and recently used lines all come
//! up less.
//!
//! Some sets tell a story, and the intro gives the reason: one guest artist
//! on every track, two artists who worked together, one artist across the
//! years, a sound from one moment, or one song title in different hands.
//!
//! Songs in a set are put next to ones they flow into: close in energy, tempo
//! and key. [`crate::dj_ask`] builds shows from a request in plain words.
//!
//! Skips count. A song skipped 3 times since you last played it through is
//! benched and never picked until you play it yourself; a song skipped in the
//! last two weeks rests; every skip in the last year halves its chances.
//! Songs can also be banned outright. Songs under a minute are left out.

use crate::dj_feel::Heard;
use crate::star_sign::Sign;
use crate::library::{fold, Track};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const DAY: i64 = 86_400;
/// Songs shorter than this are left out (intros, skits, interludes).
pub const MIN_DURATION_MS: u64 = 60_000;
/// Skips since the last full play that bench a song.
pub const BENCH_SKIPS: u32 = 3;
/// How long a skipped song rests before it can come back.
pub const REST_DAYS: i64 = 14;

/// Skips of one song.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkipStats {
    /// Skips since the song was last played through (all skips, if never).
    pub since_play: u32,
    /// Skips in the last 365 days.
    pub recent: u32,
    pub last: Option<i64>,
}

/// Everything the DJ knows about one song.
#[derive(Debug, Clone)]
pub struct Song<'a> {
    pub track: &'a Track,
    /// Stars, 0-5.
    pub rating: u8,
    pub plays: u32,
    /// Last time the song was played through, when known.
    pub last_played: Option<i64>,
    pub liked: bool,
    pub skips: SkipStats,
    pub banned: bool,
}

impl SkipStats {
    /// From skip times and the last time the song was played through.
    pub fn from_times(skips: &[i64], last_full: Option<i64>, now: i64) -> Self {
        SkipStats {
            since_play: skips.iter().filter(|&&t| last_full.is_none_or(|f| t > f)).count() as u32,
            recent: skips.iter().filter(|&&t| now - t < 365 * DAY).count() as u32,
            last: skips.iter().copied().max(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    /// Under a minute long.
    TooShort,
    /// Skipped in the last two weeks.
    Resting,
    /// Skipped again and again since it was last played through.
    Benched,
    Banned,
}

pub fn status(s: &Song, now: i64) -> Status {
    if s.banned {
        Status::Banned
    } else if s.track.duration_ms > 0 && s.track.duration_ms < MIN_DURATION_MS {
        Status::TooShort
    } else if s.skips.since_play >= BENCH_SKIPS {
        Status::Benched
    } else if s.skips.last.is_some_and(|t| now - t < REST_DAYS * DAY) {
        Status::Resting
    } else {
        Status::Ok
    }
}

// ---------------------------------------------------------------- output

/// One song picked, and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    pub rel: String,
    pub why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StationId {
    DeepCuts,
    Rediscover,
    HeavyRotation,
    ForgottenFavorites,
    FreshArrivals,
}

impl StationId {
    pub const ALL: [StationId; 5] = [StationId::DeepCuts, StationId::Rediscover, StationId::HeavyRotation, StationId::ForgottenFavorites, StationId::FreshArrivals];

    pub fn name(self) -> &'static str {
        match self {
            StationId::DeepCuts => "Deep Cuts",
            StationId::Rediscover => "Rediscover",
            StationId::HeavyRotation => "Heavy Rotation",
            StationId::ForgottenFavorites => "Forgotten Favorites",
            StationId::FreshArrivals => "Fresh Arrivals",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            StationId::DeepCuts => "Your favorite artists' songs you've hardly played.",
            StationId::Rediscover => "The best songs from artists you rarely play.",
            StationId::HeavyRotation => "Your most played songs, mixed up.",
            StationId::ForgottenFavorites => "Songs you love that you haven't heard in months.",
            StationId::FreshArrivals => "Songs added lately that you haven't played yet.",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Station {
    pub id: StationId,
    pub name: String,
    pub blurb: String,
    pub picks: Vec<Pick>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DjSet {
    /// Which kind of set ("deep_cuts", "year", ...).
    pub kind: String,
    pub title: String,
    /// What the DJ says before the set.
    pub intro: String,
    /// The reason for the set in plain words, for a language model to
    /// write an intro from ("All released in 1995.").
    pub why: String,
    pub picks: Vec<Pick>,
    /// What the set was about ("year:1997", "story:feat:snoop dogg"), so
    /// later shows can give it a rest.
    #[serde(default)]
    pub theme: String,
    /// Which written intro was used ("year#2"), so the next shows use others.
    #[serde(default)]
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Show {
    pub seed: u64,
    pub sets: Vec<DjSet>,
    /// What the DJ says to open the show.
    pub opener: String,
    pub duration_ms: u64,
    /// Something to tell the listener about a show they asked for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

// ---------------------------------------------------------------- memory

/// The shows the DJ has played, so the next ones don't repeat them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct History {
    pub shows: Vec<PastShow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PastShow {
    /// Unix time it was played (or written to the iPod).
    pub at: i64,
    pub sets: Vec<PastSet>,
    /// Written to the iPod rather than played in the app.
    #[serde(default)]
    pub ipod: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PastSet {
    pub kind: String,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub line: String,
    #[serde(default)]
    pub intro: String,
    pub rels: Vec<String>,
}

/// How long the DJ remembers a show.
const HISTORY_DAYS: i64 = 90;

impl History {
    /// Remember a show played at `at`, and forget ones older than 90 days.
    pub fn record(&mut self, show: &Show, at: i64) {
        self.record_at(show, at, false);
    }

    /// Remember a show written to the iPod at `at`.
    pub fn record_ipod(&mut self, show: &Show, at: i64) {
        self.record_at(show, at, true);
    }

    fn record_at(&mut self, show: &Show, at: i64, ipod: bool) {
        let sets = show
            .sets
            .iter()
            .map(|s| PastSet { kind: s.kind.clone(), theme: s.theme.clone(), line: s.line.clone(), intro: s.intro.clone(), rels: s.picks.iter().map(|p| p.rel.clone()).collect() })
            .collect();
        self.shows.push(PastShow { at, sets, ipod });
        self.shows.retain(|s| at - s.at < HISTORY_DAYS * DAY);
        let extra = self.shows.len().saturating_sub(300);
        self.shows.drain(..extra);
    }

    /// The last `n` intros the DJ said, newest first.
    pub fn recent_intros(&self, n: usize) -> Vec<String> {
        self.shows.iter().rev().flat_map(|s| s.sets.iter().rev()).map(|s| s.intro.clone()).filter(|i| !i.is_empty()).take(n).collect()
    }
}

/// How long a theme rests after it's been used, in days.
fn theme_rest_days(theme: &str) -> i64 {
    match theme.split(':').next().unwrap_or("") {
        // An occasional favorites set is welcome.
        "heavy" => 2,
        // Warm-ups for a new album come back every few days until it's out.
        "news" => 3,
        // Moods are always welcome; their songs still rest.
        "mood" => 1,
        "lane" => 1,
        // The sign set comes every day, so it never rests (its songs do).
        "sign" | "scorpio" => 0,
        "forgotten" | "fresh" => 3,
        // Birthdays and anniversaries carry the year, so they come back yearly.
        "event" => 30,
        "artist" | "because" => 10,
        _ => 21,
    }
}

/// How long a song rests after a show played it, in days.
fn song_rest_days(s: &Song) -> i64 {
    if s.rating >= 4 || s.liked {
        3
    } else {
        21
    }
}

/// What the history says, looked up quickly.
#[derive(Default)]
struct Memory {
    /// Lowercased rel -> when a show last played it.
    song_at: HashMap<String, i64>,
    theme_at: HashMap<String, i64>,
    /// Artists heard in a show in the last three days.
    artists_lately: HashSet<String>,
    /// Kinds of set in the last show.
    last_kinds: HashSet<String>,
    /// Written lines used in the last five shows.
    lines: HashSet<String>,
}

impl Memory {
    fn new(h: &History, p: &Profile) -> Self {
        let mut m = Memory::default();
        let by_rel: HashMap<String, usize> = p.songs.iter().enumerate().map(|(i, s)| (s.track.rel.to_lowercase(), i)).collect();
        let n = h.shows.len();
        for (k, show) in h.shows.iter().enumerate() {
            for set in &show.sets {
                if !set.theme.is_empty() {
                    let t = m.theme_at.entry(set.theme.clone()).or_insert(show.at);
                    *t = (*t).max(show.at);
                }
                if k + 5 >= n && !set.line.is_empty() {
                    m.lines.insert(set.line.clone());
                }
                if k + 1 == n {
                    m.last_kinds.insert(set.kind.clone());
                }
                for r in &set.rels {
                    let r = r.to_lowercase();
                    if p.now - show.at < 3 * DAY {
                        if let Some(&i) = by_rel.get(&r) {
                            m.artists_lately.insert(p.artist_of(i));
                        }
                    }
                    let t = m.song_at.entry(r).or_insert(show.at);
                    *t = (*t).max(show.at);
                }
            }
        }
        m
    }
}

// ---------------------------------------------------------------- randomness

/// A small seeded generator (SplitMix64), so a show can be rebuilt from its seed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// In (0, 1].
    pub fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 1.0) / (1u64 << 53) as f64
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
    pub fn pick<'t, T>(&mut self, items: &'t [T]) -> Option<&'t T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }
    /// Order `items` by weighted random choice: heavier ones tend to come
    /// first (Efraimidis-Spirakis). Weights of 0 or less go last.
    pub fn weighted_order<T>(&mut self, items: Vec<(T, f64)>) -> Vec<T> {
        let mut keyed: Vec<(f64, T)> = items
            .into_iter()
            .map(|(t, w)| {
                let k = if w > 0.0 { self.unit().ln() / w } else { f64::NEG_INFINITY };
                (k, t)
            })
            .collect();
        keyed.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        keyed.into_iter().map(|(_, t)| t).collect()
    }
}

// ---------------------------------------------------------------- the profile

/// The main artist of a song: "A feat. B" counts as A.
pub fn main_artist(t: &Track) -> &str {
    let a = if t.artist.trim().is_empty() { t.album_artist.trim() } else { t.artist.trim() };
    let lower = a.to_lowercase();
    let cut = [" feat. ", " feat ", " ft. ", " featuring ", " (feat", " [feat", " with "]
        .iter()
        .filter_map(|p| lower.find(p))
        .min()
        .unwrap_or(a.len());
    a[..cut].trim()
}

#[derive(Debug, Clone, Default)]
pub struct ArtistInfo {
    pub name: String,
    /// Indices into the profile's songs (all of them, not only usable ones).
    pub songs: Vec<usize>,
    pub plays: u32,
    /// How much you like this artist: plays, stars, likes, minus skips.
    pub affinity: f64,
    /// Rank by affinity, 1 = favorite.
    pub rank: usize,
}

/// Your listening, worked out once and used by every station and set.
pub struct Profile<'a> {
    pub songs: Vec<Song<'a>>,
    pub status: Vec<Status>,
    pub artists: HashMap<String, ArtistInfo>,
    /// Favorite artists, best first.
    pub favorites: Vec<String>,
    /// Artists you rarely play (with at least 3 usable songs), least played first.
    pub seldom: Vec<String>,
    /// Play count at the 90th percentile of played songs.
    pub plays_p90: u32,
    pub now: i64,
    /// What the listener has told the DJ (set by whoever makes the profile).
    pub taste: crate::dj_taste::Taste,
}

/// "Various Artists" and friends: not an artist to build a set around.
fn is_various(key: &str) -> bool {
    matches!(key, "various artists" | "various" | "va" | "unknown artist" | "[unknown]")
}

fn artist_key(t: &Track) -> String {
    fold(main_artist(t))
}

impl<'a> Profile<'a> {
    pub fn new(songs: Vec<Song<'a>>, now: i64) -> Self {
        let status: Vec<Status> = songs.iter().map(|s| status(s, now)).collect();
        let mut artists: HashMap<String, ArtistInfo> = HashMap::new();
        for (i, s) in songs.iter().enumerate() {
            let k = artist_key(s.track);
            if k.is_empty() || is_various(&k) {
                continue;
            }
            let a = artists.entry(k).or_insert_with(|| ArtistInfo { name: main_artist(s.track).to_string(), ..Default::default() });
            a.songs.push(i);
            a.plays += s.plays;
            let stars = match s.rating {
                5 => 8.0,
                4 => 4.0,
                3 => 1.0,
                1 | 2 => -2.0,
                _ => 0.0,
            };
            a.affinity += s.plays as f64 + stars + if s.liked { 10.0 } else { 0.0 } - 3.0 * s.skips.recent as f64;
        }
        let mut order: Vec<&String> = artists.keys().collect();
        order.sort_by(|a, b| artists[*b].affinity.partial_cmp(&artists[*a].affinity).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)));
        let order: Vec<String> = order.into_iter().cloned().collect();
        for (i, k) in order.iter().enumerate() {
            artists.get_mut(k).expect("listed").rank = i + 1;
        }
        let usable = |i: usize| status[i] == Status::Ok;
        let usable_count = |a: &ArtistInfo| a.songs.iter().filter(|&&i| usable(i)).count();

        // Favorites: the top tenth of artists you've played, starred or
        // liked (at least 5, at most 40).
        let played: Vec<&String> = order.iter().filter(|k| artists[*k].affinity > 0.0).collect();
        let n_fav = (played.len() / 10).clamp(5.min(played.len()), 40);
        let favorites: Vec<String> = played.iter().take(n_fav).map(|k| (*k).clone()).collect();

        // Seldom: artists with 3+ usable songs whose total plays are in the
        // bottom 40%, and that you haven't turned against.
        let mut big: Vec<(&String, u32)> = artists.iter().filter(|(_, a)| usable_count(a) >= 3).map(|(k, a)| (k, a.plays)).collect();
        big.sort_by_key(|(k, p)| (*p, (*k).clone()));
        let cutoff = big.get(big.len() * 2 / 5).map_or(0, |x| x.1);
        let fav: HashSet<&String> = favorites.iter().collect();
        let seldom: Vec<String> = big
            .iter()
            .filter(|(k, p)| *p <= cutoff && !fav.contains(k) && artists[*k].affinity >= 0.0)
            .map(|(k, _)| (*k).clone())
            .collect();

        let mut counts: Vec<u32> = songs.iter().map(|s| s.plays).filter(|&p| p > 0).collect();
        counts.sort_unstable();
        let plays_p90 = counts.get(counts.len() * 9 / 10).copied().unwrap_or(0).max(3);
        Profile { songs, status, artists, favorites, seldom, plays_p90, now, taste: Default::default() }
    }

    pub fn usable(&self, i: usize) -> bool {
        self.status[i] == Status::Ok
    }

    /// Played in the last `days` days.
    pub(crate) fn played_within(&self, i: usize, days: i64) -> bool {
        self.songs[i].last_played.is_some_and(|t| self.now - t < days * DAY)
    }

    /// How good a song is by your own standards, before randomness.
    pub(crate) fn quality(&self, i: usize) -> f64 {
        let s = &self.songs[i];
        let stars = match s.rating {
            5 => 6.0,
            4 => 4.0,
            3 => 2.0,
            1 | 2 => 0.2,
            _ => 1.0,
        };
        let w = stars + if s.liked { 5.0 } else { 0.0 } + (1.0 + s.plays as f64).ln();
        w * 0.5f64.powi(s.skips.recent.min(10) as i32)
    }

    pub(crate) fn artist_of(&self, i: usize) -> String {
        artist_key(self.songs[i].track)
    }

    fn display_artist(&self, key: &str) -> String {
        self.artists.get(key).map_or_else(|| key.to_string(), |a| a.name.clone())
    }

    /// Short facts about a song for its reason line.
    pub fn facts(&self, i: usize) -> String {
        let s = &self.songs[i];
        let mut out: Vec<String> = Vec::new();
        if s.liked {
            out.push("In Liked".into());
        }
        if s.rating > 0 {
            out.push(format!("{} star{}", s.rating, if s.rating == 1 { "" } else { "s" }));
        }
        out.push(match s.plays {
            0 => "Never played".into(),
            1 => "Played once".into(),
            2 => "Played twice".into(),
            n => format!("Played {n} times"),
        });
        if let Some(t) = s.last_played {
            out.push(format!("Last played {}", month_year(t)));
        }
        if s.skips.recent > 0 {
            out.push(format!("Skipped {}× this year", s.skips.recent));
        }
        out.join(" · ")
    }

    pub(crate) fn pick(&self, i: usize, lead: &str) -> Pick {
        let facts = self.facts(i);
        Pick { rel: self.songs[i].track.rel.clone(), why: if lead.is_empty() { facts } else { format!("{lead} · {facts}") } }
    }

    fn rank_lead(&self, key: &str) -> String {
        let r = self.artists.get(key).map_or(0, |a| a.rank);
        match r {
            1 => "Your top artist".into(),
            2..=10 => format!("Your #{r} artist"),
            _ => "A favorite artist".into(),
        }
    }

    /// Less-played half of an artist's usable songs.
    fn deep_cuts_of(&self, key: &str) -> Vec<usize> {
        let Some(a) = self.artists.get(key) else { return vec![] };
        let mut plays: Vec<u32> = a.songs.iter().map(|&i| self.songs[i].plays).collect();
        plays.sort_unstable();
        // The less-played half of the artist's songs.
        let limit = plays.get(plays.len().saturating_sub(1) / 2).copied().unwrap_or(0);
        // Songs you starred 4 or 5 aren't deep cuts, you know those already.
        a.songs
            .iter()
            .copied()
            .filter(|&i| self.usable(i) && !self.played_within(i, 30) && self.songs[i].plays <= limit && self.songs[i].rating < 4 && !self.songs[i].liked)
            .collect()
    }

    /// How "on repeat" a song is: plays, plus stars and likes so the station
    /// works before there's much play history. Skips cool it down.
    fn heat(&self, i: usize) -> f64 {
        let s = &self.songs[i];
        let stars = match s.rating {
            5 => 6.0,
            4 => 3.0,
            _ => 0.0,
        };
        (s.plays as f64 + stars + if s.liked { 4.0 } else { 0.0 }) * 0.5f64.powi(s.skips.recent.min(10) as i32)
    }

    pub(crate) fn forgotten(&self, i: usize) -> bool {
        let s = &self.songs[i];
        let loved = s.rating >= 4 || s.liked || (s.plays >= self.plays_p90 && s.rating != 1 && s.rating != 2);
        loved && s.last_played.is_some_and(|t| self.now - t > 120 * DAY)
    }

    fn fresh(&self, i: usize) -> bool {
        let s = &self.songs[i];
        s.plays == 0 && self.now - s.track.added < 90 * DAY
    }
}

/// "March 2025" (UTC; close enough for a reason line).
pub fn month_year(t: i64) -> String {
    const M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (y, m, _) = civil(t.div_euclid(DAY));
    format!("{} {y}", M[(m - 1) as usize])
}

/// "March 4" (UTC).
pub fn month_day(t: i64) -> String {
    format!("{} {}", month_name(t), civil(t.div_euclid(DAY)).2)
}

fn month_name(t: i64) -> &'static str {
    const M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    M[(civil(t.div_euclid(DAY)).1 - 1) as usize]
}

/// Days since 1970 to (year, month, day). Howard Hinnant's algorithm.
pub(crate) fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Spread out songs by the same artist: no two in a row where avoidable.
fn spread_artists(p: &Profile, v: Vec<usize>) -> Vec<usize> {
    let mut rest = v;
    let mut out: Vec<usize> = Vec::with_capacity(rest.len());
    while !rest.is_empty() {
        let prev = out.last().map(|&i| p.artist_of(i));
        // Keep the order, except when one artist has so many songs left that
        // they must go now to avoid a pair later.
        let mut counts: HashMap<String, usize> = HashMap::new();
        for &i in &rest {
            *counts.entry(p.artist_of(i)).or_default() += 1;
        }
        let crowded = counts.iter().find(|(a, &n)| n * 2 > rest.len() && Some(*a) != prev.as_ref()).map(|(a, _)| a.clone());
        let at = match crowded {
            Some(a) => rest.iter().position(|&i| p.artist_of(i) == a).unwrap_or(0),
            None => rest.iter().position(|&i| Some(p.artist_of(i)) != prev).unwrap_or(0),
        };
        out.push(rest.remove(at));
    }
    out
}

/// Take up to `n` from `order`, at most `per_artist` per artist.
fn cap_per_artist(p: &Profile, order: Vec<usize>, n: usize, per_artist: usize) -> Vec<usize> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for i in order {
        let c = seen.entry(p.artist_of(i)).or_default();
        if *c < per_artist {
            *c += 1;
            out.push(i);
            if out.len() == n {
                break;
            }
        }
    }
    out
}

/// Guest artists credited on a song: "A feat. B & C" or "Song (feat. B)".
fn guests(t: &Track) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut take = |s: &str, markers: &[&str]| {
        let lower = s.to_lowercase();
        if lower.len() != s.len() {
            return; // lowercasing moved the letters; don't guess
        }
        let Some((at, m)) = markers.iter().filter_map(|m| lower.find(m).map(|a| (a, m))).min() else { return };
        let rest = &s[at + m.len()..];
        let rest = &rest[..rest.find([')', ']']).unwrap_or(rest.len())];
        for g in rest.split([',', '&', '/']).flat_map(|x| x.split(" and ")).flat_map(|x| x.split(" with ")) {
            let g = g.trim();
            if !g.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(g)) {
                out.push(g.to_string());
            }
        }
    };
    take(&t.artist, &[" feat. ", " feat ", " ft. ", " featuring ", " (feat. ", " [feat. ", " with "]);
    take(&t.title, &["(feat. ", "(feat ", "(ft. ", "(featuring ", "[feat. ", "[ft. "]);
    out
}

/// A title without "(Remastered)", "- Live" and the like.
fn base_title(title: &str) -> String {
    let t = &title[..title.find(['(', '[']).unwrap_or(title.len())];
    let t = &t[..t.find(" - ").unwrap_or(t.len())];
    t.trim().to_string()
}

/// A title for matching: base title, folded, letters and digits only.
pub(crate) fn title_key(title: &str) -> String {
    fold(&base_title(title)).chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- stations

pub fn station(p: &Profile, id: StationId, len: usize, rng: &mut Rng) -> Station {
    let picks: Vec<Pick> = match id {
        StationId::DeepCuts => {
            let mut cand: Vec<(usize, f64)> = Vec::new();
            for key in &p.favorites {
                let rank = p.artists[key].rank as f64;
                for i in p.deep_cuts_of(key) {
                    cand.push((i, p.quality(i) / rank.sqrt()));
                }
            }
            let order = cap_per_artist(p, rng.weighted_order(cand), len, 3);
            spread_artists(p, order)
                .into_iter()
                .map(|i| {
                    let key = p.artist_of(i);
                    p.pick(i, &format!("Deep cut · {}", p.rank_lead(&key)))
                })
                .collect()
        }
        StationId::Rediscover => {
            let mut cand: Vec<(usize, f64)> = Vec::new();
            for key in &p.seldom {
                let mut best: Vec<usize> = p.artists[key].songs.iter().copied().filter(|&i| p.usable(i)).collect();
                best.sort_by(|a, b| p.quality(*b).partial_cmp(&p.quality(*a)).unwrap_or(std::cmp::Ordering::Equal));
                for (n, i) in best.into_iter().take(3).enumerate() {
                    cand.push((i, p.quality(i) / (1.0 + n as f64)));
                }
            }
            let order = cap_per_artist(p, rng.weighted_order(cand), len, 2);
            spread_artists(p, order)
                .into_iter()
                .map(|i| {
                    let key = p.artist_of(i);
                    let a = &p.artists[&key];
                    p.pick(i, &rediscover_lead(a))
                })
                .collect()
        }
        StationId::HeavyRotation => {
            let mut top: Vec<usize> = (0..p.songs.len()).filter(|&i| p.usable(i) && p.heat(i) > 0.0 && !p.played_within(i, 1)).collect();
            top.sort_by(|a, b| p.heat(*b).partial_cmp(&p.heat(*a)).unwrap_or(std::cmp::Ordering::Equal));
            top.truncate((len * 3).max(60));
            let cand = top.into_iter().map(|i| (i, p.heat(i))).collect();
            let order = cap_per_artist(p, rng.weighted_order(cand), len, 2);
            spread_artists(p, order).into_iter().map(|i| p.pick(i, if p.songs[i].plays >= 3 { "Heavy rotation" } else { "Top rated" })).collect()
        }
        StationId::ForgottenFavorites => {
            let cand = (0..p.songs.len()).filter(|&i| p.usable(i) && p.forgotten(i)).map(|i| (i, p.quality(i))).collect();
            let order = cap_per_artist(p, rng.weighted_order(cand), len, 3);
            spread_artists(p, order).into_iter().map(|i| p.pick(i, "Forgotten favorite")).collect()
        }
        StationId::FreshArrivals => {
            let mut v: Vec<usize> = (0..p.songs.len()).filter(|&i| p.usable(i) && p.fresh(i)).collect();
            v.sort_by_key(|&i| std::cmp::Reverse(p.songs[i].track.added));
            let order = cap_per_artist(p, v, len, 4);
            spread_artists(p, order)
                .into_iter()
                .map(|i| {
                    let days = (p.now - p.songs[i].track.added) / DAY;
                    let when = match days {
                        0 => "today".to_string(),
                        1 => "yesterday".to_string(),
                        d if d < 14 => format!("{d} days ago"),
                        d => format!("{} weeks ago", d / 7),
                    };
                    p.pick(i, &format!("Added {when}"))
                })
                .collect()
        }
    };
    Station { id, name: id.name().into(), blurb: id.blurb().into(), picks }
}

// ---------------------------------------------------------------- shows

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    /// One of the listener's own lanes.
    Lane,
    Heavy,
    /// Heavy rotation before there are enough plays: your top-rated songs.
    TopRated,
    DeepCuts,
    Forgotten,
    Because,
    Rediscover,
    Fresh,
    AlbumRun,
    Year,
    Decade,
    Genre,
    /// Story: one guest artist on every track.
    Featured,
    /// Story: two artists who worked together, and one from each.
    Collab,
    /// Story: one artist across the years, in order.
    Arc,
    /// Story: one sound from one moment, by different artists.
    Scene,
    /// Story: one song title in different hands.
    SameSong,
    /// News: a favorite artist has an album coming out soon.
    NewAlbum,
    /// News: an artist's album just came out.
    JustOut,
    /// News: an artist is in the music news this week.
    InTheNews,
    /// Mood: bright and lively.
    FeelGood,
    /// Mood: warm and calm.
    Calm,
    /// Mood: sad and slow.
    Feelings,
    /// Mood: dark and driving.
    DarkIntense,
    /// Mood: from the heaviest-sounding song to the most hopeful.
    Hopeful,
    /// The listener's star sign: songs in the sign's mood.
    SignMood,
    /// The listener's star sign: artists born under it.
    SignBorn,
    /// Event: an artist's birthday this week.
    BornToday,
    /// Event: an artist died on this day, years ago.
    Remembering,
    /// Event: an album turns 10, 20, 25, 30... this year.
    Anniversary,
    /// Story: an artist, then one they named as an influence (or the reverse).
    Roots,
    /// Story: a band, then a member on their own.
    FamilyTree,
}

impl Kind {
    fn id(self) -> &'static str {
        match self {
            Kind::Heavy => "heavy_rotation",
            Kind::TopRated => "top_rated",
            Kind::DeepCuts => "deep_cuts",
            Kind::Forgotten => "forgotten_favorites",
            Kind::Because => "because",
            Kind::Rediscover => "rediscover",
            Kind::Fresh => "fresh",
            Kind::AlbumRun => "album_run",
            Kind::Year => "year",
            Kind::Decade => "decade",
            Kind::Genre => "genre",
            Kind::Featured => "story_featured",
            Kind::Collab => "story_collab",
            Kind::Arc => "story_arc",
            Kind::Scene => "story_scene",
            Kind::SameSong => "story_same_song",
            Kind::NewAlbum => "news_new_album",
            Kind::JustOut => "news_just_out",
            Kind::InTheNews => "news_headline",
            Kind::FeelGood => "mood_feel_good",
            Kind::Calm => "mood_calm",
            Kind::Feelings => "mood_feelings",
            Kind::DarkIntense => "mood_dark",
            Kind::Hopeful => "mood_hopeful",
            Kind::SignMood => "sign_mood",
            Kind::SignBorn => "sign_born",
            Kind::Lane => "lane",
            Kind::BornToday => "event_born",
            Kind::Remembering => "event_remembering",
            Kind::Anniversary => "event_anniversary",
            Kind::Roots => "story_roots",
            Kind::FamilyTree => "story_family",
        }
    }
}

/// Familiar, then something to rediscover, then a wildcard; repeat.
const SLOTS: [&[(Kind, f64)]; 3] = [
    &[(Kind::Lane, 3.0), (Kind::Heavy, 1.0), (Kind::DeepCuts, 1.5), (Kind::Forgotten, 1.5), (Kind::Because, 1.2), (Kind::FeelGood, 0.7), (Kind::Calm, 0.7)],
    &[(Kind::Lane, 1.5), (Kind::Rediscover, 1.5), (Kind::Fresh, 1.0), (Kind::AlbumRun, 1.0), (Kind::Feelings, 0.8), (Kind::DarkIntense, 0.8)],
    &[
        (Kind::Year, 1.0),
        (Kind::Decade, 0.8),
        (Kind::Genre, 0.8),
        (Kind::Featured, 1.0),
        (Kind::Collab, 1.0),
        (Kind::Arc, 1.0),
        (Kind::Scene, 0.8),
        (Kind::SameSong, 0.6),
        (Kind::Hopeful, 0.8),
        (Kind::SignMood, 0.6),
        (Kind::SignBorn, 0.6),
        (Kind::Roots, 1.0),
        (Kind::FamilyTree, 1.0),
        (Kind::Anniversary, 0.8),
        // Only this week; the first one opens the show.
        (Kind::BornToday, 1.5),
        (Kind::Remembering, 1.5),
    ],
];

/// What the analysis heard in a song (the player's `analyze::Features`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub loudness_db: f32,
    pub dynamics_db: f32,
    pub tempo: f32,
    pub beat_strength: f32,
    pub onset_rate: f32,
    pub brightness: f32,
    pub mode: f32,
    /// The key's tonic, 0 = C.
    pub key: u8,
    pub build_db: f32,
    /// What the listening model heard, once it has been here.
    #[serde(deserialize_with = "crate::dj_feel::read", skip_serializing_if = "Option::is_none")]
    pub feel: Option<crate::dj_feel::Feel>,
}

/// Where songs sit on a mood map, compared with the rest of the library:
/// (valence, arousal), each 0-1. Valence leans on major vs minor, with a
/// little from brightness and tempo; arousal on loudness, how bright and how
/// squashed it sounds (distorted guitars are both), tempo and how busy it is.
/// The song's styles lean on both: a slow metal song measures as calm, but
/// isn't. `None` for songs not analysed, or when too few are.
fn mood_map(p: &Profile, sounds: &HashMap<String, Sound>, styles: &[crate::dj_style::Styles]) -> Vec<Option<(f64, f64)>> {
    let got: Vec<(usize, Sound)> = p.songs.iter().enumerate().filter_map(|(i, s)| sounds.get(&s.track.rel.to_lowercase()).filter(|x| x.loudness_db != 0.0).map(|x| (i, *x))).collect();
    let mut out = vec![None; p.songs.len()];
    if got.len() < 30 {
        return out;
    }
    let z = |f: &dyn Fn(&Sound) -> f32| -> Vec<f64> {
        let v: Vec<f64> = got.iter().map(|(_, s)| f(s) as f64).collect();
        let m = v.iter().sum::<f64>() / v.len() as f64;
        let sd = (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt().max(1e-9);
        v.iter().map(|x| (x - m) / sd).collect()
    };
    let zd = z(&|s| s.dynamics_db);
    let (zl, zo, zt, zb, zm) = (z(&|s| s.loudness_db), z(&|s| s.onset_rate), z(&|s| if s.beat_strength > 0.15 { s.tempo } else { 100.0 }), z(&|s| s.brightness), z(&|s| s.mode));
    let pct = |raw: Vec<f64>| -> Vec<f64> {
        let mut order: Vec<usize> = (0..raw.len()).collect();
        order.sort_by(|&a, &b| raw[a].partial_cmp(&raw[b]).unwrap_or(std::cmp::Ordering::Equal));
        let mut r = vec![0.0; raw.len()];
        for (rank, &k) in order.iter().enumerate() {
            r[k] = rank as f64 / (raw.len() - 1) as f64;
        }
        r
    };
    let n = got.len();
    let lean: Vec<(f64, f64)> = got.iter().map(|(i, _)| crate::dj_style::lean(styles[*i])).collect();
    let val = pct((0..n).map(|k| 0.6 * zm[k] + 0.2 * zb[k] + 0.2 * zt[k] + lean[k].0).collect());
    let aro = pct((0..n).map(|k| 0.3 * zl[k] + 0.12 * zo[k] + 0.13 * zt[k] + 0.25 * zb[k] - 0.2 * zd[k] + lean[k].1).collect());
    for (k, (i, _)) in got.iter().enumerate() {
        out[*i] = Some((val[k], aro[k]));
    }
    out
}

/// Is it the sign's season (Scorpio: October 23 to November 21)?
fn sign_season(sign: Sign, now: i64) -> bool {
    let (_, m, d) = civil(now.div_euclid(DAY));
    sign.contains((m, d))
}

/// The words a sign set's lines use.
fn sign_vars(sign: Option<Sign>, now: i64) -> Vec<(&'static str, String)> {
    let Some(s) = sign else { return Vec::new() };
    let season = if sign_season(s, now) { format!("It's {} season", s.name()) } else { format!("For the {} in you", s.name()) };
    vec![("sign", s.name().to_string()), ("season", season), ("sign_words", s.mood().words.to_string()), ("sign_words_cap", cap(s.mood().words)), ("sign_loves", s.mood().loves.to_string()), ("sign_dates", s.dates())]
}

pub struct ShowOptions {
    /// Stop adding sets once the show is this long.
    pub minutes: u32,
    pub seed: u64,
    /// Shows played before, so this one is fresh.
    pub history: History,
    /// New albums and headlines about your artists, as last fetched.
    pub news: crate::dj_news::NewsCache,
    /// What the analysis heard in each song (lowercase rel), for mood sets.
    pub sounds: HashMap<String, Sound>,
    /// For the iPod: each sync replaces the iPod's shows, so the first show
    /// of every sync gets the daily sign set, apart from the app's.
    pub ipod: bool,
    /// The listener's star sign, for a daily sign set (none = no sign sets).
    pub sign: Option<Sign>,
}

pub(crate) struct Builder<'p, 'a> {
    p: &'p Profile<'a>,
    rng: Rng,
    pub(crate) used: HashSet<usize>,
    /// Artists of the last few songs, to keep them from coming back too soon.
    recent_artists: Vec<String>,
    /// Themes already used ("year:1997"), so none repeats in a show.
    themes: HashSet<String>,
    memory: Memory,
    news: &'p crate::dj_news::NewsCache,
    pub(crate) mood: Vec<Option<(f64, f64)>>,
    pub(crate) styles: Vec<crate::dj_style::Styles>,
    pub(crate) heard: Heard,
    /// Lower for demos, remixes, live takes and Christmas songs out of season.
    proper: Vec<f64>,
    /// Named in one of the listener's lanes, so never one to go easy on.
    lane_artists: HashSet<String>,
    sounds: &'p HashMap<String, Sound>,
    sign: Option<Sign>,
}

pub(crate) const WORDS: [&str; 7] = ["zero", "one", "two", "three", "four", "five", "six"];

fn rediscover_lead(a: &ArtistInfo) -> String {
    match a.plays {
        0 => format!("Rediscover · You've never played {}", a.name),
        1 => format!("Rediscover · {} played once in all", a.name),
        n => format!("Rediscover · {} played {n} times in all", a.name),
    }
}

/// Fill `{name}` slots. A number word at the start of a sentence is capitalized,
/// and a title ending in "." doesn't get a second one.
pub(crate) fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else { break };
        out.push_str(&rest[..open]);
        let key = &rest[open + 1..open + close];
        let v = vars.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| *v);
        let sentence_start = out.trim_end().is_empty() || out.trim_end().ends_with(['.', '?', '!']);
        out.push_str(&if sentence_start && key == "n" { cap(v) } else { v.to_string() });
        rest = &rest[open + close + 1..];
        if rest.starts_with('.') && out.ends_with(['.', '!', '?']) {
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

impl<'p, 'a> Builder<'p, 'a> {
    pub(crate) fn new(p: &'p Profile<'a>, opts: &'p ShowOptions) -> Self {
        let styles = crate::dj_style::of_songs(p);
        Builder {
            p,
            rng: Rng::new(opts.seed),
            used: HashSet::new(),
            recent_artists: Vec::new(),
            themes: HashSet::new(),
            memory: Memory::new(&opts.history, p),
            news: &opts.news,
            mood: mood_map(p, &opts.sounds, &styles),
            styles,
            lane_artists: p.taste.lanes.iter().flat_map(|l| &l.artists).map(|a| fold(a)).collect(),
            proper: {
                // After Christmas Day, its songs rest until next year.
                let (_, month, day) = civil(p.now.div_euclid(DAY));
                p.songs.iter().map(|s| crate::dj_ask::version(s.track, month == 12 && day < 26, false)).collect()
            },
            heard: Heard::new(p.songs.iter().map(|s| opts.sounds.get(&s.track.rel.to_lowercase()).and_then(|x| x.feel)).collect()),
            sounds: &opts.sounds,
            sign: opts.sign,
        }
    }

    /// Put a set's songs in an order that flows: each next to one close in
    /// energy, tempo and key, carrying on from `last`. `toward` (energy,
    /// brightness) sorts them along a journey instead. Songs not listened
    /// to keep their order.
    pub(crate) fn flow(&self, last: Option<usize>, mut v: Vec<usize>, toward: Option<(f64, f64)>) -> Vec<usize> {
        if v.iter().any(|&i| self.mood[i].is_none()) {
            return spread_artists(self.p, v);
        }
        if let Some((e, b)) = toward {
            let along = |i: &usize| self.mood[*i].map_or(0.0, |(v, a)| a * e + v * b);
            v.sort_by(|x, y| along(x).total_cmp(&along(y)));
            return v;
        }
        let of = |i: usize| (self.sounds.get(&self.p.songs[i].track.rel.to_lowercase()), self.mood[i]);
        let mut out: Vec<usize> = Vec::with_capacity(v.len());
        while !v.is_empty() {
            let prev = out.last().copied().or(last);
            let at = prev.map_or(0, |a| {
                let cost = |i: usize| crate::dj_ask::jump(of(a), of(i)) + self.heard.alike(a, i).map_or(0.0, |x| 1.0 - x) + if self.p.artist_of(a) == self.p.artist_of(i) { 5.0 } else { 0.0 };
                (0..v.len()).min_by(|&x, &y| cost(v[x]).total_cmp(&cost(v[y]))).unwrap_or(0)
            });
            out.push(v.remove(at));
        }
        out
    }

    /// The library's key for an artist named elsewhere ("The Cure" or "Cure").
    fn lib_key(&self, name: &str) -> Option<String> {
        let f = fold(name.trim());
        let alt = f.strip_prefix("the ").map(str::to_string).unwrap_or_else(|| format!("the {f}"));
        [f, alt].into_iter().find(|k| self.p.artists.contains_key(k))
    }

    /// Usable for a show right now: not used yet, not played in the last
    /// two days, and its artist hasn't been on in the last few songs.
    /// Also resting if a recent show played it.
    fn open(&self, i: usize, artist_ok: bool) -> bool {
        self.p.usable(i) && !self.used.contains(&i) && !self.p.played_within(i, 2) && !self.resting(i) && (artist_ok || !self.recent_artists.contains(&self.p.artist_of(i)))
    }

    /// Played by a show too recently to come back yet.
    pub(crate) fn resting(&self, i: usize) -> bool {
        let s = &self.p.songs[i];
        self.memory.song_at.get(&s.track.rel.to_lowercase()).is_some_and(|&t| self.p.now - t < song_rest_days(s) * DAY)
    }

    /// Used in this show, or too recently in an earlier one.
    fn theme_taken(&self, theme: &str) -> bool {
        self.themes.contains(theme) || self.memory.theme_at.get(theme).is_some_and(|&t| self.p.now - t < theme_rest_days(theme) * DAY)
    }

    /// Artists heard in the last few days come up less.
    /// So do songs of a kind the listener wants less of, unless they've said
    /// they love that one.
    pub(crate) fn lately(&self, i: usize, w: f64) -> f64 {
        let s = &self.p.songs[i];
        let less = s.rating < 4 && !s.liked && !self.lane_artists.contains(&self.p.artist_of(i)) && self.p.taste.avoid.iter().any(|a| self.heard.place(&format!("avoid/{a}"), i).is_some_and(|x| x > 0.97));
        let w = if less { w * 0.08 } else { w };
        if self.memory.artists_lately.contains(&self.p.artist_of(i)) {
            w * 0.35
        } else {
            w
        }
    }

    /// Pick `n` songs from `cand`, weighted, by different artists.
    fn varied(&mut self, cand: Vec<(usize, f64)>, n: usize) -> Option<Vec<usize>> {
        let cand: Vec<(usize, f64)> = cand.into_iter().filter(|(i, _)| self.open(*i, false) && !self.heard.not_music(*i)).map(|(i, w)| (i, self.lately(i, w) * self.proper[i])).collect();
        let order = self.rng.weighted_order(cand);
        let v = cap_per_artist(self.p, order, n, 1);
        (v.len() == n).then_some(v)
    }

    /// Like `varied`, for songs that have a year or a rating in common but
    /// not a sound: the draw picks the first one, and the others are the ones
    /// from the draw that sound most like they belong with it.
    fn matching(&mut self, cand: Vec<(usize, f64)>, n: usize) -> Option<Vec<usize>> {
        if !self.heard.ready() {
            return self.varied(cand, n);
        }
        let artists = cand.iter().filter(|(i, _)| self.open(*i, false)).map(|(i, _)| self.p.artist_of(*i)).collect::<HashSet<_>>().len();
        let many = (n * 12).min(artists);
        let mut draw = (n..=many).rev().find_map(|k| self.varied(cand.clone(), k))?;
        let mut v = vec![draw.remove(0)];
        while v.len() < n {
            let fit = |i: usize| v.iter().map(|&j| self.heard.alike(i, j).unwrap_or(-0.2)).sum::<f64>();
            let best = (0..draw.len()).max_by(|&a, &b| fit(draw[a]).total_cmp(&fit(draw[b])))?;
            v.push(draw.remove(best));
        }
        Some(v)
    }

    /// The best songs for a description, by how much you like them: those in
    /// the library's top `part` for it, or a smaller part of a big library:
    /// a few hundred songs are plenty to choose from.
    fn fitting(&self, feel: &str, part: f64) -> Vec<(usize, f64)> {
        let part = part * self.heard.narrower();
        (0..self.p.songs.len())
            .filter_map(|i| {
                let off = (1.0 - self.heard.place(feel, i)?) / part;
                (off < 1.0).then(|| (i, self.p.quality(i).powf(0.7) * (-(1.6 * off).powi(2)).exp()))
            })
            .collect()
    }

    /// The side of the sign that's been waiting longest, give or take.
    fn next_side(&mut self, sign: Sign) -> crate::dj_sides::Side {
        let mut v: Vec<(i64, crate::dj_sides::Side)> = crate::dj_sides::sides(sign).iter().filter(|s| !self.themes.contains(&side_theme(sign, s))).map(|s| (self.memory.theme_at.get(&side_theme(sign, s)).copied().unwrap_or(0), *s)).collect();
        if v.is_empty() {
            v = crate::dj_sides::sides(sign).iter().map(|s| (0, *s)).collect();
        }
        // The ones never heard come first, then the oldest half.
        v.sort_by_key(|(t, _)| *t);
        let never = v.iter().filter(|(t, _)| *t == 0).count();
        let k = if never > 0 { never } else { v.len().div_ceil(2) };
        v[self.rng.below(k)].1
    }

    fn set_len(&mut self) -> usize {
        3 + usize::from(self.rng.below(3) == 0)
    }

    /// One side of the listener's sign.
    fn side_set(&mut self, n: usize) -> Option<(crate::dj_sides::Side, Vec<usize>)> {
        let sign = self.sign?;
        for _ in 0..3 {
            let side = self.next_side(sign);
            let cand = self.fitting(&side.feel(sign), 0.06);
            if let Some(v) = self.varied(cand, n) {
                return Some((side, self.flow(None, v, None)));
            }
            self.themes.insert(side_theme(sign, &side));
        }
        None
    }

    fn build(&mut self, mut kind: Kind) -> Option<DjSet> {
        let p = self.p;
        let n = self.set_len();
        #[allow(clippy::type_complexity)]
        let (theme, title, picks, lead, vars): (String, String, Vec<usize>, String, Vec<(&str, String)>) = match kind {
            Kind::Heavy | Kind::TopRated => {
                let mut top: Vec<usize> = (0..p.songs.len()).filter(|&i| p.heat(i) > 0.0 && self.open(i, false)).collect();
                top.sort_by(|a, b| p.heat(*b).partial_cmp(&p.heat(*a)).unwrap_or(std::cmp::Ordering::Equal));
                top.truncate(150);
                let cand = top.into_iter().map(|i| (i, p.heat(i))).collect();
                let v = self.matching(cand, n)?;
                // Until there's play history, these are your top-rated songs.
                if v.iter().filter(|&&i| p.songs[i].plays >= 3).count() * 2 < v.len() {
                    kind = Kind::TopRated;
                    ("heavy".into(), "Five-star favorites".into(), v, "Top rated".into(), vec![])
                } else {
                    ("heavy".into(), "Heavy rotation".into(), v, "Heavy rotation".into(), vec![])
                }
            }
            Kind::DeepCuts => {
                let favs: Vec<(String, f64)> = p
                    .favorites
                    .iter()
                    .filter(|k| !self.theme_taken(&format!("artist:{k}")) && !self.recent_artists.contains(k))
                    .map(|k| (k.clone(), 1.0 / (p.artists[k].rank as f64).sqrt()))
                    .collect();
                let mut found = None;
                for key in self.rng.weighted_order(favs) {
                    let cand: Vec<(usize, f64)> = p.deep_cuts_of(&key).into_iter().filter(|&i| self.open(i, true)).map(|i| (i, p.quality(i) * self.proper[i])).collect();
                    if cand.len() >= 3 {
                        let v: Vec<usize> = self.rng.weighted_order(cand).into_iter().take(n.min(4)).collect();
                        found = Some((key, v));
                        break;
                    }
                }
                let (key, v) = found?;
                let name = p.display_artist(&key);
                let lead = format!("Deep cut · {}", p.rank_lead(&key));
                (format!("artist:{key}"), format!("Deep cuts: {name}"), v, lead, vec![("artist", name)])
            }
            Kind::Forgotten => {
                let cand = (0..p.songs.len()).filter(|&i| p.forgotten(i)).map(|i| (i, p.quality(i))).collect();
                let v = self.matching(cand, n)?;
                let oldest = v.iter().filter_map(|&i| p.songs[i].last_played).max()?;
                ("forgotten".into(), "Forgotten favorites".into(), v, "Forgotten favorite".into(), vec![("since", month_year(oldest))])
            }
            Kind::Because => {
                // The artist you've played most recently (known dates only).
                let mut recent: Vec<usize> = (0..p.songs.len()).filter(|&i| p.played_within(i, 14)).collect();
                recent.sort_by_key(|&i| std::cmp::Reverse(p.songs[i].last_played));
                let seed = recent.into_iter().find(|&i| !self.theme_taken(&format!("because:{}", p.artist_of(i))))?;
                let seed_artist = p.artist_of(seed);
                let genre = fold(&p.songs[seed].track.genre);
                let year = p.songs[seed].track.year;
                if genre.is_empty() {
                    return None;
                }
                let cand = (0..p.songs.len())
                    .filter(|&i| p.artist_of(i) != seed_artist && fold(&p.songs[i].track.genre) == genre)
                    .filter(|&i| match (year, p.songs[i].track.year) {
                        (Some(a), Some(b)) => a.abs_diff(b) <= 6,
                        _ => true,
                    })
                    .map(|i| (i, p.quality(i)))
                    .collect();
                let v = self.matching(cand, n)?;
                let name = p.display_artist(&seed_artist);
                (format!("because:{seed_artist}"), format!("Because you played {name}"), v, format!("Like {name}"), vec![("artist", name)])
            }
            Kind::Rediscover => {
                let pool: Vec<String> = p.seldom.iter().filter(|k| !self.theme_taken(&format!("artist:{k}")) && !self.recent_artists.contains(k)).cloned().collect();
                // Artists you've starred or liked songs by come up more often.
                let weighted: Vec<(String, f64)> = pool
                    .into_iter()
                    .map(|k| {
                        let loved = p.artists[&k].songs.iter().filter(|&&i| p.songs[i].rating >= 4 || p.songs[i].liked).count();
                        (k, 1.0 + 3.0 * loved.min(5) as f64)
                    })
                    .collect();
                let key = self.rng.weighted_order(weighted).into_iter().next()?;
                let mut best: Vec<usize> = p.artists[&key].songs.iter().copied().filter(|&i| self.open(i, true)).collect();
                if best.len() < 2 {
                    return None;
                }
                best.sort_by(|a, b| p.quality(*b).partial_cmp(&p.quality(*a)).unwrap_or(std::cmp::Ordering::Equal));
                best.truncate(5);
                let k = if best.len() >= 3 { 3 } else { 2 };
                let cand = best.into_iter().map(|i| (i, p.quality(i))).collect();
                let v: Vec<usize> = self.rng.weighted_order(cand).into_iter().take(k).collect();
                let a = &p.artists[&key];
                let lead = rediscover_lead(a);
                let played = match a.plays {
                    0 => format!("You've never played {}", a.name),
                    1 => format!("You've played {} just once", a.name),
                    n => format!("You've played {} only {n} times", a.name),
                };
                (format!("artist:{key}"), format!("Rediscover {}", a.name), v, lead, vec![("artist", a.name.clone()), ("played", played), ("artist_plays", a.plays.to_string())])
            }
            Kind::Fresh => {
                let cand = (0..p.songs.len()).filter(|&i| p.fresh(i)).map(|i| (i, 1.0)).collect();
                let v = self.matching(cand, n)?;
                ("fresh".into(), "Fresh in the library".into(), v, "New to your library".into(), vec![])
            }
            Kind::AlbumRun => {
                // An album by an artist you like, three tracks in a row.
                let mut albums: HashMap<(String, String), Vec<usize>> = HashMap::new();
                for (i, s) in p.songs.iter().enumerate() {
                    let t = s.track;
                    if t.album.trim().is_empty() || t.track.is_none() {
                        continue;
                    }
                    let k = if t.album_artist.trim().is_empty() { artist_key(t) } else { fold(&t.album_artist) };
                    albums.entry((k, fold(&t.album))).or_default().push(i);
                }
                let mut cand: Vec<((String, String), f64)> = Vec::new();
                for (k, v) in &albums {
                    if v.len() < 6 || self.theme_taken(&format!("album:{}:{}", k.0, k.1)) || self.recent_artists.contains(&p.artist_of(v[0])) {
                        continue;
                    }
                    let w: f64 = v.iter().map(|&i| p.quality(i)).sum::<f64>() / v.len() as f64;
                    let recently = v.iter().any(|&i| p.played_within(i, 30));
                    if !recently {
                        cand.push((k.clone(), w));
                    }
                }
                cand.sort_by(|a, b| a.0.cmp(&b.0));
                let mut found = None;
                for k in self.rng.weighted_order(cand).into_iter().take(20) {
                    let mut v = albums[&k].clone();
                    v.sort_by_key(|&i| (p.songs[i].track.disc.unwrap_or(1), p.songs[i].track.track.unwrap_or(0)));
                    let runs: Vec<usize> = (0..v.len().saturating_sub(2)).filter(|&s| v[s..s + 3].iter().all(|&i| self.open(i, true))).collect();
                    if let Some(&s) = self.rng.pick(&runs) {
                        found = Some((k, v[s..s + 3].to_vec()));
                        break;
                    }
                }
                let (k, v) = found?;
                let album = p.songs[v[0]].track.album.clone();
                let artist = p.display_artist(&p.artist_of(v[0]));
                (format!("album:{}:{}", k.0, k.1), format!("Three in a row from {album}"), v, format!("From {album}"), vec![("album", album), ("artist", artist)])
            }
            Kind::Year | Kind::Decade => {
                let bucket = |y: u32| if kind == Kind::Year { y } else { y / 10 * 10 };
                let mut groups: HashMap<u32, Vec<usize>> = HashMap::new();
                for (i, s) in p.songs.iter().enumerate() {
                    if let Some(y) = s.track.year.filter(|y| (1900..=2100).contains(y)) {
                        if self.open(i, false) {
                            groups.entry(bucket(y)).or_default().push(i);
                        }
                    }
                }
                let prefix = if kind == Kind::Year { "year" } else { "decade" };
                let cand: Vec<(u32, f64)> = groups
                    .iter()
                    .filter(|(y, v)| v.len() >= 6 && !self.theme_taken(&format!("{prefix}:{y}")))
                    .map(|(y, v)| (*y, v.iter().map(|&i| p.quality(i)).sum::<f64>().sqrt()))
                    .collect();
                let cand = sorted(cand);
                let mut found = None;
                for y in self.rng.weighted_order(cand).into_iter().take(10) {
                    let c = groups[&y].iter().map(|&i| (i, p.quality(i))).collect();
                    if let Some(v) = self.matching(c, n) {
                        found = Some((y, v));
                        break;
                    }
                }
                let (y, mut v) = found?;
                v.sort_by_key(|&i| p.songs[i].track.year);
                if kind == Kind::Year {
                    (format!("year:{y}"), format!("{} from {y}", cap(WORDS[v.len()])), v, format!("From {y}"), vec![("year", y.to_string())])
                } else {
                    let d = format!("'{:02}s", y % 100);
                    (format!("decade:{y}"), format!("A trip to the {d}"), v, format!("The {d}"), vec![("decade", d)])
                }
            }
            Kind::Genre => {
                let mut groups: HashMap<String, (String, Vec<usize>)> = HashMap::new();
                for (i, s) in p.songs.iter().enumerate() {
                    let g = s.track.genre.trim();
                    let k = fold(g);
                    if k.is_empty() || ["other", "unknown", "misc", "genre"].contains(&k.as_str()) || !self.open(i, false) {
                        continue;
                    }
                    groups.entry(k).or_insert_with(|| (g.to_string(), vec![])).1.push(i);
                }
                let cand: Vec<(String, f64)> = groups
                    .iter()
                    .filter(|(k, (_, v))| v.len() >= 8 && !self.theme_taken(&format!("genre:{k}")))
                    .map(|(k, (_, v))| (k.clone(), (v.len() as f64).sqrt()))
                    .collect();
                let cand = sorted(cand);
                let mut found = None;
                for k in self.rng.weighted_order(cand).into_iter().take(10) {
                    let c = groups[&k].1.iter().map(|&i| (i, p.quality(i))).collect();
                    if let Some(v) = self.matching(c, n) {
                        found = Some((k, v));
                        break;
                    }
                }
                let (k, v) = found?;
                let name = groups[&k].0.clone();
                (format!("genre:{k}"), format!("A {name} run"), v, name.clone(), vec![("genre", name)])
            }
            Kind::Featured => {
                // One guest on songs by at least three different artists.
                let mut by_guest: HashMap<String, (String, Vec<usize>)> = HashMap::new();
                for i in 0..p.songs.len() {
                    let host = p.artist_of(i);
                    for g in guests(p.songs[i].track) {
                        let k = fold(&g);
                        if k != host && !is_various(&k) && self.open(i, true) {
                            by_guest.entry(k).or_insert_with(|| (g.clone(), vec![])).1.push(i);
                        }
                    }
                }
                let cand: Vec<(String, f64)> = by_guest
                    .iter()
                    .filter(|(k, (_, v))| !self.theme_taken(&format!("story:feat:{k}")) && v.iter().map(|&i| p.artist_of(i)).collect::<HashSet<_>>().len() >= 3)
                    .map(|(k, (_, v))| (k.clone(), (v.len() as f64).sqrt()))
                    .collect();
                let mut found = None;
                for k in self.rng.weighted_order(sorted(cand)).into_iter().take(10) {
                    let c: Vec<(usize, f64)> = by_guest[&k].1.iter().map(|&i| (i, self.lately(i, p.quality(i)))).collect();
                    let v = cap_per_artist(p, self.rng.weighted_order(c), n, 1);
                    if v.len() >= 3 {
                        found = Some((k, v));
                        break;
                    }
                }
                let (k, v) = found?;
                let guest = by_guest[&k].0.clone();
                (format!("story:feat:{k}"), format!("Featuring {guest}"), v, format!("{guest} is on it"), vec![("guest", guest)])
            }
            Kind::Collab => {
                // "A feat. B", with a song of A's own and one of B's own.
                let mut pairs: Vec<((String, String), f64)> = Vec::new();
                let mut seen = HashSet::new();
                for i in 0..p.songs.len() {
                    let a = p.artist_of(i);
                    for g in guests(p.songs[i].track) {
                        let b = fold(&g);
                        let key = (a.clone(), b.clone());
                        if b == a || !p.artists.contains_key(&b) || !p.artists.contains_key(&a) || !seen.insert(key.clone()) || self.theme_taken(&format!("story:collab:{a}|{b}")) {
                            continue;
                        }
                        if self.recent_artists.contains(&a) || self.recent_artists.contains(&b) {
                            continue;
                        }
                        let w = 1.0 + (p.artists[&a].affinity.max(0.0) + p.artists[&b].affinity.max(0.0)).sqrt();
                        pairs.push((key, w));
                    }
                }
                let mut found = None;
                for (a, b) in self.rng.weighted_order(sorted(pairs)).into_iter().take(20) {
                    let together: Vec<usize> = p.artists[&a].songs.iter().copied().filter(|&i| self.open(i, true) && guests(p.songs[i].track).iter().any(|g| fold(g) == b)).collect();
                    let solo = |k: &str, other: &str| -> Vec<(usize, f64)> {
                        p.artists[k].songs.iter().copied().filter(|&i| self.open(i, true) && !guests(p.songs[i].track).iter().any(|g| fold(g) == other)).map(|i| (i, p.quality(i))).collect()
                    };
                    let (sa, sb) = (solo(&a, &b), solo(&b, &a));
                    if together.is_empty() || sa.is_empty() || sb.is_empty() {
                        continue;
                    }
                    let both = *self.rng.pick(&together)?;
                    let first = self.rng.weighted_order(sa)[0];
                    let last = self.rng.weighted_order(sb)[0];
                    found = Some((a, b, vec![first, both, last]));
                    break;
                }
                let (a, b, v) = found?;
                let (an, bn) = (p.display_artist(&a), p.display_artist(&b));
                let song = p.songs[v[1]].track.title.clone();
                (format!("story:collab:{a}|{b}"), format!("{an} and {bn}"), v, format!("{an} and {bn}"), vec![("a", an), ("b", bn), ("song", song)])
            }
            Kind::Arc => {
                // An artist you like, from their earliest song to their latest.
                let cand: Vec<(String, f64)> = p
                    .artists
                    .iter()
                    .filter(|(k, a)| a.affinity > 0.0 && !self.recent_artists.contains(k) && !self.theme_taken(&format!("story:arc:{k}")) && !self.theme_taken(&format!("artist:{k}")))
                    .map(|(k, a)| (k.clone(), a.affinity.sqrt()))
                    .collect();
                let mut found = None;
                for k in self.rng.weighted_order(sorted(cand)).into_iter().take(30) {
                    let mut dated: Vec<(u32, usize)> = p.artists[&k].songs.iter().filter(|&&i| self.open(i, true)).filter_map(|&i| p.songs[i].track.year.filter(|y| (1900..=2100).contains(y)).map(|y| (y, i))).collect();
                    dated.sort();
                    let (Some(&(y0, _)), Some(&(y1, _))) = (dated.first(), dated.last()) else { continue };
                    if y1 - y0 < 10 {
                        continue;
                    }
                    // The best song from the first and last years, and one or
                    // two from the years between.
                    let best = |ys: &dyn Fn(u32) -> bool, rng: &mut Rng| -> Option<usize> {
                        let c: Vec<(usize, f64)> = dated.iter().filter(|(y, _)| ys(*y)).map(|&(_, i)| (i, p.quality(i))).collect();
                        rng.weighted_order(c).into_iter().next()
                    };
                    let first = best(&|y| y == y0, &mut self.rng);
                    let last = best(&|y| y == y1, &mut self.rng);
                    let mid_n = n.saturating_sub(2).clamp(1, 2);
                    let span = (y1 - y0) as f64;
                    let mut mids = Vec::new();
                    for m in 0..mid_n {
                        let centre = y0 as f64 + span * (m + 1) as f64 / (mid_n + 1) as f64;
                        let lo = centre - span / (2.0 * (mid_n + 1) as f64);
                        let hi = centre + span / (2.0 * (mid_n + 1) as f64);
                        if let Some(i) = best(&|y| y > y0 && y < y1 && (y as f64) >= lo && (y as f64) <= hi, &mut self.rng) {
                            mids.push(i);
                        }
                    }
                    if let (Some(f), Some(l), false) = (first, last, mids.is_empty()) {
                        let mut v = vec![f];
                        v.extend(mids);
                        v.push(l);
                        v.sort_by_key(|&i| p.songs[i].track.year);
                        found = Some((k, v, y0, y1));
                        break;
                    }
                }
                let (k, v, y0, y1) = found?;
                let name = p.display_artist(&k);
                (format!("story:arc:{k}"), format!("{name}, {y0} to {y1}"), v, format!("{name} over the years"), vec![("artist", name), ("from", y0.to_string()), ("to", y1.to_string()), ("span", (y1 - y0).to_string())])
            }
            Kind::Scene => {
                // One genre within three years, by different artists.
                let mut groups: HashMap<(String, u32), (String, Vec<usize>)> = HashMap::new();
                for (i, s) in p.songs.iter().enumerate() {
                    let t = s.track;
                    let k = fold(t.genre.trim());
                    let Some(y) = t.year.filter(|y| (1900..=2100).contains(y)) else { continue };
                    if k.is_empty() || ["other", "unknown", "misc", "genre"].contains(&k.as_str()) || !self.open(i, false) {
                        continue;
                    }
                    // Three-year windows starting on a year divisible by 3.
                    groups.entry((k, y / 3 * 3)).or_insert_with(|| (t.genre.trim().to_string(), vec![])).1.push(i);
                }
                let cand: Vec<((String, u32), f64)> = groups
                    .iter()
                    .filter(|(k, (_, v))| !self.theme_taken(&format!("story:scene:{}:{}", k.0, k.1)) && v.iter().map(|&i| p.artist_of(i)).collect::<HashSet<_>>().len() >= 4)
                    .map(|(k, (_, v))| (k.clone(), (v.len() as f64).sqrt()))
                    .collect();
                let mut found = None;
                for k in self.rng.weighted_order(sorted(cand)).into_iter().take(10) {
                    let c = groups[&k].1.iter().map(|&i| (i, p.quality(i))).collect();
                    if let Some(v) = self.matching(c, n) {
                        found = Some((k, v));
                        break;
                    }
                }
                let ((k, y), mut v) = found?;
                v.sort_by_key(|&i| p.songs[i].track.year);
                let genre = groups[&(k.clone(), y)].0.clone();
                (format!("story:scene:{k}:{y}"), format!("{genre}, {y} to {}", y + 2), v, format!("{genre} around {}", y + 1), vec![("genre", genre), ("from", y.to_string()), ("to", (y + 2).to_string()), ("year", (y + 1).to_string())])
            }
            Kind::NewAlbum | Kind::JustOut => {
                // Coming out in the next month, or out in the last two weeks.
                let today = p.now.div_euclid(DAY);
                let range = if kind == Kind::NewAlbum { 0..=30 } else { -14..=-1 };
                let mut cand: Vec<(usize, f64)> = Vec::new();
                for (k, r) in self.news.releases.iter().enumerate() {
                    let Some(a) = p.artists.get(&r.artist_key) else { continue };
                    if !range.contains(&(r.day - today)) || self.recent_artists.contains(&r.artist_key) || self.theme_taken(&format!("news:album:{}:{}", r.artist_key, fold(&r.title))) {
                        continue;
                    }
                    // Sooner and better-loved comes first.
                    cand.push((k, (1.0 + a.affinity.max(0.0)) / (1.0 + (r.day - today).abs() as f64 / 7.0)));
                }
                let mut found = None;
                for k in self.rng.weighted_order(cand).into_iter().take(5) {
                    let r = &self.news.releases[k];
                    let songs: Vec<usize> = p.artists[&r.artist_key].songs.iter().copied().filter(|&i| self.open(i, true)).collect();
                    // Just out and already in the library: play from it.
                    let from_it: Vec<usize> = songs.iter().copied().filter(|&i| fold(&p.songs[i].track.album) == fold(&r.title)).collect();
                    let pool = if kind == Kind::JustOut && from_it.len() >= 2 { from_it.clone() } else { songs.into_iter().filter(|i| !from_it.contains(i)).collect() };
                    if pool.len() < 2 {
                        continue;
                    }
                    let c = pool.iter().map(|&i| (i, p.quality(i))).collect();
                    let v: Vec<usize> = self.rng.weighted_order(c).into_iter().take(n).collect();
                    found = Some((r.clone(), v, kind == Kind::JustOut && from_it.len() >= 2));
                    break;
                }
                let (r, v, from_new) = found?;
                let what = if r.kind.eq_ignore_ascii_case("ep") { "EP" } else { "album" };
                let when = crate::dj_news::when(r.day, today);
                let theme = format!("news:album:{}:{}", r.artist_key, fold(&r.title));
                if kind == Kind::NewAlbum {
                    let title = format!("Warming up for {}", r.title);
                    (theme, title, v, format!("New {what} {when}"), vec![("artist", r.artist.clone()), ("album", r.title.clone()), ("what", what.into()), ("when", when)])
                } else {
                    let source = if from_new { format!("Here are {} from it", WORDS[v.len()]) } else { format!("Here are {} of their best while you get your hands on it", WORDS[v.len()]) };
                    let had = if from_new { format!("The listener already has {} in their library; these songs are from it.", r.title) } else { format!("The listener doesn't have {} in their library yet; these are other {} songs.", r.title, r.artist) };
                    (theme, format!("{} is out", r.title), v, format!("New {what}, out {when}"), vec![("artist", r.artist.clone()), ("album", r.title.clone()), ("what", what.into()), ("when", when), ("source", source), ("had", had)])
                }
            }
            Kind::InTheNews => {
                // A headline from the last week about an artist you have.
                let mut cand: Vec<((String, usize), f64)> = Vec::new();
                for (h, head) in self.news.headlines.iter().enumerate() {
                    if p.now - head.at > 7 * DAY || head.at > p.now + DAY {
                        continue;
                    }
                    for k in &head.artists {
                        let Some(a) = p.artists.get(k) else { continue };
                        if self.recent_artists.contains(k) || self.theme_taken(&format!("news:head:{k}")) {
                            continue;
                        }
                        cand.push(((k.clone(), h), 1.0 + a.affinity.max(0.0).sqrt()));
                    }
                }
                let mut found = None;
                for (k, h) in self.rng.weighted_order(sorted(cand)).into_iter().take(5) {
                    let c: Vec<(usize, f64)> = p.artists[&k].songs.iter().copied().filter(|&i| self.open(i, true)).map(|i| (i, p.quality(i))).collect();
                    if c.len() >= 3 {
                        let v: Vec<usize> = self.rng.weighted_order(c).into_iter().take(n).collect();
                        found = Some((k, h, v));
                        break;
                    }
                }
                let (k, h, v) = found?;
                let head = &self.news.headlines[h];
                let name = p.display_artist(&k);
                (format!("news:head:{k}"), format!("{name}, in the news"), v, format!("In the news · {}", head.source), vec![("artist", name), ("headline", head.title.trim_end_matches(['.', '!', '?']).to_string()), ("source", head.source.clone()), ("summary", if head.summary.is_empty() { String::new() } else { format!(" The story: {}", head.summary) })])
            }
            Kind::Lane => {
                // The lane that's been waiting longest.
                let mut lanes: Vec<(i64, usize)> = p.taste.lanes.iter().enumerate().map(|(k, l)| (self.memory.theme_at.get(&lane_theme(l)).copied().unwrap_or(0), k)).filter(|(_, k)| !self.theme_taken(&lane_theme(&p.taste.lanes[*k]))).collect();
                lanes.sort_unstable();
                let half = lanes.len().div_ceil(2);
                let (_, k) = *self.rng.pick(&lanes[..half])?;
                let lane = &p.taste.lanes[k];
                let keys: Vec<String> = lane.artists.iter().filter_map(|a| self.lib_key(a)).collect();
                let groups: Vec<Vec<usize>> = keys.iter().map(|k| p.artists[k].songs.clone()).collect();
                let near = self.heard.near(&groups);
                let cand: Vec<(usize, f64)> = (0..p.songs.len())
                    .filter_map(|i| {
                        // Before enough is heard, the artists themselves.
                        let part = if self.heard.ready() { (1.0 - near[i]) / (0.05 * self.heard.narrower()) } else if keys.contains(&p.artist_of(i)) { 0.0 } else { 2.0 };
                        (part < 1.0).then(|| (i, p.quality(i).powf(0.7) * (-(1.6 * part).powi(2)).exp()))
                    })
                    .collect();
                let v = self.varied(cand, n)?;
                (lane_theme(lane), lane.name.clone(), v, format!("Your lane: {}", lane.name), vec![("lane", lane.name.clone()), ("say", lane.say.clone())])
            }
            Kind::SignMood if self.heard.ready() => {
                let sign = self.sign?;
                let (side, v) = self.side_set(n)?;
                let mut vars = sign_vars(Some(sign), p.now);
                vars.push(("side", side.name.to_string()));
                vars.push(("side_mid", lower_the(side.name)));
                vars.push(("say", side.say.to_string()));
                (side_theme(sign, &side), format!("{}: {}", sign.name(), side.name), v, side.name.to_string(), vars)
            }
            Kind::FeelGood | Kind::Calm | Kind::Feelings | Kind::DarkIntense if self.heard.ready() => {
                let (feel, theme, title, lead, order) = match kind {
                    Kind::FeelGood => ("mood/feel_good", "mood:feel_good", "Feel-good", "Bright and lively", 1.0),
                    Kind::Calm => ("mood/calm", "mood:calm", "Calm and warm", "Warm and calm", -1.0),
                    Kind::Feelings => ("mood/feelings", "mood:feelings", "In your feelings", "Slow and heavy-hearted", -1.0),
                    _ => ("mood/dark", "mood:dark", "Dark and intense", "Dark and driving", 1.0),
                };
                let cand = self.fitting(feel, 0.08);
                let mut v = self.varied(cand, n)?;
                // Calm and sad sets settle down as they go; lively ones lift.
                v.sort_by(|&a, &b| (order * self.mood[a].map_or(0.0, |m| m.1)).total_cmp(&(order * self.mood[b].map_or(0.0, |m| m.1))));
                (theme.into(), title.into(), v, lead.into(), vec![])
            }
            Kind::FeelGood | Kind::Calm | Kind::Feelings | Kind::DarkIntense | Kind::SignMood => {
                let sign = if kind == Kind::SignMood { Some(self.sign?) } else { None };
                // A corner of the mood map.
                let inside = |v: f64, a: f64| match kind {
                    Kind::FeelGood => v > 0.6 && a > 0.6,
                    Kind::Calm => v > 0.55 && a < 0.4,
                    Kind::Feelings => v < 0.35 && a < 0.45,
                    Kind::DarkIntense => v < 0.4 && a > 0.6,
                    _ => sign.is_some_and(|s| s.suits(v, a)),
                };
                let cand: Vec<(usize, f64)> = (0..p.songs.len())
                    .filter_map(|i| {
                        let (v, a) = self.mood[i]?;
                        if !inside(v, a) {
                            return None;
                        }
                        let mut w = p.quality(i);
                        if sign.is_some_and(|s| s.mood().minor_only) {
                            // Minor key only; songs that build or swing from quiet to loud count double.
                            let s = self.sounds.get(&p.songs[i].track.rel.to_lowercase())?;
                            if s.mode >= 0.0 {
                                return None;
                            }
                            if s.build_db > 3.0 || s.dynamics_db > 20.0 {
                                w *= 2.0;
                            }
                        }
                        Some((i, w))
                    })
                    .collect();
                let mut v = self.varied(cand, n)?;
                // Calm and sad sets settle down as they go; lively ones lift.
                if let Some(order) = match kind {
                    Kind::Calm | Kind::Feelings => Some(-1.0),
                    Kind::FeelGood | Kind::DarkIntense => Some(1.0),
                    _ => sign.map(|s| s.mood().order).filter(|&o| o != 0.0),
                } {
                    v.sort_by(|&a, &b| (order * self.mood[a].map_or(0.0, |m| m.1)).partial_cmp(&(order * self.mood[b].map_or(0.0, |m| m.1))).unwrap_or(std::cmp::Ordering::Equal));
                }
                let builds = v.iter().filter(|&&i| self.sounds.get(&p.songs[i].track.rel.to_lowercase()).is_some_and(|s| s.build_db > 3.0)).count();
                let (theme, title, lead): (String, String, String) = match (kind, sign) {
                    (Kind::FeelGood, _) => ("mood:feel_good".into(), "Feel-good".into(), "Bright and lively".into()),
                    (Kind::Calm, _) => ("mood:calm".into(), "Calm and warm".into(), "Warm and calm".into()),
                    (Kind::Feelings, _) => ("mood:feelings".into(), "In your feelings".into(), "Slow and heavy-hearted".into()),
                    (Kind::DarkIntense, _) => ("mood:dark".into(), "Dark and intense".into(), "Dark and driving".into()),
                    (_, Some(s)) => ("sign:mood".into(), format!("{}: {}", s.name(), s.mood().short), cap(s.mood().short)),
                    _ => return None,
                };
                let sign_vars = sign_vars(sign, p.now);
                let build_note = match builds {
                    0 => String::new(),
                    1 => " One of them builds from quiet to loud.".into(),
                    k => format!(" {} of them build from quiet to loud.", cap(WORDS[k.min(6)])),
                };
                let mut vars = sign_vars;
                vars.push(("build_note", build_note));
                (theme, title, v, lead, vars)
            }
            Kind::Hopeful => {
                // One song from each band of the mood map, darkest to brightest.
                let bands: [(f64, f64); 4] = [(0.0, 0.25), (0.3, 0.5), (0.55, 0.75), (0.8, 1.01)];
                let mut v: Vec<usize> = Vec::new();
                for (lo, hi) in bands {
                    let cand: Vec<(usize, f64)> = (0..p.songs.len())
                        .filter(|&i| self.mood[i].is_some_and(|(val, _)| val >= lo && val < hi) && self.open(i, false) && !v.iter().any(|&j| p.artist_of(j) == p.artist_of(i)))
                        .map(|i| (i, p.quality(i)))
                        .collect();
                    v.push(self.rng.weighted_order(cand).into_iter().next()?);
                }
                ("mood:hopeful".into(), "From heavy to hopeful".into(), v, "Heavy to hopeful".into(), vec![])
            }
            Kind::SignBorn => {
                // Artists you have who were born under your sign.
                let sign = self.sign?;
                let mut born: Vec<String> = self
                    .news
                    .born
                    .iter()
                    .filter(|(k, b)| b.is_some_and(|md| sign.contains(md)) && p.artists.contains_key(*k) && !self.recent_artists.contains(*k))
                    .map(|(k, _)| k.clone())
                    .collect();
                born.sort();
                let cand: Vec<(usize, f64)> = born.iter().flat_map(|k| p.artists[k].songs.iter().copied()).filter(|&i| self.open(i, true)).map(|i| (i, p.quality(i))).collect();
                let v = cap_per_artist(p, self.rng.weighted_order(cand), n, 2);
                let artists: Vec<String> = {
                    let mut a: Vec<String> = Vec::new();
                    for &i in &v {
                        let name = p.display_artist(&p.artist_of(i));
                        if !a.contains(&name) {
                            a.push(name);
                        }
                    }
                    a
                };
                if artists.len() < 2 || v.len() < 3 {
                    return None;
                }
                let names = match artists.as_slice() {
                    [a, b] => format!("{a} and {b}"),
                    [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
                    _ => String::new(),
                };
                let born = format!("Born under {}", sign.name());
                let mut vars = sign_vars(Some(sign), p.now);
                vars.push(("names", names));
                ("sign:born".into(), born.clone(), v, born, vars)
            }
            Kind::BornToday | Kind::Remembering => {
                // A birthday (or the day an artist died) within three days.
                let today = p.now.div_euclid(DAY);
                let (ty, _, _) = civil(today);
                let born = kind == Kind::BornToday;
                let mut keys: Vec<&String> = self.news.facts.keys().filter(|k| p.artists.contains_key(*k) && !self.recent_artists.contains(*k)).collect();
                keys.sort();
                let mut cand: Vec<(usize, f64)> = Vec::new();
                let mut info: Vec<(String, i64, i64, String)> = Vec::new();
                for key in keys {
                    let f = &self.news.facts[key];
                    let Some(day) = (if born { f.begin } else { f.end }).filter(|_| f.person) else { continue };
                    let (y, m, d) = civil(day);
                    let off = crate::dj_news::days_from_civil(ty, m, d) - today;
                    let theme = format!("event:{}:{key}:{ty}", if born { "born" } else { "died" });
                    if !(-3..=3).contains(&off) || ty - y < 1 || self.theme_taken(&theme) {
                        continue;
                    }
                    cand.push((info.len(), (1.0 + p.artists[key].affinity.max(0.0)) / (1.0 + off.abs() as f64)));
                    info.push((key.clone(), y, off, theme));
                }
                let mut found = None;
                for k in self.rng.weighted_order(cand) {
                    let (key, ..) = &info[k];
                    let c: Vec<(usize, f64)> = p.artists[key].songs.iter().copied().filter(|&i| self.open(i, true)).map(|i| (i, p.quality(i))).collect();
                    let v: Vec<usize> = self.rng.weighted_order(c).into_iter().take(n).collect();
                    if v.len() >= 3 {
                        found = Some((k, v));
                        break;
                    }
                }
                let (k, v) = found?;
                let (key, y, off, theme) = info[k].clone();
                let artist = p.display_artist(&key);
                let when = if off == 0 { format!("on this day in {y}") } else { format!("on {} {}, {y}", month_name((today + off) * DAY), civil(today + off).2) };
                let years = (ty - y).to_string();
                let dead = self.news.facts[&key].end.is_some();
                if born {
                    let wish = if dead { format!("They would have been {years}.") } else if off == 0 { format!("Happy birthday, {artist}.") } else { String::new() };
                    let title = if !dead && off == 0 { format!("Happy birthday, {artist}") } else { format!("Born this week: {artist}") };
                    (theme, title, v, format!("Birthday · {artist} was born {when}"), vec![("artist", artist), ("when", when), ("years", years), ("wish", wish)])
                } else {
                    (theme, format!("Remembering {artist}"), v, format!("Remembering · {artist} died {when}"), vec![("artist", artist), ("when", when), ("years", years)])
                }
            }
            Kind::Anniversary => {
                // An album you have that turns a round number this year.
                let (ty, _, _) = civil(p.now.div_euclid(DAY));
                let mut albums: HashMap<(String, String), Vec<usize>> = HashMap::new();
                for i in 0..p.songs.len() {
                    let t = p.songs[i].track;
                    let Some(y) = t.year else { continue };
                    if t.album.trim().is_empty() || ![10, 20, 25, 30, 40, 50, 60].contains(&(ty - y as i64)) || !self.open(i, true) {
                        continue;
                    }
                    albums.entry((p.artist_of(i), fold(&t.album))).or_default().push(i);
                }
                let cand: Vec<((String, String), f64)> = albums
                    .iter()
                    .filter(|((a, al), v)| v.len() >= 3 && !self.recent_artists.contains(a) && !self.theme_taken(&format!("event:anniv:{a}:{al}:{ty}")))
                    .map(|(k, v)| (k.clone(), v.iter().map(|&i| p.quality(i)).sum::<f64>() * (1.0 + p.artists.get(&k.0).map_or(0.0, |a| a.affinity.max(0.0)))))
                    .collect();
                let key = self.rng.weighted_order(sorted(cand)).into_iter().next()?;
                let c = albums[&key].iter().map(|&i| (i, p.quality(i))).collect();
                let mut v: Vec<usize> = self.rng.weighted_order(c).into_iter().take(n).collect();
                v.sort_by_key(|&i| (p.songs[i].track.disc.unwrap_or(1), p.songs[i].track.track.unwrap_or(0), i));
                let t = p.songs[v[0]].track;
                let year = t.year.unwrap_or(0);
                let age = (ty - year as i64).to_string();
                let (album, artist) = (t.album.clone(), p.display_artist(&key.0));
                let theme = format!("event:anniv:{}:{}:{ty}", key.0, key.1);
                (theme, format!("{album} turns {age}"), v, format!("Anniversary · {album} came out in {year}"), vec![("album", album), ("artist", artist), ("age", age), ("year", year.to_string())])
            }
            Kind::Roots | Kind::FamilyTree => {
                // Two artists you have, linked: an influence (Wikidata) or a
                // band and one of its members (MusicBrainz). (first, second).
                let mut pairs: Vec<(String, String)> = Vec::new();
                let mut keys: Vec<&String> = self.news.facts.keys().filter(|k| p.artists.contains_key(*k)).collect();
                keys.sort();
                for key in keys {
                    let f = &self.news.facts[key];
                    let (before, after) = if kind == Kind::Roots { (&f.influenced_by, &f.influenced) } else { (&f.member_of, &f.members) };
                    // Roots: the influence first. Family tree: the band first.
                    for name in before {
                        if let Some(o) = self.lib_key(name) {
                            pairs.push((o, key.clone()));
                        }
                    }
                    for name in after {
                        if let Some(o) = self.lib_key(name) {
                            pairs.push((key.clone(), o));
                        }
                    }
                }
                pairs.sort();
                pairs.dedup();
                let tag = if kind == Kind::Roots { "roots" } else { "family" };
                let open_songs = |b: &Self, k: &str| -> Vec<usize> { p.artists[k].songs.iter().copied().filter(|&i| b.open(i, true)).collect() };
                let cand: Vec<(usize, f64)> = pairs
                    .iter()
                    .enumerate()
                    .filter(|(_, (a, b))| a != b && !self.recent_artists.contains(a) && !self.recent_artists.contains(b) && !self.theme_taken(&format!("story:{tag}:{a}:{b}")))
                    .filter(|(_, (a, b))| open_songs(self, a).len() >= 2 && open_songs(self, b).len() >= 2)
                    .map(|(k, (a, b))| (k, 1.0 + p.artists[a].affinity.max(0.0) + p.artists[b].affinity.max(0.0)))
                    .collect();
                let k = self.rng.weighted_order(cand).into_iter().next()?;
                let (a, b) = pairs[k].clone();
                let half = |me: &mut Self, key: &str, take: usize| -> Vec<usize> {
                    let c = open_songs(me, key).into_iter().map(|i| (i, p.quality(i))).collect();
                    let mut v: Vec<usize> = me.rng.weighted_order(c).into_iter().take(take).collect();
                    v.sort_by_key(|&i| (p.songs[i].track.year.unwrap_or(9999), i));
                    v
                };
                let first_n = n / 2;
                let mut v = half(self, &a, first_n);
                v.extend(half(self, &b, n - first_n));
                let (an, bn) = (p.display_artist(&a), p.display_artist(&b));
                let theme = format!("story:{tag}:{a}:{b}");
                if kind == Kind::Roots {
                    (theme, format!("From {an} to {bn}"), v, format!("Roots · {bn} named {an} as an influence"), vec![("from", an), ("to", bn)])
                } else {
                    (theme, format!("{bn}, in and out of {an}"), v, format!("Family tree · {bn} was in {an}"), vec![("band", an), ("member", bn)])
                }
            }
            Kind::SameSong => {
                // The same song title by different artists, oldest first.
                let mut by_title: HashMap<String, (String, Vec<usize>)> = HashMap::new();
                for (i, s) in p.songs.iter().enumerate() {
                    let t = s.track;
                    let key = title_key(&t.title);
                    if key.split(' ').count() < 3 || !self.open(i, true) {
                        continue;
                    }
                    by_title.entry(key).or_insert_with(|| (base_title(&t.title), vec![])).1.push(i);
                }
                let cand: Vec<(String, f64)> = by_title
                    .iter()
                    .filter(|(k, (_, v))| !self.theme_taken(&format!("story:same:{k}")) && v.iter().map(|&i| p.artist_of(i)).collect::<HashSet<_>>().len() >= 2)
                    .map(|(k, (_, v))| (k.clone(), v.iter().map(|&i| p.quality(i)).sum::<f64>()))
                    .collect();
                let k = self.rng.weighted_order(sorted(cand)).into_iter().next()?;
                let c = by_title[&k].1.iter().map(|&i| (i, p.quality(i))).collect();
                let mut v = cap_per_artist(p, self.rng.weighted_order(c), n, 1);
                v.sort_by_key(|&i| (p.songs[i].track.year.unwrap_or(9999), i));
                let song = by_title[&k].0.clone();
                let title = format!("{song}, {} ways", WORDS[v.len()]);
                (format!("story:same:{k}"), title, v, format!("Same title: {song}"), vec![("song", song)])
            }
        };
        if picks.len() < 2 || self.theme_taken(&theme) {
            return None;
        }
        let picks = if matches!(kind, Kind::AlbumRun | Kind::Year | Kind::Arc | Kind::Collab | Kind::Scene | Kind::SameSong | Kind::NewAlbum | Kind::JustOut | Kind::InTheNews | Kind::Hopeful | Kind::Calm | Kind::Feelings | Kind::FeelGood | Kind::DarkIntense | Kind::SignMood | Kind::Roots | Kind::FamilyTree | Kind::Anniversary) {
            picks
        } else {
            self.flow(None, spread_artists(p, picks), None)
        };
        self.themes.insert(theme.clone());
        for &i in &picks {
            self.used.insert(i);
            self.recent_artists.push(p.artist_of(i));
        }
        let keep = 6;
        if self.recent_artists.len() > keep {
            self.recent_artists.drain(..self.recent_artists.len() - keep);
        }
        let first = p.songs[picks[0]].track;
        let first_title = first.title.clone();
        let first_artist = main_artist(first).to_string();
        let mut all: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
        all.push(("n", WORDS[picks.len()]));
        all.push(("first", &first_title));
        all.push(("first_artist", &first_artist));
        // A written line not used in the last few shows, if there is one.
        let lines: Vec<(usize, &str)> = intros(kind).iter().copied().enumerate().collect();
        let unused: Vec<(usize, &str)> = lines.iter().copied().filter(|(k, _)| !self.memory.lines.contains(&format!("{}#{k}", kind.id()))).collect();
        let (k, line) = self.rng.pick(if unused.is_empty() { &lines } else { &unused }).copied().unwrap_or((0, "{first}, by {first_artist}."));
        let heard_side = kind == Kind::SignMood && self.heard.ready();
        let line = if heard_side { SIDE_LINES[k % SIDE_LINES.len()] } else { line };
        let mut intro = squeeze(&fill(line, &all));
        let mut why = squeeze(&fill(if heard_side { SIDE_WHY } else { why_template(kind) }, &all));
        // What they have in common to the ear, said out loud.
        let shared = self.heard.shared(&picks, 2).join(" and ");
        if !shared.is_empty() && !one_artist(p, &picks) {
            intro = format!("{intro} {}", TIES[self.rng.below(TIES.len())].replace("{shared}", &shared));
            why = format!("{why} What ties them together, from listening to every one: they all sound {shared}. Say so.");
        }
        // Sets picked by ear say what was heard in each song.
        let by_ear = matches!(kind, Kind::Lane | Kind::SignMood | Kind::FeelGood | Kind::Calm | Kind::Feelings | Kind::DarkIntense);
        let lead_of = |i: usize| match self.heard.shared(&[i], 2).join(", ") {
            x if x.is_empty() || !by_ear => lead.clone(),
            x => format!("{lead} · {}", cap(&x)),
        };
        Some(DjSet { kind: kind.id().into(), title, intro, why, picks: picks.iter().map(|&i| p.pick(i, &lead_of(i))).collect(), theme, line: format!("{}#{k}", kind.id()) })
    }
}

/// What the DJ says about a side of the listener's sign.
const SIDE_LINES: [&str; 4] = [
    "There's more than one side to a {sign}. This is {side_mid}. {say} First, {first} by {first_artist}.",
    "{season}, and today it's {side_mid}. {say} Here's {first}, by {first_artist}.",
    "One for {side_mid} in you. {say} Starting with {first}, by {first_artist}.",
    "Every {sign} has this side: {side_mid}. {say} Here's {first_artist}, with {first}.",
];

const SIDE_WHY: &str = "The listener is a {sign}, and a {sign} has many sides. This set is one of them: {side}. {say} Picked by listening to how each song sounds, not by its words, so don't claim to know what the songs say. Name the side, and tell the listener why these songs belong to it.";

/// What a set's songs have in common to the ear.
const TIES: [&str; 3] = ["Listen for what ties them together: they're all {shared}.", "The thread here? They're all {shared}.", "And they belong together: every one of them is {shared}."];

fn lane_theme(l: &crate::dj_taste::Lane) -> String {
    format!("lane:{}", fold(&l.name))
}

fn side_theme(sign: Sign, side: &crate::dj_sides::Side) -> String {
    format!("sign:{}/{}", sign.id(), side.id)
}

/// "The Velvet Devotee" in the middle of a sentence.
fn lower_the(name: &str) -> String {
    name.strip_prefix("The ").map_or_else(|| name.to_string(), |x| format!("the {x}"))
}

fn one_artist(p: &Profile, picks: &[usize]) -> bool {
    picks.windows(2).all(|w| p.artist_of(w[0]) == p.artist_of(w[1]))
}

/// Candidates gathered from a HashMap, in a fixed order so a seed always
/// gives the same show.
fn sorted<K: Ord, W>(mut v: Vec<(K, W)>) -> Vec<(K, W)> {
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// Spaces left by an empty slot, tidied.
fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The reason for each kind of set, stated plainly for a language model.
fn why_template(kind: Kind) -> &'static str {
    match kind {
        Kind::Heavy => "These are among the listener's most played songs.",
        Kind::TopRated => "The listener rated all of these five stars.",
        Kind::DeepCuts => "{artist} is one of the listener's favorite artists, but the listener has hardly played these songs.",
        Kind::Forgotten => "The listener loved these songs but hasn't played them since {since}.",
        Kind::Because => "The listener has been playing {artist} lately; these songs are similar in genre and era.",
        Kind::Rediscover => "The listener owns these {artist} songs but has played {artist} only {artist_plays} times in total.",
        Kind::Fresh => "These were added to the library recently and have never been played.",
        Kind::AlbumRun => "Three songs in a row, in album order, from the album {album} by {artist}.",
        Kind::Year => "All of these were released in {year}.",
        Kind::Decade => "All of these are from the {decade}.",
        Kind::Genre => "All of these are {genre}.",
        Kind::Featured => "{guest} is a guest on every one of these songs, each by a different artist.",
        Kind::Collab => "{a} and {b} made {song} together. The set is one of {a}'s own songs, then {song}, then one of {b}'s own.",
        Kind::Arc => "All by {artist}, in order from {from} to {to}, {span} years apart.",
        Kind::Scene => "All {genre}, all released between {from} and {to}, each by a different artist.",
        Kind::SameSong => "Songs called {song}, by different artists, oldest first. They may be versions of the same song.",
        Kind::NewAlbum => "{artist} has a new {what}, {album}, coming out {when}. These are older {artist} songs from the listener's library, to warm up for it.",
        Kind::JustOut => "{artist}'s new {what}, {album}, came out {when}. {had}",
        Kind::InTheNews => "{artist} is in the music news this week. Headline from {source}: {headline}.{summary} Tell the listener in a sentence what the news is, using only these details, and leave them curious enough to look up the full story on {source}. These are {artist} songs from the listener's library.",
        Kind::FeelGood => "Picked by listening to the audio: these sound bright and lively (mostly major key, upbeat and energetic) compared with the rest of the library.",
        Kind::Calm => "Picked by listening to the audio: these sound warm and calm (mostly major key, gentle and unhurried), settling down as they go.",
        Kind::Feelings => "Picked by listening to the audio: these sound slow and heavy-hearted (mostly minor key, quiet and unhurried), for an emotional moment.",
        Kind::DarkIntense => "Picked by listening to the audio: these sound dark and driving (mostly minor key, loud and busy), building in energy.",
        Kind::Hopeful => "Picked by listening to the audio: four songs in order from the heaviest, darkest-sounding to the most hopeful and bright, an emotional arc.",
        Kind::SignMood => "The listener is a {sign} and loves music that is {sign_loves}. Picked by listening to the audio: these sound {sign_words}.{build_note} {season}.",
        Kind::Lane => "The listener has a favorite lane of music they call {lane}. In their words: {say} Picked by listening for songs that sound like it.",
        Kind::SignBorn => "The listener is a {sign}. {names} were all born under {sign} ({sign_dates}). {season}.",
        Kind::BornToday => "{artist} was born {when}, {years} years ago. {wish} These are {artist} songs from the listener's library.",
        Kind::Remembering => "{artist} died {when}, {years} years ago. A respectful, warm tribute: these are {artist} songs from the listener's library.",
        Kind::Anniversary => "{album} by {artist} came out in {year}, so it turns {age} this year. These songs are from it, in album order.",
        Kind::Roots => "{to} has named {from} as an influence (according to Wikidata). The set plays {from} first, then {to}, to hear the line between them.",
        Kind::FamilyTree => "{member} was a member of {band} (according to MusicBrainz). The set plays {band} first, then {member}'s own music.",
    }
}

/// What the DJ says before each kind of set. Phase 2 swaps these for lines
/// written by a local language model; these stay as the fallback.
fn intros(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Heavy => &[
            "Back to the ones you can't stop playing. Here's {first} by {first_artist}.",
            "{n} you keep coming back to, and I don't blame you. Starting with {first}.",
            "Your heavy rotation, a few at a time. First, {first_artist}.",
        ],
        Kind::TopRated => &[
            "Straight from your five-star shelf. Here's {first} by {first_artist}.",
            "{n} you gave full marks. Starting with {first}.",
            "Only the best-rated stuff for this one. First, {first_artist}.",
        ],
        Kind::DeepCuts => &[
            "{artist} is one of your favorites, but you've hardly played these. Here's {first}.",
            "Digging deeper into {artist}. {n} you've hardly heard, starting with {first}.",
            "Everybody knows the {artist} hits. These are the other ones. First up, {first}.",
        ],
        Kind::Forgotten => &[
            "Some old favorites you haven't heard since {since}. Starting with {first} by {first_artist}.",
            "These used to be on repeat. It's been a while. Here's {first}.",
            "Remember these? You loved them, then they slipped away. {first}, by {first_artist}.",
        ],
        Kind::Because => &[
            "You've been playing {artist} lately, so here are {n} in the same spirit. First, {first_artist}.",
            "If {artist} is your mood right now, try these. Starting with {first}.",
        ],
        Kind::Rediscover => &[
            "{played}. Let's fix that. Here's {first}.",
            "Time to rediscover {artist}. This is {first}.",
            "{artist} has been sitting on the shelf. Here are their best, starting with {first}.",
        ],
        Kind::Fresh => &[
            "Fresh in your library and never played. {first}, by {first_artist}.",
            "New arrivals. You haven't pressed play on these yet. First, {first_artist}.",
        ],
        Kind::AlbumRun => &[
            "Three in a row from {album}, the way {artist} meant it. Starting with {first}.",
            "Let's sit with {album} for a bit. Three straight, starting with {first}.",
        ],
        Kind::Year => &[
            "Back to {year}. {n} songs from that year, starting with {first} by {first_artist}.",
            "What were you playing in {year}? Maybe these. First, {first}.",
            "Set the clock to {year}. Here's {first_artist}.",
        ],
        Kind::Decade => &[
            "A trip to the {decade}. Here's {first} by {first_artist}.",
            "Let's go back to the {decade}. Starting with {first_artist}.",
        ],
        Kind::Genre => &[
            "A little {genre} run. {n} songs, starting with {first} by {first_artist}.",
            "In the mood for {genre}? Here's {first}.",
        ],
        Kind::Featured => &[
            "Here's a thread for you. {guest} shows up on every one of these, each time as a guest. First, {first_artist}.",
            "{n} songs, {n} different artists, and one guest on all of them: {guest}. Starting with {first}.",
            "Listen for {guest}. They're on every track in this set, starting with {first} by {first_artist}.",
        ],
        Kind::Collab => &[
            "{a} and {b} made {song} together. So here's one from {a}, then {song}, then one from {b}.",
            "A story in three songs. {a} on their own, {a} and {b} together on {song}, then {b}. First, {first}.",
        ],
        Kind::Arc => &[
            "{artist}, from {from} to {to}. That's {span} years in {n} songs, in order, starting with {first}.",
            "Let's follow {artist} through the years. We start in {from} with {first} and end up in {to}.",
        ],
        Kind::Scene => &[
            "{genre}, {from} to {to}. Different artists, same sound, same moment. First, {first} by {first_artist}.",
            "Back to around {year}, when this {genre} was all coming out at once. Here's {first_artist}.",
        ],
        Kind::NewAlbum => &[
            "{artist} has a new {what}, {album}, coming out {when}. To warm up, here are {n} from the back catalogue, starting with {first}.",
            "Mark your calendar: {album} by {artist} lands {when}. Let's get ready with {first}.",
            "Who's excited for {album}? It's out {when}. Until then, a little {artist}, starting with {first}.",
        ],
        Kind::JustOut => &[
            "{artist}'s new {what}, {album}, came out {when}. {source}, starting with {first}.",
            "{album} is out, and it's {artist}. {source}. First, {first}.",
        ],
        Kind::InTheNews => &[
            "{artist} made the news this week. {source} has it: {headline}. The full story's worth a read. For now, here's {first}.",
            "News on {artist}: {headline}. Look it up on {source} later. Right now, {n} of theirs, starting with {first}.",
        ],
        Kind::FeelGood => &[
            "Something to lift you up. {n} that sound like sunshine, starting with {first} by {first_artist}.",
            "Feel-good time. Here's {first}, and it only gets brighter.",
        ],
        Kind::Calm => &[
            "Let's slow it down. {n} warm, easy ones, starting with {first} by {first_artist}.",
            "Time to breathe. Here's {first}, nice and calm.",
        ],
        Kind::Feelings => &[
            "This one's for when you're in your feelings. {first}, by {first_artist}.",
            "Some songs hit right in the chest. Here are {n} of them, starting with {first}.",
            "Let it all sink in. {n} slow, heavy-hearted ones, starting with {first_artist}.",
        ],
        Kind::DarkIntense => &[
            "Things get darker from here. {n} intense ones, starting with {first} by {first_artist}.",
            "Turn it up and lean into it. Dark and driving, starting with {first}.",
        ],
        Kind::Hopeful => &[
            "A little emotional journey: we start heavy with {first} and climb toward something hopeful.",
            "From the dark to the light, in four songs. First, {first} by {first_artist}.",
        ],
        Kind::SignMood => &[
            "{season}. {sign_words_cap}, starting with {first} by {first_artist}.{build_note}",
            "{season}. These are {sign_words}. First, {first}.",
        ],
        Kind::Lane => &[
            "One of your own lanes: {lane}. {say} First, {first} by {first_artist}.",
            "Right up your street, this one. {lane}, starting with {first} by {first_artist}.",
            "{lane}. {say} Here's {first_artist}, with {first}.",
        ],
        Kind::SignBorn => &[
            "{season}. {names} were all born under {sign}. Let's hear from them, starting with {first}.",
            "Born under {sign}, all of them: {names}. Here's {first} by {first_artist}.",
        ],
        Kind::BornToday => &[
            "{artist} was born {when}. {wish} Here are {n} of theirs, starting with {first}.",
            "A birthday set for {artist}, born {when}. {wish} First, {first}.",
        ],
        Kind::Remembering => &[
            "We lost {artist} {when}, {years} years ago. Let's remember them with {n} songs, starting with {first}.",
            "Remembering {artist}, who died {when}. Here's {first}.",
        ],
        Kind::Anniversary => &[
            "{album} by {artist} turns {age} this year. Let's celebrate with {n} from it, starting with {first}.",
            "Can you believe {album} came out {age} years ago? Back to {year}, starting with {first}.",
        ],
        Kind::Roots => &[
            "Every artist starts somewhere. {to} has named {from} as an influence, so here's {from} first, then {to}. Starting with {first}.",
            "Where did {to} come from? Partly from {from}. A couple from each, starting with {first}.",
        ],
        Kind::FamilyTree => &[
            "{member} was in {band}. So here's {band} first, then {member} on their own. Starting with {first}.",
            "A family tree: {band} first, then {member}, who was in the band. Here's {first}.",
        ],
        Kind::SameSong => &[
            "Same title, different artists: {song}. Let's hear them side by side, starting with {first_artist}.",
            "You've got {n} songs called {song}, by different artists. Here they are, oldest first.",
        ],
    }
}

/// An opener for a show played some other time (on the iPod), so it doesn't
/// say "this morning".
pub fn anytime_opener(p: &Profile, seed: u64) -> String {
    let month = month_name(p.now);
    let lines = [
        "Hey, it's your DJ. Everything in this show comes from your own library, picked for you, not for a label.".to_string(),
        "Welcome back. I've got a mix of favorites and forgotten ones lined up for you.".to_string(),
        format!("Good to have you. Here's some {month} listening, all from your own shelves."),
    ];
    lines[(seed % lines.len() as u64) as usize].clone()
}

fn opener(p: &Profile, rng: &mut Rng) -> String {
    let when = match (p.now.rem_euclid(DAY)) / 3600 {
        5..=11 => "this morning",
        12..=16 => "this afternoon",
        17..=21 => "tonight",
        _ => "this late",
    };
    let month = month_name(p.now);
    let lines = [
        format!("Hey, it's your DJ. Everything {when} comes from your own library, picked for you, not for a label."),
        format!("Welcome back. I've got a mix of favorites and forgotten ones lined up for {when}."),
        format!("Good to have you. Here's some {month} listening, all from your own shelves."),
    ];
    rng.pick(&lines).cloned().unwrap_or_default()
}

/// The daily sign mix: about `n` songs in the mood of the listener's sign
/// (and songs by artists born under it), at most two per artist. Needs a
/// sign, and the songs to have been listened to or birthdays; empty otherwise.
pub fn sign_daily(p: &Profile, opts: &ShowOptions, n: usize) -> Vec<Pick> {
    let Some(sign) = opts.sign else { return Vec::new() };
    let mut b = Builder::new(p, opts);
    if b.heard.ready() {
        return sides_daily(&mut b, sign, n);
    }
    let born: HashSet<&String> = opts.news.born.iter().filter(|(_, d)| d.is_some_and(|md| sign.contains(md))).map(|(k, _)| k).collect();
    let minor_only = sign.mood().minor_only;
    let cand: Vec<(usize, f64)> = (0..p.songs.len())
        .filter(|&i| p.usable(i) && !p.played_within(i, 1) && !b.resting(i))
        .filter_map(|i| {
            let sound = opts.sounds.get(&p.songs[i].track.rel.to_lowercase());
            let mood = b.mood[i].is_some_and(|(v, a)| sign.suits(v, a)) && sound.is_some_and(|s| !minor_only || s.mode < 0.0);
            let sign_born = born.contains(&p.artist_of(i));
            if !mood && !sign_born {
                return None;
            }
            let builds = minor_only && sound.is_some_and(|s| s.build_db > 3.0 || s.dynamics_db > 20.0);
            Some((i, p.quality(i) * if builds { 2.0 } else { 1.0 }))
        })
        .collect();
    let order = b.rng.weighted_order(cand);
    let v = spread_artists(p, cap_per_artist(p, order, n, 2));
    let (daily_born, daily_mood) = (format!("{} daily · Born under {}", sign.name(), sign.name()), format!("{} daily · {}", sign.name(), cap(sign.mood().short)));
    v.into_iter().map(|i| p.pick(i, if born.contains(&p.artist_of(i)) { &daily_born } else { &daily_mood })).collect()
}

/// A daily mix that goes through the sign's sides, a song or two from each.
fn sides_daily(b: &mut Builder, sign: Sign, n: usize) -> Vec<Pick> {
    let p = b.p;
    let sides = crate::dj_sides::sides(sign);
    let from = b.rng.below(sides.len());
    let (mut out, mut artists): (Vec<Pick>, HashSet<String>) = (Vec::new(), HashSet::new());
    for k in 0..sides.len() * 3 {
        if out.len() >= n {
            break;
        }
        let side = &sides[(from + k) % sides.len()];
        let cand = b.fitting(&side.feel(sign), 0.04).into_iter().filter(|(i, _)| b.open(*i, true) && !b.heard.not_music(*i) && !artists.contains(&p.artist_of(*i))).map(|(i, w)| (i, b.lately(i, w) * b.proper[i])).collect();
        if let Some(i) = b.rng.weighted_order(cand).into_iter().next() {
            b.used.insert(i);
            artists.insert(p.artist_of(i));
            out.push(p.pick(i, &format!("{} daily · {}", sign.name(), side.name)));
        }
    }
    out
}

/// Build a show: themed sets until it's about `minutes` long.
pub fn show(p: &Profile, opts: &ShowOptions) -> Show {
    let mut b = Builder::new(p, opts);
    let opener = opener(p, &mut b.rng);
    let target = opts.minutes.max(10) as u64 * 60_000;
    let mut sets: Vec<DjSet> = Vec::new();
    let mut total = 0u64;
    let mut last_kinds: Vec<Kind> = Vec::new();
    let mut misses = 0;
    let mut slot = 0usize;
    // News first: an album coming out, one just out, or a headline.
    let has_news = !opts.news.releases.is_empty() || !opts.news.headlines.is_empty() || !opts.news.facts.is_empty();
    for k in [Kind::NewAlbum, Kind::JustOut, Kind::BornToday, Kind::Remembering, Kind::InTheNews].into_iter().filter(|_| has_news) {
        if let Some(set) = b.build(k) {
            total += set.picks.iter().map(|pk| p.songs.iter().find(|s| s.track.rel == pk.rel).map_or(0, |s| s.track.duration_ms)).sum::<u64>();
            last_kinds.push(k);
            sets.push(set);
            break;
        }
    }
    // A daily sign set, all year round: in the app, unless a show in
    // the last 12 hours had one; on the iPod, in the first show of each
    // sync (the shows written a moment ago belong to the same sync). Shows
    // on the iPod and in the app don't count against each other.
    let window = if opts.ipod { 15 * 60 } else { 12 * 3600 };
    let had_today = opts.history.shows.iter().any(|sh| sh.ipod == opts.ipod && p.now - sh.at < window && sh.sets.iter().any(|s| s.kind.starts_with("sign_") || s.kind.starts_with("scorpio")));
    if !had_today && opts.sign.is_some() {
        let mut order = [Kind::SignMood, Kind::SignBorn, Kind::Lane];
        if b.rng.below(3) == 0 {
            order.reverse();
        }
        for k in order {
            if let Some(set) = b.build(k) {
                total += set.picks.iter().map(|pk| p.songs.iter().find(|s| s.track.rel == pk.rel).map_or(0, |s| s.track.duration_ms)).sum::<u64>();
                // It goes second, after any news, or first.
                last_kinds.push(k);
                sets.push(set);
                break;
            }
        }
    }
    while total < target && misses < 6 {
        // Try this slot's kinds (not the last two used), then the others.
        let mut tries: Vec<Kind> = Vec::new();
        for s in 0..3 {
            let choices: Vec<(Kind, f64)> = SLOTS[(slot + s) % 3].iter().filter(|(k, _)| (*k != Kind::Lane || !p.taste.lanes.is_empty()) && !last_kinds.iter().rev().take(2).any(|l| l == k) && last_kinds.iter().filter(|l| *l == k).count() < 2)
                // Kinds of set the last show had come up less.
                .map(|&(k, w)| (k, if b.memory.last_kinds.contains(k.id()) { w * 0.5 } else { w }))
                // Sign sets come up three times as often in the sign's season.
                .map(|(k, w)| (k, if matches!(k, Kind::SignMood | Kind::SignBorn) && opts.sign.is_some_and(|s| sign_season(s, p.now)) { w * 3.0 } else { w }))
                .collect();
            tries.extend(b.rng.weighted_order(choices));
        }
        let mut made = None;
        for k in tries {
            if let Some(set) = b.build(k) {
                made = Some((k, set));
                break;
            }
        }
        slot += 1;
        match made {
            Some((k, set)) => {
                total += set.picks.iter().map(|pk| p.songs.iter().find(|s| s.track.rel == pk.rel).map_or(0, |s| s.track.duration_ms)).sum::<u64>();
                last_kinds.push(k);
                sets.push(set);
            }
            None => misses += 1,
        }
    }
    Show { seed: opts.seed, sets, opener, duration_ms: total, note: String::new() }
}

// ---------------------------------------------------------------- skips from the iPod

/// One finished or skipped song in Rockbox's playback log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogListen {
    /// Rockbox absolute path (`/<HDD0>/Music/...` or `/Music/...`).
    pub path: String,
    /// When the song stopped, in the iPod's local clock.
    pub at: i64,
    pub skipped: bool,
}

/// Was a song left early? Under half (or under 4 minutes of a long one).
pub fn is_skip(elapsed_ms: u64, length_ms: u64) -> bool {
    length_ms > 0 && elapsed_ms < (length_ms / 2).min(240_000)
}

/// Read listens from `.rockbox/playback*.log` (`timestamp:elapsed:length:path`).
///
/// A song left early counts as a skip only when the next song started right
/// away (within 5 seconds). Turning the iPod off mid-song, or stopping, isn't
/// a skip.
pub fn read_log_listens(device_root: &std::path::Path) -> Vec<LogListen> {
    let mut rows: Vec<(i64, u64, u64, String)> = Vec::new();
    let Ok(rd) = std::fs::read_dir(device_root.join(".rockbox")) else { return vec![] };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if !(name.starts_with("playback") && name.ends_with(".log")) {
            continue;
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        rows.extend(parse_log(&String::from_utf8_lossy(&bytes)));
    }
    rows.sort_by_key(|r| r.0);
    rows.dedup();
    listens_from_rows(&rows)
}

fn parse_log(text: &str) -> Vec<(i64, u64, u64, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(4, ':');
        let (Some(ts), Some(el), Some(len), Some(path)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
        let (Ok(ts), Ok(el), Ok(len)) = (ts.trim().parse::<i64>(), el.trim().parse::<u64>(), len.trim().parse::<u64>()) else { continue };
        out.push((ts, el, len, path.trim_end_matches('\r').to_string()));
    }
    out
}

fn listens_from_rows(rows: &[(i64, u64, u64, String)]) -> Vec<LogListen> {
    let mut out = Vec::new();
    for (n, (ts, el, len, path)) in rows.iter().enumerate() {
        let early = is_skip(*el, *len);
        let skipped = early
            && rows.get(n + 1).is_some_and(|(nts, nel, _, npath)| {
                let started = nts - (*nel / 1000) as i64;
                npath != path && (started - ts).abs() <= 5
            });
        if early && !skipped {
            continue; // stopped or switched off: neither a play nor a skip
        }
        out.push(LogListen { path: path.clone(), at: *ts, skipped });
    }
    out
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_764_633_600; // 2025-12-02

    fn track(rel: &str, artist: &str, album: &str, n: u32, year: u32, genre: &str) -> Track {
        Track {
            rel: rel.into(),
            title: rel.rsplit('/').next().unwrap().into(),
            artist: artist.into(),
            album: album.into(),
            genre: genre.into(),
            year: Some(year),
            track: Some(n),
            duration_ms: 200_000,
            added: NOW - 400 * DAY,
            ..Default::default()
        }
    }

    /// 12 artists x 8 songs. Artist 0 is the clear favorite; plays drop off by artist.
    fn library() -> Vec<Track> {
        let mut v = Vec::new();
        for a in 0..12 {
            for s in 0..8 {
                let genre = if a % 2 == 0 { "Rock" } else { "Jazz" };
                v.push(track(&format!("A{a}/Album/{s:02} Song {a}-{s}"), &format!("Artist {a}"), &format!("Album {a}"), s + 1, 1990 + a, genre));
            }
        }
        v
    }

    fn songs(tracks: &[Track]) -> Vec<Song<'_>> {
        tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let a = i / 8;
                let s = i % 8;
                let plays = if a < 4 { ((12 - a) * (8 - s)) as u32 } else { (a % 3) as u32 };
                Song { track: t, rating: if s == 0 && a < 6 { 5 } else { 0 }, plays, last_played: Some(NOW - (30 + i as i64) * DAY), liked: false, skips: SkipStats::default(), banned: false }
            })
            .collect()
    }

    #[test]
    fn skips_bench_rest_and_ban() {
        let t = track("x", "A", "B", 1, 2000, "Rock");
        let mut s = Song { track: &t, rating: 0, plays: 3, last_played: None, liked: false, skips: SkipStats::default(), banned: false };
        assert_eq!(status(&s, NOW), Status::Ok);
        s.skips = SkipStats { since_play: 1, recent: 1, last: Some(NOW - 3 * DAY) };
        assert_eq!(status(&s, NOW), Status::Resting);
        s.skips.last = Some(NOW - 30 * DAY);
        assert_eq!(status(&s, NOW), Status::Ok);
        s.skips.since_play = 3;
        assert_eq!(status(&s, NOW), Status::Benched);
        s.banned = true;
        assert_eq!(status(&s, NOW), Status::Banned);
        let short = Track { duration_ms: 45_000, ..t.clone() };
        let s2 = Song { track: &short, rating: 5, plays: 0, last_played: None, liked: true, skips: SkipStats::default(), banned: false };
        assert_eq!(status(&s2, NOW), Status::TooShort);
    }

    #[test]
    fn skip_counts() {
        let s = SkipStats::from_times(&[NOW - 400 * DAY, NOW - 10 * DAY, NOW - 5 * DAY], Some(NOW - 8 * DAY), NOW);
        assert_eq!(s, SkipStats { since_play: 1, recent: 2, last: Some(NOW - 5 * DAY) });
        assert_eq!(SkipStats::from_times(&[1, 2, 3], None, NOW).since_play, 3);
    }

    #[test]
    fn main_artist_drops_features() {
        let mut t = track("x", "Jay-Z feat. Alicia Keys", "", 1, 2009, "");
        assert_eq!(main_artist(&t), "Jay-Z");
        t.artist = "Daft Punk".into();
        assert_eq!(main_artist(&t), "Daft Punk");
        t.artist = "".into();
        t.album_artist = "Various".into();
        assert_eq!(main_artist(&t), "Various");
    }

    #[test]
    fn favorites_and_seldom() {
        let lib = library();
        let p = Profile::new(songs(&lib), NOW);
        assert_eq!(p.favorites[0], "artist 0");
        assert!(p.favorites.len() >= 4);
        assert!(!p.seldom.is_empty());
        assert!(p.seldom.iter().all(|k| p.artists[k].plays <= 8), "{:?}", p.seldom);
        assert!(!p.seldom.iter().any(|k| p.favorites.contains(k)));
    }

    #[test]
    fn deep_cuts_are_favorites_least_played() {
        let lib = library();
        let p = Profile::new(songs(&lib), NOW);
        let st = station(&p, StationId::DeepCuts, 20, &mut Rng::new(1));
        assert!(!st.picks.is_empty());
        for pk in &st.picks {
            let i = p.songs.iter().position(|s| s.track.rel == pk.rel).unwrap();
            assert!(p.favorites.contains(&p.artist_of(i)), "{}", pk.rel);
            // Among the artist's less-played songs.
            let key = p.artist_of(i);
            let mut plays: Vec<u32> = p.artists[&key].songs.iter().map(|&j| p.songs[j].plays).collect();
            plays.sort_unstable();
            assert!(p.songs[i].plays <= plays[plays.len() / 2].max(1), "{} isn't a deep cut", pk.rel);
            assert!(pk.why.starts_with("Deep cut"));
        }
        // Never two by the same artist in a row when it can be helped.
        let st = station(&p, StationId::HeavyRotation, 20, &mut Rng::new(2));
        let artists: Vec<String> = st.picks.iter().map(|pk| pk.rel.split('/').next().unwrap().to_string()).collect();
        assert!(artists.windows(2).all(|w| w[0] != w[1]), "{artists:?}");
    }

    #[test]
    fn benched_and_banned_songs_never_come_back() {
        let lib = library();
        let mut s = songs(&lib);
        // Artist 0's top songs: one benched by skips, one banned.
        s[0].skips = SkipStats { since_play: 3, recent: 3, last: Some(NOW - 40 * DAY) };
        s[1].banned = true;
        let p = Profile::new(s, NOW);
        for seed in 0..30 {
            let mut rng = Rng::new(seed);
            for id in StationId::ALL {
                let st = station(&p, id, 50, &mut rng);
                assert!(st.picks.iter().all(|pk| pk.rel != lib[0].rel && pk.rel != lib[1].rel), "{id:?}");
            }
            let sh = show(&p, &ShowOptions { sign: None, minutes: 120, seed, history: History::default(), news: Default::default(), sounds: Default::default(), ipod: false });
            assert!(sh.sets.iter().flat_map(|s| &s.picks).all(|pk| pk.rel != lib[0].rel && pk.rel != lib[1].rel));
        }
    }

    #[test]
    fn shows_are_themed_sets_without_repeats() {
        let lib = library();
        let p = Profile::new(songs(&lib), NOW);
        let sh = show(&p, &ShowOptions { sign: None, minutes: 60, seed: 7, history: History::default(), news: Default::default(), sounds: Default::default(), ipod: false });
        assert!(sh.sets.len() >= 4, "{:?}", sh.sets.iter().map(|s| &s.title).collect::<Vec<_>>());
        assert!(sh.duration_ms >= 60 * 60_000);
        let mut seen = HashSet::new();
        for set in &sh.sets {
            assert!((2..=5).contains(&set.picks.len()), "{}", set.title);
            assert!(!set.intro.contains('{'), "unfilled intro: {}", set.intro);
            assert!(!set.why.contains('{') && !set.why.is_empty(), "unfilled why: {}", set.why);
            for pk in &set.picks {
                assert!(seen.insert(pk.rel.clone()), "{} twice", pk.rel);
            }
        }
        // No kind of set twice in a row.
        assert!(sh.sets.windows(2).all(|w| w[0].kind != w[1].kind));
        // Same seed, same show.
        let again = show(&p, &ShowOptions { sign: None, minutes: 60, seed: 7, history: History::default(), news: Default::default(), sounds: Default::default(), ipod: false });
        assert_eq!(sh.sets.iter().map(|s| &s.title).collect::<Vec<_>>(), again.sets.iter().map(|s| &s.title).collect::<Vec<_>>());
        // Several kinds of sets appear across a few shows.
        let kinds: HashSet<String> = (0..10).flat_map(|seed| show(&p, &ShowOptions { sign: None, minutes: 60, seed, history: History::default(), news: Default::default(), sounds: Default::default(), ipod: false }).sets.into_iter().map(|s| s.kind)).collect();
        assert!(kinds.len() >= 6, "{kinds:?}");
    }

    #[test]
    fn shows_remember_what_they_played() {
        let lib = library();
        let p = Profile::new(songs(&lib), NOW);
        let first = show(&p, &ShowOptions { sign: None, minutes: 60, seed: 3, history: History::default(), news: Default::default(), sounds: Default::default(), ipod: false });
        let mut h = History::default();
        h.record(&first, NOW - DAY);
        let fav = |rel: &str| p.songs.iter().any(|s| s.track.rel == rel && (s.rating >= 4 || s.liked));
        for seed in 10..20 {
            let next = show(&p, &ShowOptions { sign: None, minutes: 60, seed, history: h.clone(), news: Default::default(), sounds: Default::default(), ipod: false });
            for set in &next.sets {
                for pk in &set.picks {
                    let before = first.sets.iter().flat_map(|s| &s.picks).any(|q| q.rel == pk.rel);
                    assert!(!before || fav(&pk.rel), "{} came back after a day", pk.rel);
                }
                let rests_long = !matches!(set.theme.split(':').next(), Some("heavy" | "forgotten" | "fresh"));
                assert!(!rests_long || !first.sets.iter().any(|f| f.theme == set.theme), "theme {} came back after a day", set.theme);
                let line_before = first.sets.iter().any(|f| f.line == set.line);
                assert!(!line_before || intros_for(&set.kind) <= first.sets.iter().filter(|f| f.kind == set.kind).count(), "line {} again", set.line);
            }
        }
        // A month later, it can all come back.
        let later = Profile::new(songs(&lib), NOW + 40 * DAY);
        let mut h2 = History::default();
        h2.record(&first, NOW - DAY);
        assert!(!show(&later, &ShowOptions { sign: None, minutes: 60, seed: 3, history: h2.clone(), news: Default::default(), sounds: Default::default(), ipod: false }).sets.is_empty());
        assert_eq!(h2.recent_intros(2).len(), 2);
        h2.record(&first, NOW + 200 * DAY);
        assert_eq!(h2.shows.len(), 1, "old shows are forgotten");
    }

    fn intros_for(kind: &str) -> usize {
        [Kind::Heavy, Kind::TopRated, Kind::DeepCuts, Kind::Forgotten, Kind::Because, Kind::Rediscover, Kind::Fresh, Kind::AlbumRun, Kind::Year, Kind::Decade, Kind::Genre, Kind::Featured, Kind::Collab, Kind::Arc, Kind::Scene, Kind::SameSong, Kind::NewAlbum, Kind::JustOut, Kind::InTheNews, Kind::FeelGood, Kind::Calm, Kind::Feelings, Kind::DarkIntense, Kind::Hopeful, Kind::SignMood, Kind::SignBorn]
            .into_iter()
            .find(|k| k.id() == kind)
            .map_or(0, |k| intros(k).len())
    }

    #[test]
    fn news_sets_come_first() {
        use crate::dj_news::{Headline, NewsCache, Release};
        let lib = library();
        let p = Profile::new(songs(&lib), NOW);
        let today = NOW.div_euclid(DAY);
        let rel = |key: &str, name: &str, title: &str, day: i64| Release { artist_key: key.into(), artist: name.into(), title: title.into(), kind: "Album".into(), day };
        // Coming out in five days.
        let news = NewsCache { releases: vec![rel("artist 2", "Artist 2", "Bright Future", today + 5), rel("nobody", "Nobody", "Not Ours", today + 2)], ..Default::default() };
        let sh = show(&p, &ShowOptions { sign: None, minutes: 60, seed: 1, history: History::default(), news: news.clone(), sounds: Default::default(), ipod: false });
        let first = &sh.sets[0];
        assert_eq!(first.kind, "news_new_album");
        assert!(first.why.contains("Bright Future") && first.why.contains("Artist 2"), "{first:?}");
        assert!(first.picks.iter().all(|pk| pk.rel.starts_with("A2/")), "{first:?}");
        assert!(!first.intro.contains('{'));
        // Played yesterday: it rests a few days, then comes back before release.
        let mut h = History::default();
        h.record(&sh, NOW - DAY);
        assert_ne!(show(&p, &ShowOptions { sign: None, minutes: 60, seed: 1, history: h.clone(), news: news.clone(), sounds: Default::default(), ipod: false }).sets[0].kind, "news_new_album");
        // Out last week, and its songs are in the library ("Album 3").
        let out = NewsCache { releases: vec![rel("artist 3", "Artist 3", "Album 3", today - 4)], ..Default::default() };
        let sh = show(&p, &ShowOptions { sign: None, minutes: 60, seed: 1, history: History::default(), news: out, sounds: Default::default(), ipod: false });
        assert_eq!(sh.sets[0].kind, "news_just_out");
        assert!(sh.sets[0].why.contains("already has Album 3"), "{:?}", sh.sets[0]);
        // A headline from yesterday; a month-old one doesn't count.
        let head = |at: i64| Headline { title: "Artist 4 announce a tour".into(), link: "https://x".into(), source: "Pitchfork".into(), at, artists: vec!["artist 4".into()], summary: "They play twelve cities in the spring.".into() };
        let fresh = NewsCache { headlines: vec![head(NOW - DAY)], ..Default::default() };
        let sh = show(&p, &ShowOptions { sign: None, minutes: 60, seed: 1, history: History::default(), news: fresh, sounds: Default::default(), ipod: false });
        assert_eq!(sh.sets[0].kind, "news_headline");
        assert!(sh.sets[0].why.contains("Artist 4 announce a tour") && sh.sets[0].why.contains("twelve cities"), "{:?}", sh.sets[0]);
        // The written intro says what the news is, too.
        assert!(sh.sets[0].intro.contains("Artist 4 announce a tour"), "{:?}", sh.sets[0].intro);
        let stale = NewsCache { headlines: vec![head(NOW - 30 * DAY)], ..Default::default() };
        assert_ne!(show(&p, &ShowOptions { sign: None, minutes: 60, seed: 1, history: History::default(), news: stale, sounds: Default::default(), ipod: false }).sets[0].kind, "news_headline");
    }

    #[test]
    fn event_and_family_stories() {
        use crate::dj_news::{days_from_civil, ArtistFacts, NewsCache};
        let lib = library();
        let p = Profile::new(songs(&lib), NOW); // 2025-12-02
        let find = |news: &NewsCache, kind: &str| (0..60).flat_map(|seed| show(&p, &ShowOptions { sign: None, minutes: 120, seed, history: History::default(), news: news.clone(), sounds: HashMap::new(), ipod: false }).sets).find(|s| s.kind == kind);
        // Albums from 1995 and 2000 turn 30 and 25 this year.
        let an = find(&NewsCache::default(), "event_anniversary").expect("an anniversary set");
        assert!(an.title == "Album 5 turns 30" || an.title == "Album 10 turns 25", "{an:?}");
        let nums: Vec<u32> = an.picks.iter().map(|pk| lib.iter().find(|t| t.rel == pk.rel).unwrap().track.unwrap()).collect();
        assert!(nums.windows(2).all(|w| w[0] < w[1]), "album order: {nums:?}");
        // A birthday today opens the show; one who died two days ago is remembered.
        let mut news = NewsCache::default();
        news.facts.insert("artist 2".into(), ArtistFacts { person: true, begin: Some(days_from_civil(1960, 12, 2)), ..Default::default() });
        news.facts.insert("artist 4".into(), ArtistFacts { person: true, begin: Some(days_from_civil(1940, 5, 1)), end: Some(days_from_civil(2016, 11, 30)), ..Default::default() });
        // Artist 6 named Artist 8 ("The Artist 8" elsewhere) as an influence;
        // Artist 9 was in the band Artist 10.
        news.facts.insert("artist 6".into(), ArtistFacts { influenced_by: vec!["The Artist 8".into()], ..Default::default() });
        news.facts.insert("artist 10".into(), ArtistFacts { members: vec!["Artist 9".into(), "Nobody".into()], ..Default::default() });
        let first = show(&p, &ShowOptions { sign: None, minutes: 60, seed: 3, history: History::default(), news: news.clone(), sounds: HashMap::new(), ipod: false });
        let b = &first.sets[0];
        assert_eq!(b.kind, "event_born", "{:?}", first.sets.iter().map(|s| &s.kind).collect::<Vec<_>>());
        assert_eq!(b.title, "Happy birthday, Artist 2");
        assert!(b.intro.contains("on this day in 1960") && b.why.contains("65 years") && !b.intro.contains("  "), "{b:?}");
        assert!(b.picks.iter().all(|pk| pk.rel.starts_with("A2/")));
        let r = find(&news, "event_remembering").expect("a remembering set");
        assert!(r.intro.contains("November 30, 2016") && r.title == "Remembering Artist 4", "{r:?}");
        let roots = find(&news, "story_roots").expect("a roots set");
        assert_eq!(roots.title, "From Artist 8 to Artist 6");
        assert!(roots.picks[0].rel.starts_with("A8/") && roots.picks.last().unwrap().rel.starts_with("A6/"), "{roots:?}");
        let fam = find(&news, "story_family").expect("a family-tree set");
        assert_eq!(fam.title, "Artist 9, in and out of Artist 10");
        assert!(fam.picks[0].rel.starts_with("A10/") && fam.picks.last().unwrap().rel.starts_with("A9/") && fam.why.contains("member of Artist 10"), "{fam:?}");
        // A year later than a birthday window: no birthday set.
        let late = Profile::new(songs(&lib), NOW + 20 * DAY);
        assert!(!(0..20).any(|seed| show(&late, &ShowOptions { sign: None, minutes: 60, seed, history: History::default(), news: news.clone(), sounds: HashMap::new(), ipod: false }).sets.iter().any(|s| s.kind == "event_born")));
    }

    #[test]
    fn mood_and_sign_sets() {
        use crate::dj_news::NewsCache;
        let mut lib = library();
        // By what's heard alone: no genre that leans one way or the other.
        lib.iter_mut().for_each(|t| t.genre = "Rock".into());
        let p = Profile::new(songs(&lib), NOW);
        // Even artists sound bright and lively; odd ones dark; loudness and
        // busyness vary with the song number (louder songs sound brighter too).
        let mut sounds = HashMap::new();
        for (i, t) in lib.iter().enumerate() {
            let (a, s) = (i / 8, i % 8);
            let bright = a % 2 == 0;
            sounds.insert(
                t.rel.to_lowercase(),
                Sound { key: 0, loudness_db: -30.0 + 3.0 * s as f32, onset_rate: 1.0 + s as f32 * 0.5, tempo: if bright { 128.0 } else { 80.0 }, beat_strength: 0.5, brightness: if bright { 1800.0 } else { 900.0 } + 200.0 * s as f32, mode: if bright { 0.4 } else { -0.4 } + (a as f32) * 0.01, build_db: if s == 7 { 8.0 } else { 0.0 }, dynamics_db: 10.0, feel: None },
            );
        }
        let mood = mood_map(&p, &sounds, &crate::dj_style::of_songs(&p));
        assert!(mood.iter().all(Option::is_some));
        let bright_val = mood[0].unwrap().0;
        let dark_val = mood[8].unwrap().0;
        assert!(bright_val > 0.5 && dark_val < 0.5, "{bright_val} {dark_val}");
        let mut seen: HashMap<String, DjSet> = HashMap::new();
        for seed in 0..40 {
            for set in show(&p, &ShowOptions { sign: Some(Sign::Scorpio), minutes: 120, seed, history: History::default(), news: NewsCache::default(), sounds: sounds.clone(), ipod: false }).sets {
                seen.entry(set.kind.clone()).or_insert(set);
            }
        }
        let dark_artist = |rel: &str| rel[1..].split('/').next().unwrap().parse::<usize>().unwrap() % 2 == 1;
        let fg = seen.get("mood_feel_good").expect("feel-good set");
        assert!(fg.picks.iter().all(|pk| !dark_artist(&pk.rel)), "{fg:?}");
        let sc = seen.get("sign_mood").expect("sign set");
        assert!(sc.picks.iter().all(|pk| dark_artist(&pk.rel)) && sc.why.contains("Scorpio"), "{sc:?}");
        assert!(!sc.intro.contains('{'), "{sc:?}");
        let hope = seen.get("mood_hopeful").expect("hopeful set");
        let vals: Vec<f64> = hope.picks.iter().map(|pk| mood[lib.iter().position(|t| t.rel == pk.rel).unwrap()].unwrap().0).collect();
        assert!(vals.windows(2).all(|w| w[0] < w[1]), "{vals:?}");
        assert!(seen.contains_key("mood_feelings") || seen.contains_key("mood_calm") || seen.contains_key("mood_dark"));
        // Without analysis there are no mood sets.
        let plain: HashSet<String> = (0..20).flat_map(|seed| show(&p, &ShowOptions { sign: None, minutes: 120, seed, history: History::default(), news: NewsCache::default(), sounds: HashMap::new(), ipod: false }).sets.into_iter().map(|s| s.kind)).collect();
        assert!(!plain.iter().any(|k| k.starts_with("mood") || k == "sign_mood"), "{plain:?}");
        // Artists born under Scorpio.
        let mut news = NewsCache::default();
        news.born.insert("artist 1".into(), Some((11, 2)));
        news.born.insert("artist 3".into(), Some((10, 30)));
        news.born.insert("artist 5".into(), Some((3, 1)));
        news.born.insert("artist 7".into(), None);
        let born = (0..40)
            .flat_map(|seed| show(&p, &ShowOptions { sign: Some(Sign::Scorpio), minutes: 120, seed, history: History::default(), news: news.clone(), sounds: HashMap::new(), ipod: false }).sets)
            .find(|s| s.kind == "sign_born")
            .expect("a Scorpio-born set");
        assert!(born.picks.iter().all(|pk| pk.rel.starts_with("A1/") || pk.rel.starts_with("A3/")), "{born:?}");
        assert!(born.why.contains("Artist 1") && born.why.contains("Artist 3"), "{born:?}");
        // A Scorpio set every day, all year: one in the first show of the day.
        let opts = |history: History| ShowOptions { sign: Some(Sign::Scorpio), minutes: 60, seed: 5, history, news: NewsCache::default(), sounds: sounds.clone(), ipod: false };
        let first = show(&p, &opts(History::default()));
        assert!(first.sets.iter().take(2).any(|s| s.kind.starts_with("sign_")), "{:?}", first.sets.iter().map(|s| &s.kind).collect::<Vec<_>>());
        let mut h = History::default();
        h.record(&first, NOW - 3600);
        let has = |sh: &Show| sh.sets.iter().any(|s| s.kind.starts_with("sign_"));
        assert!(!show(&p, &opts(h.clone())).sets.iter().take(1).any(|s| s.kind.starts_with("sign_")));
        // Shows written to the iPod don't use up the app's, and the other
        // way round; each iPod sync opens with one.
        let mut hi = History::default();
        hi.record_ipod(&first, NOW - 3600);
        assert!(has(&show(&p, &opts(hi.clone()))), "an iPod sync doesn't use up the app's Scorpio set");
        let ipod = |history: History| ShowOptions { ipod: true, ..opts(history) };
        assert!(has(&show(&p, &ipod(h.clone()))), "nor the other way round");
        assert!(has(&show(&p, &ipod(hi.clone()))), "a new sync an hour later gets one");
        hi.record_ipod(&first, NOW - 60);
        assert!(!show(&p, &ipod(hi)).sets.iter().take(1).any(|s| s.kind.starts_with("sign_")), "only the first show of a sync");
        // A new day (13 hours on) brings another.
        let mut later = History::default();
        later.record(&first, NOW - 13 * 3600);
        assert!(has(&show(&p, &opts(later))));
        let daily = sign_daily(&p, &opts(History::default()), 12);
        assert!(daily.len() >= 8 && daily.iter().all(|pk| dark_artist(&pk.rel)), "{daily:?}");
        // Scorpio season.
        assert!(sign_season(Sign::Scorpio, crate::dj_news::days_from_civil(2026, 11, 1) * DAY));
        assert!(!sign_season(Sign::Scorpio, crate::dj_news::days_from_civil(2026, 12, 6) * DAY));
        // No sign chosen: no sign sets and no daily mix.
        let none = |history: History| ShowOptions { sign: None, ..opts(history) };
        assert!(!(0..10).any(|seed| show(&p, &ShowOptions { seed, ..none(History::default()) }).sets.iter().any(|s| s.kind.starts_with("sign_"))));
        assert!(sign_daily(&p, &none(History::default()), 12).is_empty());
        // Another sign: its own words, and artists born under it.
        let fire = (0..40)
            .flat_map(|seed| show(&p, &ShowOptions { sign: Some(Sign::Leo), seed, minutes: 120, ..opts(History::default()) }).sets)
            .find(|s| s.kind == "sign_mood")
            .expect("a Leo set");
        assert!(fire.title.starts_with("Leo:") && fire.why.contains("Leo") && !fire.why.contains("Scorpio") && !fire.intro.contains('{'), "{fire:?}");
    }

    #[test]
    fn sets_go_by_feel_once_songs_have_been_heard() {
        use crate::dj_feel::tests::like;
        use crate::dj_news::NewsCache;
        let lib: Vec<Track> = (0..400).map(|i| track(&format!("A{}/{i}.mp3", i % 50), &format!("Artist {}", i % 50), &format!("Song {i}"), 1, 1990 + (i / 50) as u32, "Rock")).collect();
        let p = Profile::new(songs(&lib), NOW);
        // Every ten artists share a sound, whatever the year.
        let feels = ["sign/scorpio/velvet", "sign/scorpio/shadow", "tone/funky", "tone/joyful", "tone/stately"];
        let group = |rel: &str| rel[1..].split('/').next().unwrap().parse::<usize>().unwrap() % 5;
        let sounds: HashMap<String, Sound> = lib.iter().map(|t| (t.rel.to_lowercase(), Sound { loudness_db: -20.0, feel: Some(like(feels[group(&t.rel)])), ..Default::default() })).collect();
        let opts = |seed: u64, history: History| ShowOptions { sign: Some(Sign::Scorpio), minutes: 120, seed, history, news: NewsCache::default(), sounds: sounds.clone(), ipod: false };
        let (mut sides, mut same, mut all) = (HashSet::new(), 0, 0);
        for seed in 0..30 {
            for set in show(&p, &opts(seed, History::default())).sets {
                assert!(!set.intro.contains('{') && !set.why.contains('{'), "{set:?}");
                if set.kind == "sign_mood" {
                    let name = set.title.strip_prefix("Scorpio: ").expect("a side in the title").to_string();
                    assert!(set.intro.contains(&lower_the(&name)) && set.why.contains(&name), "{set:?}");
                    if name == "The Velvet Devotee" {
                        assert!(set.picks.iter().all(|k| group(&k.rel) == 0), "{set:?}");
                    }
                    sides.insert(name);
                } else if set.kind == "year" {
                    all += 1;
                    same += usize::from(set.picks.iter().all(|k| group(&k.rel) == group(&set.picks[0].rel)));
                }
            }
        }
        assert!(sides.len() >= 7, "{sides:?}");
        assert!(all > 0 && same * 10 >= all * 9, "{same} of {all} year sets hold together");
        // The next days bring other sides.
        let mut h = History::default();
        let mut seen = Vec::new();
        for day in 0..8 {
            let sh = show(&p, &opts(99 + day, h.clone()));
            if let Some(s) = sh.sets.iter().find(|s| s.kind == "sign_mood") {
                assert!(day > 3 || !seen.contains(&s.theme), "{} again after {seen:?}", s.theme);
                seen.push(s.theme.clone());
            }
            h.record(&sh, NOW - (8 - day as i64) * DAY);
        }
        assert!(seen.len() >= 4, "{seen:?}");
        // The listener's own lanes, and less of what they avoid.
        let mut mine = Profile::new(songs(&lib), NOW);
        mine.taste.lanes = vec![crate::dj_taste::Lane { name: "Big rooms".into(), artists: vec!["Artist 4".into(), "Nobody here".into()], say: "Strings and all.".into() }];
        mine.taste.avoid = vec!["club".into()];
        let lane = (0..20).flat_map(|s| show(&mine, &opts(s, History::default())).sets).find(|s| s.kind == "lane").expect("a lane set");
        assert!(lane.title == "Big rooms" && lane.picks.iter().all(|k| group(&k.rel) == 4) && !lane.intro.contains('{'), "{lane:?}");
        let daily = sign_daily(&p, &opts(1, History::default()), 15);
        assert!(daily.len() >= 10 && daily[0].why.starts_with("Scorpio daily · The "), "{daily:?}");
    }

    #[test]
    fn guests_and_titles() {
        let mut t = track("x", "Dr. Dre feat. Snoop Dogg & Nate Dogg", "A", 1, 1999, "Hip Hop");
        assert_eq!(guests(&t), vec!["Snoop Dogg", "Nate Dogg"]);
        t.artist = "Santana".into();
        t.title = "Smooth (feat. Rob Thomas)".into();
        assert_eq!(guests(&t), vec!["Rob Thomas"]);
        t.title = "Dancing with Myself".into();
        assert!(guests(&t).is_empty());
        assert_eq!(title_key("Hurt (Remastered 2002) "), "hurt");
        assert_eq!(title_key("All Along the Watchtower - Live"), "all along the watchtower");
    }

    #[test]
    fn story_sets_tell_their_reason() {
        let mut lib = library();
        let mut add = |rel: &str, artist: &str, title: &str, year: u32, genre: &str| {
            let mut t = track(rel, artist, &format!("{artist} album"), 1, year, genre);
            t.title = title.into();
            lib.push(t);
        };
        // A guest on three artists' songs; two of those artists also solo.
        add("g/1", "Host One feat. The Guest", "Guest Spot One", 2001, "Soul");
        add("g/2", "Host Two feat. The Guest", "Guest Spot Two", 2003, "Soul");
        add("g/3", "Host Three", "Guest Spot Three (feat. The Guest)", 2002, "Soul");
        add("g/4", "The Guest", "Guest Alone", 2002, "Soul");
        add("g/5", "Host One", "Host One Alone", 2000, "Soul");
        // Same song, three artists.
        add("c/1", "Old Singer", "Blowin In The Wind", 1963, "Folk");
        add("c/2", "New Singer", "Blowin' in the Wind (Live)", 1995, "Folk");
        add("c/3", "Third Singer", "Blowin In The Wind - Remastered", 2010, "Folk");
        // An artist with a long career.
        for (k, y) in [1980, 1986, 1992, 1999, 2006].into_iter().enumerate() {
            add(&format!("l/{k}"), "Long Career", &format!("Era {k}"), y, "Pop");
        }
        let mut s = songs(&lib);
        for x in s.iter_mut().skip(96) {
            x.rating = 4;
        }
        let p = Profile::new(s, NOW);
        let mut kinds: HashMap<String, DjSet> = HashMap::new();
        for seed in 0..60 {
            for set in show(&p, &ShowOptions { sign: None, minutes: 120, seed, history: History::default(), news: Default::default(), sounds: Default::default(), ipod: false }).sets {
                kinds.entry(set.kind.clone()).or_insert(set);
            }
        }
        let f = kinds.get("story_featured").expect("a featuring set");
        assert!(f.picks.iter().all(|pk| pk.rel.starts_with("g/")) && f.why.contains("The Guest"), "{f:?}");
        let c = kinds.get("story_collab").expect("a collaboration set");
        assert_eq!(c.picks.len(), 3);
        assert!(c.why.contains(" made ") && !c.intro.contains('{'), "{c:?}");
        let same = kinds.get("story_same_song").expect("a same-song set");
        assert!(same.picks.iter().all(|pk| pk.rel.starts_with("c/")) && same.picks.windows(2).all(|w| w[0].rel < w[1].rel), "{same:?}");
        let arc = kinds.get("story_arc").expect("an arc set");
        assert!(arc.picks.iter().all(|pk| pk.rel.starts_with("l/")) && arc.why.contains(" years apart"), "{arc:?}");
        assert!(arc.picks.windows(2).all(|w| w[0].rel < w[1].rel), "in order: {arc:?}");
        assert!(kinds.contains_key("story_scene"), "{:?}", kinds.keys());
    }

    #[test]
    fn year_set_titles() {
        let lib = library();
        let p = Profile::new(songs(&lib), NOW);
        let titles: Vec<String> = (0..20).flat_map(|seed| show(&p, &ShowOptions { sign: None, minutes: 60, seed, history: History::default(), news: Default::default(), sounds: Default::default(), ipod: false }).sets.into_iter().map(|s| s.title)).collect();
        assert!(titles.iter().any(|t| t.starts_with("Deep cuts: Artist")), "{titles:?}");
        assert!(titles.iter().any(|t| t.starts_with("A trip to the '") || t.contains(" from 19") || t.starts_with("A Rock run") || t.starts_with("A Jazz run")), "{titles:?}");
    }

    #[test]
    fn log_skips_need_the_next_song_to_start() {
        let log = "# Started\n\
            1000:200000:200000:/<HDD0>/Music/a.flac\n\
            1010:9000:200000:/<HDD0>/Music/b.flac\n\
            1210:200000:200000:/<HDD0>/Music/c.flac\n\
            1300:60000:200000:/<HDD0>/Music/d.flac\n\
            9000:30000:200000:/<HDD0>/Music/d.flac\n";
        let rows = parse_log(log);
        let l = listens_from_rows(&rows);
        let got: Vec<(&str, bool)> = l.iter().map(|x| (x.path.rsplit('/').next().unwrap(), x.skipped)).collect();
        // b was skipped (c started right away); d at 1300 was the iPod
        // switching off; d at 9000 is the last line, so it's not known.
        assert_eq!(got, vec![("a.flac", false), ("b.flac", true), ("c.flac", false)]);
        assert!(is_skip(10_000, 200_000));
        assert!(!is_skip(250_000, 900_000));
    }

    #[test]
    fn intro_filling() {
        assert_eq!(fill("Back to 1997. {n} songs, starting with {first}.", &[("n", "four"), ("first", "The Story of O.J.")]), "Back to 1997. Four songs, starting with The Story of O.J.");
        assert_eq!(fill("{first_artist} is next.", &[("first_artist", "k.d. lang")]), "k.d. lang is next.");
    }

    #[test]
    fn dates() {
        assert_eq!(month_year(0), "January 1970");
        assert_eq!(month_year(NOW), "December 2025");
        assert_eq!(month_day(NOW), "December 2");
    }
}

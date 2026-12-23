//! What the car screen (Android Auto) lists and what a spoken request means.
//!
//! A driver gets short lists: the car cuts long ones off while moving, so
//! artists and albums are split by first letter. Everything here works on
//! plain song lists; `src-tauri/src/car.rs` turns it into menu items.

use crate::library::{fold, Track};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The most rows worth offering a driver in one list.
pub const LONG_LIST: usize = 60;

pub fn artist_of(t: &Track) -> &str {
    if t.album_artist.is_empty() { &t.artist } else { &t.album_artist }
}

pub fn album_key(t: &Track) -> String {
    format!("{}\u{1f}{}", artist_of(t).to_lowercase(), t.album.to_lowercase())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    /// Its songs, in disc and track order.
    pub rels: Vec<String>,
    /// When its newest song was added.
    pub added: i64,
}

/// Albums in shelf order (artist, then year), only `artist`'s if given.
pub fn albums(tracks: &[Track], artist: Option<&str>) -> Vec<Album> {
    type Songs = Vec<(u32, u32, String)>;
    let only = artist.map(str::to_lowercase);
    let mut m: BTreeMap<String, (Album, Songs)> = BTreeMap::new();
    for t in tracks.iter().filter(|t| !t.album.is_empty()) {
        if only.as_ref().is_some_and(|a| artist_of(t).to_lowercase() != *a) {
            continue;
        }
        let key = album_key(t);
        let (a, songs) = m.entry(key.clone()).or_insert_with(|| {
            (Album { key, title: t.album.clone(), artist: artist_of(t).to_string(), year: t.year, rels: vec![], added: t.added }, vec![])
        });
        a.added = a.added.max(t.added);
        songs.push((t.disc.unwrap_or(1), t.track.unwrap_or(0), t.rel.clone()));
    }
    let mut v: Vec<Album> = m
        .into_values()
        .map(|(mut a, mut songs)| {
            songs.sort();
            a.rels = songs.into_iter().map(|s| s.2).collect();
            a
        })
        .collect();
    v.sort_by_key(|a| (a.artist.to_lowercase(), a.year, a.title.to_lowercase()));
    v
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub songs: usize,
    /// A song whose cover stands for it.
    pub art: String,
}

fn grouped<'a>(items: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Group> {
    let mut m: BTreeMap<String, Group> = BTreeMap::new();
    for (name, rel) in items {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        m.entry(fold(name)).or_insert_with(|| Group { name: name.to_string(), songs: 0, art: rel.to_string() }).songs += 1;
    }
    let mut v: Vec<Group> = m.into_values().collect();
    v.sort_by_cached_key(|g| sort_name(&g.name));
    v
}

pub fn artists(tracks: &[Track]) -> Vec<Group> {
    grouped(tracks.iter().map(|t| (artist_of(t), t.rel.as_str())))
}

fn genres_of(t: &Track) -> impl Iterator<Item = &str> {
    t.genre.split([';', '\0']).map(str::trim).filter(|g| !g.is_empty())
}

pub fn genres(tracks: &[Track]) -> Vec<Group> {
    grouped(tracks.iter().flat_map(|t| genres_of(t).map(move |g| (g, t.rel.as_str()))))
}

pub fn songs_by(tracks: &[Track], artist: &str) -> Vec<String> {
    let a = fold(artist);
    tracks.iter().filter(|t| fold(artist_of(t)) == a || fold(&t.artist) == a).map(|t| t.rel.clone()).collect()
}

pub fn songs_in_genre(tracks: &[Track], genre: &str) -> Vec<String> {
    let g = fold(genre.trim());
    tracks.iter().filter(|t| genres_of(t).any(|x| fold(x) == g)).map(|t| t.rel.clone()).collect()
}

/// How a name sorts and which letter it's under: "The Beatles" with the Bs.
fn sort_name(name: &str) -> String {
    let f = fold(name);
    let f = f.trim_start_matches(|c: char| !c.is_alphanumeric());
    f.strip_prefix("the ").unwrap_or(f).to_string()
}

/// "A" to "Z", or "#" for everything else.
pub fn letter(name: &str) -> char {
    match sort_name(name).chars().next() {
        Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase(),
        _ => '#',
    }
}

/// The letters in use and how many names each has, A to Z and then "#".
pub fn letters<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(char, usize)> {
    let mut m: BTreeMap<(bool, char), usize> = BTreeMap::new();
    for n in names {
        let l = letter(n);
        *m.entry((l == '#', l)).or_default() += 1;
    }
    m.into_iter().map(|((_, l), n)| (l, n)).collect()
}

/// Something the listener chose to play: a whole artist or one album.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "name")]
pub enum Pick {
    Artist(String),
    Album(String),
}

/// What a set of songs just played stands for: an album, else an artist,
/// else nothing in particular (a playlist, a mix).
pub fn pick_of(tracks: &[Track], rels: &[String]) -> Option<Pick> {
    let wanted: HashSet<&str> = rels.iter().map(String::as_str).collect();
    let mut found = tracks.iter().filter(|t| wanted.contains(t.rel.as_str()));
    let first = found.next()?;
    let (artist, album) = (fold(artist_of(first)), album_key(first));
    let (mut one_album, mut n) = (!first.album.is_empty(), 1);
    for t in found {
        if fold(artist_of(t)) != artist {
            return None;
        }
        one_album &= album_key(t) == album;
        n += 1;
    }
    match (one_album && n > 1, artist.is_empty()) {
        (true, _) => Some(Pick::Album(album)),
        (false, false) => Some(Pick::Artist(artist_of(first).to_string())),
        _ => None,
    }
}

/// The artists to offer first: the ones picked lately (newest first), then
/// the ones heard lately (`heard` is songs played, newest first).
pub fn recent_artists(tracks: &[Track], picks: &[Pick], heard: &[String], max: usize) -> Vec<String> {
    let by_rel: HashMap<String, &Track> = tracks.iter().map(|t| (t.rel.to_lowercase(), t)).collect();
    let by_album: HashMap<String, &Track> = tracks.iter().filter(|t| !t.album.is_empty()).map(|t| (album_key(t), t)).collect();
    let have: HashSet<String> = tracks.iter().map(|t| fold(artist_of(t))).collect();
    let picked = picks.iter().filter_map(|p| match p {
        Pick::Artist(a) => have.contains(&fold(a)).then(|| a.clone()),
        Pick::Album(k) => by_album.get(k).map(|t| artist_of(t).to_string()),
    });
    let played = heard.iter().filter_map(|r| by_rel.get(&r.to_lowercase()).map(|t| artist_of(t).to_string()));
    let mut seen = HashSet::new();
    picked.chain(played).filter(|a| !a.is_empty() && seen.insert(fold(a))).take(max).collect()
}

/// Album keys, the same way.
pub fn recent_albums(tracks: &[Track], picks: &[Pick], heard: &[String], max: usize) -> Vec<String> {
    let by_rel: HashMap<String, &Track> = tracks.iter().map(|t| (t.rel.to_lowercase(), t)).collect();
    let picked = picks.iter().filter_map(|p| match p {
        Pick::Album(k) => Some(k.clone()),
        Pick::Artist(_) => None,
    });
    let played = heard.iter().filter_map(|r| by_rel.get(&r.to_lowercase()).filter(|t| !t.album.is_empty()).map(|t| album_key(t)));
    let have: HashSet<String> = tracks.iter().filter(|t| !t.album.is_empty()).map(album_key).collect();
    let mut seen = HashSet::new();
    picked.chain(played).filter(|k| have.contains(k) && seen.insert(k.clone())).take(max).collect()
}

/// What a spoken request asks for, once the filler words are gone.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Nothing in particular ("play music").
    Anything,
    /// The DJ.
    Dj,
    /// The newest podcast episodes.
    News,
    /// Songs with at least this many stars ("my favorites", "five star songs").
    Stars(u8),
    /// The whole library, shuffled.
    Everything,
    /// A name to look for, and the artist when they said one ("Hurt by Johnny Cash").
    Named { name: String, by: Option<String> },
}

/// Lower-case words without accents or punctuation.
pub fn words(s: &str) -> Vec<String> {
    let s = fold(s).replace(['\'', '\u{2019}'], "").replace('&', " and ");
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Understand "shuffle some Radiohead on eSync".
pub fn understand(query: &str) -> Ask {
    let mut w = words(query);
    for tail in [&["on", "esync"][..], &["in", "esync"], &["on", "e", "sync"], &["using", "esync"], &["please"]] {
        if w.ends_with(&tail.iter().map(|s| s.to_string()).collect::<Vec<_>>()) {
            w.truncate(w.len() - tail.len());
        }
    }
    for lead in [&["listen", "to"][..], &["put", "on"], &["play"], &["start"], &["shuffle"], &["some"]] {
        if w.len() > lead.len() && w.iter().zip(lead).all(|(a, b)| a == b) {
            w.drain(..lead.len());
        }
    }
    let q = w.join(" ");
    match q.as_str() {
        "" | "play" | "shuffle" | "start" | "music" | "my music" | "something" | "songs" | "esync" => return Ask::Anything,
        "dj" | "the dj" | "my dj" | "ai dj" | "a dj show" | "dj show" | "the dj show" | "a new dj show" | "new dj show" => return Ask::Dj,
        "news" | "the news" | "podcasts" | "my podcasts" | "the latest news" => return Ask::News,
        "everything" | "all songs" | "all my songs" | "all my music" | "my library" | "my whole library" => return Ask::Everything,
        "favorites" | "my favorites" | "favourites" | "my favourites" | "my favorite songs" | "my favourite songs" => return Ask::Stars(4),
        "five star songs" | "5 star songs" | "my five star songs" | "my 5 star songs" => return Ask::Stars(5),
        "four star songs" | "4 star songs" | "my four star songs" | "my 4 star songs" => return Ask::Stars(4),
        _ => {}
    }
    for lead in ["songs by ", "music by ", "something by ", "music from ", "the album ", "album ", "the song ", "the artist ", "artist ", "the playlist ", "playlist ", "my playlist "] {
        if let Some(rest) = q.strip_prefix(lead) {
            return Ask::Named { name: rest.to_string(), by: None };
        }
    }
    if let Some(list) = q.strip_suffix(" playlist") {
        return Ask::Named { name: list.strip_prefix("my ").unwrap_or(list).to_string(), by: None };
    }
    let q = q.strip_suffix(" music").unwrap_or(&q);
    // The last " by ": "Stand by Me by Ben E. King". ("Stand by Me" alone is
    // tried whole first; see [`find`].)
    let by = q.rsplit_once(" by ").map(|(_, a)| a.to_string());
    Ask::Named { name: q.to_string(), by }
}

/// How well `name` answers `want`: 3 the same, 2 starts with it, 1 has all
/// its words, 0 no match. "Air" doesn't match "Fairport Convention".
pub fn score(name: &str, want: &[String]) -> u8 {
    if want.is_empty() {
        return 0;
    }
    let strip = |v: &[String]| -> Vec<String> {
        match v.split_first() {
            Some((the, rest)) if the == "the" && !rest.is_empty() => rest.to_vec(),
            _ => v.to_vec(),
        }
    };
    let (n, w) = (strip(&words(name)), strip(want));
    if n == w || n.concat() == w.concat() {
        3
    } else if n.starts_with(&w) {
        2
    } else if w.iter().all(|x| n.contains(x)) {
        1
    } else {
        0
    }
}

/// What a search can turn up.
#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    Artist(Group),
    Album(Album),
    /// By library path.
    Song(String),
    Genre(Group),
    /// One of the names given to [`find`], by position.
    Extra(usize),
}

/// Search the library, best match first. `extra` are other things by name
/// (playlists, DJ stations, podcasts). An exact name wins, whatever it is;
/// between equals it's artist, playlist, album, song, genre.
pub fn find(tracks: &[Track], extra: &[String], name: &str, by: Option<&str>, max: usize) -> Vec<Hit> {
    let want = words(name);
    if want.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(u8, u8, Hit)> = vec![];
    for g in artists(tracks) {
        match score(&g.name, &want) {
            0 => {}
            s => hits.push((s, 5, Hit::Artist(g))),
        }
    }
    for (i, n) in extra.iter().enumerate() {
        match score(n, &want) {
            0 => {}
            s => hits.push((s, 4, Hit::Extra(i))),
        }
    }
    // "Hurt by Johnny Cash": the title and the artist, each on its own.
    let split = by.map(|a| {
        let title = words(name);
        let artist = words(a);
        (title[..title.len().saturating_sub(artist.len() + 1)].to_vec(), artist)
    });
    let titled = |title: &str, artist: &str| -> u8 {
        let whole = score(title, &want);
        let parts = split.as_ref().map_or(0, |(t, a)| if score(artist, a) > 0 { score(title, t) } else { 0 });
        // "Radiohead Creep": both in one go.
        let name = words(title);
        let both = u8::from(want.iter().any(|w| name.contains(w)) && score(artist, &want) == 0 && score(&format!("{artist} {title}"), &want) > 0);
        whole.max(parts).max(both)
    };
    for a in albums(tracks, None) {
        match titled(&a.title, &a.artist) {
            0 => {}
            s => hits.push((s, 3, Hit::Album(a))),
        }
    }
    for t in tracks {
        match titled(&t.title, &t.artist) {
            0 => {}
            s => hits.push((s, 2, Hit::Song(t.rel.clone()))),
        }
    }
    for g in genres(tracks) {
        match score(&g.name, &want) {
            0 => {}
            s => hits.push((s, 1, Hit::Genre(g))),
        }
    }
    hits.sort_by_key(|h| std::cmp::Reverse((h.0, h.1)));
    hits.into_iter().take(max).map(|h| h.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(artist: &str, album: &str, title: &str, n: u32) -> Track {
        Track { rel: format!("{artist}/{album}/{n:02} - {title}.flac"), artist: artist.into(), album: album.into(), title: title.into(), track: Some(n), genre: "Rock; Alternative".into(), ..Default::default() }
    }

    fn lib() -> Vec<Track> {
        vec![
            t("Radiohead", "Pablo Honey", "Creep", 2),
            t("Radiohead", "Pablo Honey", "You", 1),
            t("Radiohead", "OK Computer", "Airbag", 1),
            t("Fairport Convention", "Liege & Lief", "Matty Groves", 1),
            t("Air", "Moon Safari", "Sexy Boy", 2),
            t("The Beatles", "Help!", "Help!", 1),
            t("Beyoncé", "Lemonade", "Formation", 1),
            t("Ben E. King", "Best Of", "Stand by Me", 1),
            t("Johnny Cash", "American IV", "Hurt", 2),
            t("Nine Inch Nails", "The Downward Spiral", "Hurt", 14),
        ]
    }

    fn best(q: &str) -> Option<Hit> {
        let extra = vec!["Road Trip".to_string(), "Deep Cuts".to_string()];
        match understand(q) {
            Ask::Named { name, by } => find(&lib(), &extra, &name, by.as_deref(), 10).into_iter().next(),
            a => panic!("{q}: {a:?}"),
        }
    }

    fn song(h: Option<Hit>) -> String {
        match h {
            Some(Hit::Song(r)) => r,
            h => panic!("not a song: {h:?}"),
        }
    }

    #[test]
    fn spoken_requests() {
        for q in ["", "music", "play some music", "play music on eSync"] {
            assert_eq!(understand(q), Ask::Anything, "{q}");
        }
        assert_eq!(understand("start the DJ"), Ask::Dj);
        assert_eq!(understand("play the news on eSync"), Ask::News);
        assert_eq!(understand("shuffle my favorites"), Ask::Stars(4));
        assert_eq!(understand("play my five star songs"), Ask::Stars(5));
        assert!(matches!(best("shuffle some Radiohead on eSync"), Some(Hit::Artist(g)) if g.name == "Radiohead"));
        assert!(matches!(best("songs by the Beatles"), Some(Hit::Artist(g)) if g.name == "The Beatles"));
        assert!(matches!(best("Beyonce"), Some(Hit::Artist(_))));
        assert!(matches!(best("my road trip playlist"), Some(Hit::Extra(0))));
        assert!(matches!(best("deep cuts"), Some(Hit::Extra(1))));
        assert!(matches!(best("the album OK Computer"), Some(Hit::Album(a)) if a.title == "OK Computer"));
        assert!(matches!(best("alternative music"), Some(Hit::Genre(_))));
        assert!(song(best("Hurt by Johnny Cash")).contains("Johnny Cash"));
        assert!(song(best("hurt by nine inch nails")).contains("Nine Inch"));
        assert!(song(best("Stand by Me")).contains("Stand by Me"));
        assert!(song(best("Stand by Me by Ben E King")).contains("Stand by Me"));
        assert!(song(best("Radiohead Creep")).contains("Creep"));
        assert!(matches!(best("listen to Air"), Some(Hit::Artist(_))));
        assert!(best("zzz").is_none());
    }

    #[test]
    fn whole_words_only() {
        let h = find(&lib(), &[], "air", None, 10);
        assert!(matches!(&h[0], Hit::Artist(g) if g.name == "Air"));
        assert_eq!(h.len(), 1, "{h:?}");
    }

    #[test]
    fn letters_and_lists() {
        let a = artists(&lib());
        let names: Vec<&str> = a.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Air", "The Beatles", "Ben E. King", "Beyoncé", "Fairport Convention", "Johnny Cash", "Nine Inch Nails", "Radiohead"]);
        assert_eq!(letters(names.iter().copied().chain(["50 Cent", "방탄소년단"]))[..2], [('A', 1), ('B', 3)]);
        assert_eq!(letters(["50 Cent", "Abba"].into_iter()), [('A', 1), ('#', 1)]);
        assert_eq!(albums(&lib(), Some("radiohead")).len(), 2);
        assert_eq!(albums(&lib(), Some("Radiohead")).iter().find(|a| a.title == "Pablo Honey").unwrap().rels[0], "Radiohead/Pablo Honey/01 - You.flac");
        assert_eq!(songs_in_genre(&lib(), "alternative").len(), 10);
        assert_eq!(songs_by(&lib(), "beyonce").len(), 1);
    }

    #[test]
    fn picks_come_before_what_the_dj_played() {
        let l = lib();
        let rels = |a: &str| songs_by(&l, a);
        assert_eq!(pick_of(&l, &rels("Radiohead")), Some(Pick::Artist("Radiohead".into())));
        let album = albums(&l, Some("Radiohead")).remove(0);
        let two = albums(&l, Some("Radiohead")).into_iter().find(|a| a.rels.len() == 2).unwrap();
        assert_eq!(album.artist, "Radiohead");
        assert_eq!(pick_of(&l, &two.rels), Some(Pick::Album(two.key.clone())));
        assert_eq!(pick_of(&l, &l.iter().map(|t| t.rel.clone()).collect::<Vec<_>>()), None);
        let heard = vec![rels("Air")[0].to_lowercase(), rels("Johnny Cash")[0].clone(), "gone.mp3".into()];
        let picks = [Pick::Album(two.key.clone()), Pick::Artist("Johnny Cash".into()), Pick::Artist("Not Here".into())];
        assert_eq!(recent_artists(&l, &picks, &heard, 9), ["Radiohead", "Johnny Cash", "Air"]);
        assert_eq!(recent_albums(&l, &picks, &heard, 9)[0], two.key);
        assert_eq!(recent_albums(&l, &picks, &heard, 9).len(), 3);
    }
}

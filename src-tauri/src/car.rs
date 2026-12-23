//! What the phone's media browser shows: Android Auto, and the "browse"
//! side of the lock screen and Bluetooth controls. Items are plain JSON for
//! `PlaybackService.kt` (see android.rs); the picking and searching is in
//! `rbsync_core::car`, where it's tested.
//!
//! The car shows four tabs at most, cuts long lists short while moving, and
//! gives a driver a few taps. So one tap on nearly anything plays it, and the
//! long lists are split by letter:
//!
//! - `recent` → artists and albums picked or heard lately, albums just added
//! - `dj` → the DJ's show, the DJ stations, the news and the podcasts
//! - `playlists` → favorites, saved playlists, smart playlists
//! - `library` → shuffle everything, this song, artists, albums, genres, folders
//!
//! Folders: `now` (the song playing: stars, more like it), `artists`,
//! `artists:<letter>`, `artist:<name>` (its albums), `songs:<artist>`,
//! `albums`, `albums:<letter>`, `genres`, `folders`, `dir:<path>`,
//! `podcasts`, `podshow:<id>`.
//!
//! Playable ids: `show`, `station:<n>`, `smart:<id>`, `pl:<id>`,
//! `stars:<at least>`, `all`, `album:<key>`, `shuffle:<artist>`,
//! `artistnow` (more by the artist playing), `genre:<name>`, `song:<rel>` (then more by
//! that artist), `dirall:<path>` (everything under it), `dirat:<rel>` (that
//! folder from this song), `news`, `podshow:<id>` (its newest episode),
//! `podcast:<show>|<guid>`. `rate:<stars>` rates the song playing.

use crate::player::PlayerState;
use crate::CmdResult;
use rbsync_core::car::{self, Album, Ask, Group, Hit, Pick, LONG_LIST};
use rbsync_core::dj::StationId;
use rbsync_core::library::Track;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Serialize, Default, Clone)]
pub struct Item {
    id: String,
    title: String,
    subtitle: String,
    /// Tapping plays it.
    playable: bool,
    /// Tapping opens a list.
    browsable: bool,
    /// A song whose cover stands for the item.
    art: Option<String>,
    /// Show the children as a grid of covers.
    grid: bool,
    /// The heading this item sits under (items under one heading are together).
    group: String,
    /// A built-in picture instead of a cover (see `icon` in PlaybackService.kt).
    icon: &'static str,
}

fn folder(id: &str, title: &str, icon: &'static str) -> Item {
    Item { id: id.into(), title: title.into(), browsable: true, icon, ..Default::default() }
}

fn playable(id: impl Into<String>, title: impl Into<String>, subtitle: impl Into<String>) -> Item {
    Item { id: id.into(), title: title.into(), subtitle: subtitle.into(), playable: true, ..Default::default() }
}

/// Put `items` under a heading.
fn under_heading(heading: &str, items: Vec<Item>) -> impl Iterator<Item = Item> + '_ {
    items.into_iter().map(move |i| Item { group: heading.to_string(), ..i })
}

fn count(n: usize) -> String {
    if n == 1 { "1 song".into() } else { format!("{n} songs") }
}

fn album_item(a: &Album) -> Item {
    let sub = match a.year { Some(y) => format!("{} · {y}", a.artist), None => a.artist.clone() };
    Item { art: a.rels.first().cloned(), ..playable(format!("album:{}", a.key), &a.title, sub) }
}

fn artist_folder(g: &Group) -> Item {
    Item { id: format!("artist:{}", g.name), title: g.name.clone(), subtitle: count(g.songs), browsable: true, art: Some(g.art.clone()), ..Default::default() }
}

/// The library's songs, read from the last index if the app's page hasn't
/// loaded them yet (the car can start eSync without its screen).
fn tracks(app: &AppHandle) -> Vec<Track> {
    let st = app.state::<PlayerState>();
    let now = st.tracks.lock().unwrap().clone();
    if !now.is_empty() {
        return now;
    }
    warm_up(app);
    let loaded = st.tracks.lock().unwrap().clone();
    loaded
}

/// Load the library and ratings, unless they are already.
pub fn warm_up(app: &AppHandle) {
    static LOADING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = LOADING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let st = app.state::<PlayerState>();
    if st.tracks.lock().unwrap().is_empty() {
        let _ = tauri::async_runtime::block_on(crate::player::library_load(app.clone(), st.clone()));
        st.player().poke();
    }
}

fn picks_path(app: &AppHandle) -> Option<PathBuf> {
    Some(crate::dirs::config(app).ok()?.join("picks.json"))
}

fn picks(app: &AppHandle) -> Vec<Pick> {
    picks_path(app).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Remember an artist or album the listener chose, on the phone or in the
/// car, so it's at the top of the car's Recent tab. (Plays alone won't do:
/// the DJ plays a different artist every few minutes.)
pub fn note_pick(app: &AppHandle, rels: Vec<String>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(pick) = car::pick_of(&app.state::<PlayerState>().tracks.lock().unwrap(), &rels) else { return };
        static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = SAVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut all = picks(&app);
        all.retain(|p| *p != pick);
        all.insert(0, pick);
        all.truncate(40);
        if let (Some(p), Ok(json)) = (picks_path(&app), serde_json::to_vec(&all)) {
            let _ = std::fs::write(p, json);
        }
    });
}

/// Songs heard lately, newest first.
fn heard(app: &AppHandle) -> Vec<String> {
    let mut v: Vec<(String, i64)> = crate::player::library_db(app)
        .ok()
        .and_then(|db| db.plays().ok())
        .map(|m| m.into_iter().map(|(rel, (_, last))| (rel, last)).collect())
        .unwrap_or_default();
    v.sort_by_key(|a| std::cmp::Reverse(a.1));
    v.truncate(300);
    v.into_iter().map(|a| a.0).collect()
}

fn recent(app: &AppHandle) -> Vec<Item> {
    let all = tracks(app);
    let (picks, heard) = (picks(app), heard(app));
    let groups = car::artists(&all);
    let artists: Vec<Item> = car::recent_artists(&all, &picks, &heard, 12)
        .iter()
        .filter_map(|a| groups.iter().find(|g| g.name.eq_ignore_ascii_case(a)).map(|g| Item { art: Some(g.art.clone()), ..playable(format!("shuffle:{}", g.name), &g.name, count(g.songs)) }))
        .collect();
    let mut shelf = car::albums(&all, None);
    let albums: Vec<Item> = car::recent_albums(&all, &picks, &heard, 8).iter().filter_map(|k| shelf.iter().find(|a| a.key == *k).map(album_item)).collect();
    shelf.sort_by_key(|a| std::cmp::Reverse(a.added));
    let fresh: Vec<Item> = shelf.iter().take(8).map(album_item).collect();
    under_heading("Recent artists", artists).chain(under_heading("Recent albums", albums)).chain(under_heading("Just added", fresh)).collect()
}

fn stations(app: &AppHandle) -> Vec<Item> {
    let st = app.state::<PlayerState>();
    tauri::async_runtime::block_on(crate::dj::dj_stations(app.clone(), st, Some(1)))
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .filter(|(_, s)| !s.picks.is_empty())
        .map(|(i, s)| Item { art: s.picks.first().map(|p| p.rel.clone()), ..playable(format!("station:{i}"), s.name, s.blurb) })
        .collect()
}

fn dj_tab(app: &AppHandle) -> Vec<Item> {
    let on = crate::player::dj_mode(app.state::<PlayerState>());
    let show = Item { icon: "dj", ..playable("show", if on { "Start a new DJ show" } else { "Start the DJ" }, "A fresh show from your library") };
    let mut pods = vec![];
    if let Some(n) = news_item(app) {
        pods.push(n);
    }
    pods.push(folder("podcasts", "Podcasts", "podcast"));
    under_heading("DJ", vec![show]).chain(under_heading("Stations", stations(app))).chain(under_heading("News and podcasts", pods)).collect()
}

fn news_item(app: &AppHandle) -> Option<Item> {
    let fresh = crate::podcasts::latest_unplayed(app);
    let first = fresh.first()?;
    let names = fresh.iter().map(|(_, e)| e.title.clone()).collect::<Vec<_>>().join(" · ");
    Some(Item { art: Some(format!("podcast:{}", first.0)), ..playable("news", "Play the news", names) })
}

fn saved_playlists(app: &AppHandle) -> Vec<Item> {
    crate::playlists::playlists_list(app.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.songs > 0)
        .map(|p| Item { icon: "playlist", ..playable(format!("pl:{}", p.id), p.name, count(p.songs)) })
        .collect()
}

fn smart_playlists(app: &AppHandle) -> Vec<Item> {
    let st = app.state::<PlayerState>();
    tauri::async_runtime::block_on(crate::smart::smart_list(app.clone(), st))
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.parts())
        .filter(|(_, _, songs)| *songs > 0)
        .map(|(id, name, songs)| Item { icon: "playlist", ..playable(format!("smart:{id}"), name, count(songs)) })
        .collect()
}

fn rated(app: &AppHandle, at_least: u8) -> Vec<String> {
    let all = tracks(app);
    let st = app.state::<PlayerState>();
    let ratings = st.ratings.lock().unwrap();
    all.into_iter().filter(|t| ratings.get(&t.rel.to_lowercase()).is_some_and(|s| *s >= at_least)).map(|t| t.rel).collect()
}

fn playlists_tab(app: &AppHandle) -> Vec<Item> {
    let stars = [(5, "Your 5-star songs"), (4, "Your 4 and 5-star songs")]
        .into_iter()
        .filter_map(|(n, title)| {
            let songs = rated(app, n).len();
            (songs > 0).then(|| Item { icon: "star", ..playable(format!("stars:{n}"), title, count(songs)) })
        })
        .collect();
    under_heading("Favorites", stars).chain(under_heading("Playlists", saved_playlists(app))).chain(under_heading("Smart playlists", smart_playlists(app))).collect()
}

/// The library song playing now.
fn playing(app: &AppHandle) -> Option<Track> {
    let st = app.state::<PlayerState>();
    let rel = crate::player::build_status_view(app, &st).rel?;
    tracks(app).into_iter().find(|t| t.rel == rel)
}

/// Things to do with the song playing.
fn now_menu(app: &AppHandle) -> Vec<Item> {
    let Some(t) = playing(app) else { return vec![] };
    let stars = app.state::<PlayerState>().ratings.lock().unwrap().get(&t.rel.to_lowercase()).copied().unwrap_or(0);
    let mut more = vec![];
    let artist = car::artist_of(&t).to_string();
    if !artist.is_empty() {
        more.push(Item { art: Some(t.rel.clone()), ..playable(format!("shuffle:{artist}"), format!("More by {artist}"), "Shuffled") });
    }
    if !t.album.is_empty() {
        more.push(Item { art: Some(t.rel.clone()), ..playable(format!("album:{}", car::album_key(&t)), format!("Play the album {}", t.album), "From the start") });
    }
    if let Some(g) = t.genre.split([';', '\0']).map(str::trim).find(|g| !g.is_empty()) {
        more.push(Item { icon: "genre", ..playable(format!("genre:{g}"), format!("More {g}"), "Shuffled") });
    }
    let rate = (0..=5u8)
        .rev()
        .map(|n| {
            let title = match n { 0 => "No stars".into(), 1 => "1 star".into(), n => format!("{n} stars") };
            Item { icon: if n == 0 { "star_outline" } else { "star" }, ..playable(format!("rate:{n}"), title, if n == stars { "Its rating now" } else { "" }) }
        })
        .collect();
    under_heading("More like this", more).chain(under_heading(&format!("Rate {}", t.title), rate).collect::<Vec<_>>()).collect()
}

fn library_tab(app: &AppHandle) -> Vec<Item> {
    let songs = tracks(app).len();
    if songs == 0 {
        return vec![];
    }
    let mut v = vec![Item { icon: "shuffle", ..playable("all", "Shuffle everything", count(songs)) }];
    if let Some(t) = playing(app) {
        v.push(Item { subtitle: t.title.clone(), art: Some(t.rel), ..folder("now", "The song playing: rate it, more like it", "star") });
    }
    v.extend([folder("artists", "Artists", "artist"), folder("albums", "Albums", "album"), folder("genres", "Genres", "genre"), folder("folders", "Folders", "folder")]);
    v
}

/// A long list by first letter, a short one as it is.
fn by_letter<T>(kind: &str, all: &[T], name: impl Fn(&T) -> &str, item: impl Fn(&T) -> Item, noun: &str) -> Vec<Item> {
    if all.len() <= LONG_LIST {
        return all.iter().map(item).collect();
    }
    car::letters(all.iter().map(&name))
        .into_iter()
        .map(|(l, n)| Item { subtitle: format!("{n} {noun}{}", if n == 1 { "" } else { "s" }), ..folder(&format!("{kind}:{l}"), &l.to_string(), "") })
        .collect()
}

fn shelf(app: &AppHandle) -> Vec<Album> {
    let mut v = car::albums(&tracks(app), None);
    v.sort_by_key(|a| a.title.to_lowercase());
    v
}

/// The children of a folder.
pub fn browse(app: &AppHandle, parent: &str) -> Vec<Item> {
    let (kind, rest) = parent.split_once(':').unwrap_or((parent, ""));
    match (kind, rest) {
        ("root", _) => vec![Item { grid: true, ..folder("recent", "Recent", "recent") }, folder("dj", "DJ", "dj"), folder("playlists", "Playlists", "playlist"), folder("library", "Library", "library")],
        ("recent", _) => recent(app),
        ("dj", _) => dj_tab(app),
        ("playlists", _) => playlists_tab(app),
        ("library", _) => library_tab(app),
        ("now", _) => now_menu(app),
        ("folders", _) => dir_items(&tracks(app), ""),
        ("dir", path) => {
            let all = tracks(app);
            let mut v = vec![Item { icon: "shuffle", ..playable(format!("dirall:{path}"), "Play this folder", count(under(&all, path).len())) }];
            v.extend(dir_items(&all, path));
            v
        }
        ("artists", "") => by_letter("artists", &car::artists(&tracks(app)), |g| &g.name, artist_folder, "artist"),
        ("artists", l) => car::artists(&tracks(app)).iter().filter(|g| l.starts_with(car::letter(&g.name))).map(artist_folder).collect(),
        ("albums", "") => by_letter("albums", &shelf(app), |a| &a.title, album_item, "album"),
        ("albums", l) => shelf(app).iter().filter(|a| l.starts_with(car::letter(&a.title))).map(album_item).collect(),
        ("genres", _) => car::genres(&tracks(app)).iter().map(|g| Item { art: Some(g.art.clone()), ..playable(format!("genre:{}", g.name), &g.name, count(g.songs)) }).collect(),
        ("artist", name) => {
            let all = tracks(app);
            let songs = car::songs_by(&all, name);
            let mut v = vec![Item { icon: "shuffle", ..playable(format!("shuffle:{name}"), format!("Shuffle {name}"), count(songs.len())) }, folder(&format!("songs:{name}"), "Songs", "library")];
            v.extend(under_heading("Albums", car::albums(&all, Some(name)).iter().map(album_item).collect()));
            v
        }
        ("songs", name) => artist_songs(app, name),
        ("podcasts", _) => {
            let mut v: Vec<Item> = news_item(app).into_iter().collect();
            for (id, title, newest) in crate::podcasts::shows_for_car(app) {
                v.push(Item { id: format!("podshow:{id}"), title, subtitle: newest, browsable: true, art: Some(format!("podcast:{id}")), ..Default::default() });
            }
            v
        }
        ("podshow", id) => crate::podcasts::episodes_for_car(app, id)
            .into_iter()
            .map(|(guid, title, sub)| Item { art: Some(format!("podcast:{id}")), ..playable(format!("podcast:{id}|{guid}"), title, sub) })
            .collect(),
        _ => vec![],
    }
}

/// An artist's songs, the best rated and most played first.
fn artist_songs(app: &AppHandle, name: &str) -> Vec<Item> {
    let all = tracks(app);
    let wanted: std::collections::HashSet<String> = car::songs_by(&all, name).into_iter().collect();
    let plays = crate::player::library_db(app).ok().and_then(|db| db.plays().ok()).unwrap_or_default();
    let plays: std::collections::HashMap<String, i64> = plays.into_iter().map(|(rel, (n, _))| (rel.to_lowercase(), n as i64)).collect();
    let st = app.state::<PlayerState>();
    let ratings = st.ratings.lock().unwrap();
    let mut songs: Vec<&Track> = all.iter().filter(|t| wanted.contains(&t.rel)).collect();
    songs.sort_by_cached_key(|t| {
        let k = t.rel.to_lowercase();
        (std::cmp::Reverse((ratings.get(&k).copied().unwrap_or(0), plays.get(&k).copied().unwrap_or(0))), t.title.to_lowercase())
    });
    songs.into_iter().take(LONG_LIST).map(song_item).collect()
}

fn song_item(t: &Track) -> Item {
    Item { art: Some(t.rel.clone()), ..playable(format!("song:{}", t.rel), &t.title, &t.artist) }
}

/// Segments after `path` if `rel` is strictly inside `path` (case-insensitive Unicode).
fn rest_under<'a>(rel: &'a str, path: &str) -> Option<Vec<&'a str>> {
    let rel_parts: Vec<&str> = rel.split('/').collect();
    if path.is_empty() {
        return Some(rel_parts);
    }
    let dir_parts: Vec<String> = path.split('/').filter(|p| !p.is_empty()).map(|p| p.to_lowercase()).collect();
    if rel_parts.len() <= dir_parts.len() {
        return None;
    }
    for (a, b) in rel_parts.iter().zip(dir_parts.iter()) {
        if a.to_lowercase() != *b {
            return None;
        }
    }
    Some(rel_parts[dir_parts.len()..].to_vec())
}

/// Songs under `path` ("" is the top), in file-name order (track order in a
/// tidy library), with `/`-separated relative paths.
fn under<'a>(tracks: &'a [Track], path: &str) -> Vec<&'a Track> {
    let mut v: Vec<&Track> = tracks.iter().filter(|t| rest_under(&t.rel, path).is_some()).collect();
    v.sort_by_key(|t| t.rel.to_lowercase());
    v
}

/// A folder's subfolders, then its own songs.
fn dir_items(tracks: &[Track], path: &str) -> Vec<Item> {
    let mut subs: BTreeMap<String, (String, usize, String)> = BTreeMap::new();
    let mut songs = Vec::new();
    for t in under(tracks, path) {
        let Some(rest) = rest_under(&t.rel, path) else { continue };
        match rest.as_slice() {
            [name, _, ..] => {
                let e = subs.entry(name.to_lowercase()).or_insert_with(|| ((*name).to_string(), 0, t.rel.clone()));
                e.1 += 1;
            }
            [file] => songs.push((t, (*file).to_string())),
            [] => {}
        }
    }
    let mut v: Vec<Item> = subs
        .into_values()
        .map(|(name, n, rel)| {
            let full = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
            Item { id: format!("dir:{full}"), subtitle: format!("{n} songs"), title: name, browsable: true, art: Some(rel), ..Default::default() }
        })
        .collect();
    v.extend(songs.into_iter().map(|(t, file)| Item {
        id: format!("dirat:{}", t.rel),
        title: if t.title.is_empty() { file } else { t.title.clone() },
        subtitle: t.artist.clone(),
        playable: true,
        art: Some(t.rel.clone()),
        ..Default::default()
    }));
    v
}

/// The songs an item stands for, and whether they play in this order
/// (otherwise shuffled).
fn songs_of(app: &AppHandle, id: &str) -> CmdResult<(Vec<String>, bool)> {
    let st = app.state::<PlayerState>();
    let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
    Ok(match kind {
        "station" => {
            let n: usize = rest.parse().map_err(|_| "bad station")?;
            let _ = StationId::ALL.get(n).ok_or("bad station")?;
            let stations = tauri::async_runtime::block_on(crate::dj::dj_stations(app.clone(), st.clone(), Some(50)))?;
            (stations.into_iter().nth(n).map(|s| s.picks.into_iter().map(|p| p.rel).collect()).unwrap_or_default(), true)
        }
        "smart" => {
            let all = tauri::async_runtime::block_on(crate::smart::smart_list(app.clone(), st.clone()))?;
            let def = all.into_iter().map(|s| s.into_def()).find(|d| d.id == rest).ok_or("That smart playlist is gone.")?;
            (tauri::async_runtime::block_on(crate::smart::smart_songs(app.clone(), st.clone(), def))?, true)
        }
        "pl" => (crate::playlists::playlist_items(app.clone(), rest.to_string())?.into_iter().filter_map(|i| i.rel).collect(), true),
        "stars" => (rated(app, rest.parse().unwrap_or(5)), false),
        "all" => (tracks(app).into_iter().map(|t| t.rel).collect(), false),
        "album" => (car::albums(&tracks(app), None).into_iter().find(|a| a.key == rest).map(|a| a.rels).unwrap_or_default(), true),
        "shuffle" => (car::songs_by(&tracks(app), rest), false),
        "genre" => (car::songs_in_genre(&tracks(app), rest), false),
        "dirall" => (under(&tracks(app), rest).into_iter().map(|t| t.rel.clone()).collect(), true),
        _ => (vec![], true),
    })
}

fn play_songs(app: &AppHandle, rels: Vec<String>, in_order: bool) -> CmdResult<()> {
    if rels.is_empty() {
        return Err("Nothing to play there.".into());
    }
    crate::player::player_play(app.clone(), app.state::<PlayerState>(), rels, in_order.then_some(0))
}

/// One song, then more by its artist: silence after three minutes would
/// have the driver reaching for a screen again.
fn play_song(app: &AppHandle, rel: &str) -> CmdResult<()> {
    use rand::seq::SliceRandom;
    let all = tracks(app);
    let t = all.iter().find(|t| t.rel == rel).ok_or("That song isn't in your library any more.")?;
    let mut rest = car::songs_by(&all, car::artist_of(t));
    rest.retain(|r| r != rel);
    rest.shuffle(&mut rand::thread_rng());
    rest.insert(0, rel.to_string());
    play_songs(app, rest, true)
}

/// Do what the listener picked in the car or on the lock screen.
pub fn play(app: &AppHandle, id: &str) -> CmdResult<()> {
    if id == "show" {
        // With the DJ's spoken intros before each set.
        let st = app.state::<PlayerState>();
        // The PC's recorded show (in the DJ's own voice) when there's a new one.
        let show = match crate::pc_shows::next_show(app) {
            Some(pc) => pc.show,
            None => tauri::async_runtime::block_on(crate::dj::dj_show(app.clone(), st.clone(), None, None))?,
        };
        if show.sets.is_empty() {
            // Too few songs for a show: music now beats a message at the wheel.
            return play(app, "all");
        }
        return crate::voice::play_show(app, show);
    }
    if id == "news" || id.starts_with("podshow:") || id.starts_with("podcast:") {
        return crate::podcasts::play_car(app, id);
    }
    if let Some(stars) = id.strip_prefix("rate:") {
        return rate_current(app, stars.parse().map_err(|_| "bad rating")?);
    }
    if let Some(rel) = id.strip_prefix("dirat:") {
        // A song in a folder: the folder's own songs, from this one.
        let folder = rel.rsplit_once('/').map_or("", |(d, _)| d);
        let all = tracks(app);
        let rels: Vec<String> = dir_items(&all, folder).into_iter().filter_map(|i| i.id.strip_prefix("dirat:").map(str::to_string)).collect();
        let start = rels.iter().position(|r| r == rel).unwrap_or(0);
        return crate::player::player_play(app.clone(), app.state::<PlayerState>(), rels, Some(start));
    }
    if let Some(rel) = id.strip_prefix("song:") {
        return play_song(app, rel);
    }
    if id == "artistnow" {
        // The car's "more by this artist" button.
        let t = playing(app).ok_or("Nothing from your library is playing.")?;
        let mut rels = car::songs_by(&tracks(app), car::artist_of(&t));
        if rels.len() > 1 {
            rels.retain(|r| *r != t.rel);
        }
        return play_songs(app, rels, false);
    }
    let (rels, in_order) = songs_of(app, id)?;
    play_songs(app, rels, in_order)
}

/// Things with a name besides songs: playlists, stations and podcasts.
fn named(app: &AppHandle) -> Vec<Item> {
    let mut v = saved_playlists(app);
    v.extend(smart_playlists(app));
    v.extend(StationId::ALL.iter().enumerate().map(|(i, s)| Item { icon: "dj", ..playable(format!("station:{i}"), s.name(), s.blurb()) }));
    v.extend(crate::podcasts::shows_for_car(app).into_iter().map(|(id, title, newest)| Item { art: Some(format!("podcast:{id}")), ..playable(format!("podshow:{id}"), title, newest) }));
    v
}

/// Search, best match first ("play Radiohead", "play Hurt by Johnny Cash").
pub fn search(app: &AppHandle, query: &str) -> Vec<Item> {
    let (name, by) = match car::understand(query) {
        Ask::Named { name, by } => (name, by),
        Ask::Anything | Ask::Dj => return vec![Item { icon: "dj", ..playable("show", "The DJ", "A fresh show from your library") }],
        Ask::News => return vec![playable("news", "The news", "Podcasts")],
        Ask::Everything => return vec![Item { icon: "shuffle", ..playable("all", "Everything, shuffled", "") }],
        Ask::Stars(n) => return vec![Item { icon: "star", ..playable(format!("stars:{n}"), "Your favorites", "") }],
    };
    let all = tracks(app);
    let named = named(app);
    let names: Vec<String> = named.iter().map(|i| i.title.clone()).collect();
    car::find(&all, &names, &name, by.as_deref(), LONG_LIST)
        .into_iter()
        .filter_map(|h| {
            Some(match h {
                Hit::Artist(g) => Item { art: Some(g.art), group: "Artists".into(), ..playable(format!("shuffle:{}", g.name), g.name, count(g.songs)) },
                Hit::Album(a) => Item { group: "Albums".into(), ..album_item(&a) },
                Hit::Song(rel) => Item { group: "Songs".into(), ..song_item(all.iter().find(|t| t.rel == rel)?) },
                Hit::Genre(g) => Item { icon: "genre", group: "Genres".into(), ..playable(format!("genre:{}", g.name), g.name, count(g.songs)) },
                Hit::Extra(i) => Item { group: "Playlists and stations".into(), ..named.get(i)?.clone() },
            })
        })
        .collect()
}

/// "Hey Google, play …": play the best match right away.
pub fn play_search(app: &AppHandle, query: &str) -> CmdResult<()> {
    if car::understand(query) == Ask::Anything {
        // "Play music": carry on with what was playing, else the DJ.
        let st = app.state::<PlayerState>();
        if st.player().queue().1.is_some() {
            st.player().send(rbsync_player::engine::Cmd::Play);
            return Ok(());
        }
        return play(app, "show");
    }
    let Some(best) = search(app, query).into_iter().next() else {
        // Not a name: "something mellow for the drive home" is for the DJ.
        let show = crate::dj::ask(app, query).map_err(|_| format!("Nothing in your library matches \"{query}\"."))?;
        return crate::voice::play_show(app, show);
    };
    play(app, &best.id)
}

/// Turn shuffle on or off (the car's button).
pub fn toggle_shuffle(app: &AppHandle) {
    let st = app.state::<PlayerState>();
    let mut s = st.player().settings();
    s.shuffle = !s.shuffle;
    let _ = crate::player::apply_player_settings(app, &st, s);
}

/// Stars (0-5) from the lock screen, the car or the player, for the song playing now.
pub fn rate_current(app: &AppHandle, stars: u8) -> CmdResult<()> {
    let st = app.state::<PlayerState>();
    let rel = crate::player::build_status_view(app, &st).rel.ok_or("Nothing is playing.")?;
    rate_song(app, &rel, stars)
}

/// Stars for one song by its library path.
pub fn rate_song(app: &AppHandle, rel: &str, stars: u8) -> CmdResult<()> {
    let st = app.state::<PlayerState>();
    let rel = rel.to_string();
    tauri::async_runtime::block_on(crate::player::set_rating(app.clone(), st.clone(), vec![rel.clone()], stars))?;
    let _ = app.emit("ratings-changed", serde_json::json!({ "rels": [rel], "stars": stars }));
    Ok(())
}

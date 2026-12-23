//! What the phone's media browser shows: Android Auto, and the "browse"
//! side of the lock screen and Bluetooth controls. Items are plain JSON for
//! `PlaybackService.kt` (see android.rs):
//!
//! - `root` → For you, Podcasts, Playlists, Albums, Artists
//! - `foryou` → today's DJ show, the DJ stations, smart playlists
//! - `podcasts` → "The news" (newest of each show), then each show → its episodes
//! - `playlists` → the saved playlists
//! - `albums` → every album; `artists` → every artist → their albums
//! - `folders` → the music folder as it is on the drive (`dir:<path>`)
//!
//! Playable ids: `show`, `station:<n>`, `smart:<id>`, `pl:<id>`,
//! `album:<key>`, `artist:<name>`, `song:<rel>`, `dir:<path>` (everything
//! under it), `dirat:<rel>` (that folder from this song), `news`, `podshow:<id>`
//! (its newest episode), `podcast:<show>|<guid>`.

use crate::player::PlayerState;
use crate::CmdResult;
use rbsync_core::dj::StationId;
use rbsync_core::library::Track;
use serde::Serialize;
use std::collections::BTreeMap;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Serialize, Default)]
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
}

fn folder(id: &str, title: &str, grid: bool) -> Item {
    Item { id: id.into(), title: title.into(), browsable: true, grid, ..Default::default() }
}

fn album_key(t: &Track) -> String {
    format!("{}\u{1f}{}", artist_of(t).to_lowercase(), t.album.to_lowercase())
}

fn artist_of(t: &Track) -> &str {
    if t.album_artist.is_empty() { &t.artist } else { &t.album_artist }
}

struct Album {
    title: String,
    artist: String,
    year: Option<u32>,
    rels: Vec<(u32, u32, String)>,
}

/// Albums in shelf order (artist, then year), with their songs in disc/track order.
fn albums(tracks: &[Track], only_artist: Option<&str>) -> Vec<(String, Album)> {
    let mut m: BTreeMap<String, Album> = BTreeMap::new();
    for t in tracks {
        if t.album.is_empty() {
            continue;
        }
        if let Some(a) = only_artist {
            if artist_of(t).to_lowercase() != a.to_lowercase() {
                continue;
            }
        }
        let a = m.entry(album_key(t)).or_insert_with(|| Album { title: t.album.clone(), artist: artist_of(t).to_string(), year: t.year, rels: vec![] });
        a.rels.push((t.disc.unwrap_or(1), t.track.unwrap_or(0), t.rel.clone()));
    }
    let mut v: Vec<(String, Album)> = m.into_iter().collect();
    for (_, a) in v.iter_mut() {
        a.rels.sort();
    }
    v.sort_by_key(|a| (a.1.artist.to_lowercase(), a.1.year, a.1.title.to_lowercase()));
    v
}

fn album_item(key: &str, a: &Album) -> Item {
    Item {
        id: format!("album:{key}"),
        title: a.title.clone(),
        subtitle: match a.year { Some(y) => format!("{} · {y}", a.artist), None => a.artist.clone() },
        playable: true,
        art: a.rels.first().map(|r| r.2.clone()),
        ..Default::default()
    }
}

fn tracks(app: &AppHandle) -> Vec<Track> {
    app.state::<PlayerState>().tracks.lock().unwrap().clone()
}

/// The children of a folder.
pub fn browse(app: &AppHandle, parent: &str) -> Vec<Item> {
    let st = app.state::<PlayerState>();
    match parent {
        "root" => vec![folder("foryou", "For you", false), folder("podcasts", "Podcasts", false), folder("playlists", "Playlists", false), folder("albums", "Albums", true), folder("artists", "Artists", false), folder("folders", "Folders", false)],
        "folders" => dir_items(&tracks(app), ""),
        p if p.starts_with("dir:") => dir_items(&tracks(app), &p["dir:".len()..]),
        "foryou" => {
            let mut v = vec![Item { id: "show".into(), title: "DJ show".into(), subtitle: "A fresh show from your library".into(), playable: true, ..Default::default() }];
            if let Ok(stations) = tauri::async_runtime::block_on(crate::dj::dj_stations(app.clone(), st.clone(), Some(1))) {
                for (i, s) in stations.into_iter().enumerate() {
                    v.push(Item { id: format!("station:{i}"), title: s.name, subtitle: s.blurb, playable: true, art: s.picks.first().map(|p| p.rel.clone()), ..Default::default() });
                }
            }
            if let Ok(smart) = tauri::async_runtime::block_on(crate::smart::smart_list(app.clone(), st.clone())) {
                for s in smart {
                    let (id, name, songs) = s.parts();
                    if songs > 0 {
                        v.push(Item { id: format!("smart:{id}"), title: name, subtitle: format!("{songs} songs"), playable: true, ..Default::default() });
                    }
                }
            }
            v
        }
        "playlists" => crate::playlists::playlists_list(app.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.songs > 0)
            .map(|p| Item { subtitle: format!("{} songs", p.songs), id: format!("pl:{}", p.id), title: p.name, playable: true, ..Default::default() })
            .collect(),
        "albums" => albums(&tracks(app), None).iter().map(|(k, a)| album_item(k, a)).collect(),
        "artists" => {
            let mut m: BTreeMap<String, (String, usize, String)> = BTreeMap::new();
            for t in tracks(app) {
                let name = artist_of(&t).to_string();
                if name.is_empty() {
                    continue;
                }
                let e = m.entry(name.to_lowercase()).or_insert_with(|| (name, 0, t.rel.clone()));
                e.1 += 1;
            }
            m.into_values()
                .map(|(name, n, rel)| Item { id: format!("artist:{name}"), subtitle: format!("{n} songs"), title: name, browsable: true, playable: true, art: Some(rel), grid: true })
                .collect()
        }
        "podcasts" => {
            let mut v = Vec::new();
            let fresh = crate::podcasts::latest_unplayed(app);
            if !fresh.is_empty() {
                let names = fresh.iter().map(|(_, e)| e.title.clone()).collect::<Vec<_>>().join(" · ");
                v.push(Item { id: "news".into(), title: "Play the news".into(), subtitle: names, playable: true, art: Some(format!("podcast:{}", fresh[0].0)), ..Default::default() });
            }
            for (id, title, newest) in crate::podcasts::shows_for_car(app) {
                v.push(Item { id: format!("podshow:{id}"), title, subtitle: newest, browsable: true, playable: true, art: Some(format!("podcast:{id}")), ..Default::default() });
            }
            v
        }
        p if p.starts_with("podshow:") => {
            let id = &p["podshow:".len()..];
            crate::podcasts::episodes_for_car(app, id)
                .into_iter()
                .map(|(guid, title, sub)| Item { id: format!("podcast:{id}|{guid}"), title, subtitle: sub, playable: true, art: Some(format!("podcast:{id}")), ..Default::default() })
                .collect()
        }
        p if p.starts_with("artist:") => {
            let name = &p["artist:".len()..];
            albums(&tracks(app), Some(name)).iter().map(|(k, a)| album_item(k, a)).collect()
        }
        _ => vec![],
    }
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
            Item { id: format!("dir:{full}"), subtitle: format!("{n} songs"), title: name, browsable: true, playable: true, art: Some(rel), ..Default::default() }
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

/// The songs an item stands for, in play order.
fn songs_of(app: &AppHandle, id: &str) -> CmdResult<Vec<String>> {
    let st = app.state::<PlayerState>();
    let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
    Ok(match kind {
        "show" => {
            let show = tauri::async_runtime::block_on(crate::dj::dj_show(app.clone(), st.clone(), None, None))?;
            show.sets.into_iter().flat_map(|s| s.picks.into_iter().map(|p| p.rel)).collect()
        }
        "station" => {
            let n: usize = rest.parse().map_err(|_| "bad station")?;
            let _ = StationId::ALL.get(n).ok_or("bad station")?;
            let stations = tauri::async_runtime::block_on(crate::dj::dj_stations(app.clone(), st.clone(), Some(50)))?;
            stations.into_iter().nth(n).map(|s| s.picks.into_iter().map(|p| p.rel).collect()).unwrap_or_default()
        }
        "smart" => {
            let all = tauri::async_runtime::block_on(crate::smart::smart_list(app.clone(), st.clone()))?;
            let def = all.into_iter().map(|s| s.into_def()).find(|d| d.id == rest).ok_or("That smart playlist is gone.")?;
            tauri::async_runtime::block_on(crate::smart::smart_songs(app.clone(), st.clone(), def))?
        }
        "pl" => crate::playlists::playlist_items(app.clone(), rest.to_string())?.into_iter().filter_map(|i| i.rel).collect(),
        "album" => albums(&tracks(app), None).into_iter().find(|(k, _)| k == rest).map(|(_, a)| a.rels.into_iter().map(|r| r.2).collect()).unwrap_or_default(),
        "artist" => albums(&tracks(app), Some(rest)).into_iter().flat_map(|(_, a)| a.rels.into_iter().map(|r| r.2)).collect(),
        "song" => vec![rest.to_string()],
        "dir" => under(&tracks(app), rest).into_iter().map(|t| t.rel.clone()).collect(),
        _ => vec![],
    })
}

/// Play what the listener picked in the car or on the lock screen.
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
            return Err("Nothing to play there.".into());
        }
        return crate::voice::play_show(app, show);
    }
    if id == "news" || id.starts_with("podshow:") || id.starts_with("podcast:") {
        return crate::podcasts::play_car(app, id);
    }
    if let Some(rel) = id.strip_prefix("dirat:") {
        // A song in a folder: the folder's own songs, from this one.
        let folder = rel.rsplit_once('/').map_or("", |(d, _)| d);
        let all = tracks(app);
        let rels: Vec<String> = dir_items(&all, folder).into_iter().filter_map(|i| i.id.strip_prefix("dirat:").map(str::to_string)).collect();
        let start = rels.iter().position(|r| r == rel).unwrap_or(0);
        return crate::player::player_play(app.clone(), app.state::<PlayerState>(), rels, Some(start));
    }
    let rels = songs_of(app, id)?;
    if rels.is_empty() {
        return Err("Nothing to play there.".into());
    }
    crate::player::player_play(app.clone(), app.state::<PlayerState>(), rels, Some(0))
}

fn fold(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect()
}

/// Voice search ("play Radiohead", "play OK Computer"): artists first, then
/// albums, then songs.
pub fn search(app: &AppHandle, query: &str) -> Vec<Item> {
    let words: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return vec![];
    }
    let all = tracks(app);
    let hit = |s: &str| {
        let f = fold(s);
        words.iter().all(|w| f.contains(w.as_str()))
    };
    let mut out = vec![];
    // "Play the news", "play NPR", "play the BBC podcast".
    let q = words.join(" ");
    if q == "news" || q == "the news" || q == "podcasts" || q == "my podcasts" {
        out.push(Item { id: "news".into(), title: "The news".into(), subtitle: "Podcasts".into(), playable: true, ..Default::default() });
    }
    for (id, title, newest) in crate::podcasts::shows_for_car(app) {
        let words_of = format!("{title} {} podcast", id.replace('-', " "));
        if q != "news" && q != "the news" && hit(&words_of) {
            out.push(Item { id: format!("podshow:{id}"), title, subtitle: newest, playable: true, art: Some(format!("podcast:{id}")), ..Default::default() });
        }
    }
    let mut seen_artist = std::collections::HashSet::new();
    for t in &all {
        let a = artist_of(t);
        if !a.is_empty() && hit(a) && seen_artist.insert(a.to_lowercase()) {
            out.push(Item { id: format!("artist:{a}"), title: a.to_string(), subtitle: "Artist".into(), playable: true, browsable: true, art: Some(t.rel.clone()), ..Default::default() });
        }
    }
    for (k, a) in albums(&all, None) {
        if hit(&a.title) || hit(&format!("{} {}", a.artist, a.title)) {
            out.push(album_item(&k, &a));
        }
    }
    for t in &all {
        if out.len() >= 60 {
            break;
        }
        if hit(&t.title) || hit(&format!("{} {}", t.artist, t.title)) {
            out.push(Item { id: format!("song:{}", t.rel), title: t.title.clone(), subtitle: t.artist.clone(), playable: true, art: Some(t.rel.clone()), ..Default::default() });
        }
    }
    out
}

/// "Hey Google, play …": play the best match right away.
pub fn play_search(app: &AppHandle, query: &str) -> CmdResult<()> {
    if query.trim().is_empty() {
        // "Play music": today's DJ show.
        return play(app, "show");
    }
    let Some(best) = search(app, query).into_iter().next() else {
        // Not a name: "something mellow for the drive home" is for the DJ.
        let show = crate::dj::ask(app, query).map_err(|_| format!("Nothing in your library matches \"{query}\"."))?;
        return crate::voice::play_show(app, show);
    };
    play(app, &best.id)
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

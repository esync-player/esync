//! Outside facts for the DJ: new and upcoming albums by your favorite
//! artists (MusicBrainz) and music-news headlines that mention artists you
//! have (public RSS feeds). Fetched in the background at most a few times a
//! day and kept in `dj-news.json`, so shows work offline with the last copy.

use crate::dj::load_dj_settings;
use crate::{err, CmdResult};
use rbsync_core::dj_news::{self as news, Headline, NewsCache, Release};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const DAY: i64 = 86_400;
static REFRESHING: AtomicBool = AtomicBool::new(false);

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn news_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(app.path().app_config_dir().map_err(err)?.join("dj-news.json"))
}

/// The last fetched news (empty if none, or if news is turned off).
pub(crate) fn load_news(app: &AppHandle) -> NewsCache {
    if !load_dj_settings(app).news_enabled {
        return NewsCache::default();
    }
    news_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_news(app: &AppHandle, n: &NewsCache) {
    let Ok(p) = news_path(app) else { return };
    let _ = std::fs::create_dir_all(p.parent().expect("has parent"));
    if let Ok(json) = serde_json::to_string(n) {
        let tmp = p.with_extension("json.part");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    ureq::get(url).set("User-Agent", news::USER_AGENT).set("Accept", "application/json").timeout(Duration::from_secs(20)).call().map_err(err)?.into_json().map_err(err)
}

fn get_text(url: &str) -> Result<String, String> {
    let r = ureq::get(url).set("User-Agent", news::USER_AGENT).timeout(Duration::from_secs(20)).call().map_err(err)?;
    let mut s = String::new();
    std::io::Read::take(r.into_reader(), 8 << 20).read_to_string(&mut s).map_err(err)?;
    Ok(s)
}

use std::io::Read as _;

/// Fetch what's due, in the background: news feeds every 6 hours, each
/// favorite's releases once a day. `favorites` are looked up on MusicBrainz;
/// `all` (artists with a few songs) are matched against headlines. Does
/// nothing if news is off or a refresh is already running.
pub(crate) fn refresh_in_background(app: &AppHandle, favorites: Vec<(String, String)>, all: Vec<(String, String)>) {
    if !load_dj_settings(app).news_enabled || REFRESHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        refresh(&app, &favorites, &all);
        REFRESHING.store(false, Ordering::SeqCst);
        let _ = app.emit("dj-news", ());
    });
}

fn refresh(app: &AppHandle, favorites: &[(String, String)], all: &[(String, String)]) {
    let mut n = load_news(app);
    let t = now();
    let today = t.div_euclid(DAY);
    if t - n.feeds_at > 6 * 3600 {
        for (source, url) in news::FEEDS {
            let Ok(xml) = get_text(url) else { continue };
            for news::FeedItem { title, link, at, summary } in news::parse_feed(&xml) {
                let artists = news::artists_in(&title, all);
                if artists.is_empty() || t - at > 14 * DAY {
                    continue;
                }
                if let Some(h) = n.headlines.iter_mut().find(|h| h.link == link || h.title == title) {
                    // Kept from before summaries were saved: add the story.
                    if h.summary.is_empty() {
                        h.summary = summary;
                    }
                    continue;
                }
                n.headlines.push(Headline { title, link, source: source.to_string(), at, artists, summary });
            }
        }
        n.headlines.retain(|h| t - h.at <= 14 * DAY);
        n.headlines.sort_by_key(|h| std::cmp::Reverse(h.at));
        n.headlines.truncate(200);
        n.feeds_at = t;
        save_news(app, &n);
    }
    // MusicBrainz allows about one request a second.
    let pause = || std::thread::sleep(Duration::from_millis(1100));
    for (k, (key, name)) in favorites.iter().enumerate() {
        if !load_dj_settings(app).news_enabled {
            return;
        }
        let known = n.mbids.get(key).cloned();
        let mbid = match known {
            Some((Some(id), _)) => id,
            Some((None, at)) if t - at < 30 * DAY => continue,
            _ => {
                let found = get_json(&news::artist_search_url(name)).ok().and_then(|j| news::pick_artist(&j, name));
                pause();
                n.mbids.insert(key.clone(), (found.clone(), t));
                match found {
                    Some(id) => id,
                    None => continue,
                }
            }
        };
        // Their birthday (for Scorpio and birthday sets) and band members,
        // every few months.
        if n.facts.get(key).is_none_or(|f| t - f.at > 90 * DAY) {
            if let Ok(j) = get_json(&news::artist_url(&mbid)) {
                n.born.insert(key.clone(), news::birthday(&j));
                let old = n.facts.remove(key).unwrap_or_default();
                let mut f = news::artist_facts(&j);
                (f.influenced_by, f.influenced, f.at) = (old.influenced_by, old.influenced, t);
                n.facts.insert(key.clone(), f);
            }
            pause();
        }
        if n.checked.get(key).is_some_and(|&at| t - at < 20 * 3600) {
            continue;
        }
        if let Ok(j) = get_json(&news::releases_url(&mbid, today - 30, today + 365)) {
            n.releases.retain(|r| &r.artist_key != key);
            n.releases.extend(news::parse_releases(&j, key, name));
            n.checked.insert(key.clone(), t);
        }
        pause();
        if k % 10 == 9 {
            save_news(app, &n);
        }
    }
    // Influences, from Wikidata, once a week for all of them at once.
    if t - n.influences_at > 7 * DAY {
        let ids: Vec<(String, String)> = n.mbids.iter().filter_map(|(k, (id, _))| Some((k.clone(), id.clone()?))).filter(|(k, _)| n.facts.contains_key(k)).collect();
        if !ids.is_empty() {
            let list: Vec<String> = ids.iter().map(|(_, id)| id.clone()).collect();
            if let Ok(j) = get_json(&news::influences_url(&list)) {
                for f in n.facts.values_mut() {
                    f.influenced_by.clear();
                    f.influenced.clear();
                }
                for (id, by, name) in news::parse_influences(&j) {
                    let Some((key, _)) = ids.iter().find(|(_, i)| *i == id) else { continue };
                    let Some(f) = n.facts.get_mut(key) else { continue };
                    let list = if by { &mut f.influenced_by } else { &mut f.influenced };
                    if !list.contains(&name) {
                        list.push(name);
                    }
                }
                n.influences_at = t;
            }
        }
    }
    n.releases.retain(|r| r.day >= today - 30);
    n.releases.sort_by_key(|r| r.day);
    save_news(app, &n);
}

#[derive(Serialize)]
pub struct NewsView {
    /// Out in the last two weeks or coming in the next year, soonest first.
    releases: Vec<ReleaseView>,
    /// Headlines from the last week about your artists, newest first.
    headlines: Vec<Headline>,
    refreshing: bool,
    enabled: bool,
}

#[derive(Serialize)]
pub struct ReleaseView {
    #[serde(flatten)]
    release: Release,
    /// "this Friday", "on January 9".
    when: String,
    out: bool,
}

#[tauri::command]
pub fn dj_news(app: AppHandle) -> NewsView {
    let n = load_news(&app);
    let t = now();
    let today = t.div_euclid(DAY);
    let releases = n.releases.into_iter().filter(|r| r.day >= today - 14).map(|r| ReleaseView { when: news::when(r.day, today), out: r.day <= today, release: r }).collect();
    let headlines = n.headlines.into_iter().filter(|h| t - h.at <= 7 * DAY).collect();
    NewsView { releases, headlines, refreshing: REFRESHING.load(Ordering::SeqCst), enabled: load_dj_settings(&app).news_enabled }
}

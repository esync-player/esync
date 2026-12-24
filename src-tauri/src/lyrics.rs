//! Lyrics for the song playing: from its own file or tags, else (only when
//! the listener has turned that on) from LRCLIB, a free community library
//! of timed lyrics. What's found is kept, so a song is looked up once.
//!
//! LRCLIB lets any app use its API, commercial ones too, but its words are
//! typed in by its users and it gives no rights to them: those belong to
//! the songs' publishers. Everything about that source is in [`lrclib`], so
//! a licensed one can take its place.

use crate::player::{abs, library_root, rel_of, PlayerState};
use crate::{err, CmdResult};
use rbsync_core::lyrics::{self, Lyrics, Song};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

/// A song nobody had words for is asked about again after this long.
const ASK_AGAIN_SECS: i64 = 14 * 24 * 3600;
/// After the site didn't answer, leave it alone this long (longer if it asks for that).
const REST: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    /// Look words up online. Off until the listener says so: it sends the
    /// song's name out.
    online: bool,
}

/// What's kept for a song, in `lyrics/<key>.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    online: Option<Lyrics>,
    /// When it was looked up (unix seconds; 0 = never).
    asked: i64,
    /// The listener's correction: later (+) or sooner (-).
    offset_ms: i64,
    /// The listener said these aren't this song's words.
    hidden: bool,
}

impl Kept {
    fn settled(&self, now: i64) -> bool {
        self.online.is_some() || (self.asked > 0 && now - self.asked < ASK_AGAIN_SECS)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    /// The song's own file or tags.
    File,
    Lrclib,
}

#[derive(Debug, Serialize)]
pub struct LyricsView {
    #[serde(flatten)]
    lyrics: Lyrics,
    /// None: no words.
    source: Option<Source>,
    offset_ms: i64,
    hidden: bool,
    /// Whether looking online is on.
    online: bool,
    /// The site couldn't be reached.
    failed: bool,
}

fn prefs_path(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(crate::dirs::config(app).map_err(err)?.join("lyrics.json"))
}

fn prefs(app: &AppHandle) -> Prefs {
    prefs_path(app).ok().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(path: &Path, value: &impl Serialize) -> CmdResult<()> {
    std::fs::create_dir_all(path.parent().expect("has parent")).map_err(err)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(value).map_err(err)?).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

fn kept_path(app: &AppHandle, song: &Song) -> CmdResult<PathBuf> {
    Ok(crate::dirs::data(app).map_err(err)?.join("lyrics").join(format!("{}.json", song.key())))
}

fn read_kept(path: &Path) -> Kept {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn song_of(st: &PlayerState, rel: &str) -> Option<Song> {
    let tracks = st.tracks.lock().unwrap();
    let t = tracks.iter().find(|t| t.rel == rel).or_else(|| tracks.iter().find(|t| t.rel.eq_ignore_ascii_case(rel)))?;
    Some(Song { artist: t.artist.clone(), title: t.title.clone(), album: t.album.clone(), duration_ms: t.duration_ms })
}

/// One at a time: several windows ask about the same song at once, and the
/// second finds the first one's answer already kept. Holds the end of a rest.
static ASKING: Mutex<Option<Instant>> = Mutex::new(None);

/// The words of a library song.
#[tauri::command]
pub async fn song_lyrics(app: AppHandle, st: State<'_, PlayerState>, rel: String) -> CmdResult<Option<LyricsView>> {
    if !rbsync_core::pathmap::is_safe_rel(&rel) {
        return Ok(None);
    }
    let Some(song) = song_of(&st, &rel) else { return Ok(None) };
    let file = abs(&library_root(&app)?, &rel);
    tauri::async_runtime::spawn_blocking(move || -> CmdResult<_> {
        let path = kept_path(&app, &song)?;
        let online = prefs(&app).online;
        let own = lyrics::read_local(&file);
        // The song's own words, timed, settle it.
        let settled = own.as_ref().is_some_and(|l| !l.lines.is_empty());
        let mut failed = false;
        if online && !settled && !read_kept(&path).hidden {
            failed = look_up(&path, &song, lrclib::URL).is_err();
        }
        let kept = read_kept(&path);
        let found = if online { kept.online.clone().filter(|l| !l.is_empty()) } else { None };
        let (lyrics, source) = match (own, found) {
            // Timed words from online beat the file's untimed ones.
            (Some(o), Some(f)) if o.lines.is_empty() && !f.lines.is_empty() => (f, Some(Source::Lrclib)),
            (Some(o), _) => (o, Some(Source::File)),
            (None, Some(f)) => (f, Some(Source::Lrclib)),
            (None, None) => (Lyrics::default(), None),
        };
        Ok(Some(LyricsView { lyrics, source, offset_ms: kept.offset_ms, hidden: kept.hidden, online, failed }))
    })
    .await
    .map_err(err)?
}

/// Ask online about `song` unless the answer is already kept at `path`.
fn look_up(path: &Path, song: &Song, url: &str) -> Result<(), String> {
    let now = crate::now_secs();
    if read_kept(path).settled(now) {
        return Ok(());
    }
    let mut resting = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    if read_kept(path).settled(now) {
        return Ok(());
    }
    if resting.is_some_and(|until| Instant::now() < until) {
        return Err("The lyrics site didn't answer a moment ago.".into());
    }
    match lrclib::find(url, song) {
        Ok(found) => {
            *resting = None;
            write(path, &Kept { online: found, asked: now, ..read_kept(path) })
        }
        Err(e) => {
            eprintln!("[lyrics] {}", e.what);
            // Up to 30% more, so everyone held off together doesn't come back together.
            let asked_for = e.wait.mul_f64(1.0 + rand::random::<f64>() * 0.3);
            *resting = Some(Instant::now() + asked_for.max(REST));
            Err(e.what)
        }
    }
}

/// Correct a song's words: shift them, or say they're the wrong ones.
#[tauri::command]
pub fn lyrics_adjust(app: AppHandle, st: State<'_, PlayerState>, rel: String, offset_ms: i64, hidden: bool) -> CmdResult<()> {
    let song = song_of(&st, &rel).ok_or("That song isn't in the library.")?;
    let path = kept_path(&app, &song)?;
    write(&path, &Kept { offset_ms: offset_ms.clamp(-60_000, 60_000), hidden, ..read_kept(&path) })?;
    let _ = app.emit("lyrics-changed", ());
    Ok(())
}

/// Whether words are looked up online; with `set`, change it.
#[tauri::command]
pub fn lyrics_online(app: AppHandle, set: Option<bool>) -> CmdResult<bool> {
    if let Some(online) = set {
        write(&prefs_path(&app)?, &Prefs { online })?;
        let _ = app.emit("lyrics-changed", ());
    }
    Ok(prefs(&app).online)
}

#[derive(Serialize)]
pub struct SongAt {
    rel: Option<String>,
    item_id: u64,
    position_ms: u64,
}

/// The song `lead_ms` after what's heard now, and where in it that is (the
/// TV's picture is drawn that far ahead, into the next song at times).
#[tauri::command]
pub fn song_at(app: AppHandle, st: State<'_, PlayerState>, lead_ms: u32) -> Option<SongAt> {
    let a = st.player().song_ahead(lead_ms.min(15_000))?;
    let root = PathBuf::from(crate::load_settings(&app).library_root);
    Some(SongAt { rel: rel_of(&root, &a.path), item_id: a.item_id, position_ms: a.position_ms })
}

mod lrclib {
    use super::*;
    use rbsync_core::dj_news::USER_AGENT;
    use rbsync_core::lyrics::{pick, Found};

    pub const URL: &str = "https://lrclib.net";

    #[derive(Debug)]
    pub struct Failed {
        pub what: String,
        /// How long the site asked to be left alone (`Retry-After`).
        pub wait: Duration,
    }

    /// Words for `song`; None when the library has none. Errors are only
    /// for a site that can't be reached or is out of order.
    pub fn find(url: &str, song: &Song) -> Result<Option<Lyrics>, Failed> {
        let (title, artist) = (song.plain_title(), song.main_artist());
        if title.is_empty() || artist.is_empty() {
            return Ok(None);
        }
        let secs = (song.duration_ms as f64 / 1000.0).round().to_string();
        let exact: Option<Found> = get(url, "/api/get", &[("track_name", &song.title), ("artist_name", &song.artist), ("album_name", &song.album), ("duration", &secs)])?;
        if let Some(l) = exact.and_then(|f| pick(song, &[f])).filter(|l| !l.lines.is_empty()) {
            return Ok(Some(l));
        }
        // Not under this exact name, or without times: look through the others.
        let all: Option<Vec<Found>> = get(url, "/api/search", &[("track_name", &title), ("artist_name", &artist)])?;
        Ok(pick(song, &all.unwrap_or_default()))
    }

    fn get<T: serde::de::DeserializeOwned>(url: &str, path: &str, query: &[(&str, &str)]) -> Result<Option<T>, Failed> {
        let mut r = ureq::get(&format!("{url}{path}")).set("User-Agent", USER_AGENT).timeout(Duration::from_secs(12));
        for (k, v) in query {
            r = r.query(k, v);
        }
        match r.call() {
            Ok(a) => a.into_json().map(Some).map_err(|e| Failed { what: format!("lrclib{path}: {e}"), wait: Duration::ZERO }),
            // Not there, or a question it can't take (a song hours long).
            Err(ureq::Error::Status(400 | 404 | 422, _)) => Ok(None),
            // (Not the whole error: it would put the song's name in the log.)
            Err(ureq::Error::Status(code, a)) => {
                let secs = a.header("Retry-After").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
                Err(Failed { what: format!("lrclib{path} answered {code}"), wait: Duration::from_secs(secs.min(24 * 3600)) })
            }
            Err(ureq::Error::Transport(e)) => Err(Failed { what: format!("lrclib{path}: {}", e.kind()), wait: Duration::ZERO }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the site: answers in turn, and hands back what it was asked.
    fn site(answers: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let s = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", s.server_addr());
        let t = std::thread::spawn(move || {
            answers
                .into_iter()
                .map(|(code, body)| {
                    let r = s.recv().unwrap();
                    let asked = r.url().to_string();
                    r.respond(tiny_http::Response::from_string(body).with_status_code(code)).unwrap();
                    asked
                })
                .collect()
        });
        (url, t)
    }

    /// Asks the real site (or a relay to it, in LRCLIB_URL). `cargo test -p rockbox-sync real_site -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn asks_the_real_site() {
        for (artist, title, album, secs) in [
            ("ABBA", "Dancing Queen", "Arrival", 231),
            ("Queen", "Bohemian Rhapsody (Remastered 2011)", "Some Compilation", 354),
            ("Shakira feat. Wyclef Jean", "Hips Don't Lie", "Oral Fixation, Vol. 2", 218),
            ("Nobody At All 4711", "No Such Song 4711", "None", 200),
        ] {
            let song = Song { artist: artist.into(), title: title.into(), album: album.into(), duration_ms: secs * 1000 };
            let l = lrclib::find(&std::env::var("LRCLIB_URL").unwrap_or(lrclib::URL.into()), &song).unwrap();
            println!("{artist} - {title}: {:?} timed lines", l.map(|l| l.lines.len()));
        }
    }

    #[test]
    fn looks_a_song_up_once_and_keeps_corrections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lyrics/x.json");
        let song = Song { artist: "A & B".into(), title: "Song (feat. C)".into(), album: "Álbum".into(), duration_ms: 200_000 };
        write(&path, &Kept { offset_ms: 500, ..Default::default() }).unwrap();
        let hit = serde_json::json!([{ "trackName": "Song", "artistName": "A & B", "duration": 201.0, "instrumental": false, "plainLyrics": "hi", "syncedLyrics": "[00:01.00]hi" }]);
        let (url, t) = site(vec![(404, "{}".into()), (200, hit.to_string())]);
        look_up(&path, &song, &url).unwrap();
        let asked = t.join().unwrap();
        assert!(asked[0].starts_with("/api/get?") && asked[0].contains("artist_name=A+%26+B") && asked[0].contains("duration=200"), "{asked:?}");
        assert!(asked[1].starts_with("/api/search?") && asked[1].contains("track_name=Song&"), "{asked:?}");
        let k = read_kept(&path);
        assert_eq!((k.online.as_ref().unwrap().lines.len(), k.offset_ms), (1, 500));
        // Kept: nothing is asked (there's no site there any more).
        look_up(&path, &song, &url).unwrap();

        // Nobody has it: remembered too, for a while.
        let none = dir.path().join("lyrics/y.json");
        let (url, t) = site(vec![(404, "{}".into()), (200, "[]".into())]);
        look_up(&none, &song, &url).unwrap();
        t.join().unwrap();
        let k = read_kept(&none);
        assert!(k.online.is_none() && k.settled(k.asked + 60) && !k.settled(k.asked + ASK_AGAIN_SECS));

        // Out of order: not remembered as "no words", and given a rest.
        let down = dir.path().join("lyrics/z.json");
        let (url, t) = site(vec![(503, "busy".into())]);
        assert!(look_up(&down, &song, &url).is_err());
        t.join().unwrap();
        assert_eq!(read_kept(&down), Kept::default());
        assert!(look_up(&down, &song, &url).is_err());
    }
}

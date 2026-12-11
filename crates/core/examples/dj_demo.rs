//! Print a DJ show and stations from a copy of the app's library database
//! and Winamp's library: `dj_demo <library.db> <Winamp ml dir> <library root> [seed]`.
use rbsync_core::dj::{self, Profile, ShowOptions, SkipStats, Song, StationId};
use rbsync_core::library::LibraryDb;
use rbsync_core::{nde, pathmap::pc_abs_to_rel};
use std::collections::HashMap;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let db = LibraryDb::open(Path::new(&a[1])).expect("library db");
    let tracks = db.load().expect("tracks");
    let mut plays: HashMap<String, (u32, Option<i64>, u8)> = HashMap::new();
    if let Ok(Some(lib)) = nde::Library::open(Path::new(&a[2])) {
        for s in &lib.songs {
            if let Some(rel) = pc_abs_to_rel(&s.filename, &a[3]) {
                plays.insert(rel.to_lowercase(), (s.playcount, s.lastplay, s.rating));
            }
        }
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let songs: Vec<Song> = tracks
        .iter()
        .map(|t| {
            let (p, last, r) = plays.get(&t.rel.to_lowercase()).copied().unwrap_or((0, None, 0));
            Song { track: t, rating: r, plays: p, last_played: last, liked: false, skips: SkipStats::default(), banned: false }
        })
        .collect();
    let p = Profile::new(songs, now);
    let seed = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(1);
    println!("{} songs, {} artists, {} favorites, {} seldom", p.songs.len(), p.artists.len(), p.favorites.len(), p.seldom.len());
    println!("Favorites: {}", p.favorites.iter().take(15).map(|k| p.artists[k].name.as_str()).collect::<Vec<_>>().join(", "));
    let show = dj::show(&p, &ShowOptions { sign: None, minutes: 90, seed, history: Default::default(), news: Default::default(), sounds: Default::default(), ipod: false });
    println!("\n== Show ({} min) ==\n\"{}\"", show.duration_ms / 60000, show.opener);
    let by: HashMap<&str, &rbsync_core::library::Track> = tracks.iter().map(|t| (t.rel.as_str(), t)).collect();
    for s in &show.sets {
        println!("\n## {}\n  \"{}\"", s.title, s.intro);
        for pk in &s.picks {
            let t = by[pk.rel.as_str()];
            println!("  - {} — {} ({:?})  [{}]", t.title, t.artist, t.year, pk.why);
        }
    }
    let mut rng = dj::Rng::new(seed);
    for id in StationId::ALL {
        let st = dj::station(&p, id, 8, &mut rng);
        println!("\n== {} ==", st.name);
        for pk in &st.picks {
            let t = by[pk.rel.as_str()];
            println!("  - {} — {}  [{}]", t.title, t.artist, pk.why);
        }
    }
}

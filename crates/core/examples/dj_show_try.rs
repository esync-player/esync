//! Make shows from a copy of the app's library database, to read what the DJ
//! would play and say: `dj_show_try <library.db> <sign or none> <days>`
use rbsync_core::dj::{sign_daily, show, History, Profile, ShowOptions, SkipStats, Song, Sound};
use rbsync_core::library::LibraryDb;
use rbsync_core::star_sign::Sign;
use std::collections::HashMap;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let db = LibraryDb::open(Path::new(&a[1])).expect("library db");
    let tracks = db.load().expect("tracks");
    let (plays, stars, listens) = (db.plays().expect("plays"), db.ratings().expect("ratings"), db.listens().expect("listens"));
    let sounds: HashMap<String, Sound> = db.sounds().expect("sounds").into_iter().filter_map(|(r, (_, j))| serde_json::from_str(&j).ok().map(|s| (r, s))).collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let songs: Vec<Song> = tracks
        .iter()
        .map(|t| {
            let get = |k: &str| (plays.get(k).copied(), stars.get(k).map_or(0, |s| s.0));
            let (x, y) = (get(&t.rel), get(&t.rel.to_lowercase()));
            let (p, rating) = (x.0.or(y.0).unwrap_or((0, 0)), x.1.max(y.1));
            let l = listens.get(&t.rel.to_lowercase());
            let last = l.and_then(|l| l.last_full).max((p.1 > 0).then_some(p.1));
            Song { track: t, rating, plays: p.0, last_played: last, liked: false, skips: l.map_or_else(SkipStats::default, |l| SkipStats::from_times(&l.skips, last, now)), banned: false }
        })
        .collect();
    let mut p = Profile::new(songs, now);
    p.taste = db.taste().expect("taste");
    println!("{} songs, {} heard, {} lanes", tracks.len(), sounds.values().filter(|s| s.feel.is_some()).count(), p.taste.lanes.len());
    let by: HashMap<&str, &rbsync_core::library::Track> = tracks.iter().map(|t| (t.rel.as_str(), t)).collect();
    let mut history = History::default();
    for day in 0..a[3].parse::<i64>().expect("days") {
        // Each show remembers the ones before, as if a day apart.
        let opts = ShowOptions { minutes: 90, seed: day as u64 + 1, history: history.clone(), news: Default::default(), sounds: sounds.clone(), ipod: false, sign: Sign::from_id(&a[2]) };
        let t0 = std::time::Instant::now();
        let s = show(&p, &opts);
        println!("\n######## show {} ({:.1} s)", day + 1, t0.elapsed().as_secs_f32());
        for set in &s.sets {
            println!("## [{}] {}\n   \"{}\"", set.kind, set.title, set.intro);
            for x in &set.picks {
                let t = by[x.rel.as_str()];
                println!("  - {} | {} | {}", t.artist, t.title, x.why);
            }
        }
        if day == 0 {
            println!("## daily mix");
            for x in sign_daily(&p, &opts, 15) {
                let t = by[x.rel.as_str()];
                println!("  - {} | {} | {}", t.artist, t.title, x.why);
            }
        }
        history.record(&s, now - (20 - day) * 86_400);
    }
}

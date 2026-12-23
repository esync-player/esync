//! Try requests to the DJ against a copy of the app's library database:
//! `dj_ask_try <library.db> <llama-server port, or 0 for none> <minutes> <request>...`
use rbsync_core::dj::{Profile, ShowOptions, SkipStats, Song, Sound};
use rbsync_core::dj_ask::{self, Angle};
use rbsync_core::library::LibraryDb;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Instant;

/// One question to a llama-server on this computer.
fn chat(port: u16, system: &str, user: &str, temperature: f64, max_tokens: usize, schema: serde_json::Value) -> Option<String> {
    let body = serde_json::json!({
        "messages": [{ "role": "system", "content": system }, { "role": "user", "content": user }],
        "temperature": temperature, "top_p": 0.95, "max_tokens": max_tokens,
        "response_format": { "type": "json_schema", "json_schema": { "name": "answer", "strict": true, "schema": schema } },
    })
    .to_string();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
    write!(s, "POST /v1/chat/completions HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    let v: serde_json::Value = serde_json::from_str(out.split_once("\r\n\r\n")?.1).ok()?;
    Some(v["choices"][0]["message"]["content"].as_str()?.to_string())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let db = LibraryDb::open(Path::new(&a[1])).expect("library db");
    let (port, minutes): (u16, u32) = (a[2].parse().expect("port"), a[3].parse().expect("minutes"));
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
    let p = Profile::new(songs, now);
    let known = rbsync_core::dj_style::of_songs(&p).iter().filter(|s| !s.is_empty()).count();
    println!("{} songs, {} with a known style", tracks.len(), known);
    let by: HashMap<&str, &rbsync_core::library::Track> = tracks.iter().map(|t| (t.rel.as_str(), t)).collect();
    for (k, text) in a[4..].iter().enumerate() {
        let t0 = Instant::now();
        let mut ask = dj_ask::parse(text, &p);
        println!("\n==== {text}\nheard: {:?}, missed: {:?}", ask.moods, ask.missed);
        if port > 0 && dj_ask::needs_model(&ask) {
            let r = chat(port, dj_ask::MODEL_SYSTEM, &dj_ask::model_prompt(&ask), 0.2, 80, dj_ask::model_schema());
            println!("model: {r:?}");
            dj_ask::apply_model(&mut ask, &r.unwrap_or_default());
        }
        let opts = ShowOptions { minutes, seed: now as u64 + k as u64, history: Default::default(), news: Default::default(), sounds: sounds.clone(), ipod: false, sign: None };
        let mut judge = |set: &Angle, songs: &[String]| {
            let r = chat(port, dj_ask::JUDGE_SYSTEM, &dj_ask::judge_prompt(text, set, songs), 0.0, 60 * songs.len(), dj_ask::judge_schema(songs.len())).unwrap_or_default();
            let v = dj_ask::read_scores(&r, songs.len());
            let line: Vec<String> = songs.iter().zip(&v).map(|(s, x)| format!("{} {s}", x.map_or("?".into(), |x| x.to_string()))).collect();
            println!("  judged for {}: {}", set.title, line.join(" | "));
            v
        };
        let show = if port > 0 { dj_ask::show_judged(&p, &opts, &ask, Some(&mut judge)) } else { dj_ask::show(&p, &opts, &ask) };
        match show {
            Err(e) => println!("  {e}"),
            Ok(s) => {
                println!("\"{}\" {} ({:.1} s)", s.opener, s.note, t0.elapsed().as_secs_f32());
                for set in &s.sets {
                    println!("## {} | {}", set.title, set.intro);
                    for x in &set.picks {
                        let t = by[x.rel.as_str()];
                        println!("  - {} | {} | {}", t.artist, t.title, x.why);
                    }
                }
            }
        }
    }
}

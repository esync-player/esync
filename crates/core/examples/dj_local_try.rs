//! Speak lines with the phone's DJ voice, and time it:
//! `dj_local_try <engine library> <kokoro folder> <out folder> [threads] [line...]`
use rbsync_core::dj_local::Voice;
use std::path::Path;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let threads = a.get(4).and_then(|t| t.parse().ok()).unwrap_or(4);
    let own: Vec<String> = a.iter().skip(5).cloned().collect();
    let lines = if own.is_empty() {
        vec![
            "Right then, here's a proper cracker from Radiohead to kick things off, and after that we're heading back to 1995 for a bit of Oasis.".to_string(),
            "Metallica, Elvis Presley and Taylor Swift walk into a set together. Go on, trust me on this one.".to_string(),
            "Three from Soundgarden, Weezer and Khruangbin, all songs you haven't heard since the autumn.".to_string(),
        ]
    } else {
        own
    };
    let t = Instant::now();
    let names = rbsync_core::dj_voice::merged_names(&[]);
    let mut v = Voice::load(Path::new(&a[1]), Path::new(&a[2]), &names, threads).expect("load");
    println!("loaded in {:.1} s", t.elapsed().as_secs_f64());
    for (k, line) in lines.iter().enumerate() {
        let out = Path::new(&a[3]).join(format!("line-{}.wav", k + 1));
        let t = Instant::now();
        v.say(line, &out).expect("say");
        let took = t.elapsed().as_secs_f64();
        // 16-bit stereo at 24 kHz, slowed to 0.94.
        let secs = (std::fs::metadata(&out).expect("wav").len() as f64 - 44.0) / (24_000.0 * 0.94 * 4.0);
        println!("line {}: {took:.1} s of work for {secs:.1} s of speech ({:.2})", k + 1, took / secs);
    }
    if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
        s.lines().filter(|l| l.starts_with("VmHWM")).for_each(|l| println!("{l}"));
    }
}

//! Print what the DJ hears in songs: `cargo run --release -p rbsync_player --example analyze -- <files...>`
fn main() {
    for p in std::env::args().skip(1) {
        let t = std::time::Instant::now();
        match rbsync_player::analyze::analyze(std::path::Path::new(&p)) {
            Ok(f) => println!("{p}\n  {f:?}\n  {:.2} s", t.elapsed().as_secs_f32()),
            Err(e) => println!("{p}: {e}"),
        }
    }
}

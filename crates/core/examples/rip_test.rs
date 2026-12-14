//! Rip a CD with eSync's secure reader into a folder outside the library,
//! and print the CRCs to compare with an EAC log of the same CD.
//!
//! cargo run --release -p rbsync_core --example rip_test -- <drive> <offset> <out-folder> [--ctdb lookup.xml] [tracks...]
//! e.g. rip_test "\\.\F:" 667 "C:\rip-test" --ctdb ctdb.xml 12 15
//!
//! With --ctdb (a saved answer from db.cue.tools/lookup2.php), tracks that
//! don't match are read again, as the app does.

use rbsync_core::cd::{DiscToc, TocTrack};
use rbsync_core::ctdb::{self, DiscCrcs};
use rbsync_core::secure::{self, Pass, SectorSource};
use std::time::Instant;

struct Drive {
    reader: cd_da_reader::CdReader,
    opts: cd_da_reader::ReadOptions,
    leadout: u32,
    speed: Option<cd_da_reader::ReadSpeed>,
}

impl SectorSource for Drive {
    fn read(&mut self, lba: i64, count: u32) -> Result<Vec<u8>, String> {
        if lba < 0 {
            return Err("before the disc".into());
        }
        // A new speed is sent with the next read only; after that the
        // drive keeps it.
        let opts = match self.speed.take() {
            Some(sp) => self.opts.clone().with_read_speed(sp),
            None => self.opts.clone(),
        };
        self.reader.read_sector_range(lba as u32, count, &opts).map_err(|e| e.to_string())
    }
    fn defeat_cache(&mut self, near: i64) {
        let far = if near < self.leadout as i64 / 2 { self.leadout.saturating_sub(40) } else { 20 };
        let _ = self.reader.read_sector_range(far, 4, &self.opts);
    }

    fn slow_down(&mut self) {
        self.speed = Some(cd_da_reader::ReadSpeed::CustomMultiplier(4));
    }

    fn full_speed(&mut self) {
        self.speed = Some(cd_da_reader::ReadSpeed::Optimal);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: rip_test <drive> <offset> <out-folder> [tracks...]");
        std::process::exit(2);
    }
    let (drive, offset, out) = (&args[1], args[2].trim_start_matches('+').parse::<i32>().expect("offset"), std::path::PathBuf::from(&args[3]));
    let mut rest: Vec<String> = args[4..].to_vec();
    let entries = match rest.iter().position(|a| a == "--ctdb") {
        Some(i) => {
            let path = rest.get(i + 1).cloned().expect("--ctdb needs a file");
            rest.drain(i..i + 2);
            ctdb::parse_lookup(&std::fs::read_to_string(path).expect("read ctdb file"))
        }
        None => Vec::new(),
    };
    let only: Vec<u8> = rest.iter().filter_map(|a| a.parse().ok()).collect();
    std::fs::create_dir_all(&out).unwrap();
    let reader = cd_da_reader::CdReader::open_path(drive).expect("open drive");
    let t = reader.read_toc().expect("read TOC");
    let toc = DiscToc {
        tracks: t.tracks.iter().map(|x| TocTrack { number: x.number, start: x.start_lba, audio: x.is_audio }).collect(),
        leadout: t.leadout_lba,
    };
    println!("drive model: {:?}", rbsync_core::cd::drive_model(drive));
    println!("MusicBrainz disc ID: {}", toc.musicbrainz_id());
    println!("CTDB toc: {}", ctdb::toc_string(&toc));
    let opts = cd_da_reader::ReadOptions::default().with_read_speed(cd_da_reader::ReadSpeed::Unchanged);
    let mut d = Drive { reader, opts, leadout: toc.leadout, speed: None };
    let mut sums = DiscCrcs::new(&toc);
    let audio: Vec<TocTrack> = toc.audio_tracks().cloned().collect();
    let expected = ctdb::expected(&entries, audio.len());
    for tr in &audio {
        if !only.is_empty() && !only.contains(&tr.number) {
            continue;
        }
        let started = Instant::now();
        let idx = audio.iter().position(|a| a.number == tr.number).unwrap();
        let want = expected.get(idx).map(Vec::as_slice).unwrap_or(&[]);
        let r = secure::read_track_checked(&mut d, &toc, tr.number, offset, want, 3, &mut |p, a, b| {
            match p {
                Pass::Reread => eprint!("\r  track {} re-read round {a}/{b}   ", tr.number),
                Pass::Retry => eprintln!("\n  track {} didn't match CTDB, reading again ({a}/{b})", tr.number),
                _ => {}
            }
            true
        })
        .expect("read");
        sums.feed(tr.start as u64 * 588, &r.audio);
        let path = out.join(format!("{:02}.flac", tr.number));
        rbsync_core::flacout::write(&path, &r.audio, &vec![("TRACKNUMBER".into(), tr.number.to_string())]).expect("flac");
        println!(
            "Track {:>2}  Test CRC {}  Copy CRC {:08X}  re-read {}  suspicious {:?}  unreadable {}  CTDB {}  reads {}  {:.1}s",
            tr.number,
            r.test_crc.map_or("--------".to_string(), |c| format!("{c:08X}")),
            r.copy_crc,
            r.reread,
            secure::positions(&r.suspicious),
            r.unreadable,
            match r.ctdb_match { Some(true) => "match", Some(false) => "NO MATCH", None => "-" },
            r.attempts,
            started.elapsed().as_secs_f32()
        );
    }
    if only.is_empty() {
        println!("CTDB disc CRC {:08x}", sums.disc_crc());
        println!("CTDB track CRCs {}", sums.track_crcs().iter().map(|c| format!("{c:08x}")).collect::<Vec<_>>().join(" "));
    }
}

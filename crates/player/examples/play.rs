//! Smoke test on a real audio device.
//!
//!   cargo run -p rbsync_player --example play -- [--exclusive] [--seconds N] [--volume V] <file>...
//!   cargo run -p rbsync_player --example play -- [--exclusive] --tone <rate> <bits>
//!
//! `--tone` writes and plays a quiet (-60 dBFS) 1 kHz test tone, so it can
//! run without disturbing anyone even in exclusive mode (which ignores the
//! volume). Prints the player's status twice a second.

use rbsync_player::engine::{Cmd, PlayState};
use rbsync_player::{Player, PlayerSettings};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn write_tone(rate: u32, bits: u16, secs: u32) -> PathBuf {
    let path = std::env::temp_dir().join(format!("rbsync-tone-{rate}-{bits}-{secs}.wav"));
    let frames = rate * secs;
    let bps = bits / 8;
    let data_len = frames * 2 * bps as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2 * bps as u32).to_le_bytes());
    b.extend_from_slice(&(2 * bps).to_le_bytes());
    b.extend_from_slice(&bits.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    let amp = 0.001 * ((1i64 << (bits - 1)) - 1) as f64; // -60 dBFS
    for i in 0..frames {
        let v = (amp * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rate as f64).sin()).round() as i32;
        for _ in 0..2 {
            b.extend_from_slice(&v.to_le_bytes()[..bps as usize]);
        }
    }
    std::fs::write(&path, b).expect("write tone");
    path
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let mut settings = PlayerSettings { volume: 0.3, ..Default::default() };
    let mut seconds = 8u64;
    let mut files = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--exclusive" => settings.exclusive = true,
            "--seconds" => seconds = args.next().and_then(|s| s.parse().ok()).unwrap_or(8),
            "--volume" => settings.volume = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.3),
            "--tone" => {
                let rate = args.next().and_then(|s| s.parse().ok()).unwrap_or(96_000);
                let bits = args.next().and_then(|s| s.parse().ok()).unwrap_or(24);
                files.push(write_tone(rate, bits, 3 + files.len() as u32));
            }
            f => files.push(PathBuf::from(f)),
        }
    }
    if files.is_empty() {
        eprintln!("usage: play [--exclusive] [--seconds N] [--volume V] (--tone RATE BITS | FILE...)");
        std::process::exit(2);
    }
    let player = Player::new(settings);
    player.send(Cmd::PlayQueue { paths: files, start: 0 });
    let start = Instant::now();
    let mut was_playing = false;
    while start.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(500));
        let s = player.status();
        let out = s.output.as_ref().map(|o| {
            format!(
                "{} | {} Hz {}ch {} {}/{}-bit{}",
                o.device,
                o.rate,
                o.channels,
                if o.exclusive { "EXCLUSIVE" } else { "shared" },
                o.valid_bits,
                o.container_bits,
                o.note.as_ref().map(|n| format!(" | {n}")).unwrap_or_default()
            )
        });
        println!(
            "{:>5.1}s {:?} pos={}ms/{:?} fmt={:?} bit_perfect={} out={} err={:?}",
            start.elapsed().as_secs_f32(),
            s.state,
            s.position_ms,
            s.duration_ms,
            s.format.map(|f| format!("{}/{}/{}ch {}", f.bits, f.rate, f.channels, s.codec.clone().unwrap_or_default())),
            s.bit_perfect,
            out.unwrap_or_else(|| "-".into()),
            s.error
        );
        if s.state == PlayState::Playing {
            was_playing = true;
        } else if was_playing && s.state == PlayState::Stopped {
            println!("finished");
            break;
        }
    }
    player.send(Cmd::Stop);
    std::thread::sleep(Duration::from_millis(300));
}

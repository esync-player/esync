//! Checking a rip against the CUETools database (CTDB): other people's rips
//! of the same CD. If our tracks' checksums match theirs, the rip is
//! bit-perfect.
//!
//! The CTDB checksum is a plain CRC32 of the audio, leaving out the first
//! 10 sectors of the disc and the last 10 or so (drives differ most there).
//! Track checksums use the same cut: track 1 starts 10 sectors in and the
//! last track ends where the disc checksum does.

use crate::cd::DiscToc;
use serde::{Deserialize, Serialize};

/// Samples per CD sector.
pub const SAMPLES_PER_SECTOR: u64 = 588;
/// Samples left out at the start of the disc (10 sectors).
pub const EDGE_SAMPLES: u64 = 10 * SAMPLES_PER_SECTOR;

/// The disc as CTDB names it: track starts (data tracks marked `-`) and the
/// disc's length, in sectors.
pub fn toc_string(toc: &DiscToc) -> String {
    let mut parts: Vec<String> = toc
        .tracks
        .iter()
        .map(|t| format!("{}{}", if t.audio { "" } else { "-" }, t.start))
        .collect();
    parts.push(toc.leadout.to_string());
    parts.join(":")
}

/// One group of matching rips in the database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CtdbEntry {
    pub crc: u32,
    /// How many people's rips agree with it.
    pub confidence: u32,
    /// Per-track checksums (older entries only have the disc's).
    pub track_crcs: Vec<u32>,
}

/// Read a `lookup2.php` answer.
pub fn parse_lookup(xml: &str) -> Vec<CtdbEntry> {
    use quick_xml::events::Event;
    let mut out = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) if e.local_name().as_ref() == b"entry" => {
                let mut crc = None;
                let mut confidence = 0;
                let mut track_crcs = Vec::new();
                for a in e.attributes().flatten() {
                    let v = a.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
                    match a.key.local_name().as_ref() {
                        b"crc32" => crc = u32::from_str_radix(v.trim(), 16).ok(),
                        b"confidence" => confidence = v.trim().parse().unwrap_or(0),
                        b"trackcrcs" => {
                            track_crcs = v.split_whitespace().filter_map(|c| u32::from_str_radix(c, 16).ok()).collect()
                        }
                        _ => {}
                    }
                }
                if let Some(crc) = crc {
                    out.push(CtdbEntry { crc, confidence, track_crcs });
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Works out the CTDB checksums while the rip goes, from the final
/// (offset-corrected) audio, fed in disc order.
#[derive(Clone)]
pub struct DiscCrcs {
    /// Sample ranges [start, end) for each audio track, then the disc.
    ranges: Vec<(u64, u64)>,
    hashers: Vec<crc32fast::Hasher>,
}

impl DiscCrcs {
    pub fn new(toc: &DiscToc) -> Self {
        let audio: Vec<_> = toc.audio_tracks().collect();
        let first = audio.first().map_or(0, |t| t.start as u64) * SAMPLES_PER_SECTOR;
        let end_all = toc.audio_leadout() as u64 * SAMPLES_PER_SECTOR;
        let suffix = EDGE_SAMPLES + (end_all - first) % EDGE_SAMPLES;
        let (lo, hi) = (first + EDGE_SAMPLES, end_all.saturating_sub(suffix));
        let mut ranges: Vec<(u64, u64)> = audio
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let s = t.start as u64 * SAMPLES_PER_SECTOR;
                let e = audio.get(i + 1).map_or(end_all, |n| n.start as u64 * SAMPLES_PER_SECTOR);
                (s.clamp(lo, hi), e.clamp(lo, hi))
            })
            .collect();
        ranges.push((lo, hi));
        let hashers = vec![crc32fast::Hasher::new(); ranges.len()];
        DiscCrcs { ranges, hashers }
    }

    /// Add audio (16-bit stereo, little-endian) that starts at `sample`,
    /// counted from the start of the disc.
    pub fn feed(&mut self, sample: u64, bytes: &[u8]) {
        let n = bytes.len() as u64 / 4;
        let (a, b) = (sample, sample + n);
        for (i, &(s, e)) in self.ranges.iter().enumerate() {
            let (from, to) = (a.max(s), b.min(e));
            if from < to {
                self.hashers[i].update(&bytes[((from - a) * 4) as usize..((to - a) * 4) as usize]);
            }
        }
    }

    pub fn track_crcs(&self) -> Vec<u32> {
        self.hashers[..self.hashers.len() - 1].iter().map(|h| h.clone().finalize()).collect()
    }

    pub fn disc_crc(&self) -> u32 {
        self.hashers.last().map_or(0, |h| h.clone().finalize())
    }
}

/// The CTDB checksum of one track, from that track's audio alone.
pub fn track_crc(toc: &DiscToc, number: u8, audio: &[u8]) -> u32 {
    let Some(i) = toc.audio_tracks().position(|t| t.number == number) else { return 0 };
    let start = toc.audio_tracks().nth(i).map_or(0, |t| t.start as u64) * SAMPLES_PER_SECTOR;
    let mut sums = DiscCrcs::new(toc);
    sums.feed(start, audio);
    sums.track_crcs()[i]
}

/// How far (in samples) another pressing of the same CD can be shifted and
/// still be found: just under the 10 sectors left out at the disc's edges.
/// (Shifts of over 5 sectors do turn up on real CDs.)
pub const MAX_SHIFT: usize = EDGE_SAMPLES as usize - 1;

/// Look for one track in other pressings of the CD. Pressings of the same CD
/// often hold the same audio a few hundred samples earlier or later, and then
/// no checksum matches although every sample was read right.
///
/// `before` and `after` are the audio right around the track (up to
/// [`MAX_SHIFT`] samples of each are used). Returns the checksums from
/// `expected` that match, each with how many samples later than in the other
/// pressing our audio sits, the smallest shift first.
pub fn find_shifted(toc: &DiscToc, number: u8, before: &[u8], audio: &[u8], after: &[u8], expected: &[u32]) -> Vec<(u32, i32)> {
    let Some(i) = toc.audio_tracks().position(|t| t.number == number) else { return Vec::new() };
    let start = toc.audio_tracks().nth(i).map_or(0, |t| t.start as u64) * SAMPLES_PER_SECTOR;
    let (s, e) = DiscCrcs::new(toc).ranges[i];
    let margin = MAX_SHIFT.min(before.len() / 4).min(after.len() / 4);
    let len = e.saturating_sub(s) as usize;
    // Where the unshifted window starts in `audio`.
    let lead = s.saturating_sub(start) as usize;
    if len == 0 || margin == 0 || expected.is_empty() || audio.len() < (lead + len) * 4 {
        return Vec::new();
    }
    let pieces = [&before[before.len() - margin * 4..], audio, after];
    // Add samples [from, to), counted from `margin` samples before the track.
    let add = |h: &mut crc32fast::Hasher, from: usize, to: usize| {
        let mut at = 0;
        for p in pieces {
            let n = p.len() / 4;
            let (a, b) = (from.max(at), to.min(at + n));
            if a < b {
                h.update(&p[(a - at) * 4..(b - at) * 4]);
            }
            at += n;
        }
    };
    // The checksum of a window follows from the checksums of everything up to
    // its start and up to its end, so each shift costs next to nothing:
    // crc(window) = crc(up to the end) ^ grow(crc(up to the start)).
    let columns: Vec<u32> = (0..32)
        .map(|bit| {
            let mut h = crc32fast::Hasher::new_with_initial_len(1 << bit, 0);
            h.combine(&crc32fast::Hasher::new_with_initial_len(0, len as u64 * 4));
            h.finalize()
        })
        .collect();
    let grow = |crc: u32| (0..32).filter(|b| crc >> b & 1 == 1).fold(0, |x, b| x ^ columns[b]);
    let mut head = crc32fast::Hasher::new();
    let mut tail = crc32fast::Hasher::new();
    add(&mut tail, lead, lead + len);
    let mut found: Vec<(u32, i32)> = Vec::new();
    for k in 0..=2 * margin {
        let crc = tail.clone().finalize() ^ grow(head.clone().finalize());
        if expected.contains(&crc) {
            found.push((crc, k as i32 - margin as i32));
        }
        add(&mut head, lead + k, lead + k + 1);
        add(&mut tail, lead + len + k, lead + len + k + 1);
    }
    found.sort_by_key(|f| f.1.abs());
    let mut seen = Vec::new();
    found.retain(|f| !seen.contains(&f.0) && { seen.push(f.0); true });
    found
}

/// What the database says each track's checksum can be (one list per audio
/// track; empty when no entry has per-track checksums).
pub fn expected(entries: &[CtdbEntry], tracks: usize) -> Vec<Vec<u32>> {
    (0..tracks)
        .map(|i| entries.iter().filter(|e| e.track_crcs.len() == tracks).map(|e| e.track_crcs[i]).collect())
        .collect()
}

/// For each track: (matching rips, all rips) when the track matched.
/// `shifted` has the checksums each track matched in other pressings
/// ([`find_shifted`]); it may be shorter than `tracks`.
pub fn track_matches(entries: &[CtdbEntry], tracks: &[u32], shifted: &[Vec<u32>], disc: u32) -> Vec<Option<(u32, u32)>> {
    let total: u32 = entries.iter().map(|e| e.confidence).sum();
    (0..tracks.len())
        .map(|i| {
            let n: u32 = entries
                .iter()
                .filter(|e| {
                    if e.track_crcs.len() == tracks.len() {
                        e.track_crcs[i] == tracks[i] || shifted.get(i).is_some_and(|s| s.contains(&e.track_crcs[i]))
                    } else {
                        e.crc == disc
                    }
                })
                .map(|e| e.confidence)
                .sum();
            (n > 0).then_some((n, total))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cd::TocTrack;

    fn toc() -> DiscToc {
        DiscToc {
            tracks: vec![
                TocTrack { number: 1, start: 0, audio: true },
                TocTrack { number: 2, start: 100, audio: true },
                TocTrack { number: 3, start: 250 + 11_400, audio: false },
            ],
            leadout: 20_000,
        }
    }

    #[test]
    fn toc_for_ctdb() {
        assert_eq!(toc_string(&toc()), "0:100:-11650:20000");
    }

    #[test]
    fn checksums_skip_the_disc_edges() {
        let t = toc();
        // 250 sectors of audio: samples 0..147000.
        let total = 250 * 588u64;
        let audio: Vec<u8> = (0..total * 4).map(|i| (i * 7 % 251) as u8).collect();
        // Fed in uneven pieces, the result is the same.
        let mut a = DiscCrcs::new(&t);
        a.feed(0, &audio);
        let mut b = DiscCrcs::new(&t);
        let mut pos = 0u64;
        for chunk in audio.chunks(4 * 1001) {
            b.feed(pos, chunk);
            pos += chunk.len() as u64 / 4;
        }
        assert_eq!(a.track_crcs(), b.track_crcs());
        assert_eq!(a.disc_crc(), b.disc_crc());
        // Track 1 starts 10 sectors in; the end is cut by 10 sectors plus
        // the remainder (147000 % 5880 = 0, so exactly 10 sectors).
        let s = |from: u64, to: u64| crc32fast::hash(&audio[(from * 4) as usize..(to * 4) as usize]);
        assert_eq!(a.track_crcs(), vec![s(5880, 58_800), s(58_800, total - 5880)]);
        assert_eq!(a.disc_crc(), s(5880, total - 5880));
    }

    #[test]
    fn lookup_answer() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<ctdb xmlns="http://db.cuetools.net/ns/mmd-1.0#">
  <entry confidence="12" crc32="0a1b2c3d" id="1" npar="8" stride="5880" toc="0:100:250" trackcrcs="00000001 00000002" />
  <entry confidence="3" crc32="deadbeef" id="2" npar="8" stride="5880" toc="0:100:250" />
</ctdb>"#;
        let e = parse_lookup(xml);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].crc, 0x0a1b2c3d);
        assert_eq!(e[0].track_crcs, vec![1, 2]);
        let m = track_matches(&e, &[1, 9], &[], 0xdeadbeef);
        // Track 1 matches the first group; track 2 only through the
        // second group's disc checksum.
        assert_eq!(m, vec![Some((12 + 3, 15)), Some((3, 15))]);
        assert_eq!(track_matches(&e, &[1, 9], &[], 0), vec![Some((12, 15)), None]);
        // Track 2 was found in another pressing.
        assert_eq!(track_matches(&e, &[1, 9], &[vec![], vec![2]], 0), vec![Some((12, 15)), Some((12, 15))]);
    }

    #[test]
    fn another_pressing_is_found() {
        let t = toc();
        let total = 250 * 588usize;
        // Audio that never repeats, with some to spare on both sides.
        let spare = 10 * 588usize;
        let mut x = 1u32;
        let all: Vec<u8> = (0..(total + 2 * spare) * 4)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        let part = |from: usize, to: usize| &all[from * 4..to * 4];
        for shift in [-5879i32, -3688, -1, 1, 30, 5879] {
            // The other pressing: the same audio, `shift` samples along.
            let o = (spare as i32 + shift) as usize;
            let mut other = DiscCrcs::new(&t);
            other.feed(0, part(o, o + total));
            let theirs = other.track_crcs();
            for (n, a, b) in [(1u8, 0, 100 * 588), (2, 100 * 588, total)] {
                let (a, b) = (a + spare, b + spare);
                let i = n as usize - 1;
                let got = find_shifted(&t, n, part(a - MAX_SHIFT, a), part(a, b), part(b, b + MAX_SHIFT), &[7, theirs[i]]);
                assert_eq!(got, vec![(theirs[i], shift)]);
            }
        }
        // Different audio isn't.
        let (a, b) = (spare, spare + 100 * 588);
        let mut bad = part(a, b).to_vec();
        bad[200_000] ^= 1;
        let mut other = DiscCrcs::new(&t);
        other.feed(0, part(spare + 30, spare + 30 + total));
        assert!(find_shifted(&t, 1, part(a - MAX_SHIFT, a), &bad, part(b, b + MAX_SHIFT), &other.track_crcs()).is_empty());
    }
}

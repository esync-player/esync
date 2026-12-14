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

/// What the database says each track's checksum can be (one list per audio
/// track; empty when no entry has per-track checksums).
pub fn expected(entries: &[CtdbEntry], tracks: usize) -> Vec<Vec<u32>> {
    (0..tracks)
        .map(|i| entries.iter().filter(|e| e.track_crcs.len() == tracks).map(|e| e.track_crcs[i]).collect())
        .collect()
}

/// For each track: (matching rips, all rips) when the track matched.
pub fn track_matches(entries: &[CtdbEntry], tracks: &[u32], disc: u32) -> Vec<Option<(u32, u32)>> {
    let total: u32 = entries.iter().map(|e| e.confidence).sum();
    (0..tracks.len())
        .map(|i| {
            let n: u32 = entries
                .iter()
                .filter(|e| {
                    if e.track_crcs.len() == tracks.len() {
                        e.track_crcs[i] == tracks[i]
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
        let m = track_matches(&e, &[1, 9], 0xdeadbeef);
        // Track 1 matches the first group; track 2 only through the
        // second group's disc checksum.
        assert_eq!(m, vec![Some((12 + 3, 15)), Some((3, 15))]);
        assert_eq!(track_matches(&e, &[1, 9], 0), vec![Some((12, 15)), None]);
    }
}

//! Secure CD reading, the way EAC's secure mode works.
//!
//! Every track is read twice (a test pass and a copy pass). Where the two
//! passes agree, the audio is taken as read. Where they don't, or a read
//! failed, those sectors are read again and again (the drive's cache cleared
//! first, so it can't hand back the same answer from memory) until one
//! version has come back the same at least [`CONFIRM`] times. A spot that
//! never settles is a suspicious position, reported like EAC does.
//!
//! The drive's read offset is corrected here: a drive that reads `offset`
//! samples late is asked for the audio `offset` samples later, so the result
//! starts exactly where the track does. Audio before the disc or past its
//! end that the drive won't give is filled with silence, as EAC does.
//!
//! The drive itself is behind [`SectorSource`], so all of this is tested
//! with a pretend drive that makes mistakes.

use crate::cd::{DiscToc, SECTOR_BYTES};

/// Samples per sector.
const SPS: i64 = 588;
/// A sector must read the same this many times to count as settled.
pub const CONFIRM: u32 = 3;
/// Most reads of one troubled sector before giving up on it.
pub const MAX_READS: u32 = 20;
/// Sectors read at once in the main passes (about 1 second).
const CHUNK: u32 = 75;

pub trait SectorSource {
    /// Read `count` audio sectors from `lba` (2352 bytes each).
    fn read(&mut self, lba: i64, count: u32) -> Result<Vec<u8>, String>;
    /// Make sure the next read comes from the disc, not the drive's cache.
    fn defeat_cache(&mut self, near: i64);
    /// Read more slowly from now on (a damaged spot often reads better
    /// slowly). Drives may ignore it.
    fn slow_down(&mut self) {}
    /// Back to full speed after [`SectorSource::slow_down`].
    fn full_speed(&mut self) {}
}

/// Progress: which pass, how far, out of how much. Return false to stop.
pub type Progress<'a> = &'a mut dyn FnMut(Pass, u32, u32) -> bool;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Test,
    Copy,
    Reread,
    /// Reading the whole track again because it didn't match the database
    /// (attempt number, out of how many).
    Retry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackRead {
    /// The track's audio, offset corrected (16-bit stereo, little-endian).
    pub audio: Vec<u8>,
    /// CRC32 of the test pass, if it equals the final audio.
    pub test_crc: Option<u32>,
    /// CRC32 of the final audio (EAC's "Copy CRC").
    pub copy_crc: u32,
    /// Sectors read again because the passes disagreed or failed.
    pub reread: u32,
    /// Where the audio never settled, in samples from the track's start.
    pub suspicious: Vec<u64>,
    /// Sectors the drive refused to read at all (filled with silence).
    pub unreadable: u32,
    /// The listener stopped the rip.
    pub cancelled: bool,
    /// Matched other rips in the CUETools database (None: nothing to check).
    pub ctdb_match: Option<bool>,
    /// The match was with another pressing of the CD, whose audio sits this
    /// many samples away: the checksums there, and the shift of each.
    pub shifted: Vec<(u32, i32)>,
    /// Times the whole track was read (1 unless it was read again to match
    /// the database).
    pub attempts: u32,
}

/// One pass over a run of sectors: the audio, and which sectors read at all.
struct Read {
    data: Vec<u8>,
    ok: Vec<bool>,
}

impl Read {
    fn sector(&self, i: usize) -> Option<&[u8]> {
        self.ok[i].then(|| &self.data[i * SECTOR_BYTES..(i + 1) * SECTOR_BYTES])
    }
}

/// A sector's fingerprint, so the test pass needn't be kept in memory.
fn fingerprint(b: &[u8]) -> [u8; 16] {
    let h = blake3::hash(b);
    let mut out = [0; 16];
    out.copy_from_slice(&h.as_bytes()[..16]);
    out
}

/// Read one pass of `count` sectors from `first`. Sectors outside the disc
/// that the drive won't give are silence.
fn pass(src: &mut dyn SectorSource, first: i64, count: u32, disc_end: i64, which: Pass, progress: Progress) -> Option<Read> {
    let mut r = Read { data: Vec::with_capacity(count as usize * SECTOR_BYTES), ok: Vec::with_capacity(count as usize) };
    let mut lba = first;
    let end = first + count as i64;
    while lba < end {
        let n = (end - lba).min(CHUNK as i64) as u32;
        match src.read(lba, n) {
            Ok(bytes) if bytes.len() == n as usize * SECTOR_BYTES => {
                r.data.extend_from_slice(&bytes);
                r.ok.extend(std::iter::repeat_n(true, n as usize));
            }
            _ => {
                // One sector at a time, so one bad spot doesn't spoil the rest.
                for l in lba..lba + n as i64 {
                    match src.read(l, 1) {
                        Ok(b) if b.len() == SECTOR_BYTES => {
                            r.data.extend_from_slice(&b);
                            r.ok.push(true);
                        }
                        _ => {
                            r.data.extend(std::iter::repeat_n(0, SECTOR_BYTES));
                            // Lead-in and lead-out: silence is what's there.
                            r.ok.push(l < 0 || l >= disc_end);
                        }
                    }
                }
            }
        }
        lba += n as i64;
        if !progress(which, (lba - first) as u32, count) {
            return None;
        }
    }
    Some(r)
}

/// Read a track securely. `offset` is the drive's read offset correction in
/// samples (EAC's "Read offset correction", e.g. +667).
pub fn read_track(src: &mut dyn SectorSource, toc: &DiscToc, number: u8, offset: i32, progress: Progress) -> Result<TrackRead, String> {
    let (start, len) = toc.bounds(number).ok_or_else(|| format!("Track {number} isn't on this CD."))?;
    let disc_end = toc.leadout as i64;
    // The drive samples this track's audio sits at.
    let a = start as i64 * SPS + offset as i64;
    let b = a + len as i64 * SPS;
    let first = a.div_euclid(SPS);
    let last = (b + SPS - 1).div_euclid(SPS);
    let count = (last - first) as u32;
    let skip = (a - first * SPS) as usize * 4;
    let take = len as usize * SPS as usize * 4;
    let at = |i: usize| (((first + i as i64) * SPS - a).max(0) as u64).min(len as u64 * SPS as u64);

    let mut res = TrackRead::default();
    let Some(test) = pass(src, first, count, disc_end, Pass::Test, &mut *progress) else {
        res.cancelled = true;
        return Ok(res);
    };
    let test: Vec<Option<[u8; 16]>> = (0..count as usize).map(|i| test.sector(i).map(fingerprint)).collect();
    // A short track can still be in the cache from the test pass.
    src.defeat_cache(first);
    let Some(mut fin) = pass(src, first, count, disc_end, Pass::Copy, &mut *progress) else {
        res.cancelled = true;
        return Ok(res);
    };

    let bad: Vec<usize> = (0..count as usize)
        .filter(|&i| test[i].is_none() || fin.sector(i).map(fingerprint) != test[i])
        .collect();
    res.reread = bad.len() as u32;
    // Every version of each troubled sector seen so far: (fingerprint,
    // times seen, the audio if we have it).
    type Seen = Vec<([u8; 16], u32, Option<Vec<u8>>)>;
    let add = |v: &mut Seen, f: [u8; 16], b: Option<&[u8]>| match v.iter_mut().find(|e| e.0 == f) {
        Some(e) => {
            e.1 += 1;
            if e.2.is_none() {
                e.2 = b.map(<[u8]>::to_vec);
            }
        }
        None => v.push((f, 1, b.map(<[u8]>::to_vec))),
    };
    let mut seen: Vec<Seen> = bad
        .iter()
        .map(|&i| {
            let mut v: Seen = Vec::new();
            if let Some(f) = test[i] {
                add(&mut v, f, None);
            }
            if let Some(b) = fin.sector(i) {
                add(&mut v, fingerprint(b), Some(b));
            }
            v
        })
        .collect();
    // Settled: the most-read version has its audio, came back at least
    // CONFIRM times, and at least twice as often as any other version.
    let clear = |v: &Seen| -> bool {
        let mut counts: Vec<u32> = v.iter().map(|e| e.1).collect();
        counts.sort_unstable_by(|a, b| b.cmp(a));
        let best = v.iter().max_by_key(|e| e.1);
        best.is_some_and(|b| b.2.is_some() && b.1 >= CONFIRM && b.1 >= 2 * counts.get(1).copied().unwrap_or(0))
    };
    let settled = clear;
    for round in 2..MAX_READS {
        let todo: Vec<usize> = (0..bad.len()).filter(|&k| !settled(&seen[k])).collect();
        if todo.is_empty() {
            break;
        }
        if !progress(Pass::Reread, round, MAX_READS) {
            res.cancelled = true;
            return Ok(res);
        }
        src.defeat_cache(first + bad[todo[0]] as i64);
        // Runs of neighbouring sectors are read together.
        let mut k = 0;
        while k < todo.len() {
            let mut j = k + 1;
            while j < todo.len() && bad[todo[j]] == bad[todo[j - 1]] + 1 && j - k < CHUNK as usize {
                j += 1;
            }
            let lba = first + bad[todo[k]] as i64;
            let n = (j - k) as u32;
            let got: Vec<Option<Vec<u8>>> = match src.read(lba, n) {
                Ok(b) if b.len() == n as usize * SECTOR_BYTES => b.chunks(SECTOR_BYTES).map(|c| Some(c.to_vec())).collect(),
                _ => (0..n as i64).map(|d| src.read(lba + d, 1).ok().filter(|b| b.len() == SECTOR_BYTES)).collect(),
            };
            for (d, g) in got.into_iter().enumerate() {
                if let Some(g) = g {
                    add(&mut seen[todo[k + d]], fingerprint(&g), Some(&g));
                }
            }
            k = j;
        }
    }
    let mut test_matches = test.iter().all(Option::is_some);
    for (k, &i) in bad.iter().enumerate() {
        // The version read most often (among those we have the audio of).
        let sure = clear(&seen[k]);
        match seen[k].iter().filter(|e| e.2.is_some()).max_by_key(|e| e.1) {
            Some((f, _, Some(b))) => {
                fin.data[i * SECTOR_BYTES..(i + 1) * SECTOR_BYTES].copy_from_slice(b);
                fin.ok[i] = true;
                test_matches &= test[i] == Some(*f);
                if !sure {
                    res.suspicious.push(at(i));
                }
            }
            _ => {
                res.unreadable += 1;
                test_matches = false;
                res.suspicious.push(at(i));
            }
        }
    }
    fin.data.truncate(skip + take);
    fin.data.drain(..skip);
    res.audio = fin.data;
    res.copy_crc = crc32fast::hash(&res.audio);
    res.test_crc = test_matches.then_some(res.copy_crc);
    Ok(res)
}

/// The audio just before and just after a track, offset corrected (10 sectors
/// each).
fn around(src: &mut dyn SectorSource, toc: &DiscToc, number: u8, offset: i32) -> Option<(Vec<u8>, Vec<u8>)> {
    const N: i64 = 10;
    let (start, len) = toc.bounds(number)?;
    let mut get = |sector: i64| {
        let a = sector * SPS + offset as i64;
        let skip = a.rem_euclid(SPS) as usize * 4;
        let r = pass(src, a.div_euclid(SPS), N as u32 + 1, toc.leadout as i64, Pass::Copy, &mut |_, _, _| true)?;
        Some(r.data[skip..skip + N as usize * SECTOR_BYTES].to_vec())
    };
    Some((get(start as i64 - N)?, get(start as i64 + len as i64)?))
}

/// Read a track, check it against the CUETools database's checksums for
/// it (`expected`, any of which counts), and read the whole track again, up
/// to `tries` more times, until it matches. A drive can misread a spot the
/// same way twice, so two agreeing passes aren't proof; the database is.
/// Another pressing of the CD, with the same audio slightly shifted, counts
/// as a match too. If it never matches, the version read most often is kept.
pub fn read_track_checked(
    src: &mut dyn SectorSource,
    toc: &DiscToc,
    number: u8,
    offset: i32,
    expected: &[u32],
    tries: u32,
    progress: Progress,
) -> Result<TrackRead, String> {
    let mut r = read_track(src, toc, number, offset, &mut *progress)?;
    r.attempts = 1;
    if r.cancelled || expected.is_empty() {
        return Ok(r);
    }
    let crc = |r: &TrackRead| crate::ctdb::track_crc(toc, number, &r.audio);
    if expected.contains(&crc(&r)) {
        r.ctdb_match = Some(true);
        // The database confirms every sample, unsure spots included.
        r.suspicious.clear();
        return Ok(r);
    }
    // The right audio in another pressing: every sample is confirmed but the
    // few the shift leaves out at one end.
    let other_pressing = |src: &mut dyn SectorSource, r: &mut TrackRead| -> bool {
        let Some((before, after)) = around(src, toc, number, offset) else { return false };
        r.shifted = crate::ctdb::find_shifted(toc, number, &before, &r.audio, &after, expected);
        let Some(&(_, by)) = r.shifted.first() else { return false };
        let samples = (r.audio.len() / 4) as i64;
        r.ctdb_match = Some(true);
        r.suspicious.retain(|&p| (p as i64) < by as i64 || p as i64 + SPS > samples + by as i64);
        true
    };
    if other_pressing(src, &mut r) {
        return Ok(r);
    }
    let mut versions: Vec<TrackRead> = vec![r];
    for attempt in 1..=tries {
        if !progress(Pass::Retry, attempt, tries) {
            let mut c = TrackRead { cancelled: true, ..Default::default() };
            c.attempts = attempt;
            return Ok(c);
        }
        if attempt == 1 {
            src.slow_down();
        }
        src.defeat_cache(0);
        let mut again = read_track(src, toc, number, offset, &mut *progress)?;
        if again.cancelled {
            return Ok(again);
        }
        let same = expected.contains(&crc(&again));
        if same {
            again.ctdb_match = Some(true);
            again.suspicious.clear();
        }
        if same || other_pressing(src, &mut again) {
            src.full_speed();
            again.attempts = attempt + 1;
            // It took more than one try, so the first passes were wrong.
            again.test_crc = None;
            again.reread += versions.iter().map(|v| v.reread).sum::<u32>();
            return Ok(again);
        }
        versions.push(again);
    }
    src.full_speed();
    // Never matched: keep the version that came back most often.
    let n = versions.len() as u32;
    let best = (0..versions.len())
        .max_by_key(|&i| versions.iter().filter(|v| v.copy_crc == versions[i].copy_crc).count())
        .unwrap_or(0);
    let mut r = versions.swap_remove(best);
    r.ctdb_match = Some(false);
    r.attempts = n;
    r.test_crc = None;
    Ok(r)
}

/// Suspicious positions as EAC writes them, one per second.
pub fn positions(samples: &[u64]) -> Vec<String> {
    let mut out: Vec<String> = samples.iter().map(|&p| position(p)).collect();
    out.dedup();
    out
}

/// "0:01:23" for a sample position, as EAC writes suspicious positions.
pub fn position(samples: u64) -> String {
    let secs = samples / 44_100;
    format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cd::TocTrack;
    use std::collections::HashMap;

    /// A pretend disc whose audio byte at drive sample `s` is known, with
    /// sectors that misread a number of times first.
    struct Drive {
        sectors: i64,
        flaky: HashMap<i64, u32>,
        /// Sectors that never read the same twice.
        hopeless: Vec<i64>,
        reads: u32,
        noise: u8,
    }

    fn byte_at(lba: i64, i: usize) -> u8 {
        ((lba * 2352 + i as i64) * 31 % 253) as u8
    }

    impl SectorSource for Drive {
        fn read(&mut self, lba: i64, count: u32) -> Result<Vec<u8>, String> {
            if lba < 0 || lba + count as i64 > self.sectors {
                return Err("out of range".into());
            }
            self.reads += 1;
            let mut out = Vec::new();
            for l in lba..lba + count as i64 {
                let mut s: Vec<u8> = (0..SECTOR_BYTES).map(|i| byte_at(l, i)).collect();
                if let Some(n) = self.flaky.get_mut(&l) {
                    if *n > 0 {
                        // A different wrong value each time.
                        s[100] ^= 0x11 * *n as u8;
                        *n -= 1;
                    }
                }
                if self.hopeless.contains(&l) {
                    self.noise = self.noise.wrapping_add(1);
                    s[7] = self.noise;
                }
                out.extend(s);
            }
            Ok(out)
        }
        fn defeat_cache(&mut self, _near: i64) {}
    }

    fn toc() -> DiscToc {
        DiscToc {
            tracks: vec![TocTrack { number: 1, start: 0, audio: true }, TocTrack { number: 2, start: 200, audio: true }],
            leadout: 400,
        }
    }

    fn truth(from_sample: i64, samples: usize) -> Vec<u8> {
        (0..samples * 4)
            .map(|k| {
                let byte = from_sample * 4 + k as i64;
                let (lba, i) = (byte.div_euclid(2352), byte.rem_euclid(2352) as usize);
                if !(0..400).contains(&lba) { 0 } else { byte_at(lba, i) }
            })
            .collect()
    }

    fn drive() -> Drive {
        Drive { sectors: 400, flaky: HashMap::new(), hopeless: vec![], reads: 0, noise: 0 }
    }

    fn go(d: &mut Drive, n: u8, offset: i32) -> TrackRead {
        read_track(d, &toc(), n, offset, &mut |_, _, _| true).unwrap()
    }

    #[test]
    fn clean_read_with_offset() {
        let mut d = drive();
        let r = go(&mut d, 1, 667);
        assert!(r.audio == truth(667, 200 * 588));
        assert_eq!(r.test_crc, Some(r.copy_crc));
        assert_eq!((r.reread, r.suspicious.len()), (0, 0));
    }

    #[test]
    fn last_track_past_the_end_is_silence() {
        let mut d = drive();
        let r = go(&mut d, 2, 667);
        assert!(r.audio == truth(200 * 588 + 667, 200 * 588));
        assert!(r.audio[r.audio.len() - 4..].iter().all(|&b| b == 0));
        assert!(r.suspicious.is_empty());
        // And a negative offset reaches before the disc.
        let r = go(&mut drive(), 1, -30);
        assert!(r.audio == truth(-30, 200 * 588));
    }

    #[test]
    fn misreads_are_settled_by_rereading() {
        let mut d = drive();
        // Sector 50 misreads once (on the test pass); sector 51 misreads on
        // both passes.
        d.flaky.insert(50, 1);
        d.flaky.insert(51, 2);
        let r = go(&mut d, 1, 0);
        assert!(r.audio == truth(0, 200 * 588));
        assert!(r.suspicious.is_empty());
        assert!(r.reread >= 1);
        // The test pass misread, so there's no matching test CRC.
        assert_eq!(r.test_crc, None);
    }

    #[test]
    fn hopeless_sector_is_suspicious() {
        let mut d = drive();
        d.hopeless.push(120);
        let r = go(&mut d, 1, 0);
        assert_eq!(r.suspicious, vec![120 * 588]);
        assert_eq!(position(120 * 588), "0:00:01");
    }

    #[test]
    fn a_minority_of_agreeing_reads_doesnt_settle() {
        // Sector 60 reads one wrong way 3 times and right 3 times: no clear
        // winner, so it's suspicious.
        struct Split(Drive, u32);
        impl SectorSource for Split {
            fn read(&mut self, lba: i64, count: u32) -> Result<Vec<u8>, String> {
                let mut out = self.0.read(lba, count)?;
                if lba <= 60 && 60 < lba + count as i64 {
                    self.1 += 1;
                    if self.1 % 2 == 1 {
                        out[((60 - lba) as usize) * SECTOR_BYTES + 9] ^= 0xFF;
                    }
                }
                Ok(out)
            }
            fn defeat_cache(&mut self, _near: i64) {}
        }
        let mut d = Split(drive(), 0);
        let r = read_track(&mut d, &toc(), 1, 0, &mut |_, _, _| true).unwrap();
        assert_eq!(r.suspicious, vec![60 * 588]);
    }

    #[test]
    fn a_repeated_misread_is_caught_by_the_database() {
        // Sector 30 misreads the same way on the first two passes: both
        // agree, but the database checksum says otherwise.
        struct Twice(Drive, u32);
        impl SectorSource for Twice {
            fn read(&mut self, lba: i64, count: u32) -> Result<Vec<u8>, String> {
                let mut out = self.0.read(lba, count)?;
                if lba <= 30 && 30 < lba + count as i64 && self.1 < 2 {
                    self.1 += 1;
                    out[((30 - lba) as usize) * SECTOR_BYTES + 5] ^= 0x0F;
                }
                Ok(out)
            }
            fn defeat_cache(&mut self, _near: i64) {}
        }
        let t = toc();
        let right = crate::ctdb::track_crc(&t, 1, &truth(0, 200 * 588));
        let mut d = Twice(drive(), 0);
        let r = read_track_checked(&mut d, &t, 1, 0, &[right], 3, &mut |_, _, _| true).unwrap();
        assert_eq!(r.ctdb_match, Some(true));
        assert_eq!(r.attempts, 2);
        assert!(r.audio == truth(0, 200 * 588));
        assert_eq!(r.test_crc, None);
        // The same audio 30 samples along (another pressing) matches at once.
        let other = crate::ctdb::track_crc(&t, 2, &truth(200 * 588 + 30, 200 * 588));
        let r = read_track_checked(&mut drive(), &t, 2, 0, &[other], 3, &mut |_, _, _| true).unwrap();
        assert_eq!((r.ctdb_match, r.attempts, r.shifted), (Some(true), 1, vec![(other, 30)]));
        assert_eq!(r.test_crc, Some(r.copy_crc));
        // A track that never matches is flagged.
        let mut d = drive();
        let r = read_track_checked(&mut d, &t, 1, 0, &[12345], 2, &mut |_, _, _| true).unwrap();
        assert_eq!((r.ctdb_match, r.attempts), (Some(false), 3));
    }
}

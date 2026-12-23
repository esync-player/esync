//! Reading CD rip logs (Exact Audio Copy, and the EAC-style logs other
//! rippers write) to tell whether a rip came out clean.
//!
//! What a log can tell us, in order of strength:
//!
//! - **Verified**: every track matched other people's rips of the same CD in
//!   the AccurateRip or CUETools databases. The rip is bit-perfect.
//! - **Clean**: no read errors, and the test and copy passes agree, but the
//!   CD isn't in the databases (rare CDs often aren't).
//! - **Problems**: read errors, suspicious positions, or test and copy passes
//!   that disagree. The rip may have clicks or gaps.
//!
//! Logs are only ever read, never changed.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Verified,
    Clean,
    Problems,
    /// The log isn't finished (the rip is still running) or isn't a rip log.
    Incomplete,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogTrack {
    pub number: u32,
    /// The file the ripper wrote, without folder or extension.
    pub stem: String,
    /// AccurateRip: Some(confidence) when it matched.
    pub accurate: Option<u32>,
    /// AccurateRip had the CD but this track didn't match.
    pub ar_mismatch: bool,
    /// CUETools DB: (matching rips, total rips) when it matched.
    pub ctdb: Option<(u32, u32)>,
    /// Test and copy CRCs: Some(true) when both were done and agree.
    pub crc_match: Option<bool>,
    /// Read errors, suspicious positions, missing samples.
    pub errors: bool,
}

impl LogTrack {
    pub fn verified(&self) -> bool {
        self.accurate.is_some() || self.ctdb.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RipLog {
    /// "Exact Audio Copy V1.8", or the first line of the log.
    pub ripper: String,
    /// "Artist / Album" as the log names it.
    pub disc: String,
    pub tracks: Vec<LogTrack>,
    /// The log was finished (the rip is over).
    pub complete: bool,
    /// One file for the whole CD (a range rip), which can't be matched to
    /// songs.
    pub range: bool,
    /// The log says there were errors.
    pub errors: bool,
}

/// Decode a log: EAC writes UTF-16 with a byte-order mark, other rippers
/// UTF-8 or the Windows code page.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |b: &[u8], le: bool| -> String {
        let units: Vec<u16> = b
            .as_chunks::<2>().0.iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    // UTF-16 without a mark: every other byte is zero in plain text.
    if bytes.len() >= 4
        && bytes.len().is_multiple_of(2)
        && bytes
            .iter()
            .skip(1)
            .step_by(2)
            .take(200)
            .filter(|&&b| b == 0)
            .count()
            > 50
    {
        return utf16(bytes, true);
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

/// Is this text a CD rip log at all?
pub fn looks_like_rip_log(text: &str) -> bool {
    let head: String = text.chars().take(2000).collect();
    head.contains("Exact Audio Copy")
        || head.contains("EAC extraction logfile")
        || head.contains("X Lossless Decoder")
        || head.contains("CUERipper")
        || head.contains("eSync extraction logfile")
}

/// The last part of a Windows or Unix path, without its extension.
fn stem_of(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).trim();
    match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 5 => s.to_string(),
        _ => name.to_string(),
    }
}

/// "Track  3" (a track block header), but not the "Track | Start" table.
fn track_header(line: &str) -> Option<u32> {
    let rest = line.trim().strip_prefix("Track")?;
    if !rest.starts_with(' ') {
        return None;
    }
    let rest = rest.trim();
    (!rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
        .then(|| rest.parse().ok())
        .flatten()
}

/// "(1056/1068) Accurately ripped" from a CUETools table row "  1   | ...".
fn ctdb_row(line: &str) -> Option<(u32, (u32, u32))> {
    let (n, rest) = line.split_once('|')?;
    let n: u32 = n.trim().parse().ok()?;
    let rest = rest.trim();
    if !rest.to_lowercase().contains("accurately ripped") {
        return None;
    }
    let inner = rest.strip_prefix('(')?.split_once(')')?.0;
    let (a, b) = inner.split_once('/')?;
    Some((n, (a.trim().parse().ok()?, b.trim().parse().ok()?)))
}

pub fn parse(text: &str) -> RipLog {
    let mut log = RipLog {
        ripper: text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string(),
        disc: String::new(),
        tracks: Vec::new(),
        complete: false,
        range: false,
        errors: false,
    };
    let mut cur: Option<LogTrack> = None;
    let mut in_ctdb = false;
    let mut test_crc: Option<String> = None;
    let mut ctdb: Vec<(u32, (u32, u32))> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        let lower = line.to_lowercase();
        // The "Artist / Album" line follows the extraction date line.
        if log.disc.is_empty()
            && (lower.starts_with("eac extraction logfile")
                || lower.starts_with("xld extraction logfile")
                || lower.starts_with("esync extraction logfile"))
        {
            if let Some(d) = lines[i + 1..]
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.is_empty())
            {
                log.disc = d.to_string();
            }
        }
        if lower.starts_with("range status and errors") {
            log.range = true;
        }
        if lower.contains("end of status report") || lower.starts_with("==== log checksum") {
            log.complete = true;
        }
        if lower.contains("there were errors") || lower.contains("some tracks could not be read") {
            log.errors = true;
        }
        if lower.contains("cuetools db plugin") || lower.starts_with("track | ctdb status") {
            in_ctdb = true;
        }
        if in_ctdb {
            if let Some(row) = ctdb_row(line) {
                ctdb.push(row);
            }
            continue;
        }
        if let Some(n) = track_header(line) {
            if let Some(t) = cur.take() {
                log.tracks.push(t);
            }
            cur = Some(LogTrack {
                number: n,
                ..Default::default()
            });
            test_crc = None;
            continue;
        }
        let Some(t) = cur.as_mut() else { continue };
        if let Some(f) = line.strip_prefix("Filename") {
            t.stem = stem_of(f.trim());
        } else if let Some(c) = line.strip_prefix("Test CRC") {
            test_crc = Some(c.trim().to_uppercase());
        } else if let Some(c) = line.strip_prefix("Copy CRC") {
            if let Some(tc) = &test_crc {
                t.crc_match = Some(*tc == c.trim().to_uppercase());
            }
        } else if lower.starts_with("accurately ripped") {
            let conf = lower
                .split("confidence")
                .nth(1)
                .and_then(|s| {
                    s.trim()
                        .trim_start_matches(['(', ' '])
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                })
                .and_then(|n| n.parse().ok());
            t.accurate = Some(conf.unwrap_or(1));
        } else if lower.starts_with("cannot be verified as accurate") {
            t.ar_mismatch = true;
        } else if lower.starts_with("suspicious position")
            || lower.starts_with("missing samples")
            || lower.starts_with("timing problem")
            || lower.contains("read error")
        {
            t.errors = true;
        }
    }
    if let Some(t) = cur.take() {
        log.tracks.push(t);
    }
    for (n, v) in ctdb {
        if let Some(t) = log.tracks.iter_mut().find(|t| t.number == n) {
            t.ctdb = Some(v);
        }
    }
    log
}

impl RipLog {
    pub fn verdict(&self) -> Verdict {
        if !self.complete || self.tracks.is_empty() {
            return Verdict::Incomplete;
        }
        if self.errors
            || self
                .tracks
                .iter()
                .any(|t| t.errors || t.crc_match == Some(false))
        {
            return Verdict::Problems;
        }
        if self.tracks.iter().all(LogTrack::verified) {
            Verdict::Verified
        } else {
            Verdict::Clean
        }
    }

    /// One plain sentence about the rip.
    pub fn summary(&self) -> String {
        let n = self.tracks.len();
        let s = if n == 1 { "" } else { "s" };
        match self.verdict() {
            Verdict::Incomplete if self.range => {
                "This rip is one file for the whole CD, so eSync can't match it to songs.".into()
            }
            Verdict::Incomplete => {
                "The rip log isn't finished yet. eSync will check again once the rip is done."
                    .into()
            }
            Verdict::Verified => {
                let most = self
                    .tracks
                    .iter()
                    .filter_map(|t| t.ctdb.map(|c| c.0).or(t.accurate))
                    .max()
                    .unwrap_or(0);
                if most > 1 {
                    format!("All {n} track{s} ripped perfectly, confirmed by up to {most} other rips of the same CD.")
                } else {
                    format!("All {n} track{s} ripped perfectly, confirmed by other rips of the same CD.")
                }
            }
            Verdict::Clean => {
                let unverified = self.tracks.iter().filter(|t| !t.verified()).count();
                format!(
                    "No read errors in {n} track{s}, but {unverified} couldn't be compared with other rips (the CD may not be in the online databases yet)."
                )
            }
            Verdict::Problems => {
                let bad: Vec<String> = self
                    .tracks
                    .iter()
                    .filter(|t| t.errors || t.crc_match == Some(false))
                    .map(|t| t.number.to_string())
                    .collect();
                if bad.is_empty() {
                    "The rip log reports errors. Consider ripping this CD again.".into()
                } else {
                    format!("The rip had read errors on track{} {}. Consider cleaning the CD and ripping those again.", if bad.len() == 1 { "" } else { "s" }, bad.join(", "))
                }
            }
        }
    }
}


/// The drive and read offset an EAC-style log was made with:
/// ("ASUS BW-16D1X-U", 667).
pub fn drive_offset(text: &str) -> Option<(String, i32)> {
    let mut drive = None;
    let mut offset = None;
    for line in text.lines().take(80) {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Used drive") {
            let d = rest.trim_start().trim_start_matches(':').trim();
            // EAC adds "Adapter: 1  ID: 0".
            let d = d.split("Adapter:").next().unwrap_or(d);
            drive = Some(d.split_whitespace().collect::<Vec<_>>().join(" "));
        } else if let Some(rest) = l.strip_prefix("Read offset correction") {
            offset = rest.trim_start().trim_start_matches(':').trim().trim_start_matches('+').parse().ok();
        }
    }
    Some((drive?, offset?))
}

/// One track of a rip, for [`write_log`].
#[derive(Debug, Clone, Default)]
pub struct WrittenTrack {
    pub number: u32,
    /// The file's name (no folder).
    pub file: String,
    pub test_crc: Option<u32>,
    pub copy_crc: u32,
    pub reread: u32,
    /// "0:01:23" positions that never read the same twice.
    pub suspicious: Vec<String>,
    pub unreadable: u32,
    /// CUETools DB: (matching rips, all rips).
    pub ctdb: Option<(u32, u32)>,
    /// The database has this CD but this track never matched it.
    pub ctdb_mismatch: bool,
    /// The match was with another pressing of the CD, whose audio sits this
    /// many samples away.
    pub pressing: Option<i32>,
    /// Times the whole track was read to match the database.
    pub attempts: u32,
}

/// What [`write_log`] needs to know about the rip.
#[derive(Debug, Clone, Default)]
pub struct LogInfo {
    pub app: String,
    /// "11. December 2026, 14:05"
    pub when: String,
    pub artist: String,
    pub album: String,
    pub drive: String,
    pub offset: i32,
    /// (number, start sector, sectors, audio) for the table of contents.
    pub toc: Vec<(u32, u32, u32, bool)>,
    pub tracks: Vec<WrittenTrack>,
    /// CTDB's id for the disc, and how many rips it has ("not found" if 0).
    pub ctdb_total: Option<u32>,
}

fn msf(sectors: u32) -> String {
    format!("{}:{:02}.{:02}", sectors / 75 / 60, sectors / 75 % 60, sectors % 75)
}

/// A rip log in EAC's layout, so people (and [`parse`]) can read it the
/// same way.
pub fn write_log(info: &LogInfo) -> String {
    let mut o = String::new();
    let mut line = |s: &str| {
        o.push_str(s);
        o.push_str("\r\n");
    };
    line(&info.app);
    line("");
    line(&format!("eSync extraction logfile from {}", info.when));
    line("");
    line(&format!("{} / {}", info.artist, info.album));
    line("");
    line(&format!("Used drive  : {}", if info.drive.is_empty() { "(unknown)" } else { &info.drive }));
    line("");
    line("Read mode               : Secure (every sector read twice; differences re-read until one version clearly wins; tracks re-read until they match the CUETools database)");
    line("Defeat audio cache      : Yes");
    line("Make use of C2 pointers : No");
    line("");
    line(&format!("Read offset correction                      : {}", info.offset));
    line("Fill up missing offset samples with silence : Yes");
    line("Null samples used in CRC calculations       : Yes");
    line("Gap handling                                : Appended to previous track");
    line("");
    line("Used output format              : FLAC (verified by decoding)");
    line("");
    line("");
    line("TOC of the extracted CD");
    line("");
    line("     Track |   Start  |  Length  | Start sector | End sector ");
    line("    ---------------------------------------------------------");
    for &(n, start, len, audio) in &info.toc {
        let mark = if audio { "" } else { " (data)" };
        line(&format!(
            "      {n:>3}  | {:>8} | {:>8} |    {start:>6}    |   {:>6}   {mark}",
            msf(start),
            msf(len),
            start + len.saturating_sub(1)
        ));
    }
    line("");
    let mut problems = false;
    for t in &info.tracks {
        line("");
        line(&format!("Track {:>2}", t.number));
        line("");
        line(&format!("     Filename {}", t.file));
        line("");
        for p in &t.suspicious {
            line(&format!("     Suspicious position {p}"));
        }
        if t.unreadable > 0 {
            line(&format!("     Read error: {} sectors could not be read and were filled with silence", t.unreadable));
        }
        if let Some(c) = t.test_crc {
            line(&format!("     Test CRC {c:08X}"));
        }
        line(&format!("     Copy CRC {:08X}", t.copy_crc));
        if t.ctdb_mismatch {
            line(&format!(
                "     Suspicious position 0:00:00 (whole track): read {} times and never matched other rips in the CUETools database",
                t.attempts.max(1)
            ));
        } else if t.attempts > 1 {
            line(&format!("     Read {} times; the last read matched other rips in the CUETools database", t.attempts));
        }
        if let Some(by) = t.pressing {
            line(&format!("     Same audio as another pressing of this CD ({} samples apart)", by.unsigned_abs()));
        }
        if t.reread > 0 && t.suspicious.is_empty() {
            line(&format!("     {} sectors differed between the two reads and were read again until one version clearly won", t.reread));
        }
        let bad = !t.suspicious.is_empty() || t.unreadable > 0 || t.ctdb_mismatch;
        problems |= bad;
        line(if bad { "     Copy finished" } else { "     Copy OK" });
    }
    line("");
    line("");
    line(if problems { "There were errors" } else { "No errors occurred" });
    line("");
    line("End of status report");
    line("");
    line("");
    line("---- CUETools DB Plugin");
    line("");
    match info.ctdb_total {
        Some(total) if total > 0 => {
            line(&format!("Disc found in the CUETools database ({total} rips)"));
            line("");
            line("Track | CTDB Status");
            for t in &info.tracks {
                match t.ctdb {
                    Some((a, b)) => line(&format!("  {:>2}  | ({a}/{b}) Accurately ripped", t.number)),
                    None => line(&format!("  {:>2}  | (0/{total}) No match", t.number)),
                }
            }
        }
        Some(_) => line("Disc not present in the CUETools database"),
        None => line("The CUETools database couldn't be reached"),
    }
    line("");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAC: &str = "Exact Audio Copy V1.8 from 15. July 2024

EAC extraction logfile from 10. December 2026, 22:09

Shakira / Oral Fixation, Vol. 2

Used drive  : ASUS    BW-16D1X-U   Adapter: 1  ID: 0

TOC of the extracted CD

     Track |   Start  |  Length  | Start sector | End sector
    ---------------------------------------------------------
        1  |  0:00.00 |  3:46.37 |         0    |    16986
        2  |  3:46.37 |  4:18.40 |     16987    |    36376

Track  1

     Filename D:\\Music\\Shakira\\Oral Fixation, Vol. 2\\1 - Shakira - How Do You Do.wav

     Peak level 100.0 %
     Test CRC 83E38D11
     Copy CRC 83E38D11
     Accurately ripped (confidence 103)  [D31B2F0E]  (AR v2)
     Copy OK

Track  2

     Filename D:\\Music\\Shakira\\Oral Fixation, Vol. 2\\2 - Shakira - Don\u{2019}t Bother.wav

     Test CRC E63DFF84
     Copy CRC E63DFF84
     Not present in AccurateRip database
     Copy OK

No errors occurred

End of status report

---- CUETools DB Plugin V2.2.6

Track | CTDB Status
  1   | (1056/1068) Accurately ripped
  2   | (1060/1068) Accurately ripped

==== Log checksum 190DD43A ====
";

    #[test]
    fn reads_an_eac_log() {
        let log = parse(EAC);
        assert_eq!(log.disc, "Shakira / Oral Fixation, Vol. 2");
        assert_eq!(log.tracks.len(), 2);
        assert_eq!(log.tracks[0].stem, "1 - Shakira - How Do You Do");
        assert_eq!(log.tracks[0].accurate, Some(103));
        assert_eq!(log.tracks[1].stem, "2 - Shakira - Don\u{2019}t Bother");
        assert_eq!(log.tracks[1].accurate, None);
        assert_eq!(log.tracks[1].ctdb, Some((1060, 1068)));
        assert_eq!(log.tracks[1].crc_match, Some(true));
        assert!(log.complete);
        assert_eq!(log.verdict(), Verdict::Verified);
        assert!(log.summary().contains("1060"));
    }

    #[test]
    fn utf16_logs_decode() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in EAC.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let text = decode(&bytes);
        assert!(looks_like_rip_log(&text));
        assert_eq!(parse(&text).tracks.len(), 2);
    }

    #[test]
    fn errors_and_unfinished_logs() {
        let bad = EAC.replace(
            "     Copy CRC E63DFF84",
            "     Suspicious position 0:01:02\n     Copy CRC 00000000",
        );
        let log = parse(&bad);
        assert_eq!(log.verdict(), Verdict::Problems);
        assert!(log.summary().contains("track 2"));
        let cut = &EAC[..EAC.find("No errors").unwrap()];
        assert_eq!(parse(cut).verdict(), Verdict::Incomplete);
        let unverified = EAC
            .replace(
                "Accurately ripped (confidence 103)",
                "Not present in AccurateRip database",
            )
            .replace(
                "  1   | (1056/1068) Accurately ripped",
                "  1   | Not present in database",
            );
        assert_eq!(parse(&unverified).verdict(), Verdict::Clean);
    }

    #[test]
    fn our_own_log_reads_back() {
        let info = LogInfo {
            app: "eSync 1.0 CD ripper".into(),
            when: "11. December 2026, 14:05".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            drive: "ASUS BW-16D1X-U".into(),
            offset: 667,
            toc: vec![(1, 0, 12888, true), (2, 12888, 12072, true)],
            tracks: vec![
                WrittenTrack { number: 1, file: "1 - Artist - One.flac".into(), test_crc: Some(0xAB), copy_crc: 0xAB, ctdb: Some((5, 7)), ..Default::default() },
                WrittenTrack { number: 2, file: "2 - Artist - Two.flac".into(), test_crc: None, copy_crc: 0xCD, reread: 3, ..Default::default() },
            ],
            ctdb_total: Some(7),
        };
        let text = write_log(&info);
        assert!(looks_like_rip_log(&text));
        let log = parse(&text);
        assert_eq!(log.disc, "Artist / Album");
        assert_eq!(log.tracks.len(), 2);
        assert_eq!(log.tracks[0].stem, "1 - Artist - One");
        assert_eq!(log.tracks[0].crc_match, Some(true));
        assert_eq!(log.tracks[0].ctdb, Some((5, 7)));
        assert_eq!(log.tracks[1].ctdb, None);
        assert_eq!(log.verdict(), Verdict::Clean);
        assert_eq!(drive_offset(&text), Some(("ASUS BW-16D1X-U".into(), 667)));

        let mut bad = info.clone();
        bad.tracks[1].suspicious = vec!["0:01:23".into()];
        assert_eq!(parse(&write_log(&bad)).verdict(), Verdict::Problems);
        let mut miss = info.clone();
        miss.tracks[1].ctdb_mismatch = true;
        miss.tracks[1].attempts = 4;
        assert_eq!(parse(&write_log(&miss)).verdict(), Verdict::Problems);
        let mut good = info;
        good.tracks[1].ctdb = Some((7, 7));
        good.tracks[1].pressing = Some(-30);
        assert_eq!(parse(&write_log(&good)).verdict(), Verdict::Verified);
    }

    #[test]
    fn eac_drive_and_offset() {
        let eac = "Used drive  : ASUS    BW-16D1X-U   Adapter: 1  ID: 0\n\nRead offset correction                      : 667\n";
        assert_eq!(drive_offset(eac), Some(("ASUS BW-16D1X-U".into(), 667)));
        assert_eq!(drive_offset("Used drive : X\nRead offset correction : -30"), Some(("X".into(), -30)));
    }
}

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
            .chunks_exact(2)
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
                || lower.starts_with("xld extraction logfile"))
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
}

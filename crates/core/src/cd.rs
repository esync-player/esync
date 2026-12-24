//! Audio CDs: the disc's table of contents, its MusicBrainz disc ID, and
//! what MusicBrainz says is on it.
//!
//! Reading the drive happens in the app (it needs the platform's CD
//! interface); everything here is plain data so it can be tested without a
//! drive or a network.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Sectors per second of CD audio.
pub const SECTORS_PER_SECOND: u32 = 75;
/// Bytes in one sector of CD audio (588 stereo 16-bit samples).
pub const SECTOR_BYTES: usize = 2352;
/// Every disc starts with a two-second pregap that LBA 0 doesn't count.
pub const PREGAP: u32 = 150;
/// On an enhanced CD (audio, then a data session), the gap between the last
/// audio track and the data track that isn't audio.
pub const DATA_SESSION_GAP: u32 = 11_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TocTrack {
    pub number: u8,
    /// First sector, counted from 0 (no pregap).
    pub start: u32,
    pub audio: bool,
}

/// A disc's table of contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscToc {
    pub tracks: Vec<TocTrack>,
    /// First sector after the last track, counted from 0.
    pub leadout: u32,
}

impl DiscToc {
    /// The audio tracks, in order.
    pub fn audio_tracks(&self) -> impl Iterator<Item = &TocTrack> {
        self.tracks.iter().filter(|t| t.audio)
    }

    /// Where the audio part of the disc ends. On an enhanced CD the data
    /// track comes after a gap that isn't music.
    pub fn audio_leadout(&self) -> u32 {
        match self.tracks.iter().rposition(|t| t.audio) {
            Some(i) if i + 1 < self.tracks.len() => self.tracks[i + 1].start.saturating_sub(DATA_SESSION_GAP),
            _ => self.leadout,
        }
    }

    /// First sector and length (in sectors) of a track.
    pub fn bounds(&self, number: u8) -> Option<(u32, u32)> {
        let i = self.tracks.iter().position(|t| t.number == number)?;
        let start = self.tracks[i].start;
        let end = if self.tracks[i].audio && self.tracks[i + 1..].iter().all(|t| !t.audio) {
            self.audio_leadout()
        } else {
            self.tracks.get(i + 1).map_or(self.leadout, |t| t.start)
        };
        Some((start, end.saturating_sub(start)))
    }

    /// The disc ID MusicBrainz uses: the audio session only.
    pub fn musicbrainz_id(&self) -> String {
        use base64::Engine;
        use sha1::{Digest, Sha1};
        let audio: Vec<&TocTrack> = self.audio_tracks().collect();
        let (first, last) = match (audio.first(), audio.last()) {
            (Some(f), Some(l)) => (f.number, l.number),
            _ => (1, 0),
        };
        let mut h = Sha1::new();
        h.update(format!("{first:02X}{last:02X}"));
        let mut offsets = [0u32; 100];
        offsets[0] = self.audio_leadout() + PREGAP;
        for t in &audio {
            offsets[t.number as usize] = t.start + PREGAP;
        }
        for o in offsets {
            h.update(format!("{o:08X}"));
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(h.finalize());
        b64.replace('+', ".").replace('/', "_").replace('=', "-")
    }

    /// The table of contents in MusicBrainz's `toc` form, for finding
    /// releases whose disc ID isn't known yet: first, last, lead-out, offsets.
    pub fn musicbrainz_toc(&self) -> String {
        let audio: Vec<&TocTrack> = self.audio_tracks().collect();
        let first = audio.first().map_or(1, |t| t.number);
        let last = audio.last().map_or(0, |t| t.number);
        let mut parts = vec![first.to_string(), last.to_string(), (self.audio_leadout() + PREGAP).to_string()];
        parts.extend(audio.iter().map(|t| (t.start + PREGAP).to_string()));
        parts.join("+")
    }

    /// Length of the audio part of the disc, in seconds.
    pub fn audio_seconds(&self) -> u32 {
        let start = self.audio_tracks().next().map_or(0, |t| t.start);
        self.audio_leadout().saturating_sub(start) / SECTORS_PER_SECOND
    }
}

// ----- What MusicBrainz says -----

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdTrackInfo {
    pub number: u32,
    pub title: String,
    pub artist: String,
    pub length_ms: Option<u64>,
}

/// One release (an edition of an album) that this disc belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdRelease {
    /// MusicBrainz release ID.
    pub mbid: String,
    pub title: String,
    pub artist: String,
    /// "2009-10-09", "2009" or "".
    pub date: String,
    pub country: String,
    pub label: String,
    pub barcode: String,
    /// Which disc of the release this is (1-based), and how many it has.
    pub disc: u32,
    pub discs: u32,
    /// Songs on the release's earlier discs, so this disc's songs can be
    /// numbered straight through.
    pub tracks_before: u32,
    /// The songs on this disc.
    pub tracks: Vec<CdTrackInfo>,
    /// The disc ID itself is on this release (not only a similar disc).
    pub exact: bool,
    /// The release has front cover art in the Cover Art Archive.
    pub has_cover: bool,
}

impl CdRelease {
    pub fn year(&self) -> Option<u32> {
        self.date.get(..4).and_then(|y| y.parse().ok())
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// "Artist feat. Other" from an artist credit.
fn credit(v: &Value) -> String {
    v.get("artist-credit")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .map(|p| {
                    let name = p.get("name").and_then(Value::as_str).unwrap_or_default();
                    format!("{name}{}", p.get("joinphrase").and_then(Value::as_str).unwrap_or(""))
                })
                .collect::<String>()
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

/// Read MusicBrainz's answer to a disc ID (or `toc`) lookup. A release is
/// listed once per matching disc. Exact matches come first.
pub fn parse_lookup(json: &Value, disc_id: &str, audio_tracks: usize) -> Vec<CdRelease> {
    let releases = match json.get("releases").and_then(Value::as_array) {
        Some(r) => r,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for r in releases {
        let media = r.get("media").and_then(Value::as_array).cloned().unwrap_or_default();
        // The disc in hand: the one with this disc ID, or else one with the
        // same number of songs.
        let has_id = |m: &Value| {
            m.get("discs")
                .and_then(Value::as_array)
                .is_some_and(|d| d.iter().any(|d| d.get("id").and_then(Value::as_str) == Some(disc_id)))
        };
        let count = |m: &Value| {
            m.get("track-count")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .or_else(|| m.get("tracks").and_then(Value::as_array).map(|t| t.len()))
                .unwrap_or(0)
        };
        let exact = media.iter().position(has_id);
        let idx = match exact.or_else(|| media.iter().position(|m| count(m) == audio_tracks)) {
            Some(i) => i,
            None => continue,
        };
        let medium = &media[idx];
        let artist = credit(r);
        let tracks = medium
            .get("tracks")
            .and_then(Value::as_array)
            .map(|ts| {
                ts.iter()
                    .enumerate()
                    .map(|(i, t)| {
                        let rec = t.get("recording");
                        let mut title = s(t, "title");
                        if title.is_empty() {
                            title = rec.map(|r| s(r, "title")).unwrap_or_default();
                        }
                        let mut by = credit(t);
                        if by.is_empty() {
                            by = rec.map(credit).unwrap_or_default();
                        }
                        if by.is_empty() {
                            by = artist.clone();
                        }
                        CdTrackInfo {
                            number: t.get("position").and_then(Value::as_u64).map_or(i as u32 + 1, |p| p as u32),
                            title,
                            artist: by,
                            length_ms: t.get("length").and_then(Value::as_u64),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let label = r
            .get("label-info")
            .and_then(Value::as_array)
            .and_then(|l| l.iter().find_map(|li| li.get("label").map(|l| s(l, "name"))))
            .unwrap_or_default();
        let has_cover = r
            .get("cover-art-archive")
            .is_some_and(|c| c.get("front").and_then(Value::as_bool).unwrap_or(false));
        out.push(CdRelease {
            mbid: s(r, "id"),
            title: s(r, "title"),
            artist,
            date: s(r, "date"),
            country: s(r, "country"),
            label,
            barcode: s(r, "barcode"),
            disc: medium.get("position").and_then(Value::as_u64).map_or(idx as u32 + 1, |p| p as u32),
            discs: media.len().max(1) as u32,
            tracks_before: media[..idx].iter().map(|m| count(m) as u32).sum(),
            tracks,
            exact: exact.is_some(),
            has_cover,
        });
    }
    out.sort_by_key(|r| !r.exact);
    out
}

/// The drive's maker and model ("ASUS BW-16D1X-U"), for the rip log and to
/// match the read offset in older rip logs. Not on a Mac yet.
#[cfg(windows)]
pub fn drive_model(path: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Ioctl::{
        PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
    // SAFETY: plain Win32 calls on a handle we open and close here; the
    // output buffer is ours and its size is passed along.
    unsafe {
        let h = CreateFileW(wide.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut q: STORAGE_PROPERTY_QUERY = std::mem::zeroed();
        q.PropertyId = StorageDeviceProperty;
        q.QueryType = PropertyStandardQuery;
        let mut buf = vec![0u8; 1024];
        let mut got = 0u32;
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            &q as *const _ as *const _,
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr() as *mut _,
            buf.len() as u32,
            &mut got,
            std::ptr::null_mut(),
        );
        CloseHandle(h);
        if ok == 0 || (got as usize) < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
            return None;
        }
        let d = &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
        let text = |off: u32| -> String {
            let off = off as usize;
            if off == 0 || off >= buf.len() {
                return String::new();
            }
            let end = buf[off..].iter().position(|&b| b == 0).map_or(buf.len(), |p| off + p);
            String::from_utf8_lossy(&buf[off..end]).trim().to_string()
        };
        let name = format!("{} {}", text(d.VendorIdOffset), text(d.ProductIdOffset));
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        (!name.is_empty()).then_some(name)
    }
}

/// `/dev/sr0`: what the kernel read from the drive.
#[cfg(target_os = "linux")]
pub fn drive_model(path: &str) -> Option<String> {
    let dev = std::path::Path::new(path).file_name()?;
    let dir = std::path::Path::new("/sys/block").join(dev).join("device");
    let text = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
    let name = format!("{} {}", text("vendor"), text("model")).split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn drive_model(_path: &str) -> Option<String> {
    None
}

/// Same drive? Logs and Windows space the maker and model differently.
pub fn same_drive(a: &str, b: &str) -> bool {
    let k = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    !k(a).is_empty() && k(a) == k(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example from MusicBrainz's "Disc ID Calculation" page.
    fn sample() -> DiscToc {
        let starts = [150, 15363, 32314, 46592, 63414, 80489];
        DiscToc {
            tracks: starts
                .iter()
                .enumerate()
                .map(|(i, &s)| TocTrack { number: i as u8 + 1, start: s - PREGAP, audio: true })
                .collect(),
            leadout: 95462 - PREGAP,
        }
    }

    #[test]
    fn musicbrainz_disc_id() {
        assert_eq!(sample().musicbrainz_id(), "49HHV7Eb8UKF3aQiNmu1GR8vKTY-");
        assert_eq!(sample().musicbrainz_toc(), "1+6+95462+150+15363+32314+46592+63414+80489");
    }

    #[test]
    fn enhanced_cd_leaves_out_the_data_track() {
        let mut toc = sample();
        // Add a data session after the music: the ID is the same as the
        // audio-only disc whose lead-out is 11,400 sectors before it.
        toc.tracks.push(TocTrack { number: 7, start: 95462 - PREGAP + DATA_SESSION_GAP, audio: false });
        toc.leadout = 200_000;
        assert_eq!(toc.audio_leadout(), 95462 - PREGAP);
        assert_eq!(toc.musicbrainz_id(), "49HHV7Eb8UKF3aQiNmu1GR8vKTY-");
        assert_eq!(toc.bounds(6), Some((80489 - PREGAP, 95462 - 80489)));
        assert_eq!(toc.bounds(7).map(|b| b.0), Some(95462 - PREGAP + DATA_SESSION_GAP));
    }

    #[test]
    fn reads_a_lookup() {
        let json: Value = serde_json::json!({
            "releases": [
                {
                    "id": "other", "title": "Album", "date": "2009", "country": "GB",
                    "artist-credit": [{"name": "Singer", "joinphrase": ""}],
                    "media": [{"position": 1, "track-count": 6, "discs": [{"id": "nope"}], "tracks": [
                        {"position": 1, "title": "One", "length": 1000}
                    ]}]
                },
                {
                    "id": "rel", "title": "Album (Deluxe)", "date": "2009-10-09", "country": "US",
                    "barcode": "123", "label-info": [{"label": {"name": "Label"}}],
                    "cover-art-archive": {"front": true},
                    "artist-credit": [{"name": "Singer", "joinphrase": " & "}, {"name": "Band", "joinphrase": ""}],
                    "media": [
                        {"position": 1, "track-count": 2, "discs": [], "tracks": []},
                        {"position": 2, "track-count": 6, "discs": [{"id": "DISC"}], "tracks": [
                            {"position": 1, "title": "Song", "length": 2000,
                             "artist-credit": [{"name": "Singer", "joinphrase": " feat. "}, {"name": "Guest", "joinphrase": ""}]},
                            {"position": 2, "title": "", "recording": {"title": "Other Song"}}
                        ]}
                    ]
                }
            ]
        });
        let r = parse_lookup(&json, "DISC", 6);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].mbid, "rel");
        assert!(r[0].exact && !r[1].exact);
        assert_eq!(r[0].artist, "Singer & Band");
        assert_eq!((r[0].disc, r[0].discs, r[0].tracks_before), (2, 2, 2));
        assert_eq!(r[0].year(), Some(2009));
        assert_eq!(r[0].label, "Label");
        assert!(r[0].has_cover);
        assert_eq!(r[0].tracks[0].artist, "Singer feat. Guest");
        assert_eq!(r[0].tracks[1].title, "Other Song");
        assert_eq!(r[0].tracks[1].artist, "Singer & Band");
    }
}

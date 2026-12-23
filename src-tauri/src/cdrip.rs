//! Ripping CDs, step one: finding the drive, reading the disc's table of
//! contents, and looking the album up on MusicBrainz.

use crate::err;
use crate::manage::refuse_during_sync;
use crate::player::{library_db, library_root};
use crate::{load_settings, CmdResult};
use rbsync_core::cd::{self, CdRelease, DiscToc, TocTrack};
use rbsync_core::ctdb::{self, DiscCrcs};
use rbsync_core::organize::clean_component;
use rbsync_core::riplog::{self, LogInfo, WrittenTrack};
use rbsync_core::secure::{self, Pass, SectorSource};
use rbsync_core::dj_news::USER_AGENT;
use rbsync_core::standard::match_key;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
pub struct CdDrive {
    /// The platform's name for the drive (`\\.\E:`, `disk6`, `/dev/sr0`).
    pub path: String,
    /// A short name to show ("E:").
    pub label: String,
    pub has_audio_cd: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscTrack {
    pub number: u8,
    pub audio: bool,
    pub seconds: u32,
}

/// An album already in the library that looks like this CD.
#[derive(Debug, Clone, Serialize)]
pub struct LibraryMatch {
    pub folder: String,
    pub songs: usize,
    /// The folder has a rip log: this CD was ripped before.
    pub ripped: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CdDisc {
    pub drive: String,
    pub toc: DiscToc,
    pub tracks: Vec<DiscTrack>,
    pub disc_id: String,
    pub seconds: u32,
    /// Releases this disc belongs to, best first.
    pub releases: Vec<CdRelease>,
    /// Why the lookup failed (no internet, MusicBrainz down).
    pub lookup_error: Option<String>,
    /// The library album that matches the first release.
    pub in_library: Option<LibraryMatch>,
}

fn label(path: &str) -> String {
    let p = path.trim_start_matches(r"\\.\").trim_start_matches("/dev/");
    p.to_string()
}

fn read_toc(path: &str) -> CmdResult<DiscToc> {
    let reader = cd_da_reader::CdReader::open_path(path).map_err(|e| format!("Can't open the CD drive: {e}"))?;
    let toc = reader.read_toc().map_err(|e| format!("Can't read the CD: {e}"))?;
    Ok(DiscToc {
        tracks: toc.tracks.iter().map(|t| TocTrack { number: t.number, start: t.start_lba, audio: t.is_audio }).collect(),
        leadout: toc.leadout_lba,
    })
}

/// Ask MusicBrainz which releases have this disc.
fn lookup(toc: &DiscToc, disc_id: &str) -> Result<Vec<CdRelease>, String> {
    let url = format!(
        "https://musicbrainz.org/ws/2/discid/{disc_id}?toc={}&inc=artist-credits+recordings+labels&cdstubs=no&fmt=json",
        toc.musicbrainz_toc()
    );
    let resp = ureq::get(&url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .timeout(Duration::from_secs(20))
        .call();
    let json: serde_json::Value = match resp {
        Ok(r) => r.into_json().map_err(err)?,
        // Not known, and no disc like it.
        Err(ureq::Error::Status(404, _)) => return Ok(Vec::new()),
        Err(ureq::Error::Status(code, _)) => return Err(format!("MusicBrainz answered {code}. Try again in a minute.")),
        Err(e) => return Err(format!("Couldn't reach MusicBrainz ({e}). Check the internet connection.")),
    };
    Ok(cd::parse_lookup(&json, disc_id, toc.audio_tracks().count()))
}

fn library_match(app: &AppHandle, artist: &str, album: &str) -> Option<LibraryMatch> {
    let root = library_root(app).ok()?;
    let tracks = library_db(app).ok()?.load().ok()?;
    let (want_artist, want_album) = (match_key(artist), match_key(album));
    if want_album.is_empty() {
        return None;
    }
    let mut folders: BTreeMap<String, usize> = BTreeMap::new();
    for t in &tracks {
        let by = if t.album_artist.is_empty() { &t.artist } else { &t.album_artist };
        let a = match_key(&t.album);
        // "Album" matches "Album (Deluxe Edition)" either way round.
        let same_album = a == want_album || a.starts_with(&want_album) || want_album.starts_with(&a);
        if match_key(by) == want_artist && !a.is_empty() && same_album {
            let folder = t.rel.rsplit_once('/').map_or("", |(f, _)| f).to_string();
            *folders.entry(folder).or_default() += 1;
        }
    }
    let (folder, songs) = folders.into_iter().max_by_key(|(_, n)| *n)?;
    let ripped = has_rip_log(&root, &folder);
    Some(LibraryMatch { folder, songs, ripped })
}

fn has_rip_log(root: &Path, folder: &str) -> bool {
    let dir = folder.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let p = e.path();
        p.extension().is_some_and(|x| x.eq_ignore_ascii_case("log"))
            && std::fs::read(&p).is_ok_and(|b| rbsync_core::riplog::looks_like_rip_log(&rbsync_core::riplog::decode(&b)))
    })
}

#[tauri::command]
pub async fn cd_drives() -> CmdResult<Vec<CdDrive>> {
    if RIPPING.load(Ordering::SeqCst) {
        return Err("A CD is being ripped.".into());
    }
    tauri::async_runtime::spawn_blocking(|| {
        let drives = cd_da_reader::CdReader::list_drives().map_err(|e| format!("Can't look for CD drives: {e}"))?;
        Ok(drives.into_iter().map(|d| CdDrive { label: label(&d.path), path: d.path, has_audio_cd: d.has_audio_cd }).collect())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn cd_read(app: AppHandle, drive: String) -> CmdResult<CdDisc> {
    tauri::async_runtime::spawn_blocking(move || {
        let toc = read_toc(&drive)?;
        if toc.audio_tracks().next().is_none() {
            return Err("This disc has no music on it.".into());
        }
        let disc_id = toc.musicbrainz_id();
        let tracks = toc
            .tracks
            .iter()
            .map(|t| DiscTrack {
                number: t.number,
                audio: t.audio,
                seconds: toc.bounds(t.number).map_or(0, |(_, n)| n / cd::SECTORS_PER_SECOND),
            })
            .collect();
        let (releases, lookup_error) = match lookup(&toc, &disc_id) {
            Ok(r) => (r, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let in_library = releases.first().and_then(|r| library_match(&app, &r.artist, &r.title));
        Ok(CdDisc { drive, seconds: toc.audio_seconds(), toc, tracks, disc_id, releases, lookup_error, in_library })
    })
    .await
    .map_err(err)?
}

/// The library album that looks like this release, if any.
#[tauri::command]
pub async fn cd_library_match(app: AppHandle, artist: String, album: String) -> CmdResult<Option<LibraryMatch>> {
    tauri::async_runtime::spawn_blocking(move || Ok(library_match(&app, &artist, &album))).await.map_err(err)?
}

/// A release's front cover from the Cover Art Archive, as a data URL.
#[tauri::command]
pub async fn cd_cover(mbid: String) -> CmdResult<Option<String>> {
    if !mbid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') || mbid.is_empty() {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine;
        use std::io::Read;
        let url = format!("https://coverartarchive.org/release/{mbid}/front-500");
        let resp = match ureq::get(&url).set("User-Agent", USER_AGENT).timeout(Duration::from_secs(30)).call() {
            Ok(r) => r,
            Err(_) => return Ok(None),
        };
        let mime = resp.content_type().to_string();
        let mut bytes = Vec::new();
        resp.into_reader().take(8 << 20).read_to_end(&mut bytes).map_err(err)?;
        let mime = if mime.starts_with("image/") { mime } else { "image/jpeg".into() };
        Ok(Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
    })
    .await
    .map_err(err)?
}


// ----- The read offset -----

#[derive(Debug, Clone, Serialize)]
pub struct OffsetGuess {
    /// The drive's maker and model, where the system says.
    pub drive_model: String,
    pub offset: Option<i32>,
    /// "settings", "log" (the listener's older rip logs) or "" (unknown).
    pub source: String,
}

/// Drive and offset from the newest rip logs in the library, looked up once.
static LOG_OFFSETS: Mutex<Option<Vec<(String, i32)>>> = Mutex::new(None);

fn offsets_from_logs(root: &Path) -> Vec<(String, i32)> {
    let mut logs: Vec<(i64, PathBuf)> = walkdir::WalkDir::new(root)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("log")))
        .filter_map(|e| Some((rbsync_core::scan::mtime_secs(&e.metadata().ok()?), e.into_path())))
        .collect();
    logs.sort_by_key(|a| std::cmp::Reverse(a.0));
    logs.iter()
        .take(40)
        .filter_map(|(_, p)| riplog::drive_offset(&riplog::decode(&std::fs::read(p).ok()?)))
        .collect()
}

#[tauri::command]
pub async fn cd_offset_guess(app: AppHandle, drive: String) -> CmdResult<OffsetGuess> {
    tauri::async_runtime::spawn_blocking(move || {
        let model = cd::drive_model(&drive).unwrap_or_default();
        if let Some(o) = load_settings(&app).cd_offset {
            return Ok(OffsetGuess { drive_model: model, offset: Some(o), source: "settings".into() });
        }
        let found = {
            let mut cache = LOG_OFFSETS.lock().unwrap();
            if cache.is_none() {
                *cache = Some(library_root(&app).map(|r| offsets_from_logs(&r)).unwrap_or_default());
            }
            cache.clone().unwrap_or_default()
        };
        // The same drive's offset; with no model to go on, the newest log's
        // drive if all the logs agree on one.
        let pick = if model.is_empty() {
            found.first().filter(|f| found.iter().all(|g| cd::same_drive(&g.0, &f.0))).cloned()
        } else {
            found.iter().find(|(d, _)| cd::same_drive(d, &model)).cloned()
        };
        Ok(match pick {
            Some((d, o)) => OffsetGuess { drive_model: if model.is_empty() { d } else { model }, offset: Some(o), source: "log".into() },
            None => OffsetGuess { drive_model: model, offset: None, source: String::new() },
        })
    })
    .await
    .map_err(err)?
}

// ----- Ripping -----

#[derive(Debug, Clone, Deserialize)]
pub struct RipSong {
    pub number: u8,
    pub title: String,
    pub artist: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RipRequest {
    pub drive: String,
    /// The album artist.
    pub artist: String,
    pub album: String,
    pub year: String,
    pub genre: String,
    /// MusicBrainz release ID, if known.
    pub mbid: String,
    pub disc: u32,
    pub discs: u32,
    pub songs: Vec<RipSong>,
    pub offset: i32,
    /// Library folder to rip into ("" = Album Artist/Album).
    pub folder: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RipProgress {
    /// Position of the song being ripped (1-based) and how many there are.
    pub index: usize,
    pub count: usize,
    pub number: u8,
    pub title: String,
    /// "test", "copy", "reread", "save", "check"
    pub stage: String,
    /// The whole rip, 0..1.
    pub fraction: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RipDone {
    pub folder: String,
    pub cancelled: bool,
    pub error: Option<String>,
    /// One sentence about how the rip went.
    pub summary: String,
    pub verdict: Option<rbsync_core::riplog::Verdict>,
}

/// Times a track that doesn't match the CUETools database is read again.
const RETRIES: u32 = 3;

static RIPPING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);

struct Drive {
    reader: cd_da_reader::CdReader,
    opts: cd_da_reader::ReadOptions,
    leadout: u32,
    speed: Option<cd_da_reader::ReadSpeed>,
}

impl SectorSource for Drive {
    fn read(&mut self, lba: i64, count: u32) -> Result<Vec<u8>, String> {
        if lba < 0 {
            return Err("before the start of the disc".into());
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
        // Read somewhere far away, so the drive's cache holds that instead.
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

fn file_name(n: u8, artist: &str, title: &str) -> String {
    clean_component(&format!("{n} - {artist} - {title}.flac"))
}

fn ctdb_lookup(toc: &DiscToc) -> Option<Vec<ctdb::CtdbEntry>> {
    let url = format!("https://db.cue.tools/lookup2.php?version=3&ctdb=1&fuzzy=0&metadata=none&toc={}", ctdb::toc_string(toc));
    match ureq::get(&url).set("User-Agent", USER_AGENT).timeout(Duration::from_secs(20)).call() {
        Ok(r) => Some(ctdb::parse_lookup(&r.into_string().ok()?)),
        Err(ureq::Error::Status(404, _)) => Some(Vec::new()),
        Err(_) => None,
    }
}

fn when() -> String {
    // Local time isn't in std; the log gives the date in UTC.
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let (h, m) = (secs.rem_euclid(86_400) / 3600, secs.rem_euclid(3600) / 60);
    // Civil date from days since 1970 (Howard Hinnant's method).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    format!("{d}. {} {y}, {h:02}:{m:02} UTC", MONTHS[(mo - 1) as usize])
}

fn rip(app: &AppHandle, req: &RipRequest) -> Result<RipDone, String> {
    let root = library_root(app)?;
    let folder = if req.folder.trim().is_empty() {
        format!("{}/{}", clean_component(req.artist.trim()), clean_component(req.album.trim()))
    } else {
        req.folder.trim().trim_matches('/').to_string()
    };
    let dir = folder.split('/').fold(root.clone(), |p, c| p.join(c));
    let reader = cd_da_reader::CdReader::open_path(&req.drive).map_err(|e| format!("Can't open the CD drive: {e}"))?;
    let toc = read_toc(&req.drive)?;
    let audio: Vec<TocTrack> = toc.audio_tracks().cloned().collect();
    let songs: Vec<(TocTrack, RipSong)> = audio
        .iter()
        .map(|t| {
            let s = req.songs.iter().find(|s| s.number == t.number).cloned();
            (t.clone(), s.unwrap_or(RipSong { number: t.number, title: format!("Track {}", t.number), artist: req.artist.clone() }))
        })
        .collect();
    let files: Vec<String> = songs.iter().map(|(t, s)| file_name(t.number, if s.artist.trim().is_empty() { &req.artist } else { &s.artist }, &s.title)).collect();
    if let Some(f) = files.iter().find(|f| dir.join(f).exists()) {
        return Err(format!("{folder}/{f} is already there. This CD looks ripped already; move the old rip out of the way to rip it again."));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("Can't make the folder {}: {e}", dir.display()))?;
    let opts = cd_da_reader::ReadOptions::default().with_read_speed(cd_da_reader::ReadSpeed::Unchanged);
    let mut drive = Drive { reader, opts, leadout: toc.leadout, speed: None };
    let model = cd::drive_model(&req.drive).unwrap_or_default();
    let db = ctdb_lookup(&toc);

    // What the database says each track should be, to read again until it
    // matches (a drive can misread a spot the same way twice).
    let expected = db.as_ref().map(|e| ctdb::expected(e, audio.len())).unwrap_or_default();
    let total: f64 = songs.iter().map(|(t, _)| toc.bounds(t.number).map_or(0, |b| b.1) as f64).sum::<f64>().max(1.0);
    let mut done_sectors = 0f64;
    let mut sums = DiscCrcs::new(&toc);
    let mut written: Vec<WrittenTrack> = Vec::new();
    // Checksums each track matched in other pressings of the CD.
    let mut shifted: Vec<Vec<u32>> = Vec::new();
    let mut made: Vec<PathBuf> = Vec::new();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let cleanup = |made: &[PathBuf]| {
        for p in made {
            let _ = std::fs::remove_file(p);
        }
    };
    for (i, ((t, s), file)) in songs.iter().zip(&files).enumerate() {
        let len = toc.bounds(t.number).map_or(0, |b| b.1) as f64;
        let mut report = |stage: &str, frac: f64, force: bool| {
            if force || last_emit.elapsed() >= Duration::from_millis(200) {
                last_emit = Instant::now();
                let _ = app.emit(
                    "cd-rip-progress",
                    RipProgress {
                        index: i + 1,
                        count: songs.len(),
                        number: t.number,
                        title: s.title.clone(),
                        stage: stage.into(),
                        fraction: ((done_sectors + len * frac) / total).min(1.0),
                    },
                );
            }
        };
        report("test", 0.0, true);
        let want = expected.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let mut retrying = false;
        let read = secure::read_track_checked(&mut drive, &toc, t.number, req.offset, want, RETRIES, &mut |pass, done, of| {
            let f = done as f64 / of.max(1) as f64;
            match pass {
                Pass::Retry => {
                    retrying = true;
                    report("verify", 0.9, true)
                }
                _ if retrying => report("verify", 0.9, false),
                Pass::Test => report("test", f * 0.45, false),
                Pass::Copy => report("copy", 0.45 + f * 0.45, false),
                Pass::Reread => report("reread", 0.9, false),
            }
            !CANCEL.load(Ordering::SeqCst)
        })?;
        if read.cancelled {
            cleanup(&made);
            return Ok(RipDone { folder, cancelled: true, error: None, summary: "Ripping stopped. The songs ripped so far were removed.".into(), verdict: None });
        }
        report("save", 0.95, true);
        sums.feed(t.start as u64 * ctdb::SAMPLES_PER_SECTOR, &read.audio);
        let artist = if s.artist.trim().is_empty() { req.artist.clone() } else { s.artist.clone() };
        let mut tags: rbsync_core::flacout::Tags = vec![
            ("TITLE".into(), s.title.clone()),
            ("ARTIST".into(), artist),
            ("ALBUM".into(), req.album.clone()),
            ("ALBUMARTIST".into(), req.artist.clone()),
            ("DATE".into(), req.year.clone()),
            ("GENRE".into(), req.genre.clone()),
            ("TRACKNUMBER".into(), t.number.to_string()),
            ("TOTALTRACKS".into(), audio.len().to_string()),
            ("DISCNUMBER".into(), req.disc.max(1).to_string()),
            ("TOTALDISCS".into(), req.discs.max(1).to_string()),
        ];
        if !req.mbid.is_empty() {
            tags.push(("MUSICBRAINZ_ALBUMID".into(), req.mbid.clone()));
        }
        let path = dir.join(file);
        if let Err(e) = rbsync_core::flacout::write(&path, &read.audio, &tags) {
            cleanup(&made);
            return Err(format!("Couldn't save track {}: {e}", t.number));
        }
        made.push(path);
        written.push(WrittenTrack {
            number: t.number as u32,
            file: file.clone(),
            test_crc: read.test_crc,
            copy_crc: read.copy_crc,
            reread: read.reread,
            suspicious: secure::positions(&read.suspicious),
            unreadable: read.unreadable,
            ctdb: None,
            ctdb_mismatch: read.ctdb_match == Some(false),
            pressing: read.shifted.first().map(|s| s.1),
            attempts: read.attempts,
        });
        shifted.push(read.shifted.iter().map(|s| s.0).collect());
        done_sectors += len;
    }

    let _ = app.emit("cd-rip-progress", RipProgress { index: songs.len(), count: songs.len(), number: 0, title: String::new(), stage: "check".into(), fraction: 1.0 });
    if let Some(entries) = &db {
        for (w, m) in written.iter_mut().zip(ctdb::track_matches(entries, &sums.track_crcs(), &shifted, sums.disc_crc())) {
            w.ctdb = m;
        }
    }
    let info = LogInfo {
        app: format!("eSync {} CD ripper", app.package_info().version),
        when: when(),
        artist: req.artist.clone(),
        album: req.album.clone(),
        drive: model,
        offset: req.offset,
        toc: toc
            .tracks
            .iter()
            .map(|t| (t.number as u32, t.start, toc.bounds(t.number).map_or(0, |b| b.1), t.audio))
            .collect(),
        tracks: written,
        ctdb_total: db.as_ref().map(|e| e.iter().map(|x| x.confidence).sum()),
    };
    save_front_cover(&dir, &req.mbid);
    let text = riplog::write_log(&info);
    let log_path = dir.join(clean_component(&format!("{} - {}.log", req.artist.trim(), req.album.trim())));
    // UTF-8 with a byte-order mark, so Notepad shows any accents right.
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    std::fs::write(&log_path, bytes).map_err(|e| format!("Couldn't save the rip log: {e}"))?;
    let log = riplog::parse(&text);
    Ok(RipDone { folder, cancelled: false, error: None, summary: log.summary(), verdict: Some(log.verdict()) })
}

/// Save the release's front cover as `front.jpg` when the folder has no
/// pictures, so the album fix can make `cover.jpg` from it.
fn save_front_cover(dir: &Path, mbid: &str) {
    use std::io::Read;
    if mbid.is_empty() || !mbid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return;
    }
    let has_image = std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        [".jpg", ".jpeg", ".png", ".webp", ".bmp"].iter().any(|x| n.ends_with(x))
    });
    if has_image {
        return;
    }
    let url = format!("https://coverartarchive.org/release/{mbid}/front-1200");
    let Ok(resp) = ureq::get(&url).set("User-Agent", USER_AGENT).timeout(Duration::from_secs(60)).call() else { return };
    if !resp.content_type().contains("jpeg") {
        return;
    }
    let mut bytes = Vec::new();
    if resp.into_reader().take(30 << 20).read_to_end(&mut bytes).is_ok() && bytes.len() > 1000 {
        let _ = std::fs::write(dir.join("front.jpg"), bytes);
    }
}

#[tauri::command]
pub fn cd_rip(app: AppHandle, req: RipRequest) -> CmdResult<()> {
    refuse_during_sync(&app)?;
    if req.album.trim().is_empty() || req.artist.trim().is_empty() {
        return Err("Fill in the album and album artist first.".into());
    }
    if RIPPING.swap(true, Ordering::SeqCst) {
        return Err("A CD is already being ripped.".into());
    }
    CANCEL.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let done = match rip(&app, &req) {
            Ok(d) => d,
            Err(e) => RipDone { folder: String::new(), cancelled: false, error: Some(e), summary: String::new(), verdict: None },
        };
        RIPPING.store(false, Ordering::SeqCst);
        let _ = app.emit("cd-rip-done", done);
    });
    Ok(())
}

/// A rip is running (the page may have been left and come back to).
#[tauri::command]
pub fn cd_rip_busy() -> bool {
    RIPPING.load(Ordering::SeqCst)
}

#[tauri::command]
pub fn cd_rip_cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    #[test]
    fn drive_labels() {
        assert_eq!(super::label(r"\\.\E:"), "E:");
        assert_eq!(super::label("/dev/sr0"), "sr0");
        assert_eq!(super::label("disk6"), "disk6");
    }
}

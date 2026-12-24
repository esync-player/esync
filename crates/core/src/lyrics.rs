//! Song lyrics that follow the music: reading the timed "LRC" format, the
//! words kept with a song (an `.lrc` file beside it, or its tags), and
//! picking the right answer from an online lyrics library.

use crate::rip::core_title;
use crate::standard::match_key;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One line and when it's sung.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub ms: u64,
    /// Empty where the singing stops for a while.
    pub text: String,
}

/// A song's words. Timed ones are in `lines`; words without times are in
/// `plain` only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub plain: String,
    pub instrumental: bool,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.plain.is_empty() && !self.instrumental
    }
}

/// Words from text that may or may not carry LRC times.
pub fn parse(text: &str) -> Lyrics {
    let lines = parse_lrc(text);
    if lines.is_empty() {
        return Lyrics { plain: tidy_plain(text), ..Default::default() };
    }
    let plain = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    Lyrics { lines, plain: plain.trim().to_string(), instrumental: false }
}

/// Words without times, minus LRC header lines like `[ar:...]`.
fn tidy_plain(text: &str) -> String {
    let keep: Vec<&str> = text.lines().map(str::trim_end).filter(|l| header(l.trim()).is_none()).collect();
    keep.join("\n").trim().to_string()
}

/// `[ar:Artist]` -> ("ar", "Artist").
fn header(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.strip_prefix('[')?.strip_suffix(']')?.split_once(':')?;
    (!k.is_empty() && k.len() <= 10 && k.chars().all(|c| c.is_ascii_alphabetic())).then_some((k, v.trim()))
}

/// The timed lines of an LRC file, in order. A line can carry several times
/// (a chorus), word times (`<00:12.34>`) are dropped, and an `[offset:]` is
/// applied. Empty when nothing in it is timed.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut offset = 0i64;
    let mut out: Vec<(i64, String)> = Vec::new();
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = raw.trim();
        if let Some((k, v)) = header(rest) {
            if k.eq_ignore_ascii_case("offset") {
                offset = v.trim_start_matches('+').parse().unwrap_or(0);
            }
            continue;
        }
        let mut times = Vec::new();
        while let Some((ms, after)) = stamp(rest, '[', ']') {
            times.push(ms);
            rest = after.trim_start();
        }
        if times.is_empty() {
            continue;
        }
        let words = without_word_times(rest);
        out.extend(times.into_iter().map(|t| (t as i64, words.clone())));
    }
    // A positive offset shows the words sooner.
    let mut lines: Vec<Line> = out.into_iter().map(|(t, text)| Line { ms: (t - offset).max(0) as u64, text }).collect();
    lines.sort_by_key(|l| l.ms);
    // Times on every line but all the same (some files say 00:00 throughout): not timed.
    if lines.len() > 1 && lines.first().map(|l| l.ms) == lines.last().map(|l| l.ms) {
        return Vec::new();
    }
    if lines.iter().all(|l| l.text.is_empty()) {
        return Vec::new();
    }
    lines
}

/// A time tag at the start of `s` (`[mm:ss]`, `[mm:ss.xx]`, `[hh:mm:ss.xx]`)
/// in ms, and what follows it.
fn stamp(s: &str, open: char, close: char) -> Option<(u64, &str)> {
    let inner = s.strip_prefix(open)?;
    let end = inner.find(close)?;
    let (t, after) = (&inner[..end], &inner[end + close.len_utf8()..]);
    let parts: Vec<&str> = t.trim().split(':').collect();
    let (h, m, s) = match parts[..] {
        [m, s] => ("0", m, s),
        // `[mm:ss:xx]`, with a colon before the hundredths, is seen too.
        [m, s, x] if x.len() == 2 && !x.contains('.') => return Some((clock("0", m, &format!("{s}.{x}"))?, after)),
        [h, m, s] => (h, m, s),
        _ => return None,
    };
    Some((clock(h, m, s)?, after))
}

fn clock(h: &str, m: &str, s: &str) -> Option<u64> {
    let digits = |v: &str| !v.is_empty() && v.len() <= 4 && v.chars().all(|c| c.is_ascii_digit());
    let s = s.replace(',', ".");
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    if !digits(h) || !digits(m) || !digits(whole) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let ms: u64 = format!("{frac:0<3}")[..3].parse().ok()?;
    Some(((h.parse::<u64>().ok()? * 60 + m.parse::<u64>().ok()?) * 60 + whole.parse::<u64>().ok()?) * 1000 + ms)
}

fn without_word_times(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = match stamp(&rest[i..], '<', '>') {
            Some((_, after)) => after,
            None => {
                out.push('<');
                &rest[i + 1..]
            }
        };
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words kept with a song: its `.lrc` file (same name, same folder),
/// else its tags. Timed words win over plain ones.
pub fn read_local(song: &Path) -> Option<Lyrics> {
    let beside = lrc_beside(song).and_then(|p| std::fs::read(p).ok()).map(|b| parse(&decode(&b))).filter(|l| !l.is_empty());
    if beside.as_ref().is_some_and(|l| !l.lines.is_empty()) {
        return beside;
    }
    match (beside, from_tags(song)) {
        (Some(b), Some(t)) if t.lines.is_empty() => Some(b),
        (b, t) => t.or(b),
    }
}

fn lrc_beside(song: &Path) -> Option<PathBuf> {
    ["lrc", "LRC", "Lrc"].iter().map(|e| song.with_extension(e)).find(|p| p.is_file())
}

/// Text files come in several encodings; old LRC files often aren't UTF-8.
fn decode(b: &[u8]) -> String {
    if let Some((enc, skip)) = encoding_rs::Encoding::for_bom(b) {
        return enc.decode_without_bom_handling(&b[skip..]).0.into_owned();
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(b).0.into_owned(),
    }
}

fn from_tags(song: &Path) -> Option<Lyrics> {
    use lofty::file::TaggedFileExt;
    use lofty::tag::ItemKey;
    let file = lofty::read_from_path(song).ok()?;
    let mut best: Option<Lyrics> = None;
    for tag in file.tags() {
        // Different taggers use different names for the same thing.
        let texts = tag.items().filter(|i| match i.key() {
            ItemKey::Lyrics => true,
            ItemKey::Unknown(k) => ["LYRICS", "SYNCEDLYRICS", "UNSYNCEDLYRICS", "UNSYNCED LYRICS"].iter().any(|n| k.eq_ignore_ascii_case(n)),
            _ => false,
        });
        for l in texts.filter_map(|i| i.value().text()).map(parse).filter(|l| !l.is_empty()) {
            if best.as_ref().is_none_or(|b| b.lines.is_empty() && !l.lines.is_empty()) {
                best = Some(l);
            }
        }
    }
    best
}

/// What identifies a song to a lyrics library.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Song {
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration_ms: u64,
}

impl Song {
    /// The name its words are stored under: by what the song is, not where
    /// its file is, so moving or renaming the file keeps them.
    pub fn key(&self) -> String {
        let id = format!("{}\n{}\n{}\n{}", match_key(&self.artist), match_key(&self.title), match_key(&self.album), self.duration_ms / 1000);
        blake3::hash(id.as_bytes()).to_hex()[..32].to_string()
    }

    /// The title as other releases of the same recording have it.
    pub fn plain_title(&self) -> String {
        let t = core_title(&self.title);
        if t.is_empty() { self.title.clone() } else { t }
    }

    /// The first of several artists.
    pub fn main_artist(&self) -> String {
        let a = self.artist.split(';').next().unwrap_or("").trim();
        let low = a.to_ascii_lowercase();
        let cut = [" feat. ", " ft. ", " featuring "].iter().filter_map(|s| low.find(s)).min().unwrap_or(a.len());
        a[..cut].trim().to_string()
    }
}

/// One answer from LRCLIB.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Found {
    pub track_name: String,
    pub artist_name: String,
    pub duration: Option<f64>,
    pub instrumental: bool,
    pub plain_lyrics: Option<String>,
    pub synced_lyrics: Option<String>,
}

/// Times made for a recording this much longer or shorter still fit.
const SAME_RECORDING_S: f64 = 3.0;

impl Found {
    fn off_by(&self, song: &Song) -> f64 {
        self.duration.map_or(f64::MAX, |d| (d - song.duration_ms as f64 / 1000.0).abs())
    }

    fn lyrics(&self, song: &Song) -> Lyrics {
        let timed = self.synced_lyrics.as_deref().map(parse).unwrap_or_default();
        // Another recording (a live take, say): its words may do, its times won't.
        let lines = if self.off_by(song) <= SAME_RECORDING_S { timed.lines } else { Vec::new() };
        let plain = self.plain_lyrics.as_deref().map(tidy_plain).filter(|p| !p.is_empty()).unwrap_or(timed.plain);
        Lyrics { instrumental: self.instrumental && lines.is_empty() && plain.is_empty(), lines, plain }
    }
}

/// The best of several answers for `song`: the same title and artist, timed
/// for this recording if there is one.
pub fn pick(song: &Song, found: &[Found]) -> Option<Lyrics> {
    let title = match_key(&song.plain_title());
    let artist = match_key(&song.main_artist());
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    found
        .iter()
        .filter(|f| {
            let theirs = match_key(&f.artist_name);
            match_key(&core_title(&f.track_name)) == title && !theirs.is_empty() && (theirs.contains(&artist) || artist.contains(&theirs))
        })
        .map(|f| (f.lyrics(song), f.off_by(song)))
        .filter(|(l, _)| !l.is_empty())
        // An "instrumental" version says nothing about the sung one.
        .filter(|(l, off)| !l.instrumental || *off <= SAME_RECORDING_S)
        .min_by(|(a, x), (b, y)| (a.lines.is_empty(), a.instrumental).cmp(&(b.lines.is_empty(), b.instrumental)).then(x.total_cmp(y)))
        .map(|(l, _)| l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64, text: &str) -> Line {
        Line { ms, text: text.into() }
    }

    #[test]
    fn reads_timed_lines() {
        let l = parse("\u{feff}[ar:Someone]\n[ti:Song]\n\n[00:12.50]First line\r\n[01:02]Second\n[00:20.5][01:10.123] Chorus <00:20.60>goes <00:21.00>here\n[00:30.00]\n[00:15,25]Comma");
        assert_eq!(
            l.lines,
            [at(12_500, "First line"), at(15_250, "Comma"), at(20_500, "Chorus goes here"), at(30_000, ""), at(62_000, "Second"), at(70_123, "Chorus goes here")]
        );
        assert!(l.plain.starts_with("First line\nComma"));
    }

    #[test]
    fn applies_the_offset_and_odd_times() {
        assert_eq!(parse_lrc("[offset:+500]\n[00:01.00]a\n[00:00.20]b"), [at(0, "b"), at(500, "a")]);
        assert_eq!(parse_lrc("[offset:-500]\n[00:01.00]a"), [at(1500, "a")]);
        assert_eq!(parse_lrc("[00:01:50]a\n[1:00:01.5]b"), [at(1500, "a"), at(3_601_500, "b")]);
    }

    #[test]
    fn untimed_words_stay_plain() {
        let l = parse("[ar:Someone]\nHello <3\n\n[Chorus]\nWorld [x2]");
        assert!(l.lines.is_empty());
        assert_eq!(l.plain, "Hello <3\n\n[Chorus]\nWorld [x2]");
        // Every line at zero isn't timing.
        assert!(parse("[00:00.00]a\n[00:00.00]b").lines.is_empty());
        assert!(parse("").is_empty());
        assert_eq!(parse_lrc("[00:01.00]I <3 you"), [at(1000, "I <3 you")]);
    }

    #[test]
    fn finds_the_file_beside_the_song_in_any_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("01 - A.B.flac");
        assert_eq!(read_local(&song), None);
        std::fs::write(dir.path().join("01 - A.B.lrc"), b"[00:01.00]Caf\xe9").unwrap();
        assert_eq!(read_local(&song).unwrap().lines, [at(1000, "Café")]);
        let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain("[00:02.00]Ünder".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        std::fs::write(dir.path().join("01 - A.B.lrc"), utf16).unwrap();
        assert_eq!(read_local(&song).unwrap().lines, [at(2000, "Ünder")]);
    }

    #[test]
    fn reads_the_songs_own_tags() {
        use lofty::config::WriteOptions;
        use lofty::file::TaggedFileExt;
        use lofty::tag::{ItemKey, Tag, TagExt};
        let dir = tempfile::tempdir().unwrap();
        let files: [(&str, &[u8]); 2] = [("a.flac", include_bytes!("../testdata/tone.flac")), ("b.mp3", include_bytes!("../testdata/tone.mp3"))];
        for (name, bytes) in files {
            let song = dir.path().join(name);
            std::fs::write(&song, bytes).unwrap();
            assert_eq!(read_local(&song), None, "{name}");
            let kind = lofty::read_from_path(&song).unwrap().primary_tag_type();
            let mut tag = Tag::new(kind);
            tag.insert_text(ItemKey::Lyrics, "[00:01.00]in the tag".into());
            tag.save_to_path(&song, WriteOptions::default()).unwrap();
            assert_eq!(read_local(&song).unwrap().lines, [at(1000, "in the tag")], "{name}");
            // Untimed words beside it don't push the timed ones out.
            std::fs::write(song.with_extension("lrc"), "just words").unwrap();
            assert_eq!(read_local(&song).unwrap().lines.len(), 1, "{name}");
        }
    }

    fn song() -> Song {
        Song { artist: "The Band feat. Guest".into(), title: "A Song (2011 Remaster)".into(), album: "An Album".into(), duration_ms: 200_400 }
    }

    fn found(artist: &str, title: &str, secs: f64, synced: Option<&str>) -> Found {
        Found { track_name: title.into(), artist_name: artist.into(), duration: Some(secs), plain_lyrics: Some("words".into()), synced_lyrics: synced.map(Into::into), ..Default::default() }
    }

    #[test]
    fn picks_the_recording_that_fits() {
        let s = song();
        let live = found("The Band", "A Song", 260.0, Some("[00:09.00]live"));
        let other = found("The Band", "Another Song", 200.0, Some("[00:01.00]wrong song"));
        let cover = found("Somebody", "A Song", 200.0, Some("[00:01.00]wrong artist"));
        let right = found("Band, The Band", "A Song - Remastered 2011", 201.0, Some("[00:05.00]right"));
        assert_eq!(pick(&s, &[live.clone(), other.clone(), cover.clone(), right]).unwrap().lines, [at(5000, "right")]);
        // Only another recording: its words, without its times.
        let l = pick(&s, &[other.clone(), live, cover]).unwrap();
        assert!(l.lines.is_empty());
        assert_eq!(l.plain, "words");
        assert_eq!(pick(&s, &[other]), None);
        let instrumental = Found { plain_lyrics: None, instrumental: true, ..found("The Band", "A Song", 200.0, None) };
        assert!(pick(&s, std::slice::from_ref(&instrumental)).unwrap().instrumental);
        assert_eq!(pick(&s, &[Found { duration: Some(300.0), ..instrumental }]), None);
    }

    #[test]
    fn stored_under_what_the_song_is() {
        let a = song();
        assert_eq!(a.key(), Song { title: "a song (2011 remaster)".into(), ..song() }.key());
        assert_ne!(a.key(), Song { duration_ms: 260_000, ..song() }.key());
        assert_eq!(a.main_artist(), "The Band");
        assert_eq!(a.plain_title(), "A Song");
    }
}

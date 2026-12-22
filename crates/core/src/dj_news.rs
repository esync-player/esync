//! What's going on outside the library, for the DJ: upcoming and new albums
//! by your favorite artists (from MusicBrainz) and music-news headlines that
//! mention them (from public RSS feeds).
//!
//! This module only builds requests and reads replies; the app does the
//! fetching (at most once a day, about one request a second to MusicBrainz)
//! and keeps the result in a file, so shows work offline with whatever was
//! last fetched. Nothing about the listener is sent except the names of
//! their favorite artists, to look them up.

use crate::library::fold;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const DAY: i64 = 86_400;

/// An album or EP with a release date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// The artist's key in the library (folded main artist).
    pub artist_key: String,
    pub artist: String,
    pub title: String,
    /// "Album" or "EP".
    pub kind: String,
    /// Release day, as days since 1970 (UTC).
    pub day: i64,
}

/// A news headline that mentions artists in the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Headline {
    pub title: String,
    pub link: String,
    /// Where it came from ("Pitchfork").
    pub source: String,
    /// Unix time it was published.
    pub at: i64,
    /// Library artist keys it mentions.
    pub artists: Vec<String>,
    /// The story in a sentence or two, from the feed (may be empty).
    #[serde(default)]
    pub summary: String,
}

/// What the app last fetched, kept between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewsCache {
    /// Artist key -> MusicBrainz id (None: looked up, not found) and when.
    #[serde(default)]
    pub mbids: HashMap<String, (Option<String>, i64)>,
    /// Artist key -> when its releases were last checked.
    #[serde(default)]
    pub checked: HashMap<String, i64>,
    #[serde(default)]
    pub releases: Vec<Release>,
    #[serde(default)]
    pub headlines: Vec<Headline>,
    /// When the news feeds were last read.
    #[serde(default)]
    pub feeds_at: i64,
    /// Artist key -> birthday (month, day), for solo artists; None for
    /// bands or unknown dates.
    #[serde(default)]
    pub born: HashMap<String, Option<(u32, u32)>>,
    /// Artist key -> what MusicBrainz and Wikidata say about them, for
    /// story sets (birthdays, band members, influences).
    #[serde(default)]
    pub facts: HashMap<String, ArtistFacts>,
    /// When influences were last looked up on Wikidata.
    #[serde(default)]
    pub influences_at: i64,
}

/// Facts about an artist, for event and family-tree stories.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtistFacts {
    /// A person (not a band).
    pub person: bool,
    /// Born (or formed) and died (or split up), as days since 1970, when
    /// MusicBrainz has the full date.
    pub begin: Option<i64>,
    pub end: Option<i64>,
    /// Bands this person was in.
    pub member_of: Vec<String>,
    /// People in this band.
    pub members: Vec<String>,
    /// Artists they named as an influence, and artists who named them.
    pub influenced_by: Vec<String>,
    pub influenced: Vec<String>,
    /// When these were fetched (0: never).
    pub at: i64,
}

/// Read an artist object (looked up with `inc=artist-rels`).
pub fn artist_facts(artist: &serde_json::Value) -> ArtistFacts {
    let mut f = ArtistFacts { person: artist["type"].as_str() == Some("Person"), ..Default::default() };
    f.begin = artist["life-span"]["begin"].as_str().and_then(parse_ymd);
    f.end = artist["life-span"]["end"].as_str().and_then(parse_ymd);
    for r in artist["relations"].as_array().into_iter().flatten() {
        if r["type"].as_str() != Some("member of band") {
            continue;
        }
        let Some(name) = r["artist"]["name"].as_str() else { continue };
        let list = if r["direction"].as_str() == Some("backward") { &mut f.members } else { &mut f.member_of };
        if !list.iter().any(|n| n == name) {
            list.push(name.to_string());
        }
    }
    f
}

/// Who influenced these artists, and whom they influenced (Wikidata's
/// "influenced by", looked up by MusicBrainz id). One request for all.
pub fn influences_url(mbids: &[String]) -> String {
    let values: Vec<String> = mbids.iter().filter(|m| m.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).map(|m| format!("\"{m}\"")).collect();
    let q = format!(
        "SELECT ?mbid ?dir ?name WHERE {{ VALUES ?mbid {{ {} }} ?a wdt:P434 ?mbid . {{ ?a wdt:P737 ?o . BIND(\"by\" AS ?dir) }} UNION {{ ?o wdt:P737 ?a . BIND(\"of\" AS ?dir) }} ?o rdfs:label ?name . FILTER(LANG(?name) = \"en\") }}",
        values.join(" ")
    );
    format!("https://query.wikidata.org/sparql?format=json&query={}", encode(&q))
}

/// A Wikidata reply: (MusicBrainz id, true if they were influenced by
/// `name`, false if they influenced `name`, name).
pub fn parse_influences(json: &serde_json::Value) -> Vec<(String, bool, String)> {
    json["results"]["bindings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| Some((b["mbid"]["value"].as_str()?.to_string(), b["dir"]["value"].as_str()? == "by", b["name"]["value"].as_str()?.to_string())))
        .collect()
}

/// Public music-news feeds: (name, URL). Headlines and links only.
pub const FEEDS: &[(&str, &str)] = &[
    ("Pitchfork", "https://pitchfork.com/feed/feed-news/rss"),
    ("Stereogum", "https://www.stereogum.com/feed/"),
    ("Consequence", "https://consequence.net/feed/"),
    ("NME", "https://www.nme.com/news/music/feed"),
];

/// MusicBrainz asks every client to name itself.
pub const USER_AGENT: &str = "eSync/0.3 ( https://github.com/esync-player/esync )";

/// Look up an artist by name.
pub fn artist_search_url(name: &str) -> String {
    format!("https://musicbrainz.org/ws/2/artist?fmt=json&limit=5&query={}", encode(&format!("artist:\"{}\"", name.replace('"', ""))))
}

/// One artist by id, with the bands they were in (or their members).
pub fn artist_url(mbid: &str) -> String {
    format!("https://musicbrainz.org/ws/2/artist/{}?fmt=json&inc=artist-rels", encode(mbid))
}

/// A solo artist's birthday (month, day) from a MusicBrainz artist object.
pub fn birthday(artist: &serde_json::Value) -> Option<(u32, u32)> {
    if artist["type"].as_str() != Some("Person") {
        return None;
    }
    let day = parse_ymd(artist["life-span"]["begin"].as_str()?)?;
    let (_, m, d) = crate::dj::civil(day);
    Some((m, d))
}

/// An artist's albums and EPs first released between two days.
pub fn releases_url(mbid: &str, from_day: i64, to_day: i64) -> String {
    let q = format!("arid:{mbid} AND (primarytype:album OR primarytype:ep) AND firstreleasedate:[{} TO {}]", ymd(from_day), ymd(to_day));
    format!("https://musicbrainz.org/ws/2/release-group?fmt=json&limit=25&query={}", encode(&q))
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The best match for `name` in an artist search reply: same name (ignoring
/// case and accents) and a high score. Ties go to the first (most relevant).
pub fn pick_artist(json: &serde_json::Value, name: &str) -> Option<String> {
    let want = fold(name);
    json["artists"].as_array()?.iter().find_map(|a| {
        let score = a["score"].as_i64().unwrap_or(0);
        let same = a["name"].as_str().is_some_and(|n| fold(n) == want) || a["aliases"].as_array().is_some_and(|al| al.iter().any(|x| x["name"].as_str().is_some_and(|n| fold(n) == want)));
        (same && score >= 90).then(|| a["id"].as_str().map(str::to_string)).flatten()
    })
}

/// Releases in a release-group search reply that have a full date.
pub fn parse_releases(json: &serde_json::Value, artist_key: &str, artist: &str) -> Vec<Release> {
    let Some(groups) = json["release-groups"].as_array() else { return vec![] };
    groups
        .iter()
        .filter(|g| g["secondary-types"].as_array().is_none_or(|s| s.is_empty())) // no live albums or compilations
        .filter_map(|g| {
            let day = parse_ymd(g["first-release-date"].as_str()?)?;
            Some(Release {
                artist_key: artist_key.to_string(),
                artist: artist.to_string(),
                title: g["title"].as_str()?.to_string(),
                kind: g["primary-type"].as_str().unwrap_or("Album").to_string(),
                day,
            })
        })
        .collect()
}

/// "2026-12-11" -> days since 1970. Partial dates ("2026", "2026-12") aren't
/// a release day, so they're left out.
pub fn parse_ymd(s: &str) -> Option<i64> {
    let mut it = s.trim().split('-');
    let (y, m, d) = (it.next()?.parse::<i64>().ok()?, it.next()?.parse::<u32>().ok()?, it.next()?.parse::<u32>().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

fn ymd(day: i64) -> String {
    let (y, m, d) = crate::dj::civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// (year, month, day) -> days since 1970. Howard Hinnant's algorithm.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// One item in a news feed.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedItem {
    pub title: String,
    pub link: String,
    /// Unix time it was published.
    pub at: i64,
    /// The story in a sentence or two (may be empty).
    pub summary: String,
}

/// Unescape XML text content including numeric character references and common HTML entities.
pub(crate) fn unescape_xml_text(t: &quick_xml::events::BytesText<'_>) -> String {
    t.unescape_with(|ent| {
        Some(match ent {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" => " ",
            "ndash" => "–",
            "mdash" => "—",
            "rsquo" => "’",
            "lsquo" => "‘",
            "rdquo" => "”",
            "ldquo" => "“",
            "hellip" => "…",
            _ => "",
        })
    })
    .map(|c| c.into_owned())
    .unwrap_or_else(|_| String::from_utf8_lossy(t).into_owned())
}

/// Items in an RSS or Atom feed.
pub fn parse_feed(xml: &str) -> Vec<FeedItem> {
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let (mut in_item, mut field) = (false, String::new());
    let (mut title, mut link, mut date, mut summary) = (String::new(), String::new(), String::new(), String::new());
    let mut cur_text = String::new();
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if name == "item" || name == "entry" {
                    in_item = true;
                    (title, link, date, summary) = (String::new(), String::new(), String::new(), String::new());
                } else if in_item {
                    if name == "link" {
                        if let Some(h) = e.attributes().flatten().find(|a| a.key.as_ref() == b"href") {
                            link = h.unescape_value().map(|v| v.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&h.value).to_string());
                        }
                    }
                    field = name;
                    cur_text.clear();
                }
            }
            Ok(Event::Empty(e)) => {
                if in_item && e.local_name().as_ref() == b"link" {
                    if let Some(h) = e.attributes().flatten().find(|a| a.key.as_ref() == b"href") {
                        link = h.unescape_value().map(|v| v.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&h.value).to_string());
                    }
                }
            }
            Ok(Event::Text(t)) if in_item => {
                cur_text.push_str(&unescape_xml_text(&t));
            }
            Ok(Event::CData(t)) if in_item => {
                cur_text.push_str(&String::from_utf8_lossy(&t));
            }
            Ok(Event::End(e)) => {
                if in_item && !field.is_empty() {
                    let trimmed = cur_text.trim();
                    if !trimmed.is_empty() {
                        push_field(&field, trimmed, &mut title, &mut link, &mut date, &mut summary);
                    }
                    cur_text.clear();
                }
                let name = e.local_name();
                if name.as_ref() == b"item" || name.as_ref() == b"entry" {
                    in_item = false;
                    if let Some(at) = parse_feed_date(&date) {
                        if !title.trim().is_empty() {
                            let title = tidy(&title);
                            let summary = summary_of(&summary, &title);
                            out.push(FeedItem { title, link: link.trim().to_string(), at, summary });
                        }
                    }
                }
                field.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn push_field(field: &str, text: &str, title: &mut String, link: &mut String, date: &mut String, summary: &mut String) {
    match field {
        "title" => title.push_str(text),
        "description" | "summary" => {
            summary.push_str(text);
            summary.push(' ');
        }
        "link" if link.is_empty() => link.push_str(text),
        "pubDate" | "published" | "updated" | "date" if date.is_empty() => date.push_str(text),
        _ => {}
    }
}

/// A feed's description as a sentence or two of plain text: HTML and
/// "The post ... appeared first on ..." lines dropped, at most ~300
/// characters, cut at a sentence end. Empty when it only repeats the title.
pub fn summary_of(raw: &str, title: &str) -> String {
    // Tags out (the text may still hold escaped HTML).
    let mut plain = String::new();
    let mut depth = 0usize;
    for c in tidy(raw).chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => {
                depth -= 1;
                plain.push(' ');
            }
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let mut s = tidy(&plain);
    for p in [",", ".", ";", ":", "!", "?"] {
        s = s.replace(&format!(" {p}"), p);
    }
    for cut in ["The post ", "Continue reading", "Read more", "[...]", "[…]", "…", "..."] {
        if let Some(i) = s.find(cut) {
            s.truncate(i);
        }
    }
    let s = s.trim().trim_end_matches(['-', ',', ':', ';']).trim().to_string();
    let same = |a: &str, b: &str| {
        let k = |x: &str| x.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        k(a) == k(b)
    };
    if s.chars().count() < 20 || same(&s, title) {
        return String::new();
    }
    // Whole sentences, up to ~300 characters.
    let mut out = String::new();
    for sentence in s.split_inclusive(['.', '!', '?']) {
        if !out.is_empty() && out.chars().count() + sentence.chars().count() > 300 {
            break;
        }
        out.push_str(sentence);
    }
    if out.chars().count() > 320 {
        let cut: String = out.chars().take(300).collect();
        out = match cut.rfind(' ') {
            Some(i) => format!("{}.", cut[..i].trim_end_matches([',', ';', ':'])),
            None => cut,
        };
    }
    let out = out.trim().to_string();
    if out.ends_with(['.', '!', '?']) { out } else { format!("{out}.") }
}

/// HTML entities decoded, curly quotes and dashes made plain, spaces squeezed.
pub(crate) fn tidy(s: &str) -> String {
    let mut d = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('&') {
        d.push_str(&rest[..a]);
        let tail = &rest[a..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let ent = end.map(|e| &tail[1..e]);
        let ch = match ent {
            Some("amp") => Some('&'),
            Some("quot") => Some('"'),
            Some("apos") => Some('\''),
            Some("lt") => Some('<'),
            Some("gt") => Some('>'),
            Some("nbsp") => Some(' '),
            Some(e) if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            Some(e) if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match (ch, end) {
            (Some(c), Some(e)) => {
                d.push(c);
                rest = &tail[e + 1..];
            }
            _ => {
                d.push('&');
                rest = &tail[1..];
            }
        }
    }
    d.push_str(rest);
    let s = d;
    s.replace(['‘', '’'], "'").replace(['“', '”'], "\"").replace(['–', '—'], "-").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Fri, 05 Dec 2026 14:30:00 +0000" (RSS) or "2026-12-05T14:30:00Z" (Atom).
pub fn parse_feed_date(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(day) = s.get(..10).and_then(parse_ymd) {
        let hms = s.get(11..19).unwrap_or("00:00:00");
        let secs = hms.split(':').filter_map(|x| x.parse::<i64>().ok()).fold(0, |a, x| a * 60 + x);
        return Some(day * DAY + secs);
    }
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let parts: Vec<&str> = s.split_whitespace().collect();
    let at = usize::from(parts.first().is_some_and(|p| p.ends_with(',')));
    let d: u32 = parts.get(at)?.parse().ok()?;
    let m = M.iter().position(|x| parts.get(at + 1).is_some_and(|p| p.to_lowercase().starts_with(x)))? as u32 + 1;
    let y: i64 = parts.get(at + 2)?.parse().ok()?;
    let secs = parts.get(at + 3).map_or(0, |hms| hms.split(':').filter_map(|x| x.parse::<i64>().ok()).fold(0, |a, x| a * 60 + x));
    let offset = parts.get(at + 4).and_then(|z| {
        let sign = if z.starts_with('-') { -1 } else { 1 };
        let digits = z.trim_start_matches(['+', '-']);
        if digits.len() != 4 {
            return None;
        }
        Some(sign * (digits[..2].parse::<i64>().ok()? * 3600 + digits[2..].parse::<i64>().ok()? * 60))
    });
    Some(days_from_civil(y, m, d) * DAY + secs - offset.unwrap_or(0))
}

/// Library artists named in a headline. Names must appear as whole words,
/// and short or common one-word names are left out, so "Air" or "Yes"
/// don't match every headline.
pub fn artists_in(headline: &str, artists: &[(String, String)]) -> Vec<String> {
    let h: Vec<String> = words(headline);
    let mut out = Vec::new();
    for (key, name) in artists {
        let w = words(name);
        if w.is_empty() || (w.len() == 1 && (w[0].len() < 5 || COMMON.contains(&w[0].as_str()))) {
            continue;
        }
        if h.windows(w.len()).any(|x| x == w.as_slice()) && !out.contains(key) {
            out.push(key.clone());
        }
    }
    out
}

const COMMON: &[&str] = &["music", "album", "dance", "family", "nirvana", "people", "garbage", "heart", "chicago", "boston", "europe", "america", "journey", "poison", "train", "queen", "genesis", "kansas", "bush", "live", "tour", "video", "single", "songs", "lorde", "seal", "prince", "madness"];

fn words(s: &str) -> Vec<String> {
    fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// How a release day reads from `today` ("tomorrow", "this Friday", "on December 12").
pub fn when(day: i64, today: i64) -> String {
    const W: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    let wd = W[day.rem_euclid(7) as usize];
    match day - today {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        2..=6 => format!("this {wd}"),
        -6..=-2 => format!("last {wd}"),
        _ => format!("on {}", crate::dj::month_day(day * DAY)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_ymd("1970-01-02"), Some(1));
        assert_eq!(parse_ymd("2026-12"), None);
        assert_eq!(ymd(parse_ymd("2026-12-11").unwrap()), "2026-12-11");
        let fri = parse_ymd("2026-12-11").unwrap();
        assert_eq!(when(fri, fri - 3), "this Friday");
        assert_eq!(when(fri, fri - 1), "tomorrow");
        assert_eq!(when(fri, fri - 20), "on December 11");
        assert_eq!(parse_feed_date("Fri, 05 Dec 2026 14:30:00 +0100"), Some(parse_ymd("2026-12-05").unwrap() * DAY + 13 * 3600 + 30 * 60));
        assert_eq!(parse_feed_date("2026-12-05T14:30:00Z"), Some(parse_ymd("2026-12-05").unwrap() * DAY + 14 * 3600 + 30 * 60));
    }

    #[test]
    fn musicbrainz_replies() {
        let a: serde_json::Value = serde_json::json!({"artists": [
            {"id": "x1", "name": "Radiohead Tribute", "score": 100},
            {"id": "a74b1b7f", "name": "Radiohead", "score": 98}
        ]});
        assert_eq!(pick_artist(&a, "radiohead").as_deref(), Some("a74b1b7f"));
        assert_eq!(pick_artist(&a, "Portishead"), None);
        let bjork = serde_json::json!({"type": "Person", "life-span": {"begin": "1965-11-21"}});
        assert_eq!(birthday(&bjork), Some((11, 21)));
        
        assert_eq!(birthday(&serde_json::json!({"type": "Group", "life-span": {"begin": "1985-01-01"}})), None);
        let g: serde_json::Value = serde_json::json!({"release-groups": [
            {"title": "New One", "primary-type": "Album", "first-release-date": "2026-12-11"},
            {"title": "Someday", "primary-type": "Album", "first-release-date": "2027"},
            {"title": "Live at X", "primary-type": "Album", "secondary-types": ["Live"], "first-release-date": "2026-12-20"},
            {"title": "Small", "primary-type": "EP", "first-release-date": "2026-12-01"}
        ]});
        let r = parse_releases(&g, "radiohead", "Radiohead");
        assert_eq!(r.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["New One", "Small"]);
        assert_eq!(r[1].kind, "EP");
        let u = releases_url("abc", parse_ymd("2026-12-01").unwrap(), parse_ymd("2027-06-01").unwrap());
        assert!(u.contains("arid%3Aabc") && u.contains("2026-12-01%20TO%202027-06-01"), "{u}");
        assert!(artist_search_url("Sigur Rós").contains("artist%3A%22Sigur%20R%C3%B3s%22"));
    }

    #[test]
    fn feeds_and_mentions() {
        let rss = r#"<?xml version="1.0"?><rss><channel><title>News</title>
            <item><title><![CDATA[Radiohead Announce New Album &amp; Tour]]></title><link>https://x/1</link><pubDate>Fri, 05 Dec 2026 14:30:00 +0000</pubDate></item>
            <item><title>Garbage day</title><link>https://x/2</link><pubDate>Fri, 05 Dec 2026 10:00:00 GMT</pubDate></item>
            <item><title>Wet Leg share new song</title><link>https://x/3</link><pubDate>Fri, 05 Dec 2026 10:00:00 GMT</pubDate>
            <description><![CDATA[<p>The band&#8217;s second album, <em>Moisturizer</em>, arrives in March. They recorded it in a week.</p><p>The post Wet Leg share new song appeared first on Stereogum.</p>]]></description></item>
            </channel></rss>"#;
        let items = parse_feed(rss);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "Radiohead Announce New Album & Tour");
        assert_eq!(items[0].summary, "");
        assert_eq!(items[2].summary, "The band's second album, Moisturizer, arrives in March. They recorded it in a week.");
        assert_eq!(tidy("Bowie&#8217;s  &#x201C;last&#x201D; A&B"), "Bowie's \"last\" A&B");
        assert_eq!(items[0].link, "https://x/1");
        // Summaries: plain text, whole sentences, never just the title again.
        assert_eq!(summary_of("Wet Leg share new song", "Wet Leg Share New Song"), "");
        let long = "One two three four five six seven eight nine ten. ".repeat(10);
        let s = summary_of(&long, "x");
        assert!(s.len() <= 320 && s.ends_with('.'), "{s}");
        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>Björk shares video</title><link href="https://y/1"/><published>2026-12-04T09:00:00Z</published></entry></feed>"#;
        let items = parse_feed(atom);
        assert_eq!(items[0].link, "https://y/1");
        let lib = vec![("radiohead".to_string(), "Radiohead".to_string()), ("bjork".to_string(), "Björk".to_string()), ("garbage".to_string(), "Garbage".to_string()), ("air".to_string(), "Air".to_string()), ("the national".to_string(), "The National".to_string())];
        assert_eq!(artists_in("Radiohead announce new album", &lib), ["radiohead"]);
        assert_eq!(artists_in("Bjork shares video", &lib), ["bjork"]);
        assert!(artists_in("Garbage day in the air", &lib).is_empty(), "common words don't count");
        assert!(artists_in("The National Anthem singer", &lib).contains(&"the national".to_string()));
        assert!(artists_in("Radioheads everywhere", &lib).is_empty());
    }

    #[test]
    fn artist_facts_and_influences() {
        // The shape of a MusicBrainz artist lookup with inc=artist-rels.
        let band: serde_json::Value = serde_json::json!({
            "id": "a74b1b7f-71a5-4011-9441-d0b5e4122711", "name": "Radiohead", "type": "Group",
            "life-span": { "begin": "1985", "end": null, "ended": false },
            "relations": [
                { "type": "member of band", "direction": "backward", "target-type": "artist", "artist": { "id": "x", "name": "Thom Yorke" } },
                { "type": "member of band", "direction": "backward", "target-type": "artist", "artist": { "id": "y", "name": "Jonny Greenwood" } },
                { "type": "collaboration", "direction": "forward", "target-type": "artist", "artist": { "id": "z", "name": "Someone" } }
            ]
        });
        let f = artist_facts(&band);
        assert!(!f.person && f.begin.is_none() && f.end.is_none());
        assert_eq!(f.members, vec!["Thom Yorke", "Jonny Greenwood"]);
        assert!(f.member_of.is_empty());
        let person: serde_json::Value = serde_json::json!({
            "type": "Person", "life-span": { "begin": "1947-01-08", "end": "2016-01-10", "ended": true },
            "relations": [ { "type": "member of band", "direction": "forward", "artist": { "name": "Tin Machine" } } ]
        });
        let f = artist_facts(&person);
        assert!(f.person);
        assert_eq!(f.begin.map(ymd).as_deref(), Some("1947-01-08"));
        assert_eq!(f.end.map(ymd).as_deref(), Some("2016-01-10"));
        assert_eq!(f.member_of, vec!["Tin Machine"]);
        // A SPARQL JSON reply.
        let url = influences_url(&["a74b1b7f-71a5-4011-9441-d0b5e4122711".into(), "bad\" id".into()]);
        assert!(url.starts_with("https://query.wikidata.org/sparql?format=json&query=") && url.contains("a74b1b7f") && !url.contains("bad"));
        let reply: serde_json::Value = serde_json::json!({ "head": { "vars": ["mbid", "dir", "name"] }, "results": { "bindings": [
            { "mbid": { "type": "literal", "value": "a74b" }, "dir": { "type": "literal", "value": "by" }, "name": { "xml:lang": "en", "type": "literal", "value": "Pixies" } },
            { "mbid": { "type": "literal", "value": "a74b" }, "dir": { "type": "literal", "value": "of" }, "name": { "xml:lang": "en", "type": "literal", "value": "Muse" } },
            { "mbid": { "type": "literal", "value": "a74b" } }
        ] } });
        assert_eq!(parse_influences(&reply), vec![("a74b".into(), true, "Pixies".into()), ("a74b".into(), false, "Muse".into())]);
    }

    #[test]
    fn entities_and_links() {
        let rss = r#"<rss><channel><item>
            <title>Simon &amp; Garfunkel&#8217;s &quot;Live&quot; LP</title>
            <link>https://example.com/item?a=1&amp;b=2</link>
            <description>Rock &amp; Roll&#8217;s finest &apos;70s show.</description>
            <pubDate>Fri, 05 Dec 2026 12:00:00 GMT</pubDate>
        </item></channel></rss>"#;
        let items = parse_feed(rss);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Simon & Garfunkel's \"Live\" LP");
        assert_eq!(items[0].link, "https://example.com/item?a=1&b=2");
        assert_eq!(items[0].summary, "Rock & Roll's finest '70s show.");
    }
}

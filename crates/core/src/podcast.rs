//! Podcasts: the shows eSync follows and reading their RSS feeds.
//!
//! This module only knows feeds and episodes; the app does the fetching,
//! keeps the episodes it downloaded, and remembers where you stopped.

use crate::dj_news::{parse_feed_date, summary_of, tidy, unescape_xml_text};
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};

/// A show eSync follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    /// Short and stable: names the show's folder and its saved state.
    pub id: String,
    /// The feed's own title, once read (until then, a name we gave it).
    pub title: String,
    pub feed: String,
}

/// The shows every new install follows.
pub fn default_shows() -> Vec<Show> {
    vec![
        Show { id: "npr-news-now".into(), title: "NPR News Now".into(), feed: "https://feeds.npr.org/500005/podcast.xml".into() },
        Show { id: "bbc-global-news".into(), title: "Global News Podcast".into(), feed: "https://podcasts.files.bbci.co.uk/p02nq0gn.rss".into() },
    ]
}

/// An id for a show added by its feed link.
pub fn show_id(feed: &str) -> String {
    let h = blake3::hash(feed.trim().as_bytes()).to_hex();
    format!("feed-{}", &h[..12])
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Episode {
    /// The feed's id for the episode (its audio link when the feed has none).
    pub guid: String,
    pub title: String,
    /// A sentence or two about it (may be empty).
    pub summary: String,
    /// Unix time it came out.
    pub at: i64,
    /// Length in seconds, when the feed says.
    pub secs: u64,
    /// The audio file.
    pub url: String,
    /// Its size in bytes, when the feed says.
    pub bytes: u64,
}

impl Episode {
    /// The file name the episode is kept under: stable for the episode,
    /// safe on every system, with the audio's own extension.
    pub fn file_name(&self) -> String {
        let h = blake3::hash(self.guid.as_bytes()).to_hex();
        let path = self.url.split(['?', '#']).next().unwrap_or("");
        let ext = path
            .rsplit('/')
            .next()
            .and_then(|f| f.rsplit_once('.'))
            .map(|(_, e)| e.to_ascii_lowercase())
            .filter(|e| ["mp3", "m4a", "aac", "mp4", "ogg", "oga", "opus", "flac", "wav"].contains(&e.as_str()))
            .unwrap_or_else(|| "mp3".into());
        format!("{}.{ext}", &h[..16])
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Feed {
    pub title: String,
    /// The show's square picture.
    pub image: String,
    /// Newest first.
    pub episodes: Vec<Episode>,
}

fn attr(e: &BytesStart, key: &[u8]) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == key).map(|a| a.unescape_value().map(|v| v.to_string()).unwrap_or_else(|_| String::from_utf8_lossy(&a.value).to_string()))
}

/// "280", "4:40" or "1:02:03" in seconds.
pub fn parse_duration(s: &str) -> u64 {
    let s = s.trim();
    if s.is_empty() {
        return 0;
    }
    s.split(':').map(|p| p.trim().split('.').next().unwrap_or("").parse::<u64>().unwrap_or(0)).fold(0, |a, x| a * 60 + x)
}

/// Read a podcast's RSS feed. Items without audio are left out.
pub fn parse_feed(xml: &str) -> Feed {
    let mut r = quick_xml::Reader::from_str(xml);
    let mut feed = Feed::default();
    // Element names from the root down to where the reader is.
    let mut path: Vec<String> = Vec::new();
    let mut ep: Option<(Episode, String, String)> = None; // episode, raw description, raw date
    let mut channel_image_url = String::new();
    let mut cur_text = String::new();

    let start = |e: &BytesStart, path: &[String], ep: &mut Option<(Episode, String, String)>, feed: &mut Feed| {
        let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
        let in_item = path.iter().any(|p| p == "item");
        if name == "item" {
            *ep = Some((Episode::default(), String::new(), String::new()));
        } else if name == "enclosure" && in_item {
            if let Some((ep, _, _)) = ep.as_mut() {
                let kind = attr(e, b"type").unwrap_or_default();
                if ep.url.is_empty() && (kind.is_empty() || kind.starts_with("audio") || kind.starts_with("video")) {
                    ep.url = attr(e, b"url").unwrap_or_default();
                    ep.bytes = attr(e, b"length").and_then(|l| l.trim().parse().ok()).unwrap_or(0);
                }
            }
        } else if name == "itunes:image" && !in_item && feed.image.is_empty() {
            feed.image = attr(e, b"href").unwrap_or_default();
        }
    };

    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                start(&e, &path, &mut ep, &mut feed);
                path.push(String::from_utf8_lossy(e.name().as_ref()).to_string());
                cur_text.clear();
            }
            Ok(Event::Empty(e)) => start(&e, &path, &mut ep, &mut feed),
            Ok(Event::Text(t)) => {
                cur_text.push_str(&unescape_xml_text(&t));
            }
            Ok(Event::CData(t)) => {
                cur_text.push_str(&String::from_utf8_lossy(&t));
            }
            Ok(Event::End(e)) => {
                let here = path.last().map(String::as_str).unwrap_or("");
                let parent = path.len().checked_sub(2).and_then(|i| path.get(i)).map(String::as_str).unwrap_or("");
                if !cur_text.is_empty() {
                    if let Some((ep, desc, date)) = ep.as_mut() {
                        match here {
                            "title" if parent == "item" && ep.title.is_empty() => ep.title = tidy(&cur_text),
                            "guid" if ep.guid.is_empty() => ep.guid = cur_text.trim().to_string(),
                            "pubDate" | "dc:date" if date.is_empty() => *date = cur_text.trim().to_string(),
                            "itunes:duration" => ep.secs = parse_duration(&cur_text),
                            "description" | "itunes:summary" | "content:encoded" if desc.is_empty() => *desc = cur_text.clone(),
                            _ => {}
                        }
                    } else if here == "title" && parent == "channel" && feed.title.is_empty() {
                        feed.title = tidy(&cur_text);
                    } else if here == "url" && parent == "image" && channel_image_url.is_empty() {
                        channel_image_url = cur_text.trim().to_string();
                    }
                }
                cur_text.clear();
                path.pop();
                if e.name().as_ref() == b"item" {
                    if let Some((mut e, desc, date)) = ep.take() {
                        e.title = tidy(&e.title);
                        e.at = parse_feed_date(&date).unwrap_or(0);
                        e.summary = summary_of(&desc, &e.title);
                        if e.guid.is_empty() {
                            e.guid = e.url.clone();
                        }
                        if !e.url.is_empty() && !e.title.is_empty() {
                            feed.episodes.push(e);
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if feed.image.is_empty() {
        feed.image = channel_image_url;
    }
    feed.episodes.sort_by_key(|a| std::cmp::Reverse(a.at));
    feed
}

/// How far into an episode to start: where you stopped, unless that was
/// at the very start or the very end (then from the top).
pub fn resume_at(position_ms: u64, duration_ms: u64) -> u64 {
    if position_ms < 15_000 || (duration_ms > 0 && position_ms + 30_000 >= duration_ms) {
        0
    } else {
        position_ms.saturating_sub(3_000)
    }
}

/// Heard to the end (or near enough): counts as played.
pub fn finished(position_ms: u64, duration_ms: u64) -> bool {
    duration_ms > 0 && position_ms + 30_000.min(duration_ms / 10) >= duration_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    const NPR: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd" xmlns:content="http://purl.org/rss/1.0/modules/content/">
<channel>
  <title>NPR News Now</title>
  <link>https://www.npr.org/podcasts/500005/npr-news-now</link>
  <image><url>https://media.npr.org/small.jpg</url><title>NPR News Now</title></image>
  <itunes:image href="https://media.npr.org/tile.jpg"/>
  <item>
    <title>7pm ET, December 14 | The latest headlines from NPR</title>
    <description><![CDATA[<p>NPR News Now is the latest news in five minutes. Updated hourly.</p>]]></description>
    <pubDate>Tue, 15 Dec 2026 00:09:33 +0000</pubDate>
    <guid isPermaLink="false">older-guid</guid>
    <itunes:duration>300</itunes:duration>
    <enclosure url="https://tracking.example/npr/older.mp3?d=300&amp;p=500005" length="4800000" type="audio/mpeg"/>
  </item>
  <item>
    <title>8pm ET, December 14 | The latest headlines from NPR</title>
    <pubDate>Tue, 15 Dec 2026 01:09:33 +0000</pubDate>
    <guid isPermaLink="false">8fe03879-a4a4-4c4c-9d5f-0a1c8df89624</guid>
    <itunes:duration>280</itunes:duration>
    <enclosure url="https://tracking.example/npr/newest.mp3?d=280" length="4586728" type="audio/mpeg"/>
  </item>
  <item><title>No audio here</title><pubDate>Tue, 15 Dec 2026 02:00:00 +0000</pubDate></item>
</channel></rss>"#;

    #[test]
    fn reads_a_feed() {
        let f = parse_feed(NPR);
        assert_eq!(f.title, "NPR News Now");
        assert_eq!(f.image, "https://media.npr.org/tile.jpg");
        assert_eq!(f.episodes.len(), 2);
        let e = &f.episodes[0];
        assert_eq!(e.title, "8pm ET, December 14 | The latest headlines from NPR");
        assert_eq!(e.guid, "8fe03879-a4a4-4c4c-9d5f-0a1c8df89624");
        assert_eq!(e.secs, 280);
        assert_eq!(e.bytes, 4_586_728);
        assert_eq!(e.url, "https://tracking.example/npr/newest.mp3?d=280");
        assert!(e.at > f.episodes[1].at);
        assert_eq!(f.episodes[1].url, "https://tracking.example/npr/older.mp3?d=300&p=500005");
        assert_eq!(f.episodes[1].summary, "NPR News Now is the latest news in five minutes. Updated hourly.");
        assert!(e.file_name().ends_with(".mp3"));
        assert_ne!(e.file_name(), f.episodes[1].file_name());
    }

    #[test]
    fn channel_image_fallback_and_durations() {
        let xml = r#"<rss><channel><title>Global News Podcast</title><image><url>https://ichef.example/p.jpg</url></image>
          <item><title>Leaders meet</title><pubDate>Mon, 14 Dec 2026 21:30:00 GMT</pubDate>
          <itunes:duration>00:32:10</itunes:duration><enclosure url="https://open.live.bbc.co.uk/x/p0abc.mp3" type="audio/mpeg"/></item>
        </channel></rss>"#;
        let f = parse_feed(xml);
        assert_eq!(f.image, "https://ichef.example/p.jpg");
        assert_eq!(f.episodes[0].secs, 32 * 60 + 10);
        assert_eq!(f.episodes[0].guid, "https://open.live.bbc.co.uk/x/p0abc.mp3");
        assert_eq!(parse_duration("4:40"), 280);
        assert_eq!(parse_duration("1:02:03"), 3723);
        assert_eq!(parse_duration(""), 0);
    }

    #[test]
    fn resuming() {
        assert_eq!(resume_at(5_000, 300_000), 0);
        assert_eq!(resume_at(100_000, 300_000), 97_000);
        assert_eq!(resume_at(290_000, 300_000), 0);
        assert!(finished(295_000, 300_000));
        assert!(!finished(200_000, 300_000));
        assert!(!finished(0, 0));
    }

    #[test]
    fn entities_preserved() {
        let xml = r#"<rss><channel>
          <title>Arts &amp; Culture&#8217;s Hour</title>
          <item>
            <title>Rock &amp; Soul &apos;75 &#8217;Revisited&#8217;</title>
            <guid>ep-1&amp;part=2</guid>
            <description>Stories &amp; songs from the artist&#8217;s archive.</description>
            <pubDate>Mon, 14 Dec 2026 21:30:00 GMT</pubDate>
            <enclosure url="https://example.com/ep.mp3?a=1&amp;b=2" type="audio/mpeg"/>
          </item>
        </channel></rss>"#;
        let f = parse_feed(xml);
        assert_eq!(f.title, "Arts & Culture's Hour");
        assert_eq!(f.episodes.len(), 1);
        let e = &f.episodes[0];
        assert_eq!(e.title, "Rock & Soul '75 'Revisited'");
        assert_eq!(e.guid, "ep-1&part=2");
        assert_eq!(e.summary, "Stories & songs from the artist's archive.");
        assert_eq!(e.url, "https://example.com/ep.mp3?a=1&b=2");
    }
}

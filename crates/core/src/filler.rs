//! Album filler that shuffle leaves out: intros, outros, skits and silence.
//!
//! It goes by the title and the length only (no audio is read), so it
//! leans towards keeping a song: "Enjoy the Silence" or a five-minute song
//! called "Outro" still plays.

use crate::library::{fold, Track};

/// Anything shorter than this is a skit, a spoken bit or a silent gap.
const TINY_MS: u64 = 30_000;
/// An intro or outro longer than this is a real song.
const INTRO_MAX_MS: u64 = 4 * 60_000;
/// An interlude longer than this is a real song.
const INTERLUDE_MAX_MS: u64 = 90_000;
/// "Untitled" longer than this is a real song.
const UNTITLED_MAX_MS: u64 = 60_000;

/// True for a track that shuffle should skip.
pub fn is_filler(t: &Track) -> bool {
    let title = if t.title.trim().is_empty() {
        // No title tag: the file name without its track number.
        let stem = t.rel.rsplit('/').next().unwrap_or("");
        stem.rsplit_once('.').map_or(stem, |(s, _)| s).to_string()
    } else {
        t.title.clone()
    };
    title_is_filler(&title, t.duration_ms)
}

/// `duration_ms` 0 means unknown.
pub fn title_is_filler(title: &str, duration_ms: u64) -> bool {
    let known = duration_ms > 0;
    if known && duration_ms < TINY_MS {
        return true;
    }
    let short = |max: u64| !known || duration_ms <= max;
    let words = words(&fold(title));
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("skit") || has("skits") {
        return true;
    }
    if (has("intro") || has("introduction") || has("outro")) && short(INTRO_MAX_MS) {
        return true;
    }
    if (has("interlude") || has("segue")) && short(INTERLUDE_MAX_MS) {
        return true;
    }
    // A title that is nothing but "Silence" (or close to it), not one
    // that has the word in it.
    let bare: Vec<&str> = words.iter().map(String::as_str).filter(|w| !is_number(w) && *w != "track").collect();
    match bare.as_slice() {
        ["silence"] | ["silent", "track"] | ["blank"] | ["blank", "track"] | ["gap"] | ["empty"] | ["nothing"] => true,
        ["untitled"] | ["hidden", "track"] => short(UNTITLED_MAX_MS),
        [] => known && duration_ms < 60_000,
        _ => false,
    }
}

fn is_number(w: &str) -> bool {
    !w.is_empty() && w.chars().all(|c| c.is_ascii_digit())
}

/// Lower-case words; brackets and punctuation split them.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::title_is_filler as f;

    const MIN: u64 = 60_000;

    #[test]
    fn skits_intros_and_outros_are_filler() {
        assert!(f("Skit", 2 * MIN));
        assert!(f("Bank Account (Skit)", 3 * MIN));
        assert!(f("Intro", 90_000));
        assert!(f("The Introduction", 2 * MIN));
        assert!(f("Outro", 3 * MIN));
        assert!(f("Intro (feat. Somebody)", 0));
        assert!(f("Interlude", 50_000));
        assert!(f("Track 12", 5_000));
    }

    #[test]
    fn silence_is_filler() {
        assert!(f("Silence", 4 * MIN));
        assert!(f("[Silence]", 10 * MIN));
        assert!(f("13 - Silence", 2 * MIN));
        assert!(f("Untitled", 40_000));
        assert!(f("Hidden Track", 20_000));
    }

    #[test]
    fn real_songs_stay() {
        assert!(!f("Enjoy the Silence", 4 * MIN));
        assert!(!f("The Sound of Silence", 3 * MIN));
        assert!(!f("Outro", 4 * MIN + 7_000)); // M83's "Outro" is a song
        assert!(!f("Introspection", 3 * MIN));
        assert!(!f("Sketch for Summer", 2 * MIN));
        assert!(!f("Untitled", 5 * MIN));
        assert!(!f("Interlude", 3 * MIN));
        assert!(!f("Intro to the Night", 5 * MIN));
        assert!(!f("Gap Year", 3 * MIN));
        assert!(!f("Ordinary Song", 0));
    }

    #[test]
    fn very_short_tracks_are_filler() {
        assert!(f("Anything At All", 12_000));
        assert!(!f("Anything At All", 45_000));
    }
}

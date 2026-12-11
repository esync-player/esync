//! Star signs, for the DJ's optional sign sets: a set in the mood of the
//! listener's sign, and one of artists born under it. Off unless the
//! listener picks a sign.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sign {
    Aries,
    Taurus,
    Gemini,
    Cancer,
    Leo,
    Virgo,
    Libra,
    Scorpio,
    Sagittarius,
    Capricorn,
    Aquarius,
    Pisces,
}

/// How a sign's mood set sounds.
#[derive(Debug, Clone, Copy)]
pub struct SignMood {
    /// For titles: "deep and intense".
    pub short: &'static str,
    /// For intros: "deep, dark and intense".
    pub words: &'static str,
    /// For the AI: what the listener loves.
    pub loves: &'static str,
    /// Only minor-key songs (and songs that build count double).
    pub minor_only: bool,
    /// 1 = the set lifts as it goes, -1 = it settles down, 0 = as picked.
    pub order: f64,
}

impl Sign {
    pub const ALL: [Sign; 12] = [
        Sign::Aries,
        Sign::Taurus,
        Sign::Gemini,
        Sign::Cancer,
        Sign::Leo,
        Sign::Virgo,
        Sign::Libra,
        Sign::Scorpio,
        Sign::Sagittarius,
        Sign::Capricorn,
        Sign::Aquarius,
        Sign::Pisces,
    ];

    /// The sign's first day, as (month, day).
    fn start(self) -> (u32, u32) {
        match self {
            Sign::Aries => (3, 21),
            Sign::Taurus => (4, 20),
            Sign::Gemini => (5, 21),
            Sign::Cancer => (6, 21),
            Sign::Leo => (7, 23),
            Sign::Virgo => (8, 23),
            Sign::Libra => (9, 23),
            Sign::Scorpio => (10, 23),
            Sign::Sagittarius => (11, 22),
            Sign::Capricorn => (12, 22),
            Sign::Aquarius => (1, 20),
            Sign::Pisces => (2, 19),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Sign::Aries => "aries",
            Sign::Taurus => "taurus",
            Sign::Gemini => "gemini",
            Sign::Cancer => "cancer",
            Sign::Leo => "leo",
            Sign::Virgo => "virgo",
            Sign::Libra => "libra",
            Sign::Scorpio => "scorpio",
            Sign::Sagittarius => "sagittarius",
            Sign::Capricorn => "capricorn",
            Sign::Aquarius => "aquarius",
            Sign::Pisces => "pisces",
        }
    }

    pub fn from_id(id: &str) -> Option<Sign> {
        Sign::ALL.into_iter().find(|s| s.id().eq_ignore_ascii_case(id.trim()))
    }

    pub fn name(self) -> &'static str {
        match self {
            Sign::Aries => "Aries",
            Sign::Taurus => "Taurus",
            Sign::Gemini => "Gemini",
            Sign::Cancer => "Cancer",
            Sign::Leo => "Leo",
            Sign::Virgo => "Virgo",
            Sign::Libra => "Libra",
            Sign::Scorpio => "Scorpio",
            Sign::Sagittarius => "Sagittarius",
            Sign::Capricorn => "Capricorn",
            Sign::Aquarius => "Aquarius",
            Sign::Pisces => "Pisces",
        }
    }

    /// The sign of a birthday.
    pub fn of((m, d): (u32, u32)) -> Sign {
        let key = |md: (u32, u32)| md.0 * 100 + md.1;
        let k = key((m, d));
        // The latest start on or before the day; before March 21 that's
        // Capricorn, Aquarius or Pisces.
        Sign::ALL.into_iter().filter(|s| key(s.start()) <= k).max_by_key(|s| key(s.start())).unwrap_or(Sign::Capricorn)
    }

    pub fn contains(self, md: (u32, u32)) -> bool {
        Sign::of(md) == self
    }

    /// "October 23 to November 21".
    pub fn dates(self) -> String {
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let (m, d) = self.start();
        let next = Sign::ALL[(Sign::ALL.iter().position(|&s| s == self).unwrap_or(0) + 1) % 12].start();
        // The day before the next sign starts.
        let (em, ed) = if next.1 > 1 { (next.0, next.1 - 1) } else { (if next.0 == 1 { 12 } else { next.0 - 1 }, 31) };
        format!("{} {d} to {} {ed}", MONTHS[m as usize - 1], MONTHS[em as usize - 1])
    }

    pub fn mood(self) -> SignMood {
        match self {
            Sign::Scorpio => SignMood { short: "deep and intense", words: "deep, dark and intense", loves: "intense, deep and transformative", minor_only: true, order: 1.0 },
            Sign::Cancer | Sign::Pisces => SignMood { short: "tender and dreamy", words: "tender, dreamy and full of feeling", loves: "emotional, tender and dreamy", minor_only: false, order: -1.0 },
            Sign::Aries | Sign::Leo | Sign::Sagittarius => SignMood { short: "bold and fiery", words: "bold, fiery and full of energy", loves: "bold, passionate and high-energy", minor_only: false, order: 1.0 },
            Sign::Taurus | Sign::Virgo | Sign::Capricorn => SignMood { short: "warm and grounded", words: "warm, grounded and steady", loves: "warm, grounded and steady", minor_only: false, order: 0.0 },
            Sign::Gemini | Sign::Libra | Sign::Aquarius => SignMood { short: "bright and restless", words: "bright, clever and on the move", loves: "bright, clever and full of movement", minor_only: false, order: 0.0 },
        }
    }

    /// Does a song at this place on the mood map (valence, arousal, both
    /// 0..1 percentiles) suit the sign's mood set?
    pub fn suits(self, v: f64, a: f64) -> bool {
        match self {
            Sign::Scorpio => v < 0.45 && a > 0.55,
            Sign::Cancer | Sign::Pisces => v < 0.5 && a < 0.5,
            Sign::Aries | Sign::Leo | Sign::Sagittarius => a > 0.7,
            Sign::Taurus | Sign::Virgo | Sign::Capricorn => v > 0.45 && a > 0.3 && a < 0.65,
            Sign::Gemini | Sign::Libra | Sign::Aquarius => v > 0.55 && a > 0.45,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_by_date() {
        assert_eq!(Sign::of((10, 23)), Sign::Scorpio);
        assert_eq!(Sign::of((11, 21)), Sign::Scorpio);
        assert_eq!(Sign::of((10, 22)), Sign::Libra);
        assert_eq!(Sign::of((11, 22)), Sign::Sagittarius);
        assert_eq!(Sign::of((1, 1)), Sign::Capricorn);
        assert_eq!(Sign::of((12, 31)), Sign::Capricorn);
        assert_eq!(Sign::of((1, 20)), Sign::Aquarius);
        assert_eq!(Sign::of((3, 20)), Sign::Pisces);
        assert_eq!(Sign::of((3, 21)), Sign::Aries);
        assert_eq!(Sign::Scorpio.dates(), "October 23 to November 21");
        assert_eq!(Sign::Capricorn.dates(), "December 22 to January 19");
        assert_eq!(Sign::Pisces.dates(), "February 19 to March 20");
        assert_eq!(Sign::from_id("Scorpio"), Some(Sign::Scorpio));
        assert_eq!(Sign::from_id(""), None);
    }
}

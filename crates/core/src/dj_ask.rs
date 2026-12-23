//! Asking the DJ for something in plain words: "rainy night, nothing too
//! sad, 90s", "start calm and build up for the gym, 45 minutes", "mellow
//! songs like Radiohead I haven't heard in ages".
//!
//! [`parse`] picks out what it knows (moods and moments, genres and artists
//! in your library, years, how long) with a word list, so it works on every
//! device with nothing to download. On a computer with the DJ's writer set
//! up, a request the list can't place goes to that local model (see
//! [`model_prompt`]), which only fills in the mood. [`show`] then builds a
//! show from the library, set by set, each song next to ones it flows with.

use crate::dj::{self, Builder, DjSet, Profile, Rng, Show, ShowOptions, Sound};
use crate::library::fold;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Which corner of your listening to pick from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Taste {
    Favorites,
    /// Never played.
    Unheard,
    /// Loved, but not played in months.
    Forgotten,
    /// Added lately.
    Fresh,
}

/// What was asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ask {
    pub text: String,
    /// Calm (0) to intense (1), at the start and at the end.
    pub energy: Option<(f64, f64)>,
    /// Sad or dark (0) to happy (1), at the start and at the end.
    pub bright: Option<(f64, f64)>,
    /// Library genres (as tagged) that fit, and what the listener called them.
    pub genres: HashSet<String>,
    pub genre_words: Vec<String>,
    pub not_genres: HashSet<String>,
    /// Artist keys to play, to play music like, and to leave out.
    pub artists: Vec<String>,
    pub like: Vec<String>,
    pub not_artists: Vec<String>,
    pub years: Option<(u32, u32)>,
    pub taste: Option<Taste>,
    /// Words that must be in the title, album or genre ("christmas").
    pub about: Vec<String>,
    pub minutes: Option<u32>,
    /// The moods heard, in the DJ's words ("mellow", "rainy").
    pub moods: Vec<String>,
    /// Words that meant nothing to the word list.
    pub missed: Vec<String>,
}

impl Ask {
    pub fn has_mood(&self) -> bool {
        self.energy.is_some() || self.bright.is_some()
    }

    /// Nothing in the request could be placed.
    pub fn is_empty(&self) -> bool {
        !self.has_mood()
            && self.genres.is_empty()
            && self.not_genres.is_empty()
            && self.artists.is_empty()
            && self.like.is_empty()
            && self.not_artists.is_empty()
            && self.years.is_none()
            && self.taste.is_none()
            && self.about.is_empty()
    }

    /// Goes from one mood to another.
    fn moves(&self) -> bool {
        let far = |r: Option<(f64, f64)>| r.is_some_and(|(a, b)| (a - b).abs() > 0.1);
        far(self.energy) || far(self.bright)
    }

    /// What was asked for, in a few words: "Rainy and mellow 90s rock".
    pub fn title(&self, p: &Profile) -> String {
        let mut out: Vec<String> = Vec::new();
        let sep = if self.moves() && self.moods.len() == 2 { " to " } else { " and " };
        if !self.moods.is_empty() {
            out.push(self.moods.iter().take(2).cloned().collect::<Vec<_>>().join(sep));
        }
        match self.taste {
            Some(Taste::Favorites) => out.push("favorite".into()),
            Some(Taste::Unheard) => out.push("never-played".into()),
            Some(Taste::Forgotten) => out.push("forgotten".into()),
            Some(Taste::Fresh) => out.push("newly added".into()),
            None => {}
        }
        if let Some((a, b)) = self.years {
            out.push(if a == b {
                a.to_string()
            } else if a % 10 == 0 && b == a + 9 {
                if a < 2000 { format!("{}s", a % 100) } else { format!("{a}s") }
            } else if a <= 1900 {
                format!("pre-{}", b + 1)
            } else if b >= 2100 {
                format!("{a} and later")
            } else {
                format!("{a} to {b}")
            });
        }
        out.extend(self.about.first().cloned());
        let names = |v: &[String]| v.iter().take(2).map(|k| p.artists.get(k).map_or(k.clone(), |a| a.name.clone())).collect::<Vec<_>>().join(" and ");
        if !self.artists.is_empty() {
            out.push(names(&self.artists));
        } else if !self.genre_words.is_empty() {
            out.push(self.genre_words.iter().take(2).cloned().collect::<Vec<_>>().join(" and "));
        } else {
            out.push("songs".into());
        }
        if !self.like.is_empty() {
            out.push(format!("like {}", names(&self.like)));
        }
        dj::cap(&out.join(" "))
    }
}

/// Moods, moments and activities: the words, how bright (0 sad, 1 happy) and
/// how energetic (0 calm, 1 intense) that is, and what the DJ calls it.
/// Phrases are matched before single words.
#[allow(clippy::type_complexity)]
const MOODS: &[(&[&str], Option<f64>, Option<f64>, &str)] = &[
    (&["sad", "sadness", "sorrow", "sorrowful", "depressing", "depressed", "cry", "crying", "tearjerker", "tearjerkers"], Some(0.12), Some(0.25), "sad"),
    (&["heartbreak", "heartbroken", "heartache", "breakup", "break up", "broken hearted", "dumped"], Some(0.12), Some(0.3), "heartbroken"),
    (&["melancholy", "melancholic", "bittersweet", "wistful"], Some(0.3), Some(0.28), "bittersweet"),
    (&["lonely", "loneliness", "alone"], Some(0.2), Some(0.22), "lonely"),
    (&["gloomy", "bleak", "somber", "sombre", "grim"], Some(0.12), Some(0.35), "gloomy"),
    (&["emotional", "in my feelings", "in my feels", "feels", "deep", "soulful", "moving"], Some(0.3), Some(0.35), "emotional"),
    (&["moody", "brooding", "atmospheric"], Some(0.25), Some(0.4), "moody"),
    (&["dark", "darker", "sinister", "haunting", "spooky", "creepy", "eerie", "halloween"], Some(0.1), Some(0.5), "dark"),
    (&["rain", "rainy", "raining", "rainy day", "stormy", "storm", "cloudy", "grey day", "gray day"], Some(0.3), Some(0.25), "rainy day"),
    (&["late night", "late nights", "midnight", "after hours", "3am", "2am", "night time", "nighttime"], Some(0.35), Some(0.28), "late night"),
    (&["night drive", "driving at night", "drive at night", "night driving", "late night drive"], Some(0.3), Some(0.5), "night drive"),
    (&["nostalgic", "nostalgia", "reminiscing", "memories"], Some(0.5), Some(0.4), "nostalgic"),
    (&["dreamy", "ethereal", "floaty", "spacey", "hazy", "trippy"], Some(0.5), Some(0.22), "dreamy"),
    (&["calm", "calming", "calmer", "peaceful", "serene", "tranquil", "soothing", "quiet", "soft", "gentle", "softer"], Some(0.6), Some(0.12), "calm"),
    (&["stressed", "stressful", "anxious", "anxiety", "stress", "overwhelmed", "rough day", "bad day", "hard day", "long day", "long shift", "decompress", "de stress", "unwind", "unwinding"], Some(0.6), Some(0.15), "unwinding"),
    (&["sleep", "sleepy", "sleeping", "bedtime", "asleep", "lullaby", "lullabies", "drift off", "bed", "nap"], Some(0.55), Some(0.04), "sleepy"),
    (&["tired", "exhausted", "worn out"], Some(0.6), Some(0.15), "easy"),
    (&["chill", "chilled", "chilling", "chillout", "chill out", "laid back", "mellow", "relaxed", "relaxing", "relax", "easygoing", "easy going", "easy listening", "low key", "lowkey", "lazy"], Some(0.62), Some(0.22), "mellow"),
    (&["cozy", "cosy", "warm", "fireplace", "snuggle", "snowy", "snow"], Some(0.68), Some(0.22), "cozy"),
    (&["romantic", "romance", "date night", "love songs", "love song", "slow dance", "slow dancing", "candlelight", "wedding", "anniversary"], Some(0.68), Some(0.3), "romantic"),
    (&["sexy", "sensual", "sultry", "seductive"], Some(0.45), Some(0.35), "sultry"),
    (&["focus", "focused", "concentrate", "concentration", "study", "studying", "homework", "reading", "coding", "background"], Some(0.55), Some(0.25), "focused"),
    (&["dinner", "dinner party", "coffee", "brunch", "breakfast", "sunday morning", "lazy sunday", "wine"], Some(0.68), Some(0.3), "easygoing"),
    (&["morning", "mornings", "sunrise"], Some(0.75), Some(0.42), "morning"),
    (&["wake up", "wake me up", "waking up", "get going", "get moving", "keep me awake", "stay awake"], Some(0.75), Some(0.75), "wide-awake"),
    (&["hopeful", "hope", "optimistic", "inspiring", "inspirational", "inspired", "uplifting", "uplift"], Some(0.85), Some(0.5), "hopeful"),
    (&["happy", "happier", "joy", "joyful", "cheerful", "cheery", "cheer me up", "cheer up", "good mood", "smile", "bright", "positive", "good vibes"], Some(0.92), Some(0.62), "happy"),
    (&["feel good", "feelgood", "fun", "playful", "upbeat", "peppy", "lively", "bouncy"], Some(0.85), Some(0.72), "feel-good"),
    (&["groovy", "groove", "funky", "swagger"], Some(0.7), Some(0.6), "groovy"),
    (&["sunny", "summer", "summery", "beach", "sunshine", "bbq", "barbecue", "cookout", "pool", "poolside"], Some(0.88), Some(0.62), "sunny"),
    (&["road trip", "roadtrip", "drive", "driving", "highway", "cruising", "cruise", "on the road", "commute"], Some(0.68), Some(0.64), "road trip"),
    (&["cleaning", "clean the house", "chores", "cooking", "housework", "washing up"], Some(0.8), Some(0.72), "get-it-done"),
    (&["party", "partying", "celebrate", "celebration", "friday night", "saturday night", "weekend", "club", "clubbing", "new years eve"], Some(0.8), Some(0.88), "party"),
    (&["dance", "dancing", "danceable", "dancey"], Some(0.75), Some(0.82), "dancing"),
    (&["bored", "boring", "excited", "exciting"], Some(0.75), Some(0.78), "exciting"),
    (&["triumphant", "victory", "victorious", "epic", "anthem", "anthems", "anthemic", "confident", "powerful", "badass"], Some(0.72), Some(0.86), "anthemic"),
    (&["energetic", "energy", "high energy", "energizing", "hype", "hyped", "hyper", "pumped", "pump me up", "pumped up", "amped", "fast", "faster", "rowdy", "loud", "louder"], None, Some(0.92), "high-energy"),
    (&["workout", "work out", "working out", "gym", "exercise", "lifting", "weights", "run", "running", "jog", "jogging", "cardio", "training", "cycling"], None, Some(0.92), "workout"),
    (&["motivation", "motivated", "motivating", "motivate"], Some(0.65), Some(0.85), "motivating"),
    (&["intense", "driven", "gritty", "raw"], Some(0.3), Some(0.86), "intense"),
    (&["angry", "anger", "rage", "raging", "furious", "aggressive", "pissed", "pissed off", "mad", "brutal"], Some(0.1), Some(0.95), "angry"),
    (&["heavy", "heavier", "hard", "harder", "hard hitting"], Some(0.25), Some(0.92), "heavy"),
    (&["slow", "slower", "slow songs", "low energy", "ballad", "ballads", "acoustic", "unplugged", "stripped back"], None, Some(0.16), "slow"),
];

/// Words that say nothing about the music.
const STOP: &str = "a about actually after all also am an and any anything are around as at bad be because been before bit but by can could day days dj do does doing dont don t every \
feel feeling feelings few for from get getting give go goes going good got great had has have having hear heard help her here him his home hour hours house how i id if im in into is it its ive just keep kind \
kinda last later less let lets like listen listening little ll long lot lots low m make man maybe me mind minute minutes mins min mix mood moods more most much music my myself need needs nice night no not now of off oh ok okay old on one only or \
our out over pick play played playing playlist please put re really right s set shift short should show so some someone something songs song sort sound sounding sounds start stay still stuff style such super sure take than thanks that the their them then \
there these they thing things think this time to today tonight too track tracks tune tunes type until up us ve very vibe vibes vibey wanna want wanting was we week were what when where which while who will with without work working would yeah year years yes you your while end ending finish \
start starting starts build building builds nothing never avoid skip except enough tomorrow evening afternoon someday right real pretty quite totally kids wife husband friend friends mom dad family car";

fn words_of(s: &str) -> Vec<String> {
    fold(s).chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().map(String::from).collect()
}

/// One typo away (a letter wrong, missing, extra or two swapped).
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 || a.first() != b.first() {
        return false;
    }
    let i = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[i..], &b[i..]);
    let tail = |v: &[char], n: usize| v.get(n..).map(<[char]>::to_vec).unwrap_or_default();
    tail(ra, 1) == tail(rb, 1) || ra == tail(rb, 1) || tail(ra, 1) == rb || (ra.len() >= 2 && rb.len() >= 2 && ra[0] == rb[1] && ra[1] == rb[0] && ra[2..] == rb[2..])
}

/// "80s", "eighties", "1997", "2000s" as a range of years.
fn years_of(w: &str) -> Option<(u32, u32)> {
    const NAMES: [(&str, u32); 8] = [("fifties", 1950), ("sixties", 1960), ("seventies", 1970), ("eighties", 1980), ("nineties", 1990), ("noughties", 2000), ("aughts", 2000), ("twenties", 2020)];
    if let Some((_, y)) = NAMES.iter().find(|(n, _)| *n == w) {
        return Some((*y, y + 9));
    }
    if let Some(n) = w.strip_suffix('s').and_then(|d| d.parse::<u32>().ok()) {
        return match n {
            30..=90 if n % 10 == 0 => Some((1900 + n, 1909 + n)),
            0 | 10 | 20 => Some((2000 + n, 2009 + n)),
            1930..=2020 if n % 10 == 0 => Some((n, n + 9)),
            _ => None,
        };
    }
    w.parse::<u32>().ok().filter(|y| w.len() == 4 && (1930..=2100).contains(y)).map(|y| (y, y))
}

/// Genre words people use for the same thing.
const SAME_GENRE: &[&[&str]] = &[
    &["hip hop", "rap", "hiphop"],
    &["r b", "rnb", "rhythm and blues"],
    &["electronic", "electronica", "edm", "techno", "house", "trance", "electro"],
    &["alternative", "alt", "alt rock", "indie", "indie rock"],
    &["classical", "orchestral", "symphony"],
    &["soundtrack", "soundtracks", "score", "movie music"],
];

fn contains_words(hay: &[String], needle: &[String]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

enum Hit {
    Artist(String),
    Genre(HashSet<String>, String),
    Mood(usize),
    Years(u32, u32),
    Taste(Taste),
    About(Vec<String>, String),
}

/// Work out what was asked for, against what's in the library.
pub fn parse(text: &str, p: &Profile) -> Ask {
    let text: String = text.trim().chars().take(300).collect();
    let mut ask = Ask { text: text.clone(), ..Default::default() };
    // "80's" and "'80s" are "80s"; "don't" splits into "don t".
    let joined = text.replace("0's", "0s").replace("0’s", "0s");
    let mut w = words_of(&joined);
    ask.minutes = take_minutes(&mut w);

    let stop: HashSet<&str> = STOP.split_whitespace().collect();
    let mood_at: HashMap<Vec<String>, usize> = MOODS.iter().enumerate().flat_map(|(k, m)| m.0.iter().map(move |s| (words_of(s), k))).collect();
    // Artists by the words of their name, with and without "the".
    let mut artist_at: HashMap<Vec<String>, String> = HashMap::new();
    for (k, a) in &p.artists {
        let n = words_of(&a.name);
        if n.first().is_some_and(|f| f == "the") && n.len() > 1 {
            artist_at.entry(n[1..].to_vec()).or_insert_with(|| k.clone());
        }
        artist_at.insert(n, k.clone());
    }
    let mut genres: HashMap<String, Vec<String>> = HashMap::new();
    for s in &p.songs {
        let g = s.track.genre.trim();
        if !g.is_empty() && !genres.contains_key(g) {
            genres.insert(g.to_string(), words_of(g));
        }
    }
    let genre_hit = |phrase: &[String]| -> Option<HashSet<String>> {
        let said = phrase.join(" ");
        let mut ways: Vec<Vec<String>> = vec![phrase.to_vec()];
        for same in SAME_GENRE.iter().filter(|s| s.contains(&said.as_str())) {
            ways.extend(same.iter().map(|x| words_of(x)));
        }
        let got: HashSet<String> = genres.iter().filter(|(_, gw)| ways.iter().any(|x| contains_words(gw, x))).map(|(g, _)| g.clone()).collect();
        (!got.is_empty()).then_some(got)
    };
    let phrase_is = |s: &[String], options: &[&str]| options.contains(&s.join(" ").as_str());

    let find = |s: &[String]| -> Option<Hit> {
        let one = s.len() == 1;
        if phrase_is(s, &["haven t heard in a while", "haven t heard in ages", "haven t heard in forever", "haven t heard in years", "haven t heard in months", "haven t played in ages", "haven t played in a while", "havent heard in a while", "havent heard in ages", "havent heard in forever", "havent heard in years", "forgot about", "forgotten", "in ages", "in forever", "in a long time"]) {
            return Some(Hit::Taste(Taste::Forgotten));
        }
        if phrase_is(s, &["never heard", "never played", "haven t heard", "haven t played", "havent heard", "havent played", "unheard", "unplayed", "deep cuts", "new to me"]) {
            return Some(Hit::Taste(Taste::Unheard));
        }
        if phrase_is(s, &["just added", "recently added", "newly added", "new arrivals", "added lately", "added recently"]) {
            return Some(Hit::Taste(Taste::Fresh));
        }
        if phrase_is(s, &["favorite", "favorites", "favourite", "favourites", "fave", "faves", "i love", "my best", "best", "top rated", "five star", "5 star", "five stars", "5 stars", "i like most"]) {
            return Some(Hit::Taste(Taste::Favorites));
        }
        if phrase_is(s, &["christmas", "xmas", "holiday songs", "holiday music", "christmassy"]) {
            return Some(Hit::About(["christmas", "xmas", "santa", "noel", "noël", "sleigh", "jingle", "reindeer", "mistletoe", "winter wonderland", "holy night"].map(String::from).to_vec(), "Christmas".into()));
        }
        if phrase_is(s, &["oldies", "golden oldies"]) {
            return Some(Hit::Years(1900, 1979));
        }
        if phrase_is(s, &["old school", "old songs", "old music"]) {
            return Some(Hit::Years(1900, 1994));
        }
        if phrase_is(s, &["modern", "recent", "recent years", "newer"]) {
            return Some(Hit::Years((dj::civil(p.now.div_euclid(86_400)).0 as u32).saturating_sub(8), 2100));
        }
        if one {
            if let Some((a, b)) = years_of(&s[0]) {
                return Some(Hit::Years(a, b));
            }
            // A mood word wins over a one-word genre or artist ("Happy",
            // "Heart"); a plain word is never an artist ("Yes", "Them").
            if let Some(&k) = mood_at.get(s) {
                return Some(Hit::Mood(k));
            }
            if stop.contains(s[0].as_str()) {
                return None;
            }
        } else if s.iter().all(|x| stop.contains(x.as_str())) && !artist_at.contains_key(s) && !mood_at.contains_key(s) {
            return None;
        }
        if let Some(k) = artist_at.get(s) {
            return Some(Hit::Artist(k.clone()));
        }
        if let Some(g) = genre_hit(s) {
            return Some(Hit::Genre(g, s.join(" ").replace("r b", "R&B").replace("rnb", "R&B")));
        }
        mood_at.get(s).map(|&k| Hit::Mood(k))
    };

    // (word position, bright, energy)
    let mut heard: Vec<(usize, Option<f64>, Option<f64>)> = Vec::new();
    let mut turns: Vec<usize> = Vec::new();
    let directed = w.iter().any(|x| matches!(x.as_str(), "from" | "start" | "starting" | "starts" | "begin" | "go" | "goes" | "going"));
    let (mut not, mut not_too, mut like) = (0usize, false, 0usize);
    let mut i = 0;
    while i < w.len() {
        let mut step = 0;
        for n in (1..=6.min(w.len() - i)).rev() {
            let Some(hit) = find(&w[i..i + n]) else { continue };
            step = n;
            match hit {
                Hit::Artist(k) => {
                    let to = if not > 0 { &mut ask.not_artists } else if like > 0 { &mut ask.like } else { &mut ask.artists };
                    if !to.contains(&k) {
                        to.push(k);
                    }
                    // "like X and Y", "no X or Y" carry on.
                    not = not.min(1) * 4;
                    like = like.min(1) * 4;
                    not_too = false;
                }
                Hit::Genre(g, said) => {
                    if not > 0 {
                        ask.not_genres.extend(g);
                        not = 4;
                    } else {
                        ask.genres.extend(g);
                        if !ask.genre_words.contains(&said) {
                            ask.genre_words.push(said);
                        }
                    }
                }
                Hit::Mood(k) => {
                    let (_, b, e, name) = MOODS[k];
                    let (b, e) = if not > 0 {
                        // "Not too sad" leans away; "nothing sad" goes the other way.
                        let flip = |x: f64| if not_too { 0.5 + (0.5 - x) * 0.3 } else { 1.0 - x };
                        // Say no to the stronger side of the word only
                        // ("nothing heavy" is about energy, not sadness).
                        let (db, de) = (b.map_or(0.0, |x| (x - 0.5).abs()), e.map_or(0.0, |x| (x - 0.5).abs()));
                        if db > de { (b.map(flip), None) } else { (None, e.map(flip)) }
                    } else {
                        if !ask.moods.iter().any(|m| m == name) {
                            ask.moods.push(name.to_string());
                        }
                        (b, e)
                    };
                    heard.push((i, b, e));
                    (not, not_too) = (0, false);
                }
                Hit::Years(a, b) => {
                    ask.years = Some(ask.years.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
                }
                Hit::Taste(t) => ask.taste = Some(t),
                Hit::About(mut words, name) => {
                    if not == 0 {
                        ask.about = std::iter::once(name).chain(words.drain(..)).collect();
                    }
                }
            }
            break;
        }
        if step == 0 {
            let x = w[i].as_str();
            match x {
                "no" | "not" | "without" | "nothing" | "avoid" | "except" | "skip" | "don" | "isn" => not = 5,
                "too" if not > 0 => (not, not_too) = (4, true),
                "like" | "similar" if !(i > 0 && matches!(w[i - 1].as_str(), "d" | "i" | "would" | "feel" | "id")) => like = 4,
                "then" | "into" | "toward" | "towards" | "until" | "end" | "ending" | "finish" | "finishing" => turns.push(i),
                "to" if directed => turns.push(i),
                "but" => (not, not_too, like) = (0, false, 0),
                _ if stop.contains(x) || x.parse::<u32>().is_ok() => {}
                _ => {
                    // A slip of the finger?
                    let typo = (x.chars().count() >= 5).then(|| mood_at.keys().filter(|k| k.len() == 1 && k[0].chars().count() >= 5 && near(&k[0], x)).min()).flatten().cloned();
                    if let Some(k) = typo {
                        w[i] = k[0].clone();
                        continue;
                    }
                    ask.missed.push(x.to_string());
                }
            }
            not = not.saturating_sub(1);
            like = like.saturating_sub(1);
            step = 1;
        }
        i += step;
    }

    // "Building up", "winding down".
    let said = w.join(" ");
    let builds = ["build up", "builds up", "building up", "builds", "ramp up", "gets louder", "gets heavier", "pick up", "picks up"].iter().any(|x| said.contains(x));
    let winds = ["wind down", "winding down", "winds down", "cool down", "cooldown", "slow down", "calm down", "mellow out"].iter().any(|x| said.contains(x));

    let mean = |v: Vec<f64>| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
    let turn = turns.iter().copied().find(|&t| heard.iter().any(|h| h.0 < t) && heard.iter().any(|h| h.0 > t));
    let part = |late: bool, f: &dyn Fn(&(usize, Option<f64>, Option<f64>)) -> Option<f64>| mean(heard.iter().filter(|h| turn.is_none_or(|t| (h.0 > t) == late)).filter_map(f).collect());
    let range = |f: &dyn Fn(&(usize, Option<f64>, Option<f64>)) -> Option<f64>| match (part(false, f), part(true, f)) {
        (Some(a), Some(b)) => Some((a, b)),
        (Some(a), None) | (None, Some(a)) => Some((a, a)),
        _ => None,
    };
    ask.bright = range(&|h| h.1);
    ask.energy = range(&|h| h.2);
    if turn.is_none() && builds {
        let (a, b) = ask.energy.unwrap_or((0.3, 0.9));
        ask.energy = Some((a.min(0.35), b.max(0.88)));
        ask.moods.push("building up".into());
    } else if turn.is_none() && winds {
        let (a, b) = ask.energy.unwrap_or((0.6, 0.1));
        ask.energy = Some((a.max(0.6), b.min(0.12)));
        ask.moods.retain(|m| m != "slow" && m != "calm" && m != "mellow");
        ask.moods.push("winding down".into());
    }
    ask.missed.dedup();
    ask
}

/// "45 minutes", "an hour and a half", "2 hours", taken out of the words.
fn take_minutes(w: &mut Vec<String>) -> Option<u32> {
    let num = |x: &str| -> Option<f64> {
        match x {
            "a" | "an" | "one" => Some(1.0),
            "two" => Some(2.0),
            "three" => Some(3.0),
            "four" => Some(4.0),
            "ten" => Some(10.0),
            "fifteen" => Some(15.0),
            "twenty" => Some(20.0),
            "thirty" => Some(30.0),
            "forty" => Some(40.0),
            _ => x.parse().ok(),
        }
    };
    for i in 0..w.len() {
        let unit = match w[i].as_str() {
            "minute" | "minutes" | "min" | "mins" => 1.0,
            "hour" | "hours" | "hr" | "hrs" => 60.0,
            _ => continue,
        };
        let half_before = i >= 2 && w[i - 2] == "half" || i >= 1 && w[i - 1] == "half";
        let n = if half_before { 0.5 } else { i.checked_sub(1).and_then(|j| num(&w[j])).unwrap_or(1.0) };
        let half_after = unit == 60.0 && w[i + 1..].starts_with(&["and".to_string(), "a".into(), "half".into()]);
        let mut from = i - usize::from(i >= 1 && (half_before || num(&w[i - 1]).is_some()));
        if half_before && w[from] != "half" {
            from -= 1;
        }
        let to = i + 1 + if half_after { 3 } else { 0 };
        w.drain(from..to);
        let m = n * unit + if half_after { 30.0 } else { 0.0 };
        return Some((m as u32).clamp(10, 360));
    }
    None
}

// ---------------------------------------------------------------- the local model

pub const MODEL_SYSTEM: &str = "You turn a listener's request for music into numbers. Reply with JSON only: \
{\"energy\": 0-10, \"happiness\": 0-10, \"label\": \"one or two words\"}. \
energy: 0 is silent and sleepy, 5 is medium, 10 is loud and frantic. happiness: 0 is devastated or sinister, 5 is neutral, 10 is overjoyed. \
Think about what music would suit the moment described. label names the mood or moment in one or two plain words. \
If the request only names an artist, song or album and no mood or moment, reply {\"energy\": null, \"happiness\": null, \"label\": \"\"}.";

pub fn model_prompt(ask: &Ask) -> String {
    format!("The request: {}", ask.text.replace(['\n', '"'], " "))
}

/// Fill in the mood from the model's answer. False if it made no sense.
pub fn apply_model(ask: &mut Ask, reply: &str) -> bool {
    let (Some(a), Some(b)) = (reply.find('{'), reply.rfind('}')) else { return false };
    let Some(v) = reply.get(a..=b).and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok()) else { return false };
    let level = |k: &str| v[k].as_f64().filter(|x| (0.0..=10.0).contains(x)).map(|x| 0.05 + x / 10.0 * 0.9);
    let (Some(e), Some(h)) = (level("energy"), level("happiness")) else { return false };
    ask.energy = Some((e, e));
    ask.bright = Some((h, h));
    let label = words_of(v["label"].as_str().unwrap_or("")).into_iter().take(2).collect::<Vec<_>>().join(" ");
    if !label.is_empty() && label.len() <= 24 {
        ask.moods = vec![label];
    }
    true
}

// ---------------------------------------------------------------- the show

const LINES: &[&str] = &[
    "You asked, so here it is. {first} by {first_artist} to begin.",
    "Staying right where you wanted to be. Here's {first}, by {first_artist}.",
    "{n} more in that spirit. First up, {first_artist} with {first}.",
    "Keeping the mood going. This is {first_artist}, {first}.",
    "Still on your request. {first}, from {first_artist}.",
    "Another {n} that belong in this one, starting with {first}.",
    "No change of plan. {first_artist} is next, with {first}.",
];

/// Songs asked for, before mood: right genre, artist, years and so on.
fn fits(p: &Profile, ask: &Ask, i: usize, like: &(HashSet<String>, Option<(u32, u32)>), taste: bool) -> bool {
    let t = p.songs[i].track;
    let key = p.artist_of(i);
    let g = t.genre.trim();
    if !p.usable(i) || ask.not_artists.contains(&key) || ask.not_genres.contains(g) {
        return false;
    }
    if !ask.artists.is_empty() && !ask.artists.contains(&key) {
        return false;
    }
    if !ask.genres.is_empty() && !ask.genres.contains(g) {
        return false;
    }
    if !ask.like.is_empty() && (ask.like.contains(&key) || !like.0.contains(&fold(g)) || like.1.is_some_and(|(a, b)| t.year.is_some_and(|y| y + 6 < a || y > b + 6))) {
        return false;
    }
    if ask.years.is_some_and(|(a, b)| !t.year.is_some_and(|y| (a..=b).contains(&y))) {
        return false;
    }
    if !ask.about.is_empty() {
        let hay = fold(&format!("{} {} {}", t.title, t.album, t.genre));
        if !ask.about[1..].iter().any(|x| hay.contains(&fold(x))) {
            return false;
        }
    }
    !taste
        || match ask.taste {
            None => true,
            Some(Taste::Favorites) => p.songs[i].rating >= 4 || p.songs[i].liked || p.songs[i].plays >= p.plays_p90,
            Some(Taste::Unheard) => p.songs[i].plays == 0,
            Some(Taste::Forgotten) => p.forgotten(i),
            Some(Taste::Fresh) => p.now - t.added < 90 * 86_400,
        }
}

/// Build the show that was asked for, or say plainly why it can't be.
pub fn show(p: &Profile, opts: &ShowOptions, ask: &Ask) -> Result<Show, String> {
    if ask.is_empty() {
        return Err("I couldn't find a mood, artist, genre or year in that. Try something like \"calm rainy night\", \"upbeat 80s for a road trip\" or \"start mellow and build up\".".into());
    }
    let title = ask.title(p);
    let mut b = Builder::new(p, opts);
    // "Like X": X's genres, around X's years.
    let mut like = (HashSet::new(), None);
    for k in &ask.like {
        for &i in p.artists.get(k).map_or(&[][..], |a| &a.songs) {
            let t = p.songs[i].track;
            if !t.genre.trim().is_empty() {
                like.0.insert(fold(t.genre.trim()));
            }
            if let Some(y) = t.year {
                like.1 = Some(like.1.map_or((y, y), |(a, z): (u32, u32)| (a.min(y), z.max(y))));
            }
        }
    }
    let mut note = String::new();
    let all = |taste: bool| (0..p.songs.len()).filter(|&i| fits(p, ask, i, &like, taste)).collect::<Vec<usize>>();
    let mut pool = all(true);
    if pool.len() < 4 && ask.taste.is_some() {
        let wider = all(false);
        if wider.len() > pool.len() {
            pool = wider;
            note = "There weren't enough songs of that kind, so this picks from the rest too.".into();
        }
    }
    if pool.is_empty() {
        return Err(format!("Nothing in your library fits \"{title}\"."));
    }
    if ask.has_mood() {
        let known: Vec<usize> = pool.iter().copied().filter(|&i| b.mood[i].is_some()).collect();
        if known.len() >= 3 {
            pool = known;
        } else if ask.genres.is_empty() && ask.artists.is_empty() && ask.like.is_empty() && ask.years.is_none() && ask.about.is_empty() && ask.taste.is_none() {
            return Err("The DJ hasn't listened to enough of your songs to know their moods yet. The Moods section on this page shows how far along it is.".into());
        } else {
            note = "The DJ hasn't listened to these songs yet, so it can't tell their moods apart. The rest of your request counts.".into();
        }
    }
    let target = ask.minutes.unwrap_or(opts.minutes).max(10) as u64 * 60_000;
    let single = ask.artists.len() == 1;
    let guess = (target / 230_000).max(4) as usize;
    let per_artist = if ask.artists.is_empty() { (guess / 8).max(2) } else { usize::MAX };
    let mut count: HashMap<String, usize> = HashMap::new();
    let (mut sets, mut total): (Vec<DjSet>, u64) = (Vec::new(), 0);
    let mut last: Option<usize> = None;
    let mut rng = Rng::new(opts.seed ^ 0xA5C);
    while total < target {
        // Where the show should be by the middle of this set.
        let at = ((total as f64 + 460_000.0) / target as f64).clamp(0.0, 1.0);
        let at = if sets.is_empty() { 0.0 } else { at };
        let want = |r: Option<(f64, f64)>| r.map(|(a, z)| a + (z - a) * at);
        let (we, wb) = (want(ask.energy), want(ask.bright));
        let open: Vec<usize> = pool.iter().copied().filter(|i| !b.used.contains(i) && count.get(&p.artist_of(*i)).is_none_or(|c| *c < per_artist)).collect();
        let off = |i: usize| -> f64 {
            let Some((v, a)) = b.mood[i] else { return 0.0 };
            (we.map_or(0.0, |x| (a - x).powi(2)) + wb.map_or(0.0, |x| (v - x).powi(2))).sqrt()
        };
        // Measured from the closest there is: "calm metal" is the calmest
        // metal you have.
        let best = open.iter().map(|&i| off(i)).fold(f64::MAX, f64::min);
        let cand: Vec<(usize, f64)> = open
            .iter()
            .map(|&i| {
                let fit = (-((off(i) - best) / 0.13).powi(2)).exp();
                let rest = if b.resting(i) || p.played_within(i, 2) { 0.12 } else { 1.0 };
                (i, b.lately(i, p.quality(i)).sqrt() * fit * rest)
            })
            .filter(|(_, w)| *w > 1e-9)
            .collect();
        let n = 4 + usize::from(rng.below(3) == 0);
        let mut picks: Vec<usize> = Vec::new();
        let order = rng.weighted_order(cand);
        // Different artists within a set, if there are enough.
        for strict in [true, false] {
            for &i in &order {
                if picks.len() < n && !picks.contains(&i) && (!strict || single || !picks.iter().any(|&j| p.artist_of(j) == p.artist_of(i))) {
                    picks.push(i);
                }
            }
        }
        if picks.is_empty() {
            break;
        }
        let picks = b.flow(last, picks, ask.moves().then(|| (ask.energy.map_or(0.0, |(a, z)| z - a), ask.bright.map_or(0.0, |(a, z)| z - a))));
        last = picks.last().copied();
        for &i in &picks {
            b.used.insert(i);
            *count.entry(p.artist_of(i)).or_default() += 1;
            total += p.songs[i].track.duration_ms.max(1_000);
        }
        let k = sets.len();
        let first = p.songs[picks[0]].track;
        let num = dj::WORDS.get(picks.len()).copied().unwrap_or("a few");
        // The first line opens; the others take turns.
        let line = if k == 0 { LINES[0] } else { LINES[1 + (k - 1 + (opts.seed % 5) as usize) % (LINES.len() - 1)] };
        let intro = dj::fill(line, &[("first", &first.title), ("first_artist", dj::main_artist(first)), ("n", num)]);
        let heard = if ask.has_mood() && b.mood[picks[0]].is_some() { " Picked by listening to the audio for that mood." } else { "" };
        let place = if ask.moves() { if at < 0.3 { " This is the start of the journey." } else if at > 0.8 { " This is where it was heading." } else { " Partway there now." } } else { "" };
        sets.push(DjSet {
            kind: "asked".into(),
            title: if k == 0 { title.clone() } else { format!("{title}, part {}", k + 1) },
            intro,
            why: format!("The listener asked the DJ for this, in their own words: {}.{heard}{place}", ask.text.replace(['\n', '"'], " ").trim_end_matches(['.', '!', '?'])),
            picks: picks.iter().map(|&i| p.pick(i, &lead(ask, &b.mood[i], &title))).collect(),
            theme: format!("ask:{}", fold(&title)),
            line: format!("asked#{k}"),
        });
    }
    if note.is_empty() && total + 10 * 60_000 < target {
        note = format!("That's everything that fits: {} minutes.", (total / 60_000).max(1));
    }
    let opener = format!("You asked for {}. Here's what I found on your own shelves.", lower_first(&title, p));
    Ok(Show { seed: opts.seed, sets, opener, duration_ms: total, note })
}

/// Why a song fits, from what was heard in it.
fn lead(ask: &Ask, mood: &Option<(f64, f64)>, title: &str) -> String {
    let Some((v, a)) = mood.filter(|_| ask.has_mood()) else { return title.to_string() };
    let e = match a {
        a if a < 0.2 => "Very calm",
        a if a < 0.4 => "Easygoing",
        a if a < 0.6 => "Medium energy",
        a if a < 0.8 => "Lively",
        _ => "Full energy",
    };
    let b = match v {
        v if v < 0.25 => "dark",
        v if v < 0.45 => "wistful",
        v if v < 0.6 => "balanced",
        v if v < 0.8 => "warm",
        _ => "bright",
    };
    format!("{e}, {b}")
}

/// A title inside a sentence: small first letter, unless it's a name.
fn lower_first(title: &str, p: &Profile) -> String {
    let first = title.split(' ').next().unwrap_or("");
    let name = p.artists.values().any(|a| title.starts_with(&a.name)) || first == "Christmas" || first.chars().nth(1).is_some_and(|c| !c.is_lowercase());
    if name {
        return title.to_string();
    }
    let mut c = title.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// How well `b` follows `a`, 0 best: close in energy and mood, a tempo that
/// matches (or is double or half), and a key that sits well with it.
pub(crate) fn jump(a: (Option<&Sound>, Option<(f64, f64)>), b: (Option<&Sound>, Option<(f64, f64)>)) -> f64 {
    let mut cost = 0.0;
    if let (Some(x), Some(y)) = (a.1, b.1) {
        cost += 1.5 * (x.1 - y.1).abs() + 0.8 * (x.0 - y.0).abs();
    }
    if let (Some(x), Some(y)) = (a.0, b.0) {
        if x.beat_strength > 0.15 && y.beat_strength > 0.15 && x.tempo > 0.0 && y.tempo > 0.0 {
            let d = (x.tempo as f64 / y.tempo as f64).log2();
            cost += 1.5 * (d - d.round()).abs();
        }
        // Steps around the circle of fifths, minor keys as their major.
        let place = |s: &Sound| (s.key as i32 + if s.mode < 0.0 { 3 } else { 0 }) * 7 % 12;
        let d = (place(x) - place(y)).rem_euclid(12);
        cost += 0.06 * d.min(12 - d) as f64;
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dj::{SkipStats, Song};
    use crate::library::Track;

    const NOW: i64 = 1_766_448_000; // 2025-12-23

    /// 240 songs, 24 artists; energy and brightness spread evenly.
    fn library() -> (Vec<Track>, HashMap<String, Sound>) {
        let names = ["Radiohead", "The Cure", "Happy", "Metallica", "Miles Davis", "Björk"];
        let genres = ["Alternative Rock", "New Wave", "Pop", "Heavy Metal", "Jazz", "Electronic", "Hip-Hop/Rap", "R&B"];
        let (mut v, mut m) = (Vec::new(), HashMap::new());
        for i in 0..240usize {
            let a = i % 24;
            let artist = names.get(a).map_or(format!("Artist {a}"), |s| s.to_string());
            let rel = format!("{artist}/X/{i}.flac");
            let (e, b) = ((i * 7 % 240) as f32 / 240.0, (i * 101 % 240) as f32 / 240.0);
            m.insert(rel.to_lowercase(), Sound { loudness_db: -30.0 + 20.0 * e, onset_rate: 1.0 + 4.0 * e, tempo: 100.0, beat_strength: 0.5, brightness: 1500.0, mode: b * 2.0 - 1.0, key: (i % 12) as u8, ..Default::default() });
            let title = if i % 40 == 5 { format!("Christmas Song {i}") } else { format!("Song {i}") };
            v.push(Track { rel, title, artist, genre: genres[a % 8].into(), year: Some(1970 + (i as u32 * 13) % 55), duration_ms: 240_000, added: NOW - 400 * 86_400, ..Default::default() });
        }
        (v, m)
    }

    fn songs(t: &[Track]) -> Vec<Song<'_>> {
        t.iter().enumerate().map(|(i, t)| Song { track: t, rating: if i % 3 == 0 { 5 } else { 0 }, plays: (i % 4) as u32, last_played: None, liked: false, skips: SkipStats::default(), banned: i == 7 }).collect()
    }

    fn opts(sounds: HashMap<String, Sound>, seed: u64) -> ShowOptions {
        ShowOptions { minutes: 60, seed, history: Default::default(), news: Default::default(), sounds, ipod: false, sign: None }
    }

    #[test]
    fn understands_plain_words() {
        let (t, _) = library();
        let p = Profile::new(songs(&t), NOW);
        let ask = |s: &str| parse(s, &p);

        let a = ask("something mellow for a rainy night");
        assert!(a.energy.unwrap().0 < 0.3 && a.missed.is_empty(), "{a:?}");
        assert_eq!(a.title(&p), "Mellow and rainy day songs");

        let a = ask("upbeat 80's rock for a road trip, 2 hours please");
        assert_eq!((a.years, a.minutes), (Some((1980, 1989)), Some(120)));
        assert!(a.genres.contains("Alternative Rock") && a.energy.unwrap().0 > 0.6, "{a:?}");
        assert_eq!(a.title(&p), "Feel-good and road trip 80s rock");

        // Two halves: a mood to start on and one to end on.
        for s in ["start calm and end with high energy", "from calm to high energy", "calm, then high energy"] {
            let a = ask(s);
            let (from, to) = a.energy.unwrap();
            assert!(from < 0.2 && to > 0.85, "{s}: {a:?}");
        }
        let a = ask("happy songs to work out to");
        assert_eq!(a.energy.map(|e| e.0 == e.1), Some(true), "no journey here: {a:?}");
        let a = ask("something that builds up for the gym");
        assert!(a.energy.unwrap().0 < 0.4 && a.energy.unwrap().1 > 0.85);
        assert!(ask("help me wind down").energy.unwrap().1 < 0.15);

        // Saying no.
        let a = ask("dark but nothing heavy, no jazz");
        assert!(a.bright.unwrap().0 < 0.2 && a.energy.unwrap().0 < 0.4, "{a:?}");
        assert!(a.not_genres.contains("Jazz") && a.genres.is_empty());
        let a = ask("not too sad");
        assert!((0.5..0.7).contains(&a.bright.unwrap().0), "{a:?}");
        assert!(ask("don't play metallica").not_artists == ["metallica"]);

        // Artists and genres from the library.
        assert_eq!(ask("sad radiohead").artists, ["radiohead"]);
        assert_eq!(ask("bjork please").artists.len(), 1);
        assert_eq!(ask("cure songs").artists.len(), 1);
        let a = ask("something like The Cure and Radiohead");
        assert!(a.like.len() == 2 && a.artists.is_empty(), "{a:?}");
        assert!(ask("I'd like Radiohead").artists == ["radiohead"]);
        assert!(ask("happy music").artists.is_empty(), "a mood, not the band");
        assert_eq!(ask("heavy metal").genres.len(), 1);
        assert!(!ask("heavy metal").has_mood());
        assert_eq!(ask("some rap").genres, ask("hip hop").genres);
        assert_eq!(ask("r&b").genre_words, ["R&B"]);

        // Everything else.
        assert_eq!(ask("stuff I haven't heard in ages").taste, Some(Taste::Forgotten));
        assert_eq!(ask("songs I've never played").taste, Some(Taste::Unheard));
        assert_eq!(ask("my favorites, an hour and a half").minutes, Some(90));
        assert_eq!(ask("half an hour of calm").minutes, Some(30));
        assert_eq!(ask("christmas songs").about[0], "Christmas");
        assert!(ask("melow and relxaing").has_mood(), "typos");
        let a = ask("wrapping presents");
        assert!(a.is_empty() && a.missed == ["wrapping", "presents"], "{a:?}");
    }

    #[test]
    fn shows_fit_what_was_asked() {
        let (t, sounds) = library();
        let p = Profile::new(songs(&t), NOW);
        for seed in 0..8 {
            let o = opts(sounds.clone(), seed);
            let b = Builder::new(&p, &o);
            let mood = |rel: &str| b.mood[t.iter().position(|x| x.rel == rel).unwrap()].unwrap();
            let picks = |s: &str| -> Vec<String> { show(&p, &o, &parse(s, &p)).unwrap().sets.iter().flat_map(|s| s.picks.iter().map(|x| x.rel.clone())).collect() };
            let calm = picks("calm");
            assert!((14..=20).contains(&calm.len()), "about an hour: {}", calm.len());
            let mean = |v: &[String]| v.iter().map(|r| mood(r).1).sum::<f64>() / v.len() as f64;
            assert!(mean(&calm) < 0.35, "{}", mean(&calm));
            assert!(mean(&picks("workout")) > 0.7);
            // A journey gets there, a set at a time.
            let j = picks("from calm to high energy");
            assert!(mean(&j[..4]) < 0.35 && mean(&j[j.len() - 4..]) > 0.65, "{:?}", j.iter().map(|r| mood(r).1).collect::<Vec<_>>());
            // No repeats, nothing banned.
            assert_eq!(j.iter().collect::<HashSet<_>>().len(), j.len());
            assert!(!j.contains(&t[7].rel));
            assert!(picks("sad radiohead").iter().all(|r| r.starts_with("Radiohead/")));
            assert!(picks("like radiohead").iter().all(|r| !r.starts_with("Radiohead/")));
            assert!(picks("jazz").iter().all(|r| t.iter().any(|x| x.rel == *r && x.genre == "Jazz")));
            assert_eq!(picks("christmas").len(), 6);
        }
    }

    #[test]
    fn says_why_when_it_cant() {
        let (t, sounds) = library();
        let p = Profile::new(songs(&t), NOW);
        let o = opts(sounds, 1);
        assert!(show(&p, &o, &parse("wrapping presents", &p)).unwrap_err().contains("Try something like"));
        assert!(show(&p, &o, &parse("jazz from 1931", &p)).unwrap_err().contains("Nothing in your library"));
        // Songs not listened to yet.
        let none = opts(HashMap::new(), 1);
        assert!(show(&p, &none, &parse("calm", &p)).unwrap_err().contains("listened"));
        let s = show(&p, &none, &parse("calm jazz", &p)).unwrap();
        assert!(!s.note.is_empty() && !s.sets.is_empty());
        // A short list is said to be one.
        assert!(show(&p, &o, &parse("christmas", &p)).unwrap().note.starts_with("That's everything"));
    }

    #[test]
    fn the_model_fills_in_the_mood() {
        let (t, _) = library();
        let p = Profile::new(songs(&t), NOW);
        let mut a = parse("wrapping presents", &p);
        assert!(!apply_model(&mut a, "I can't do that"));
        assert!(!apply_model(&mut a, "{\"energy\": 40, \"happiness\": 5}"));
        assert!(apply_model(&mut a, "Sure: {\"energy\": 4, \"happiness\": 8, \"label\": \"Gift wrapping\"}"));
        assert_eq!(a.title(&p), "Gift wrapping songs");
        assert!(a.bright.unwrap().0 > 0.7);
    }
}

//! Asking the DJ for something in plain words: "rainy night, nothing too
//! sad, 90s", "start calm and build up for the gym, 45 minutes", "mellow
//! songs like Radiohead I haven't heard in ages".
//!
//! [`parse`] picks out what it knows (moods and moments, genres and artists
//! in your library, years, how long) with a word list, so it works on every
//! device with nothing to download. On a computer with the DJ's writer set
//! up, a request the list can't place goes to that local model (see
//! [`model_prompt`]), which only names the moods that suit it. [`plan`] turns
//! the moods into sets that each take a different side of the scene, and
//! [`show`] fills them from the library: songs in styles that suit the set,
//! at its energy, each next to ones it flows with. The model can also check
//! the songs before they're picked (see [`judge_prompt`]).

use crate::dj::{self, Builder, DjSet, Profile, Rng, Show, ShowOptions, Sound};
use crate::dj_scenes::{self, Part};
use crate::dj_style::Styles;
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
    /// Which of `moods` the request starts from and ends on, when it goes
    /// from one to another.
    turn: Option<usize>,
    /// What the DJ's writer called the moment, when the word list had no name.
    pub label: Option<String>,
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
        if let Some(l) = &self.label {
            out.push(l.clone());
        } else if !self.moods.is_empty() {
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

/// The words, how bright, how energetic, and the name.
type Mood = (&'static [&'static str], Option<f64>, Option<f64>, &'static str);

/// Moods, moments and activities: the words, how bright (0 sad, 1 happy) and
/// how energetic (0 calm, 1 intense) that is, and what the DJ calls it.
/// Phrases are matched before single words.
const MOODS: &[Mood] = &[
    (&["sad", "sadness", "sorrow", "sorrowful", "depressing", "depressed", "cry", "crying", "tearjerker", "tearjerkers"], Some(0.12), Some(0.25), "sad"),
    (&["heartbreak", "heartbroken", "heartache", "breakup", "break up", "broken hearted", "dumped"], Some(0.12), Some(0.3), "heartbroken"),
    (&["melancholy", "melancholic", "bittersweet", "wistful"], Some(0.3), Some(0.28), "bittersweet"),
    (&["lonely", "loneliness", "alone"], Some(0.2), Some(0.22), "lonely"),
    (&["gloomy", "bleak", "somber", "sombre", "grim"], Some(0.12), Some(0.35), "gloomy"),
    (&["emotional", "in my feelings", "in my feels", "feels", "deep", "soulful", "moving"], Some(0.3), Some(0.35), "emotional"),
    (&["moody", "brooding", "atmospheric"], Some(0.25), Some(0.4), "moody"),
    (&["dark", "darker", "sinister", "haunting", "spooky", "creepy", "eerie", "halloween"], Some(0.1), Some(0.5), "dark"),
    (&["rain", "rainy", "raining", "rainy day", "stormy", "storm", "thunder", "thunderstorm", "drizzle", "cloudy", "grey day", "gray day"], Some(0.3), Some(0.25), "rainy day"),
    (&["late night", "late nights", "midnight", "after hours", "3am", "2am", "night time", "nighttime", "can t sleep", "insomnia"], Some(0.35), Some(0.28), "late night"),
    (&["night drive", "driving at night", "drive at night", "night driving", "late night drive"], Some(0.3), Some(0.5), "night drive"),
    (&["nostalgic", "nostalgia", "reminiscing", "memories"], Some(0.5), Some(0.4), "nostalgic"),
    (&["dreamy", "ethereal", "floaty", "spacey", "hazy", "trippy"], Some(0.5), Some(0.22), "dreamy"),
    (&["calm", "calming", "calmer", "peaceful", "serene", "tranquil", "soothing", "quiet", "soft", "gentle", "softer"], Some(0.6), Some(0.12), "calm"),
    (&["stressed", "stressful", "anxious", "anxiety", "stress", "overwhelmed", "rough day", "bad day", "hard day", "long day", "long shift", "decompress", "de stress", "unwind", "unwinding"], Some(0.6), Some(0.15), "unwinding"),
    (&["sleep", "sleepy", "sleeping", "bedtime", "asleep", "lullaby", "lullabies", "drift off", "bed", "nap"], Some(0.55), Some(0.04), "sleepy"),
    (&["tired", "exhausted", "worn out"], Some(0.6), Some(0.15), "easy"),
    (&["chill", "chilled", "chilling", "chillout", "chill out", "laid back", "mellow", "relaxed", "relaxing", "relax", "easygoing", "easy going", "easy listening", "low key", "lowkey", "lazy"], Some(0.62), Some(0.22), "mellow"),
    (&["cozy", "cosy", "warm", "fireplace", "snuggle", "snuggled", "curled up", "blanket", "blankets", "hot chocolate", "hot cocoa", "hygge", "toasty", "wrapped up", "in the warm", "staying in"], Some(0.68), Some(0.22), "cozy"),
    (&["snowy", "snow", "snowing", "snowfall", "snowed in", "snow day", "blizzard", "winter", "wintry", "winters", "frost", "frosty", "icy", "freezing", "cold outside", "cold out"], Some(0.52), Some(0.2), "snowy"),
    (&["miss you", "miss them", "miss her", "miss him", "missing you", "missing them", "missing her", "missing him", "missing someone", "miss someone", "missing my", "miss my", "homesick", "far away", "moved away", "long distance", "grief", "grieving"], Some(0.28), Some(0.25), "missing someone"),
    (&["space", "outer space", "stargazing", "stars", "galaxy", "cosmic", "astronaut", "sci fi", "scifi", "northern lights"], Some(0.5), Some(0.28), "space"),
    (&["neon", "cyberpunk", "blade runner", "futuristic", "dystopian", "tokyo", "city", "big city", "downtown", "city at night", "synthwave"], Some(0.3), Some(0.5), "neon city"),
    (&["ocean", "sea", "seaside", "waves", "sailing", "boat", "lake", "harbor", "harbour", "fishing"], Some(0.62), Some(0.32), "seaside"),
    (&["forest", "woods", "hiking", "hike", "camping", "campfire", "bonfire", "mountains", "mountain", "cabin", "nature", "trail"], Some(0.64), Some(0.32), "outdoors"),
    (&["freedom", "free at last", "finally free", "relief", "relieved", "quit my job", "quit a job", "quit the job", "last day of work", "last day of school", "good news", "got the job", "graduated", "graduation", "promotion", "passed my exam", "passed my test", "new chapter", "fresh start", "new beginning"], Some(0.8), Some(0.62), "freedom"),
    (&["autumn", "autumnal", "leaves", "october", "november", "fall day", "fall weather", "fall evening"], Some(0.42), Some(0.3), "autumn"),
    (&["cooking", "cook", "baking", "bake", "kitchen", "making dinner", "making breakfast"], Some(0.74), Some(0.5), "cooking"),
    (&["romantic", "romance", "date night", "love songs", "love song", "slow dance", "slow dancing", "candlelight", "wedding", "anniversary"], Some(0.68), Some(0.3), "romantic"),
    (&["sexy", "sensual", "sultry", "seductive"], Some(0.45), Some(0.35), "sultry"),
    (&["focus", "focused", "concentrate", "concentration", "study", "studying", "homework", "reading", "coding", "background"], Some(0.55), Some(0.25), "focused"),
    (&["dinner", "dinner party", "coffee", "tea", "supper", "brunch", "breakfast", "sunday morning", "lazy sunday", "wine"], Some(0.68), Some(0.3), "easygoing"),
    (&["morning", "mornings", "sunrise"], Some(0.75), Some(0.42), "morning"),
    (&["wake up", "wake me up", "waking up", "get going", "get moving", "keep me awake", "stay awake", "staying awake", "awake", "alert"], Some(0.75), Some(0.75), "wide-awake"),
    (&["hopeful", "hope", "optimistic", "inspiring", "inspirational", "inspired", "uplifting", "uplift"], Some(0.85), Some(0.5), "hopeful"),
    (&["happy", "happier", "joy", "joyful", "cheerful", "cheery", "cheer me up", "cheer up", "good mood", "smile", "bright", "positive", "good vibes"], Some(0.92), Some(0.62), "happy"),
    (&["feel good", "feelgood", "fun", "playful", "upbeat", "peppy", "lively", "bouncy"], Some(0.85), Some(0.72), "feel-good"),
    (&["groovy", "groove", "funky", "swagger"], Some(0.7), Some(0.6), "groovy"),
    (&["sunny", "summer", "summery", "beach", "sunshine", "spring", "bbq", "barbecue", "cookout", "pool", "poolside"], Some(0.88), Some(0.62), "sunny"),
    (&["road trip", "roadtrip", "drive", "driving", "highway", "cruising", "cruise", "on the road", "commute"], Some(0.68), Some(0.64), "road trip"),
    (&["cleaning", "clean the house", "clean", "tidying", "laundry", "yard work", "chores", "housework", "washing up"], Some(0.8), Some(0.72), "get-it-done"),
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
outside inside indoors outdoors im sitting looking watching window windows weather day out while whilst bottle open partner boyfriend girlfriend people everyone everybody here somewhere place world \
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

/// Where a mood was said, how bright and how energetic it is.
type Heard = (usize, Option<f64>, Option<f64>);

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
    let mut heard: Vec<Heard> = Vec::new();
    let mut turns: Vec<usize> = Vec::new();
    // Where each of `ask.moods` was said.
    let mut mood_from: Vec<usize> = Vec::new();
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
                            mood_from.push(i);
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
    let part = |late: bool, f: &dyn Fn(&Heard) -> Option<f64>| mean(heard.iter().filter(|h| turn.is_none_or(|t| (h.0 > t) == late)).filter_map(f).collect());
    let range = |f: &dyn Fn(&Heard) -> Option<f64>| match (part(false, f), part(true, f)) {
        (Some(a), Some(b)) => Some((a, b)),
        (Some(a), None) | (None, Some(a)) => Some((a, a)),
        _ => None,
    };
    ask.turn = turn.map(|t| mood_from.iter().filter(|&&at| at < t).count());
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
    // "Need to stay awake" rules out the calm half of "after a long night".
    if ask.turn.is_none() && ask.moods.iter().any(|m| m == "wide-awake") {
        let level = |m: &String| MOODS.iter().find(|x| x.3 == m).and_then(|x| x.2).unwrap_or(0.5);
        ask.moods.retain(|m| level(m) > 0.45);
        ask.moods.sort_by_key(|m| m != "wide-awake");
        ask.energy = ask.energy.map(|(a, b)| (a.max(0.72), b.max(0.72)));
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

pub const MODEL_SYSTEM: &str = "You help a radio DJ understand what a listener wants to hear. Picture the moment they describe: where they are, how they feel, what they need from the music. \
From the list of moods, choose the 2 or 3 that suit that moment best, the most important first. They should show different sides of it, and none may work against what the listener needs \
(someone who has to stay awake doesn't want sleepy music, and someone with good news wants to celebrate, not to calm down). Then give a label: one to three plain words that name the moment. \
If the request only names an artist, a song or an album and no mood or moment, give no moods and an empty label.";

/// Names of the moods with scenes, as the model gets to choose from.
fn mood_names() -> Vec<&'static str> {
    dj_scenes::SCENES.iter().map(|(n, _)| *n).collect()
}

pub fn model_prompt(ask: &Ask) -> String {
    format!("The moods: {}.\n\nThe listener said: \"{}\"", mood_names().join(", "), quoted(&ask.text))
}

/// What the model's answer must look like.
pub fn model_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "moods": { "type": "array", "items": { "type": "string", "enum": mood_names() }, "maxItems": 3 },
            "label": { "type": "string", "maxLength": 28 },
        },
        "required": ["moods", "label"],
        "additionalProperties": false,
    })
}

fn quoted(text: &str) -> String {
    text.replace(['\n', '\r'], " ").replace('"', "'")
}

/// Is the request worth asking the model about? Only if the word list missed
/// what it's about.
pub fn needs_model(ask: &Ask) -> bool {
    !ask.missed.is_empty() && (ask.is_empty() || (!ask.has_mood() && ask.missed.len() >= 2) || ask.missed.len() >= 4)
}

/// Add the moods from the model's answer. False if it made no sense.
pub fn apply_model(ask: &mut Ask, reply: &str) -> bool {
    let (Some(a), Some(b)) = (reply.find('{'), reply.rfind('}')) else { return false };
    let Some(v) = reply.get(a..=b).and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok()) else { return false };
    let named: Vec<&Mood> = v["moods"].as_array().into_iter().flatten().filter_map(|m| m.as_str()).filter_map(|m| MOODS.iter().find(|x| x.3 == m)).take(3).collect();
    if named.is_empty() {
        return false;
    }
    let had = !ask.moods.is_empty();
    for m in &named {
        if ask.moods.len() < 3 && !ask.moods.iter().any(|x| x == m.3) {
            ask.moods.push(m.3.to_string());
        }
    }
    if !ask.has_mood() {
        let mean = |f: &dyn Fn(&Mood) -> Option<f64>| {
            let x: Vec<f64> = named.iter().filter_map(|m| f(m)).collect();
            (!x.is_empty()).then(|| x.iter().sum::<f64>() / x.len() as f64)
        };
        ask.bright = mean(&|m| m.1).map(|x| (x, x));
        ask.energy = mean(&|m| m.2).map(|x| (x, x));
    }
    let label = words_of(v["label"].as_str().unwrap_or("")).into_iter().take(3).collect::<Vec<_>>().join(" ");
    if !had && !label.is_empty() && label.len() <= 28 {
        ask.label = Some(label);
    }
    true
}

/// How the model checks songs. It has to write each song's name next to its
/// score: given only numbers, a small model loses its place.
pub const JUDGE_SYSTEM: &str = "You check songs for a radio DJ. For each numbered song, score how well it suits the set, from 0 (would ruin the mood) to 10 (perfect), going by how that song or that artist really sounds. \
A loud, angry or frantic song in a calm set scores 0 to 2, and so does a sleepy song in a lively one, however well its title fits. Songs you don't know get 5.";

pub fn judge_prompt(ask: &str, set: &Angle, songs: &[String]) -> String {
    let list: Vec<String> = songs.iter().enumerate().map(|(k, s)| format!("{}. {}", k + 1, quoted(s))).collect();
    format!("The listener asked for: \"{}\"\nThe set: {}. {} It should sound {}, {}.\n\nThe songs:\n{}", quoted(ask), set.title, set.say, set.feel(), set.want.names().join(" or "), list.join("\n"))
}

pub fn judge_schema(n: usize) -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": { "scores": { "type": "array", "minItems": n, "maxItems": n, "items": {
            "type": "object",
            "properties": { "n": { "type": "integer" }, "song": { "type": "string", "maxLength": 60 }, "score": { "type": "integer", "minimum": 0, "maximum": 10 } },
            "required": ["n", "song", "score"],
            "additionalProperties": false,
        } } },
        "required": ["scores"],
        "additionalProperties": false,
    })
}

/// The scores from the model's answer, one for each of `n` songs; None for
/// one it left out.
pub fn read_scores(reply: &str, n: usize) -> Vec<Option<u32>> {
    let mut out = vec![None; n];
    let v: serde_json::Value = reply.find('{').zip(reply.rfind('}')).and_then(|(a, b)| reply.get(a..=b)).and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
    for x in v["scores"].as_array().into_iter().flatten() {
        if let (Some(k), Some(s)) = (x["n"].as_u64(), x["score"].as_u64().filter(|s| *s <= 10)) {
            if let Some(slot) = (k as usize).checked_sub(1).and_then(|k| out.get_mut(k)) {
                *slot = Some(s as u32);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the plan

/// What one set is after.
#[derive(Debug, Clone, Default)]
pub struct Angle {
    pub title: String,
    pub say: String,
    pub bright: Option<f64>,
    pub energy: Option<f64>,
    /// Styles that suit it, and ones that would break it. Empty = any.
    pub want: Styles,
    pub avoid: Styles,
    /// Words that make a title fit better.
    pub words: Vec<String>,
}

impl Angle {
    /// "calm and warm".
    fn feel(&self) -> String {
        let e = match self.energy.unwrap_or(0.5) {
            e if e < 0.2 => "very calm",
            e if e < 0.42 => "gentle",
            e if e < 0.62 => "easy to move to",
            e if e < 0.82 => "lively",
            _ => "loud and fast",
        };
        let b = match self.bright.unwrap_or(0.5) {
            b if b < 0.22 => "dark",
            b if b < 0.42 => "wistful",
            b if b < 0.58 => "neither happy nor sad",
            b if b < 0.76 => "warm",
            _ => "happy",
        };
        format!("{e} and {b}")
    }
}

const LOUD: &str = "metal,industrial,punk,hard rock";
const BUSY: &str = "hip hop,house,dance-pop,k-pop,disco";
const QUIET: &str = "ambient,classical,standards,folk";

fn angle(part: &Part, bright: Option<f64>, energy: Option<f64>) -> Angle {
    let want = Styles::of(part.want);
    let avoid = match energy.unwrap_or(part.energy) {
        e if e < 0.42 => Styles::of(LOUD).and(Styles::of(BUSY)),
        e if e < 0.62 => Styles::of(LOUD),
        e if e > 0.75 => Styles::of(QUIET),
        _ => Styles::default(),
    };
    Angle {
        title: part.title.into(),
        say: part.say.into(),
        bright: Some(bright.unwrap_or(part.bright)),
        energy: Some(energy.unwrap_or(part.energy)),
        want,
        avoid: avoid.without(want),
        words: part.words.split(',').filter(|w| !w.is_empty()).map(String::from).collect(),
    }
}

/// The sets for a request, `n` of them: each a different side of what was
/// asked for. Two moods take turns ("snowy" and "cozy"); a journey goes from
/// the first to the last. Empty if there's no mood in it.
pub fn plan(ask: &Ask, n: usize, seed: u64) -> Vec<Angle> {
    if !ask.has_mood() || n == 0 {
        return Vec::new();
    }
    let mut rng = Rng::new(seed ^ 0x51AB);
    if ask.moves() {
        // Along the way: whichever part, of the mood it's nearest to or of
        // the steps in between, is closest to where the show should be.
        let from: Vec<&Part> = ask.moods.iter().take(ask.turn.unwrap_or(0)).flat_map(|m| dj_scenes::parts(m)).collect();
        let to: Vec<&Part> = ask.moods.iter().skip(ask.turn.unwrap_or(0)).flat_map(|m| dj_scenes::parts(m)).filter(|x| x.title != "Warm-up").collect();
        let mut used: Vec<&str> = Vec::new();
        return (0..n)
            .map(|k| {
                let at = if n == 1 { 0.0 } else { k as f64 / (n - 1) as f64 };
                let go = |r: Option<(f64, f64)>| r.map(|(a, z)| a + (z - a) * at);
                let (e, b) = (go(ask.energy), go(ask.bright));
                let own = if at < 0.34 { &from[..] } else if at > 0.66 { &to[..] } else { &[] };
                let far = |x: &Part| e.map_or(0.0, |e| (x.energy - e).abs()) + b.map_or(0.0, |b| 0.7 * (x.bright - b).abs());
                let best = own.iter().copied().map(|x| (far(x) - 0.15, x)).chain(dj_scenes::STEPS.iter().map(|x| (far(x), x))).map(|(d, x)| (d + 0.5 * used.iter().filter(|u| **u == x.title).count() as f64, x)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1).expect("steps");
                used.push(best.title);
                angle(best, b, e)
            })
            .collect();
    }
    let (we, wb) = (ask.energy.map(|e| e.0), ask.bright.map(|b| b.0));
    // Each mood's parts, starting from a different one each time.
    let mut decks: Vec<Vec<&Part>> = ask
        .moods
        .iter()
        .map(|m| {
            let mut v: Vec<&Part> = dj_scenes::parts(m).iter().collect();
            if !v.is_empty() {
                let k = rng.below(v.len());
                v.rotate_left(k);
            }
            v
        })
        .filter(|v| !v.is_empty())
        .collect();
    if decks.is_empty() {
        // "Not too sad": a level, and no scene.
        decks.push(dj_scenes::STEPS.iter().filter(|s| we.is_none_or(|e| (s.energy - e).abs() < 0.25)).collect());
    }
    let mut out: Vec<Angle> = Vec::new();
    let mut k = 0;
    while out.len() < n && decks.iter().any(|d| k < d.len()) {
        for d in &decks {
            if let Some(x) = d.get(k).filter(|x| out.len() < n && !out.iter().any(|o| o.title == x.title)) {
                // With more than one mood, each part leans towards the others.
                let mix = |own: f64, all: Option<f64>| all.map_or(own, |a| own + 0.3 * (a - own));
                out.push(angle(x, Some(mix(x.bright, wb)), Some(mix(x.energy, we))));
            }
        }
        k += 1;
    }
    // A sad show ends on the hopeful part.
    out.sort_by_key(|a| dj_scenes::LAST.contains(&a.title.as_str()));
    // Out of parts: feelings close to these ones, then round again.
    let level = |v: &[Part]| (v.iter().map(|x| x.bright).sum::<f64>() / v.len() as f64, v.iter().map(|x| x.energy).sum::<f64>() / v.len() as f64);
    let (tb, te) = (out.iter().filter_map(|a| a.bright).sum::<f64>() / out.len().max(1) as f64, out.iter().filter_map(|a| a.energy).sum::<f64>() / out.len().max(1) as f64);
    let mut near: Vec<(f64, &Part)> = dj_scenes::FEELINGS
        .iter()
        .filter(|m| !ask.moods.iter().any(|x| x == *m))
        .map(|m| dj_scenes::parts(m))
        .filter(|v| {
            let (b, e) = level(v);
            (b - tb).abs() < 0.35 && (e - te).abs() < 0.26
        })
        .flatten()
        .map(|x| ((x.bright - tb).abs() + (x.energy - te).abs(), x))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, x) in near.into_iter().take(n.saturating_sub(out.len())) {
        out.push(angle(x, None, None));
    }
    let first = out.len();
    while first > 0 && out.len() < n {
        let mut a = out[out.len() - first].clone();
        a.title = format!("{}, again", a.title.trim_end_matches(", again"));
        a.say = "Back to where we were a little while ago.".into();
        out.push(a);
    }
    out
}

// ---------------------------------------------------------------- the show

/// After what the set is about ("Pull a chair up to the fire."), the song.
const SAY_LINES: &[&str] = &[
    "{say} Here's {first} by {first_artist}.",
    "{say} {first_artist} first, with {first}.",
    "{say} This is {first}, from {first_artist}.",
    "{say} {n} for that, starting with {first_artist} and {first}.",
];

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

/// How much a song belongs in a set by its styles, 0-1: a folk singer more
/// than a pop star who has made a folk album.
fn suits(s: Styles, a: &Angle) -> f64 {
    if a.want.is_empty() {
        return 1.0;
    }
    let both = Styles(s.0 & a.want.0);
    match (both.is_empty(), s.meets(a.avoid)) {
        (false, false) => 0.4 + 0.6 * both.0.count_ones() as f64 / s.0.count_ones() as f64,
        (false, true) => 0.06,
        (true, false) => 0.015, // or nobody knows what it is
        (true, true) => 0.001,
    }
}

/// Give each style a set wants its share. A library has fifty pop songs for
/// every folk song, and one artist's twenty albums outnumber ten artists' one:
/// left alone, every set would be the same few big names.
fn share(p: &Profile, styles: &[Styles], a: &Angle, cand: &mut [(usize, f64)]) {
    let mut per_artist: HashMap<String, f64> = HashMap::new();
    for (i, w) in cand.iter() {
        *per_artist.entry(p.artist_of(*i)).or_default() += w;
    }
    for (i, w) in cand.iter_mut() {
        *w /= per_artist[&p.artist_of(*i)].powf(0.8).max(1e-12);
    }
    let wanted: Vec<Styles> = a.want.names().into_iter().map(Styles::of).collect();
    // Each song stands for the scarcest wanted style it has.
    let size: Vec<f64> = wanted.iter().map(|s| cand.iter().filter(|(i, _)| styles[*i].meets(*s)).map(|x| x.1).sum()).collect();
    let class = |i: usize| (0..wanted.len()).filter(|&k| styles[i].meets(wanted[k])).min_by(|&x, &y| size[x].total_cmp(&size[y]));
    let mut mass = vec![0.0; wanted.len()];
    let mut other = 0.0;
    let mut names: Vec<HashSet<String>> = vec![HashSet::new(); wanted.len()];
    for (i, w) in cand.iter() {
        if let Some(k) = class(*i) {
            mass[k] += w;
            names[k].insert(p.artist_of(*i));
        } else {
            other += w;
        }
    }
    for (i, w) in cand.iter_mut() {
        *w = match class(*i) {
            // Two folk singers don't fill a quarter of every set.
            Some(k) => *w / mass[k].max(1e-12) * (names[k].len() as f64 / 4.0).min(1.0),
            // Everything else together: an outsider now and then, or the
            // whole set when the library has none of what it wants.
            None => *w / other.max(1e-12) * 0.03,
        };
    }
}

/// Demos, spoken pieces and karaoke don't belong in a show; remixes and live
/// takes seldom do. Christmas songs wait for December, or to be asked for.
pub(crate) fn version(t: &crate::library::Track, december: bool, christmas: bool) -> f64 {
    let title = words_of(&t.title);
    let has = |w: &[&str]| title.iter().any(|x| w.contains(&x.as_str()));
    let odd = if has(&["demo", "karaoke", "commentary", "instrumental", "acapella", "acappella", "cappella", "memo", "interview", "outtake", "rehearsal", "reprise", "interlude", "narration", "prayer", "spoken", "speech", "monologue", "dialogue"]) {
        0.03
    } else if t.title.contains(['(', '[', '-']) && has(&["remix", "remixed", "mix", "live", "edit", "dub", "version"]) {
        0.12
    } else {
        1.0
    };
    let hay = fold(&format!("{} {} {}", t.title, t.album, t.genre));
    let festive = ["christmas", "xmas", "santa", "noel", "sleigh", "jingle"].iter().any(|w| hay.contains(w));
    odd * if festive && !christmas { if december { 0.4 } else { 0.01 } } else { 1.0 }
}

/// Checks songs for a set: given the set and "Title - Artist" lines, a score
/// from 0 to 10 for each.
pub type Judge<'j> = dyn FnMut(&Angle, &[String]) -> Vec<Option<u32>> + 'j;

/// How many songs the judge hears for each set.
const SHORTLIST: usize = 11;

/// Build the show that was asked for, or say plainly why it can't be.
pub fn show(p: &Profile, opts: &ShowOptions, ask: &Ask) -> Result<Show, String> {
    show_judged(p, opts, ask, None)
}

/// [`show`], with something that knows music checking the songs first.
pub fn show_judged(p: &Profile, opts: &ShowOptions, ask: &Ask, mut judge: Option<&mut Judge>) -> Result<Show, String> {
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
    let all = |taste: bool| (0..p.songs.len()).filter(|&i| !crate::filler::is_filler(p.songs[i].track) && fits(p, ask, i, &like, taste)).collect::<Vec<usize>>();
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
    let per_artist = if ask.artists.is_empty() { (guess / 12).max(2) } else { usize::MAX };
    // A kind of music that was asked for by name is the style; otherwise
    // each set has its own.
    let named = !(ask.genres.is_empty() && ask.artists.is_empty() && ask.like.is_empty() && ask.about.is_empty());
    let moves = ask.moves();
    // A set runs about fifteen minutes. A journey has to end on time; other
    // shows have a set or two to spare.
    let sets_in = (target / 930_000).max(2) as usize;
    let mut angles = plan(ask, if moves { sets_in } else { sets_in + 2 }.min(26), opts.seed);
    if named {
        for a in &mut angles {
            (a.want, a.avoid) = Default::default();
        }
    }
    let december = dj::civil(p.now.div_euclid(86_400)).1 == 12;
    let christmas = ask.about.first().is_some_and(|x| x == "Christmas");
    // What a song brings whatever the set: how much you like it and its
    // artist, and whether it's the proper version.
    let base: HashMap<usize, f64> = pool
        .iter()
        .map(|&i| {
            let fan = p.artists.get(&p.artist_of(i)).map_or(1.0, |a| 1.0 + 0.35 * (1.0 + a.affinity.max(0.0)).ln()).min(3.0);
            let rest = if b.resting(i) || p.played_within(i, 2) { 0.12 } else { 1.0 };
            (i, b.lately(i, p.quality(i)).powf(0.8) * fan * rest * version(p.songs[i].track, december, christmas))
        })
        .collect();
    let mut count: HashMap<String, usize> = HashMap::new();
    let mut titles: HashSet<String> = HashSet::new();
    let same = |i: usize| format!("{}|{}", p.artist_of(i), dj::title_key(&p.songs[i].track.title));
    let (mut sets, mut total): (Vec<DjSet>, u64) = (Vec::new(), 0);
    let mut last: Option<usize> = None;
    let mut rng = Rng::new(opts.seed ^ 0xA5C);
    while total < target {
        let k = sets.len();
        let at = if angles.len() < 2 { 0.0 } else { k as f64 / (angles.len() - 1) as f64 };
        let set = angles.get(k).cloned().unwrap_or_else(|| {
            let mut a = angles.last().cloned().unwrap_or_default();
            if !a.title.is_empty() {
                (a.title, a.say) = (format!("{}, still", a.title), "Staying right here for one more.".into());
            }
            a
        });
        let open: Vec<usize> = pool.iter().copied().filter(|i| !b.used.contains(i) && !titles.contains(&same(*i)) && count.get(&p.artist_of(*i)).is_none_or(|c| *c < per_artist)).collect();
        let off = |i: usize| -> f64 {
            let Some((v, a)) = b.mood[i] else { return 0.0 };
            // How energetic a song is can be heard more surely than how happy.
            (set.energy.map_or(0.0, |x| (a - x).powi(2)) + set.bright.map_or(0.0, |x| 0.4 * (v - x).powi(2))).sqrt()
        };
        // Measured from the closest there is: "calm metal" is the calmest
        // metal you have.
        let best = open.iter().filter(|&&i| suits(b.styles[i], &set) > 0.5).map(|&i| off(i)).fold(f64::MAX, f64::min);
        let best = if best == f64::MAX { open.iter().map(|&i| off(i)).fold(f64::MAX, f64::min) } else { best };
        // How the scene sounds, for songs the DJ has properly listened to.
        let scene = format!("scene/{}", set.title);
        let heard = |i: usize| b.heard.place(&scene, i).map_or(1.0, |x| 0.02 + (-((1.0 - x) / 0.18).powi(2)).exp());
        let mut cand: Vec<(usize, f64)> = open
            .iter()
            .map(|&i| {
                let fit = (-((off(i) - best).max(0.0) / 0.15).powi(2)).exp();
                let title = words_of(&p.songs[i].track.title);
                let word = if set.words.iter().any(|w| title.contains(w)) { 2.5 } else { 1.0 };
                (i, base[&i] * fit * suits(b.styles[i], &set) * word * heard(i))
            })
            .filter(|(_, w)| *w > 1e-9)
            .collect();
        if !set.want.is_empty() {
            share(p, &b.styles, &set, &mut cand);
        }
        let n = 4 + usize::from(rng.below(3) == 0);
        let mut picks: Vec<usize> = Vec::new();
        let mut order = rng.weighted_order(cand);
        if let Some(judge) = judge.as_mut().filter(|_| !angles.is_empty()) {
            // Different artists on the shortlist, then the best of it.
            let mut short: Vec<usize> = Vec::new();
            for strict in [true, false] {
                for &i in &order {
                    if short.len() < SHORTLIST && !short.contains(&i) && (!strict || single || !short.iter().any(|&j| p.artist_of(j) == p.artist_of(i))) {
                        short.push(i);
                    }
                }
            }
            let hear = |judge: &mut Judge, short: &[usize]| -> Vec<u32> {
                let lines: Vec<String> = short.iter().map(|&i| format!("{} - {}", p.songs[i].track.title, dj::main_artist(p.songs[i].track))).collect();
                let scores = judge(&set, &lines);
                (0..short.len()).map(|k| scores.get(k).copied().flatten().unwrap_or(5)).collect()
            };
            let mut scores = hear(judge, &short);
            // Turned nearly all of them down? Offer it some others.
            if scores.iter().filter(|s| **s >= 4).count() < 4 {
                let more: Vec<usize> = order.iter().copied().filter(|i| !short.iter().any(|&j| p.artist_of(j) == p.artist_of(*i))).fold(Vec::new(), |mut v, i| {
                    if v.len() < SHORTLIST && !v.iter().any(|&j| p.artist_of(j) == p.artist_of(i)) {
                        v.push(i);
                    }
                    v
                });
                if !more.is_empty() {
                    scores.extend(hear(judge, &more));
                    short.extend(more);
                }
            }
            let score = |k: usize| scores[k];
            let mut ranked: Vec<(usize, usize)> = (0..short.len()).map(|k| (k, short[k])).filter(|(k, _)| score(*k) >= 4).collect();
            // 7 and up are as good as each other; the draw stays in charge.
            ranked.sort_by_key(|(k, _)| std::cmp::Reverse(score(*k).min(7)));
            let out: HashSet<usize> = short.iter().copied().filter(|i| !ranked.iter().any(|r| r.1 == *i)).collect();
            let rest: Vec<usize> = order.iter().copied().filter(|i| !short.contains(i)).collect();
            // Songs it turned down only come back if there's nothing else.
            let enough = ranked.len() >= 3;
            order = ranked.into_iter().map(|r| r.1).collect();
            if !enough {
                order.extend(rest.into_iter().chain(out));
            }
        }
        // Different artists within a set, if there are enough.
        for strict in [true, false] {
            for &i in &order {
                if picks.len() < n && !picks.contains(&i) && !picks.iter().any(|&j| same(i) == same(j)) && (!strict || single || !picks.iter().any(|&j| p.artist_of(j) == p.artist_of(i))) {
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
            titles.insert(same(i));
            *count.entry(p.artist_of(i)).or_default() += 1;
            total += p.songs[i].track.duration_ms.max(1_000);
        }
        let first = p.songs[picks[0]].track;
        let num = dj::WORDS.get(picks.len()).copied().unwrap_or("a few");
        // The first line opens; the others take turns.
        let line = if !set.say.is_empty() { SAY_LINES[(k + opts.seed as usize) % SAY_LINES.len()] } else if k == 0 { LINES[0] } else { LINES[1 + (k - 1 + (opts.seed % 5) as usize) % (LINES.len() - 1)] };
        let intro = dj::fill(line, &[("say", &set.say), ("first", &first.title), ("first_artist", dj::main_artist(first)), ("n", num)]);
        let about = if set.title.is_empty() { String::new() } else { format!(" This set is one side of that: {}. {} Talk about this, and don't repeat what you said about the other sets.", set.title, set.say) };
        let heard = if ask.has_mood() && b.mood[picks[0]].is_some() { " Picked by listening to the audio for that mood." } else { "" };
        let place = if ask.moves() { if at < 0.3 { " This is the start of the journey." } else if at > 0.8 { " This is where it was heading." } else { " Partway there now." } } else { "" };
        sets.push(DjSet {
            kind: "asked".into(),
            title: if !set.title.is_empty() {
                set.title.clone()
            } else if k == 0 { title.clone() } else { format!("{title}, part {}", k + 1) },
            intro,
            why: format!("The listener asked the DJ for this, in their own words: {}.{about}{heard}{place}", ask.text.replace(['\n', '"'], " ").trim_end_matches(['.', '!', '?'])),
            picks: picks.iter().map(|&i| p.pick(i, &lead(ask, &b.mood[i], b.styles[i], &title))).collect(),
            theme: format!("ask:{}", fold(if set.title.is_empty() { &title } else { &set.title })),
            line: format!("asked#{k}"),
        });
    }
    if note.is_empty() && total + 10 * 60_000 < target {
        note = format!("That's everything that fits: {} minutes.", (total / 60_000).max(1));
    }
    // In the listener's own words, unless that's a speech.
    let said = quoted(ask.text.trim().trim_end_matches(['.', '!', '?', ',']));
    let opener = if ask.has_mood() && said.chars().count() <= 90 {
        format!("You said: {said}. Here's what I found on your own shelves.")
    } else {
        format!("You asked for {}. Here's what I found on your own shelves.", lower_first(&title, p))
    };
    Ok(Show { seed: opts.seed, sets, opener, duration_ms: total, note })
}

/// Why a song fits, from what was heard in it.
fn lead(ask: &Ask, mood: &Option<(f64, f64)>, styles: Styles, title: &str) -> String {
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
    match styles.names()[..] {
        [] => format!("{e}, {b}"),
        [one] => format!("{e}, {b} {one}"),
        [one, two, ..] => format!("{e}, {b} {one} and {two}"),
    }
}

/// A title inside a sentence: small first letter, unless it's a name.
fn lower_first(title: &str, p: &Profile) -> String {
    let first = title.split(' ').next().unwrap_or("");
    let name = p.artists.values().any(|a| title.strip_prefix(a.name.as_str()).is_some_and(|r| r.is_empty() || r.starts_with(' '))) || first == "Christmas" || first.chars().nth(1).is_some_and(|c| !c.is_lowercase());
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
    fn every_mood_has_a_scene() {
        for (_, _, _, name) in MOODS {
            assert!(!dj_scenes::parts(name).is_empty(), "{name}");
        }
        for (name, _) in dj_scenes::SCENES {
            assert!(MOODS.iter().any(|m| m.3 == *name), "{name}");
        }
    }

    #[test]
    fn a_scene_is_more_than_one_idea() {
        let (t, _) = library();
        let p = Profile::new(songs(&t), NOW);
        let a = parse("It's snowy outside and I'm warm inside", &p);
        assert_eq!(a.moods, ["snowy", "cozy"]);
        assert!(a.missed.is_empty(), "{a:?}");
        for seed in 0..20 {
            let v = plan(&a, 5, seed);
            assert_eq!(v.iter().map(|x| &x.title).collect::<HashSet<_>>().len(), 5);
            // Both sides of it, and nothing loud in either.
            let of = |m: &str| v.iter().filter(|x| dj_scenes::parts(m).iter().any(|y| y.title == x.title)).count();
            assert!(of("snowy") >= 2 && of("cozy") >= 2);
            assert!(v.iter().all(|x| x.avoid.meets(Styles::of("metal")) && !x.want.meets(x.avoid) && x.energy.unwrap() < 0.45));
        }
        // Longer than the scene has parts for.
        assert_eq!(plan(&a, 12, 1).len(), 12);
        // A journey goes there in steps.
        let v = plan(&parse("from calm to high energy", &p), 5, 1);
        assert!(v.windows(2).all(|w| w[0].energy < w[1].energy), "{v:?}");
        assert!(v[0].avoid.meets(Styles::of("metal")) && !v[4].avoid.meets(Styles::of("metal")));
        assert!(plan(&parse("jazz", &p), 5, 1).is_empty());
    }

    #[test]
    fn staying_awake_rules_out_the_quiet_moods() {
        let (t, _) = library();
        let p = Profile::new(songs(&t), NOW);
        let a = parse("driving home after a long night, need to stay awake", &p);
        assert_eq!(a.moods[0], "wide-awake");
        assert!(plan(&a, 7, 4).iter().all(|x| x.energy.unwrap() > 0.5), "{a:?}");
        assert_eq!(plan(&parse("sad songs", &p), 4, 4)[3].title, "A little light");
        // "Night in" isn't staying in.
        assert_eq!(parse("rainy night in a cyberpunk city", &p).moods, ["rainy day", "neon city"]);
        // No set comes twice in a long show of any mood.
        for (name, _) in dj_scenes::SCENES {
            let a = Ask { moods: vec![name.to_string()], energy: Some((0.5, 0.5)), ..Default::default() };
            let v = plan(&a, 8, 2);
            assert_eq!(v.iter().map(|x| &x.title).collect::<HashSet<_>>().len(), v.len(), "{name}");
        }
    }

    #[test]
    fn a_big_catalogue_doesnt_take_over() {
        // 300 songs by one folk singer, 3 each by ten others, 500 pop songs.
        let mut t: Vec<Track> = Vec::new();
        let mut add = |artist: String, genre: &str, n: usize| {
            for _ in 0..n {
                let i = t.len();
                t.push(Track { rel: format!("{i}.flac"), title: format!("Song {i}"), artist: artist.clone(), genre: genre.into(), duration_ms: 240_000, added: NOW - 400 * 86_400, ..Default::default() });
            }
        };
        add("Big Folk".into(), "Folk", 300);
        (0..10).for_each(|k| add(format!("Folk {k}"), "Folk", 3));
        (0..10).for_each(|k| add(format!("Pop {k}"), "Pop", 50));
        let sounds: HashMap<String, Sound> = t.iter().enumerate().map(|(i, x)| (x.rel.clone(), Sound { loudness_db: -20.0 + (i * 7 % 11) as f32 / 2.0, mode: (i * 5 % 13) as f32 / 13.0, ..Default::default() })).collect();
        let p = Profile::new(songs(&t), NOW);
        let (mut big, mut pop, mut all) = (0, 0, 0);
        for seed in 0..10 {
            let s = show(&p, &opts(sounds.clone(), seed), &parse("cozy", &p)).unwrap();
            // The sets that want folk; there's none of the other styles here.
            let folk = |x: &&DjSet| dj_scenes::parts("cozy").iter().any(|y| y.title == x.title && y.want.contains("folk"));
            for x in s.sets.iter().filter(folk).flat_map(|x| &x.picks) {
                let a = &t[x.rel.trim_end_matches(".flac").parse::<usize>().unwrap()].artist;
                all += 1;
                big += usize::from(a == "Big Folk");
                pop += usize::from(a.starts_with("Pop"));
            }
        }
        assert!(big * 4 < all && pop * 3 < all, "{big} by the big one, {pop} pop, of {all}");
    }

    #[test]
    fn the_judge_turns_songs_down() {
        let (t, sounds) = library();
        let p = Profile::new(songs(&t), NOW);
        let o = opts(sounds, 3);
        let mut heard = 0;
        // Doesn't care for odd-numbered songs.
        let mut judge = |_: &Angle, v: &[String]| -> Vec<Option<u32>> {
            heard += v.len();
            v.iter().map(|s| Some(if s.split(' ').nth(1).unwrap().trim().parse::<u32>().unwrap_or(1) % 2 == 0 { 9 } else { 1 })).collect()
        };
        let s = show_judged(&p, &o, &parse("calm", &p), Some(&mut judge)).unwrap();
        let odd = s.sets.iter().flat_map(|x| &x.picks).filter(|x| t.iter().position(|y| y.rel == x.rel).unwrap() % 2 == 1).count();
        let all: usize = s.sets.iter().map(|x| x.picks.len()).sum();
        assert!(heard > 0 && odd * 4 < all, "{odd} of {all}");
        assert_eq!(read_scores("{\"scores\":[{\"n\":2,\"song\":\"x\",\"score\":7},{\"n\":9,\"song\":\"y\",\"score\":7}]}", 3), [None, Some(7), None]);
        assert_eq!(read_scores("no idea", 2), [None, None]);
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
        assert!(needs_model(&a) && !needs_model(&parse("calm rainy night", &p)));
        assert!(apply_model(&mut a, "Sure: {\"moods\": [\"cozy\", \"happy\"], \"label\": \"Gift wrapping\"}"));
        assert_eq!(a.title(&p), "Gift wrapping songs");
        assert_eq!(a.moods, ["cozy", "happy"]);
        assert!(a.bright.unwrap().0 > 0.7);
        assert!(!apply_model(&mut a, "{\"moods\": [\"purple\"], \"label\": \"\"}"));
    }
}

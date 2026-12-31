//! How a song feels. A listening model turns each song into a list of
//! numbers, and descriptions ("sultry, slow late-night groove") into numbers
//! of the same kind, so songs can be ranked by how well they fit one.
//!
//! The songs are listened to on a computer (see the player's `listen`); the
//! descriptions are in data/feels.tsv, and scripts/make-feels.py turns them
//! into data/feels.bin. The fits sit close together, so only a song's place
//! among the rest of the library counts, never the number itself.

use base64::Engine;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

/// Numbers kept per song. The model gives 512, made so that they can be cut.
pub const SIZE: usize = 256;

/// Which model the numbers come from. Songs heard with another one are heard
/// again. It's kept in the hundreds of a song's `sounds` version, over the
/// version of the plain measurements.
pub const MODEL: u32 = 1;

/// Whole numbers are kept, this many for a length of one.
const SCALE: f32 = 127.0 * 4.0;

/// Below this many songs, a song's place among them says little.
const ENOUGH: usize = 200;

/// What the model heard in a song.
#[derive(Clone, Copy, PartialEq)]
pub struct Feel(pub [i8; SIZE]);

impl std::fmt::Debug for Feel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Feel({}, {}, ..)", self.0[0], self.0[1])
    }
}

impl Feel {
    /// From the model's numbers (`SIZE` or more). `None` for silence and
    /// anything else without a direction.
    pub fn of(v: &[f32]) -> Option<Feel> {
        let v = v.get(..SIZE)?;
        let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !len.is_finite() || len < 1e-6 {
            return None;
        }
        let mut out = [0i8; SIZE];
        for (o, x) in out.iter_mut().zip(v) {
            *o = (x / len * SCALE).round().clamp(-127.0, 127.0) as i8;
        }
        Some(Feel(out))
    }

    pub fn encode(&self) -> String {
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(self.0.map(|x| x as u8))
    }

    pub fn decode(s: &str) -> Option<Feel> {
        let b = base64::engine::general_purpose::STANDARD_NO_PAD.decode(s).ok()?;
        let b: [u8; SIZE] = b.try_into().ok()?;
        Some(Feel(b.map(|x| x as i8)))
    }
}

impl Serialize for Feel {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.encode())
    }
}

/// `None` for text that isn't one, so a newer kind doesn't lose the rest of
/// what was heard.
pub fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Feel>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.and_then(|s| Feel::decode(&s)))
}

fn dot(a: &[i8; SIZE], b: &[i8; SIZE]) -> i32 {
    a.iter().zip(b).map(|(x, y)| *x as i32 * *y as i32).sum()
}

fn table() -> &'static HashMap<&'static str, [i8; SIZE]> {
    static T: OnceLock<HashMap<&'static str, [i8; SIZE]>> = OnceLock::new();
    T.get_or_init(|| {
        let names = include_str!("../data/feels.tsv").lines().filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|l| l.split('\t').next());
        names.zip(include_bytes!("../data/feels.bin").chunks_exact(SIZE)).map(|(n, b)| (n, std::array::from_fn(|k| b[k] as i8))).collect()
    })
}

/// A description's numbers, by its name in the list.
pub fn vector(name: &str) -> Option<&'static [i8; SIZE]> {
    table().get(name)
}

/// Words for a sound that several songs share: (name in the list, as an
/// adjective).
const TONES: &[(&str, &str)] = &[
    ("tone/brooding", "brooding"),
    ("tone/haunting", "haunting"),
    ("tone/heavy", "heavy"),
    ("tone/raw", "raw"),
    ("tone/aching", "aching"),
    ("tone/tender", "tender"),
    ("tone/warm", "warm"),
    ("tone/dreamy", "dreamy"),
    ("tone/hushed", "hushed"),
    ("tone/hypnotic", "hypnotic"),
    ("tone/sultry", "sultry"),
    ("tone/funky", "funky"),
    ("tone/swaggering", "swaggering"),
    ("tone/defiant", "defiant"),
    ("tone/soaring", "soaring"),
    ("tone/joyful", "joyful"),
    ("tone/sunny", "sunny"),
    ("tone/wistful", "wistful"),
    ("tone/dramatic", "dramatic"),
    ("tone/euphoric", "euphoric"),
    ("tone/sleek", "sleek"),
    ("tone/rootsy", "rootsy"),
    ("tone/soulful", "soulful"),
    ("tone/restless", "restless"),
    ("tone/playful", "playful"),
    ("tone/stately", "stately"),
];

/// The library, as heard. Songs go by their place in the profile.
pub struct Heard {
    feels: Vec<Option<Feel>>,
    known: usize,
    /// The library's average song, taken out before two songs are compared:
    /// all music has a lot in common.
    middle: [f32; SIZE],
    ranks: RefCell<HashMap<String, Rc<Vec<f32>>>>,
}

impl Heard {
    pub fn new(feels: Vec<Option<Feel>>) -> Heard {
        let known = feels.iter().flatten().count();
        let mut middle = [0f32; SIZE];
        for f in feels.iter().flatten() {
            for (m, x) in middle.iter_mut().zip(f.0) {
                *m += x as f32 / known as f32;
            }
        }
        Heard { feels, known, middle, ranks: RefCell::default() }
    }

    /// Has enough been listened to for a song's place to mean something?
    pub fn ready(&self) -> bool {
        self.known >= ENOUGH
    }

    /// How much closer to a description the picks can be than in a library of
    /// a couple of thousand songs, which has fewer to choose from.
    pub fn narrower(&self) -> f64 {
        (2500.0 / self.known.max(1) as f64).sqrt().min(1.0)
    }

    pub fn knows(&self, i: usize) -> bool {
        self.feels[i].is_some()
    }

    /// Each song's place for a description, 0 (fits worst) to 1 (fits best);
    /// songs not listened to are below 0.
    fn places(&self, name: &str) -> Option<Rc<Vec<f32>>> {
        if !self.ready() {
            return None;
        }
        if let Some(r) = self.ranks.borrow().get(name) {
            return Some(r.clone());
        }
        let v = vector(name)?;
        let mut fit: Vec<(i32, usize)> = self.feels.iter().enumerate().filter_map(|(i, f)| f.as_ref().map(|f| (dot(&f.0, v), i))).collect();
        fit.sort_unstable();
        let mut out = vec![-1.0; self.feels.len()];
        let last = (fit.len() - 1) as f32;
        for (k, (_, i)) in fit.into_iter().enumerate() {
            out[i] = k as f32 / last;
        }
        let r = Rc::new(out);
        self.ranks.borrow_mut().insert(name.to_string(), r.clone());
        Some(r)
    }

    /// A song's place in the library for a description, 0 to 1.
    pub fn place(&self, name: &str, i: usize) -> Option<f64> {
        self.places(name).map(|r| r[i] as f64).filter(|x| *x >= 0.0)
    }

    /// How alike two songs feel: 1 the same, about 0 for two songs at random.
    pub fn alike(&self, a: usize, b: usize) -> Option<f64> {
        let (x, y) = (self.feels[a].as_ref()?, self.feels[b].as_ref()?);
        let (mut d, mut xx, mut yy) = (0f32, 0f32, 0f32);
        for k in 0..SIZE {
            let (p, q) = (x.0[k] as f32 - self.middle[k], y.0[k] as f32 - self.middle[k]);
            d += p * q;
            xx += p * p;
            yy += q * q;
        }
        Some((d / (xx * yy).sqrt().max(1e-6)) as f64)
    }

    /// Each song's place, 0 to 1, by how close it is to the nearest of these
    /// groups of songs (an artist's songs, say). Below 0 if not listened to.
    pub fn near(&self, groups: &[Vec<usize>]) -> Vec<f64> {
        let unit = |v: &mut [f32; SIZE]| {
            let len = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            v.iter_mut().for_each(|x| *x /= len);
        };
        let off = |f: &Feel| -> [f32; SIZE] { std::array::from_fn(|k| f.0[k] as f32 - self.middle[k]) };
        let centres: Vec<[f32; SIZE]> = groups
            .iter()
            .filter_map(|g| {
                let mut c = [0f32; SIZE];
                let mut n = 0;
                for f in g.iter().filter_map(|&i| self.feels[i].as_ref()) {
                    let mut v = off(f);
                    unit(&mut v);
                    c.iter_mut().zip(v).for_each(|(a, b)| *a += b);
                    n += 1;
                }
                unit(&mut c);
                (n > 0).then_some(c)
            })
            .collect();
        let mut out = vec![-1.0; self.feels.len()];
        if centres.is_empty() || !self.ready() {
            return out;
        }
        let mut fit: Vec<(f32, usize)> = self
            .feels
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let mut v = off(f.as_ref()?);
                unit(&mut v);
                Some((centres.iter().map(|c| c.iter().zip(&v).map(|(a, b)| a * b).sum::<f32>()).fold(-1.0, f32::max), i))
            })
            .collect();
        fit.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let last = (fit.len() - 1) as f64;
        for (k, (_, i)) in fit.into_iter().enumerate() {
            out[i] = k as f64 / last;
        }
        out
    }

    /// Talk, noise and near silence, which fit descriptions of quiet music
    /// better than music does.
    pub fn not_music(&self, i: usize) -> bool {
        self.place("skip/filler", i).is_some_and(|x| x > 0.995)
    }

    /// The words that fit these songs best, all of them: up to `n`, strongest
    /// first. None if they have nothing much in common.
    pub fn shared(&self, songs: &[usize], n: usize) -> Vec<&'static str> {
        if songs.is_empty() || !songs.iter().all(|&i| self.knows(i)) {
            return Vec::new();
        }
        let mut v: Vec<(f64, &str)> = TONES
            .iter()
            .filter_map(|(name, word)| {
                let at: Vec<f64> = songs.iter().filter_map(|&i| self.place(name, i)).collect();
                let low = at.iter().copied().fold(1.0, f64::min);
                let mean = at.iter().sum::<f64>() / at.len().max(1) as f64;
                (at.len() == songs.len() && low >= 0.6 && mean >= 0.8).then_some((mean + 0.5 * low, *word))
            })
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.into_iter().take(n).map(|(_, w)| w).collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A song that sounds exactly like a description.
    pub(crate) fn like(name: &str) -> Feel {
        Feel(*vector(name).unwrap())
    }

    #[test]
    fn the_list_and_its_numbers_match() {
        let names = include_str!("../data/feels.tsv").lines().filter(|l| !l.is_empty() && !l.starts_with('#')).count();
        assert_eq!(include_bytes!("../data/feels.bin").len(), names * SIZE, "run scripts/make-feels.py after changing feels.tsv");
        assert_eq!(table().len(), names, "a name is there twice");
        for (t, _) in TONES {
            assert!(vector(t).is_some(), "{t}");
        }
        for x in crate::dj_scenes::SCENES.iter().flat_map(|(_, v)| v.iter()).chain(crate::dj_scenes::STEPS) {
            assert!(vector(&format!("scene/{}", x.title)).is_some(), "{}", x.title);
        }
    }

    #[test]
    fn stored_and_read_back() {
        let f = like("tone/heavy");
        assert_eq!(Feel::decode(&f.encode()), Some(f));
        assert_eq!(Feel::decode("abc"), None);
        assert_eq!(Feel::of(&[0.0; 512]), None);
        assert_eq!(Feel::of(&[1.0; 10]), None);
        let v: Vec<f32> = f.0.iter().map(|x| *x as f32 * 3.0).collect();
        assert!(dot(&Feel::of(&v).unwrap().0, &f.0) > 0);
    }

    #[test]
    fn songs_rank_by_what_they_sound_like() {
        let names = ["tone/heavy", "tone/tender", "tone/funky", "tone/dreamy", "tone/stately", "tone/rootsy", "tone/playful", "tone/sunny"];
        let mut feels: Vec<Option<Feel>> = (0..240).map(|i| Some(like(names[i % 8]))).collect();
        feels.push(None);
        let h = Heard::new(feels);
        assert!(h.ready());
        let heavy = h.place("tone/heavy", 0).unwrap();
        assert!(heavy > 0.87 && h.place("tone/heavy", 1).unwrap() < heavy);
        assert_eq!(h.place("tone/heavy", 240), None);
        assert!(h.alike(0, 8).unwrap() > 0.99 && h.alike(0, 1).unwrap() < 0.2);
        assert_eq!(h.alike(0, 240), None);
        assert!(h.shared(&[0, 8, 16], 6).contains(&"heavy"));
        assert!(h.shared(&[0, 240], 2).is_empty());
        assert!(!Heard::new(vec![Some(like("tone/heavy")); 20]).ready());
    }
}

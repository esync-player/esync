//! How the DJ's voice says a line, worked out here and not by the voice
//! program: the voice's own dictionary silently skips words it doesn't have,
//! and more than half of well-known artists have one (Metallica, Elvis,
//! Radiohead). Every word gets some way to be said.
//!
//! The sounds are written in Kokoro's letters, in British English.

use crate::dj_voice as dv;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

/// The most sounds the voice takes in one go (it was made for 510).
const MOST: usize = 480;

/// Names no dictionary has, or that it gets wrong, and that the rules below
/// would too.
const NAMES: &[(&str, &str)] = &[
    ("adrianne", "ˌAdɹiˈan"),
    ("aespa", "ˈɛspə"),
    ("aiko", "ˈIkQ"),
    ("alanis", "əlˈanɪs"),
    ("alvvays", "ˈɔːlwAz"),
    ("aphex", "ˈAfɛks"),
    ("ariana", "ˌɑːɹiˈɑːnə"),
    ("autechre", "ɔːtˈɛkə"),
    ("avicii", "əvˈiːʧi"),
    ("azealia", "əzˈiːliə"),
    ("beabadoobee", "bˌiːbədˈuːbi"),
    ("beyonce", "biˈɒnsA"),
    ("blige", "blˈIʤ"),
    ("bocelli", "bəʧˈɛli"),
    ("boingo", "bˈYŋɡQ"),
    ("bootsy", "bˈuːtsi"),
    ("borgir", "bˈɔːɡɪə"),
    ("buble", "bˈuːblA"),
    ("byrds", "bˈɜːdz"),
    ("cardi", "kˈɑːdi"),
    ("ceelo", "sˈiːlQ"),
    ("chaka", "ʃˈɑːkə"),
    ("charli", "ʧˈɑːli"),
    ("chevelle", "ʃəvˈɛl"),
    ("ciara", "siˈɛːɹə"),
    ("cocteau", "kˈɒktQ"),
    ("coldplay", "kˈQldplA"),
    ("creedence", "kɹˈiːdᵊns"),
    ("crue", "kɹˈuː"),
    ("deftones", "dˈɛftQnz"),
    ("dimmu", "dˈɪmuː"),
    ("dio", "dˈiːQ"),
    ("django", "ʤˈaŋɡQ"),
    ("doja", "dˈQʤə"),
    ("dre", "dɹˈA"),
    ("dua", "dˈuːə"),
    ("eilish", "ˈIlɪʃ"),
    ("einaudi", "AnˈWdi"),
    ("ennio", "ˈɛniQ"),
    ("enya", "ˈɛnjə"),
    ("eurythmics", "jʊəɹˈɪðmɪks"),
    ("fugees", "fˈuːʤiːz"),
    ("gojira", "ɡQʤˈɪəɹə"),
    ("gorillaz", "ɡəɹˈɪləz"),
    ("grieg", "ɡɹˈiːɡ"),
    ("guetta", "ɡˈɛtə"),
    ("haim", "hˈIəm"),
    ("iggy", "ˈɪɡi"),
    ("inxs", "ɪn əksˈɛs"),
    ("isakov", "ˈIzəkɒf"),
    ("juanes", "hwˈɑːnɛs"),
    ("kacey", "kˈAsi"),
    ("kanye", "kˈɑːnjA"),
    ("kehlani", "kAlˈɑːni"),
    ("kesha", "kˈɛʃə"),
    ("khruangbin", "kɹˈʌŋbɪn"),
    ("kygo", "kˈIɡQ"),
    ("latifah", "lətˈiːfə"),
    ("lauryn", "lˈɒɹɪn"),
    ("linkin", "lˈɪŋkɪn"),
    ("lizzo", "lˈɪzQ"),
    ("ludacris", "lˈuːdəkɹɪs"),
    ("lumineers", "lˌuːmɪnˈɪəz"),
    ("lynyrd", "lˈɛnəd"),
    ("macklemore", "mˈakləmɔː"),
    ("mazzy", "mˈazi"),
    ("megadeth", "mˈɛɡədɛθ"),
    ("meshuggah", "məʃˈʊɡə"),
    ("minaj", "mɪnˈɑːʒ"),
    ("mitski", "mˈɪtski"),
    ("mogwai", "mˈɒɡwI"),
    ("moroder", "məɹˈQdə"),
    ("mudvayne", "mˈʌdvAn"),
    ("nas", "nˈɑːz"),
    ("neko", "nˈiːkQ"),
    ("nine", "nˈIn"),
    ("noize", "nˈYz"),
    ("odesza", "Qdˈɛsə"),
    ("oingo", "ˈYŋɡQ"),
    ("opeth", "ˈQpɛθ"),
    ("orbison", "ˈɔːbɪsᵊn"),
    ("phoebe", "fˈiːbi"),
    ("ramones", "ɹəmˈQnz"),
    ("rammstein", "ɹˈamʃtIn"),
    ("rakim", "ɹɑːkˈɪm"),
    ("reznor", "ɹˈɛznə"),
    ("rexha", "ɹˈɛksə"),
    ("rihanna", "ɹiˈanə"),
    ("rosalia", "ɹˌQzəlˈiːə"),
    ("roxette", "ɹɒksˈɛt"),
    ("satie", "sˈati"),
    ("shania", "ʃənˈIə"),
    ("shinedown", "ʃˈIndWn"),
    ("sia", "sˈiːə"),
    ("siouxsie", "sˈuːzi"),
    ("skrillex", "skɹˈɪlɛks"),
    ("skynyrd", "skˈɪnəd"),
    ("sleater", "slˈAtə"),
    ("solange", "sQlˈɑːnʒ"),
    ("spektor", "spˈɛktə"),
    ("staind", "stˈAnd"),
    ("stormzy", "stˈɔːmzi"),
    ("sufjan", "sˈuːfjɑːn"),
    ("sza", "sˈɪzə"),
    ("thelonious", "θəlˈQniəs"),
    ("tiesto", "tiˈɛstQ"),
    ("timbaland", "tˈɪmbəlˌand"),
    ("tinashe", "tɪnˈɑːʃA"),
    ("tycho", "tˈIkQ"),
    ("vangelis", "vaŋɡˈɛlɪs"),
    ("veruca", "vəɹˈuːkə"),
    ("weeknd", "wˈiːkˌɛnd"),
    ("weezer", "wˈiːzə"),
    ("wyclef", "wˈIklɛf"),
    ("yusuf", "jˈʊsʊf"),
    ("zedd", "zˈɛd"),
    ("zevon", "zˈiːvɒn"),
    ("zz", "zˌɛdzˈɛd"),
];

/// Names from Carnegie Mellon's dictionary that the voice's own lacks,
/// made by scripts/make-name-sounds.py.
fn name_sounds() -> &'static HashMap<String, String> {
    static NAMES: OnceLock<HashMap<String, String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut text = String::new();
        let packed: &[u8] = include_bytes!("../data/name-sounds.txt.gz");
        if flate2::read::GzDecoder::new(packed).read_to_string(&mut text).is_err() {
            return HashMap::new();
        }
        text.lines().filter_map(|l| l.split_once(' ')).map(|(w, p)| (w.to_string(), p.to_string())).collect()
    })
}

/// Says lines in British English, from the voice's own dictionary first.
pub struct Sayer {
    lexicon: HashMap<String, String>,
    names: Vec<(String, String)>,
}

impl Sayer {
    /// `kokoro` is the voice's folder; `names` are (name, sounds like).
    pub fn load(kokoro: &Path, names: &[(String, String)]) -> Sayer {
        // The dictionary puts a space between sounds; the voice reads one as
        // a gap between words.
        let lexicon = dv::load_lexicon(&kokoro.join("lexicon-gb-en.txt")).into_iter().map(|(w, p)| (w, p.replace(' ', ""))).collect();
        Sayer::new(lexicon, names)
    }

    pub fn new(lexicon: HashMap<String, String>, names: &[(String, String)]) -> Sayer {
        // Names go into the dictionary under a made-up word each, swapped
        // into the text before it's read.
        let mut s = Sayer { lexicon, names: Vec::new() };
        for (name, sounds) in names {
            let name = name.trim();
            if let (false, Ok(p)) = (name.is_empty(), dv::sounds_to_phonemes(sounds, &s.lexicon)) {
                let key = dv::name_key(name);
                s.lexicon.insert(key.clone(), p.replace(' ', ""));
                s.names.push((name.to_string(), key));
            }
        }
        // Longest first, so "Sigur Rós" wins over a shorter name inside it.
        s.names.sort_by_key(|(n, _)| std::cmp::Reverse(n.chars().count()));
        s
    }

    fn known(&self, w: &str) -> Option<String> {
        let own = |w: &str| {
            let list = || NAMES.iter().find(|(n, _)| *n == w).map(|(_, p)| p.to_string());
            list().or_else(|| self.lexicon.get(w).cloned()).or_else(|| name_sounds().get(w).cloned())
        };
        if let Some(p) = own(w) {
            return Some(p);
        }
        // "Metallica's", "Ramones'"
        if let Some(p) = w.strip_suffix("'s").and_then(own) {
            return Some(with_s(&p));
        }
        own(w.trim_matches('\''))
    }

    /// Two or three known words run together: "Soundgarden", "Radiohead".
    fn joined(&self, w: &str) -> Option<String> {
        let min = |k: usize| k >= 3 && w.len() - k >= 3;
        // The most even split reads best ("shine down", not "shined own").
        let mut cuts: Vec<usize> = (0..w.len()).filter(|&k| w.is_char_boundary(k) && min(k)).collect();
        cuts.sort_by_key(|&k| (w.len() as i64 - 2 * k as i64).abs());
        cuts.into_iter().find_map(|k| {
            // Only everyday words: a name made of bits of other names isn't one.
            let (a, b) = (self.lexicon.get(&w[..k])?, self.lexicon.get(&w[k..])?);
            Some(format!("{a}{}", b.replace('ˈ', "ˌ")))
        })
    }

    /// How one word is said. `shown` is as written, for its capitals.
    pub fn word(&self, shown: &str) -> String {
        let w = shown.to_lowercase();
        if let Some(p) = self.known(&w) {
            return p;
        }
        let letters: String = w.chars().filter(char::is_ascii_lowercase).collect();
        if letters.is_empty() {
            return String::new();
        }
        let vowels = letters.chars().filter(|c| "aeiouy".contains(*c)).count();
        let capitals = shown.chars().filter(char::is_ascii_alphabetic).all(|c| c.is_ascii_uppercase());
        // "KMFDM", "LCD", "XTC": letter by letter.
        if vowels == 0 || (capitals && letters.len() <= 3) {
            return self.spelled(&letters);
        }
        self.joined(&letters).unwrap_or_else(|| guess(&letters))
    }

    fn spelled(&self, letters: &str) -> String {
        let n = letters.len();
        letters
            .chars()
            .enumerate()
            .map(|(k, c)| {
                let p = self.lexicon.get(&c.to_string()).cloned().unwrap_or_default();
                // The last letter carries the weight: "k m f d EM".
                if k + 1 == n { p } else { p.replace('ˈ', "ˌ") }
            })
            .collect()
    }

    /// A line as the sounds of its sentences, ready for the voice.
    pub fn line(&self, text: &str) -> Vec<String> {
        let text = dv::swap_names(text, &self.names);
        let text = dv::speakable(&text, &|w| self.known(w).is_some());
        let text = dv::plain_ascii(&text);
        let mut out: Vec<String> = Vec::new();
        let mut now = String::new();
        let mut words = text.split_whitespace().peekable();
        while let Some(raw) = words.next() {
            // "year-old", "AC/DC" and "P!nk" are several words, or one.
            let end = raw.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '\'');
            let tail = &raw[end.len()..];
            let said: Vec<String> = end.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'').flat_map(numbers_apart).map(|w| self.word(&w)).filter(|p| !p.is_empty()).collect();
            if !said.is_empty() {
                if !now.is_empty() {
                    now.push(' ');
                }
                now.push_str(&said.join(" "));
            }
            let stop = tail.chars().find(|c| ".!?".contains(*c));
            let pause = tail.chars().find(|c| ",;:".contains(*c));
            if let (Some(c), false) = (stop.or(pause), now.is_empty()) {
                if !now.ends_with([',', ';', ':']) {
                    now.push(c);
                }
            }
            let long = now.chars().count() > MOST * 3 / 4 && pause.is_some();
            if stop.is_some() || long || now.chars().count() > MOST || words.peek().is_none() {
                let s = std::mem::take(&mut now);
                if s.chars().any(char::is_alphabetic) {
                    out.extend(short_enough(&s));
                }
            }
        }
        out
    }
}

/// Cut a sentence with one enormous word in it to what the voice takes.
fn short_enough(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    chars.chunks(MOST).map(|c| c.iter().collect()).collect()
}

/// "blink182" as "blink" and "one hundred and eighty-two".
fn numbers_apart(w: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for c in w.chars() {
        match parts.last_mut() {
            Some(p) if p.ends_with(|l: char| l.is_ascii_digit()) == c.is_ascii_digit() => p.push(c),
            _ => parts.push(c.to_string()),
        }
    }
    parts
        .into_iter()
        .flat_map(|p| match p.parse::<u64>() {
            Ok(n) => dv::number_words(n).split([' ', '-']).map(String::from).collect(),
            Err(_) => vec![p],
        })
        .collect()
}

/// A word's sounds with 's on the end.
fn with_s(p: &str) -> String {
    let end = match p.chars().last() {
        Some('s' | 'z' | 'ʃ' | 'ʒ' | 'ʧ' | 'ʤ') => "ɪz",
        Some('p' | 't' | 'k' | 'f' | 'θ') => "s",
        _ => "z",
    };
    format!("{p}{end}")
}

/// Spellings and their sounds, longest first. `^` is the start of the word
/// and `$` its end.
const RULES: &[(&str, &str)] = &[
    ("ough$", "Q"), ("tion", "ʃᵊn"), ("sion", "ʒᵊn"), ("eaux", "Q"), ("augh", "ɔː"), ("eigh", "A"),
    ("sch", "ʃ"), ("tch", "ʧ"), ("dge", "ʤ"), ("igh", "I"), ("eau", "Q"), ("^kn", "n"), ("^wr", "ɹ"), ("^ps", "s"), ("^x", "z"), ("ck", "k"),
    ("ch", "ʧ"), ("sh", "ʃ"), ("th", "θ"), ("ph", "f"), ("gh", "ɡ"), ("kh", "k"), ("zh", "ʒ"), ("rh", "ɹ"), ("wh", "w"), ("qu", "kw"), ("ng$", "ŋ"), ("nk", "ŋk"), ("dj", "ʤ"), ("tz", "ts"), ("cz", "ʧ"),
    ("air", "ɛː"), ("eer", "ɪə"), ("ear", "ɪə"), ("oor", "ɔː"), ("our", "ɔː"),
    ("ee", "iː"), ("ea", "iː"), ("oo", "uː"), ("ou", "uː"), ("ow", "Q"), ("oa", "Q"), ("oi", "Y"), ("oy", "Y"), ("ai", "A"), ("ay", "A"), ("ei", "I"), ("ey$", "i"), ("ey", "A"), ("au", "ɔː"), ("aw", "ɔː"), ("ew", "uː"), ("ie$", "i"), ("ie", "iː"), ("ii$", "i"), ("ue$", "uː"), ("aa", "ɑː"), ("ae", "A"), ("oe", "Q"), ("uu", "uː"), ("eu", "Y"), ("ui", "uː"),
    ("ar+", "ɑː"), ("or+", "ɔː"), ("er+", "ɜː"), ("ir+", "ɜː"), ("ur+", "ɜː"), ("yr+", "ɜː"),
    ("er$", "ə"), ("or$", "ə"), ("ar$", "ɑː"), ("a$", "ə"), ("o$", "Q"), ("i$", "i"), ("y$", "i"), ("u$", "uː"), ("^y", "j"), ("ce", "sɛ"), ("ci", "sɪ"), ("cy", "sI"), ("ge$", "ʤ"),
    ("a", "a"), ("b", "b"), ("c", "k"), ("d", "d"), ("e", "ɛ"), ("f", "f"), ("g", "ɡ"), ("h", "h"), ("i", "ɪ"), ("j", "ʤ"), ("k", "k"), ("l", "l"), ("m", "m"), ("n", "n"), ("o", "ɒ"), ("p", "p"), ("q", "k"), ("r", "ɹ"),
    ("s", "s"), ("t", "t"), ("u", "ʌ"), ("v", "v"), ("w", "w"), ("x", "ks"), ("y", "ɪ"), ("z", "z"),
];

const VOWEL_SOUNDS: &str = "AIQWYaɑɒɔəɛɜɪiʊuʌᵊ";

/// A word no list has, from its spelling.
fn guess(w: &str) -> String {
    let c: Vec<char> = w.chars().collect();
    let is_vowel = |k: usize| c.get(k).is_some_and(|c| "aeiou".contains(*c));
    // A silent e at the end lengthens the vowel before it: "blaze".
    let silent_e = c.len() > 3 && c[c.len() - 1] == 'e' && !is_vowel(c.len() - 2) && is_vowel(c.len() - 3) && !is_vowel(c.len() - 4);
    let mut out: Vec<String> = Vec::new();
    let mut k = 0;
    let end = if silent_e { c.len() - 1 } else { c.len() };
    while k < end {
        if silent_e && k == end - 2 {
            out.push(match c[k] { 'a' => "A", 'e' => "iː", 'i' => "I", 'o' => "Q", _ => "uː" }.into());
            k += 1;
            continue;
        }
        // A doubled consonant is said once.
        if k > 0 && c[k] == c[k - 1] && !is_vowel(k) {
            k += 1;
            continue;
        }
        let hit = RULES.iter().find(|(spelt, _)| {
            let start = spelt.starts_with('^');
            let last = spelt.ends_with('$');
            let before = spelt.ends_with('+'); // followed by a consonant
            let s: Vec<char> = spelt.chars().filter(|c| !"^$+".contains(*c)).collect();
            let stop = k + s.len();
            stop <= end && c[k..stop] == s[..] && (!start || k == 0) && (!last || stop == end) && (!before || (stop < end && !is_vowel(stop) && c[stop] != 'r' && c[stop] != 'y'))
        });
        match hit {
            Some((spelt, sound)) => {
                out.push(sound.to_string());
                k += spelt.chars().filter(|c| !"^$+".contains(*c)).count();
            }
            None => k += 1,
        }
    }
    // The weight goes on the first vowel, or the last but one in a longer
    // word that ends in a vowel ("Morissetta").
    let vowels: Vec<usize> = (0..out.len()).filter(|&i| out[i].starts_with(|c| VOWEL_SOUNDS.contains(c)) || out[i].ends_with(|c| VOWEL_SOUNDS.contains(c))).collect();
    let open = "aiou".contains(c[c.len() - 1]);
    let at = if open && vowels.len() >= 3 { vowels.get(vowels.len() - 2) } else { vowels.first() };
    if let Some(&i) = at {
        let v = out[i].find(|c| VOWEL_SOUNDS.contains(c)).unwrap_or(0);
        out[i].insert(v, 'ˈ');
    }
    out.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sayer(names: &[(&str, &str)]) -> Sayer {
        let lexicon = [
            ("right", "ɹˈIt"), ("then", "ðɛn"), ("here", "hˈɪə"), ("is", "ɪz"), ("from", "fɹɒm"), ("and", "and"), ("radio", "ɹˈAdiQ"), ("head", "hˈɛd"), ("sound", "sˈWnd"), ("garden", "ɡˈɑːdᵊn"), ("beau", "bˈQ"), ("e", "ˈiː"),
            ("k", "kˈA"), ("m", "ˈɛm"), ("f", "ˈɛf"), ("d", "dˈiː"), ("old", "ˈQld"), ("year", "jˈɪə"), ("two", "tˈuː"),
        ];
        let names: Vec<(String, String)> = names.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        Sayer::new(lexicon.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), &names)
    }

    #[test]
    fn every_word_is_said() {
        let s = sayer(&[]);
        assert_eq!(s.word("Radiohead"), "ɹˈAdiQhˌɛd");
        assert_eq!(s.word("Soundgarden"), "sˈWndɡˌɑːdᵊn");
        assert_eq!(s.word("Metallica"), "mətˈalɪkə");
        assert_eq!(s.word("Metallica's"), "mətˈalɪkəz");
        assert_eq!(s.word("Elvis"), "ˈɛlvɪs");
        assert_eq!(s.word("KMFDM"), "kˌAˌɛmˌɛfdˌiːˈɛm");
        assert_eq!(s.word("Weezer"), "wˈiːzə");
        for w in ["Hocico", "Haujobb", "Wumpscut", "Xymox", "Kaytranada", "Blaqk", "Zzyzx", "Eau", "a'"] {
            assert!(!s.word(w).is_empty(), "{w}");
        }
    }

    #[test]
    fn lines_become_sentences() {
        let s = sayer(&[("Bowie", "BEAU e")]);
        let l = s.line("Right then, here's Radiohead. And from 2 year-old Bowie!");
        assert_eq!(l, ["ɹˈIt ðɛn, hˈɪəz ɹˈAdiQhˌɛd.", "and fɹɒm tˈuː jˈɪə ˈQld bˈQˌiː!"]);
        assert!(s.line("  ... ").is_empty());
        // Very long lines are cut to what the voice takes, and nothing's lost.
        let long = s.line(&"sound garden ".repeat(200));
        assert!(long.len() > 3 && long.iter().all(|p| p.chars().count() <= MOST + 20));
        assert_eq!(long.iter().map(|p| p.matches('W').count()).sum::<usize>(), 200);
    }

    #[test]
    fn only_letters_the_voice_has() {
        // From Kokoro's tokens.txt: an unknown one would be skipped.
        let ok = |p: &str| p.chars().all(|c| " .,!?;:AIOQSTWYabcdefhijklmnopqrstuvwxyzæçðøŋœɐɑɒɔəɚɛɜɡɪɹɾʃʊʌʒʔʤʧˈˌːθᵊᵻ".contains(c));
        for (w, p) in NAMES.iter().map(|(w, p)| (w.to_string(), p.to_string())).chain(name_sounds().iter().map(|(w, p)| (w.clone(), p.clone()))) {
            assert!(ok(&p), "{w}: {p}");
        }
        assert!(name_sounds().len() > 60_000);
        for (_, p) in RULES {
            assert!(ok(p), "{p}");
        }
    }
}

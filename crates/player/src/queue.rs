//! The play queue.
//!
//! Shuffle is a fixed random order (a "lap"): every song plays once before
//! any repeats, songs added while shuffling go somewhere in the unplayed part
//! (never before the current song), and a new lap never starts with the song
//! that just ended.
//!
//! Album filler (intros, outros, skits, silence) is marked when it is
//! queued, and a shuffled order leaves it out, unless it's the song that was
//! picked to start or everything left is filler. Turning shuffle off brings
//! it back in its place. Songs can also carry a lower shuffle weight (songs
//! rated 1 or 2 stars): they still play, but a shuffled order tends to put
//! them late, so in a long queue they come up less often.

use crate::blend::Sort;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    /// Stable for the life of the entry, so the UI can follow it as the
    /// queue changes.
    pub id: u64,
    pub path: PathBuf,
    /// Where to start when this entry next begins (a podcast's saved spot,
    /// or a song that a "play now" interrupted). Used once, then 0.
    #[serde(skip)]
    pub start_ms: u64,
    /// How shuffle treats it.
    #[serde(skip)]
    pub mark: Mark,
}

/// How shuffle treats a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// Intro, outro, skit or silence: shuffle leaves it out.
    pub filler: bool,
    /// Shuffle weight in percent: 100 is a normal song, lower comes up less
    /// often (later in a shuffled order).
    pub weight: u8,
    /// Song, DJ line or podcast: how it runs into its neighbours.
    pub sort: Sort,
}

impl Default for Mark {
    fn default() -> Self {
        Self { filler: false, weight: 100, sort: Sort::Song }
    }
}

impl Mark {
    pub const FILLER: Mark = Mark { filler: true, weight: 100, sort: Sort::Song };
}

/// Something to add to the queue: a file, where to start it, and how
/// shuffle treats it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub start_ms: u64,
    pub mark: Mark,
}

impl Entry {
    /// A song (or podcast) that starts `start_ms` in.
    pub fn at(path: PathBuf, start_ms: u64) -> Self {
        Self { path, start_ms, mark: Mark::default() }
    }
}

impl From<PathBuf> for Entry {
    fn from(path: PathBuf) -> Self {
        Self { path, start_ms: 0, mark: Mark::default() }
    }
}

/// A random order of `0..weights.len()` where a lower weight tends to come
/// later (weighted sampling without replacement: each index gets the key
/// `u^(100/weight)` and the highest keys go first). All 100s is a plain
/// shuffle.
pub fn weighted_order<R: Rng + ?Sized>(weights: &[u8], rng: &mut R) -> Vec<usize> {
    let mut keyed: Vec<(f64, usize)> = weights
        .iter()
        .enumerate()
        .map(|(i, &w)| {
            let u: f64 = rng.gen_range(f64::MIN_POSITIVE..1.0);
            (u.powf(100.0 / f64::from(w.max(1))), i)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
    keyed.into_iter().map(|(_, i)| i).collect()
}

/// The queue as saved between runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Saved {
    /// Files in list order (the order shown with shuffle off).
    pub paths: Vec<PathBuf>,
    /// Play order as indexes into `paths`.
    pub order: Vec<usize>,
    /// Position in `order` of the current song.
    pub pos: Option<usize>,
    /// Where in the current song to pick up.
    #[serde(default)]
    pub position_ms: u64,
    #[serde(default)]
    pub shuffle: bool,
}

pub struct Queue {
    items: Vec<Item>,
    /// Play order as indexes into `items`.
    order: Vec<usize>,
    /// Position in `order` of the current song.
    pos: Option<usize>,
    shuffle: bool,
    repeat: Repeat,
    rng: StdRng,
    next_id: u64,
}

impl Default for Queue {
    fn default() -> Self {
        Self::with_rng(StdRng::from_entropy())
    }
}

impl Queue {
    pub fn with_rng(rng: StdRng) -> Self {
        Self { items: Vec::new(), order: Vec::new(), pos: None, shuffle: false, repeat: Repeat::Off, rng, next_id: 1 }
    }

    fn make_items<E: Into<Entry>>(&mut self, entries: Vec<E>) -> Vec<Item> {
        entries
            .into_iter()
            .map(|e| {
                let e: Entry = e.into();
                let id = self.next_id;
                self.next_id += 1;
                Item { id, path: e.path, start_ms: e.start_ms, mark: e.mark }
            })
            .collect()
    }

    /// Where the current entry should start, once: later plays of it
    /// (repeat, Prev) start from the top.
    pub fn take_start(&mut self, id: u64) -> u64 {
        self.items.iter_mut().find(|i| i.id == id).map_or(0, |i| std::mem::take(&mut i.start_ms))
    }

    /// Set where the entry `id` starts the next time it plays.
    pub fn set_start(&mut self, id: u64, ms: u64) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.start_ms = ms;
        }
    }

    /// Update queued file paths after library files were moved or renamed.
    /// Returns true if any queued entry changed.
    pub fn rename_paths(&mut self, map: &std::collections::HashMap<PathBuf, PathBuf>) -> bool {
        let mut changed = false;
        for i in &mut self.items {
            if let Some(to) = map.get(&i.path) {
                if &i.path != to {
                    i.path = to.clone();
                    changed = true;
                }
            }
        }
        changed
    }

    /// The queue to save, with `position_ms` into the current song.
    pub fn save(&self, position_ms: u64) -> Saved {
        Saved {
            paths: self.items.iter().map(|i| i.path.clone()).collect(),
            order: self.order.clone(),
            pos: self.pos,
            position_ms,
            shuffle: self.shuffle,
        }
    }

    /// Bring back a saved queue (nothing plays), with each song's `marks`
    /// (in `saved.paths` order; missing ones are normal songs). A saved queue
    /// that doesn't add up is ignored. (A shuffled order can leave out
    /// filler, so it may be shorter than the list.)
    pub fn restore(&mut self, saved: Saved, marks: &[Mark]) -> bool {
        let n = saved.paths.len();
        let mut seen = vec![false; n];
        let valid = saved.order.len() <= n
            && (saved.shuffle || saved.order.len() == n)
            && saved.order.iter().all(|&i| i < n && !std::mem::replace(&mut seen[i], true))
            && saved.pos.is_none_or(|p| p < saved.order.len());
        if !valid {
            return false;
        }
        let entries: Vec<Entry> = saved
            .paths
            .into_iter()
            .enumerate()
            .map(|(i, path)| Entry { path, start_ms: 0, mark: marks.get(i).copied().unwrap_or_default() })
            .collect();
        self.items = self.make_items(entries);
        self.order = saved.order;
        self.pos = saved.pos;
        self.shuffle = saved.shuffle;
        if !self.shuffle {
            // List order and play order are the same with shuffle off.
            let cur = self.pos.map(|p| self.order[p]);
            self.order = (0..n).collect();
            self.pos = cur;
        }
        if let Some(i) = self.pos.map(|p| self.order[p]) {
            self.items[i].start_ms = saved.position_ms;
        }
        true
    }

    /// Every entry's file, in list order.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|i| i.path.clone()).collect()
    }

    /// Give the entries new shuffle marks (in list order, as [`Self::paths`]),
    /// e.g. once the library and ratings have loaded after a restore, or a
    /// rating changed. The current lap keeps its order; the next shuffle
    /// uses the new marks.
    pub fn set_marks(&mut self, marks: &[Mark]) {
        if marks.len() == self.items.len() {
            for (i, m) in self.items.iter_mut().zip(marks) {
                i.mark = *m;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn set_repeat(&mut self, r: Repeat) {
        self.repeat = r;
    }

    pub fn current(&self) -> Option<&Item> {
        self.pos.map(|p| &self.items[self.order[p]])
    }

    /// Items in play order, and where the current one is.
    pub fn in_order(&self) -> (Vec<&Item>, Option<usize>) {
        (self.order.iter().map(|&i| &self.items[i]).collect(), self.pos)
    }

    pub fn position_of(&self, id: u64) -> Option<usize> {
        self.order.iter().position(|&i| self.items[i].id == id)
    }

    /// Replace the queue and start at `start` (an index into `paths`).
    pub fn replace<E: Into<Entry>>(&mut self, paths: Vec<E>, start: usize) {
        self.items = self.make_items(paths);
        if self.items.is_empty() {
            self.order.clear();
            self.pos = None;
            return;
        }
        let start = start.min(self.items.len() - 1);
        self.order = (0..self.items.len()).collect();
        if self.shuffle {
            self.shuffle_from(start);
        } else {
            self.pos = Some(start);
        }
    }

    /// Indexes into `items` for a shuffled order, leaving out filler when
    /// anything else is there to play.
    fn shuffle_pool(&self, skip: Option<usize>) -> Vec<usize> {
        let all = (0..self.items.len()).filter(|&i| Some(i) != skip);
        let music: Vec<usize> = all.clone().filter(|&i| !self.items[i].mark.filler).collect();
        if music.is_empty() {
            all.collect()
        } else {
            music
        }
    }

    /// Put `idx` (indexes into `items`) in a random order where songs with a
    /// lower weight tend to come later.
    fn weighted_shuffle(&mut self, idx: &mut Vec<usize>) {
        if idx.iter().all(|&i| self.items[i].mark.weight >= 100) {
            idx.shuffle(&mut self.rng);
            return;
        }
        let weights: Vec<u8> = idx.iter().map(|&i| self.items[i].mark.weight).collect();
        let order = weighted_order(&weights, &mut self.rng);
        *idx = order.into_iter().map(|k| idx[k]).collect();
    }

    /// New random order with `first` at the front.
    fn shuffle_from(&mut self, first: usize) {
        let mut rest = self.shuffle_pool(Some(first));
        self.weighted_shuffle(&mut rest);
        self.order = std::iter::once(first).chain(rest).collect();
        self.pos = Some(0);
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        let cur = self.pos.map(|p| self.order[p]);
        if self.items.is_empty() {
            return;
        }
        if on {
            match cur {
                Some(c) => self.shuffle_from(c),
                None => {
                    let mut order = self.shuffle_pool(None);
                    self.weighted_shuffle(&mut order);
                    self.order = order;
                }
            }
        } else {
            self.order = (0..self.items.len()).collect();
            self.pos = cur;
        }
    }

    /// Add to the end (or, shuffling, somewhere among the songs still to play).
    pub fn append<E: Into<Entry>>(&mut self, paths: Vec<E>) {
        let new = self.make_items(paths);
        for item in new {
            let idx = self.items.len();
            self.items.push(item);
            if self.shuffle {
                let lo = self.pos.map_or(0, |p| p + 1);
                let at = self.rng.gen_range(lo..=self.order.len());
                self.order.insert(at, idx);
            } else {
                self.order.push(idx);
            }
        }
    }

    /// Add at the very end of the play order, even while shuffling (what you
    /// asked to hear after everything else).
    pub fn append_last<E: Into<Entry>>(&mut self, paths: Vec<E>) {
        let new = self.make_items(paths);
        for item in new {
            self.order.push(self.items.len());
            self.items.push(item);
        }
        self.point_at_first();
    }

    /// Songs added while nothing was queued: Play starts at the first one.
    fn point_at_first(&mut self) {
        if self.pos.is_none() && !self.items.is_empty() {
            self.pos = Some(0);
        }
    }

    /// Insert right after the current song.
    pub fn play_next<E: Into<Entry>>(&mut self, paths: Vec<E>) {
        let at_order = self.pos.map_or(0, |p| p + 1);
        // Keep `items` in display order too when not shuffling.
        let at_items = self.pos.map_or(0, |p| self.order[p] + 1);
        self.insert(paths, at_order, at_items);
        self.point_at_first();
    }

    /// Insert before the current song and make the first one current: the
    /// interrupted song comes back after them (from `resume_ms`).
    pub fn play_now<E: Into<Entry>>(&mut self, paths: Vec<E>, resume_ms: u64) {
        if paths.is_empty() {
            return;
        }
        let at_order = self.pos.unwrap_or(0);
        let at_items = self.pos.map_or(0, |p| self.order[p]);
        if let Some(cur) = self.current().map(|i| i.id) {
            if resume_ms > 0 {
                self.set_start(cur, resume_ms);
            }
        }
        self.insert(paths, at_order, at_items);
        self.pos = Some(at_order);
    }

    fn insert<E: Into<Entry>>(&mut self, paths: Vec<E>, at_order: usize, at_items: usize) {
        let new = self.make_items(paths);
        let n = new.len();
        for (k, item) in new.into_iter().enumerate() {
            self.items.insert(at_items + k, item);
        }
        for i in self.order.iter_mut() {
            if *i >= at_items {
                *i += n;
            }
        }
        for k in 0..n {
            self.order.insert(at_order + k, at_items + k);
        }
        if let Some(p) = self.pos {
            if at_order <= p {
                self.pos = Some(p + n);
            }
        }
    }

    /// Move the entry at play position `from` so it ends up at `to`. The
    /// current song stays current, wherever it moves to.
    pub fn move_entry(&mut self, from: usize, to: usize) {
        let n = self.order.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let cur = self.current().map(|i| i.id);
        if self.shuffle {
            let idx = self.order.remove(from);
            self.order.insert(to, idx);
        } else {
            // Shuffle off: list order is play order.
            let item = self.items.remove(from);
            self.items.insert(to, item);
        }
        self.pos = cur.and_then(|id| self.position_of(id));
    }

    /// Remove the entry at `order_pos`. Removing the current song makes the
    /// song after it current.
    pub fn remove(&mut self, order_pos: usize) {
        if order_pos >= self.order.len() {
            return;
        }
        let idx = self.order.remove(order_pos);
        self.items.remove(idx);
        for i in self.order.iter_mut() {
            if *i > idx {
                *i -= 1;
            }
        }
        if let Some(p) = self.pos {
            if self.order.is_empty() {
                self.pos = None;
            } else if order_pos < p {
                self.pos = Some(p - 1);
            } else if order_pos == p && p >= self.order.len() {
                self.pos = None;
            }
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.pos = None;
    }

    pub fn jump(&mut self, order_pos: usize) -> Option<&Item> {
        if order_pos < self.order.len() {
            self.pos = Some(order_pos);
        }
        self.current()
    }

    /// Move to the next song. `manual` is a press of Next: it skips past a
    /// song on repeat-one. Returns `None` at the end of the queue.
    pub fn advance(&mut self, manual: bool) -> Option<&Item> {
        let p = self.pos?;
        if self.repeat == Repeat::One && !manual {
            return self.current();
        }
        if p + 1 < self.order.len() {
            self.pos = Some(p + 1);
        } else if self.repeat != Repeat::Off || (manual && self.repeat == Repeat::One) {
            if self.shuffle && self.order.len() > 1 {
                // New lap (without any filler that was picked or added by
                // hand last time); don't start with the song that just played.
                let last = self.order[p];
                let mut order: Vec<usize> = self.order.iter().copied().filter(|&i| !self.items[i].mark.filler).collect();
                if order.len() <= 1 {
                    order = self.order.clone();
                }
                self.weighted_shuffle(&mut order);
                self.order = order;
                if self.order[0] == last && self.order.len() > 1 {
                    let j = self.rng.gen_range(1..self.order.len());
                    self.order.swap(0, j);
                }
            }
            self.pos = Some(0);
        } else {
            return None;
        }
        self.current()
    }

    /// Previous song (stays on the first one).
    pub fn retreat(&mut self) -> Option<&Item> {
        let p = self.pos?;
        if p > 0 {
            self.pos = Some(p - 1);
        } else if self.repeat == Repeat::All {
            self.pos = Some(self.order.len() - 1);
        }
        self.current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn paths(n: usize) -> Vec<PathBuf> {
        (0..n).map(|i| PathBuf::from(format!("{i}.flac"))).collect()
    }

    fn q(seed: u64) -> Queue {
        Queue::with_rng(StdRng::seed_from_u64(seed))
    }

    fn name(i: Option<&Item>) -> String {
        i.unwrap().path.display().to_string()
    }

    #[test]
    fn plays_in_order_and_stops_at_the_end() {
        let mut q = q(1);
        q.replace(paths(3), 1);
        assert_eq!(name(q.current()), "1.flac");
        assert_eq!(name(q.advance(false)), "2.flac");
        assert!(q.advance(false).is_none());
        q.set_repeat(Repeat::All);
        assert_eq!(name(q.advance(false)), "0.flac");
        assert_eq!(name(q.retreat()), "2.flac");
    }

    #[test]
    fn repeat_one_holds_until_next_is_pressed() {
        let mut q = q(1);
        q.replace(paths(3), 0);
        q.set_repeat(Repeat::One);
        assert_eq!(name(q.advance(false)), "0.flac");
        assert_eq!(name(q.advance(true)), "1.flac");
    }

    #[test]
    fn shuffle_plays_everything_once_per_lap_starting_with_the_chosen_song() {
        let mut q = q(7);
        q.set_shuffle(true);
        q.replace(paths(500), 42);
        q.set_repeat(Repeat::All);
        assert_eq!(name(q.current()), "42.flac");
        for _lap in 0..3 {
            let mut seen = HashSet::new();
            seen.insert(name(q.current()));
            for _ in 0..499 {
                assert!(seen.insert(name(q.advance(false))), "repeated within a lap");
            }
            let last = name(q.current());
            assert_ne!(name(q.advance(false)), last, "new lap began with the last song");
        }
    }

    #[test]
    fn songs_added_while_shuffling_never_land_before_the_current_one() {
        let mut q = q(3);
        q.set_shuffle(true);
        q.replace(paths(50), 0);
        for _ in 0..20 {
            q.advance(false);
        }
        let (before, pos) = q.in_order();
        let played: Vec<String> = before[..=pos.unwrap()].iter().map(|i| i.path.display().to_string()).collect();
        q.append((100..150).map(|i| PathBuf::from(format!("{i}.flac"))).collect());
        let (after, pos2) = q.in_order();
        assert_eq!(pos, pos2);
        let still: Vec<String> = after[..=pos2.unwrap()].iter().map(|i| i.path.display().to_string()).collect();
        assert_eq!(played, still);
        assert_eq!(after.len(), 100);
    }

    #[test]
    fn play_next_and_remove_keep_the_current_song() {
        let mut q = q(1);
        q.replace(paths(4), 1);
        q.play_next(vec![PathBuf::from("x.flac"), PathBuf::from("y.flac")]);
        let (o, p) = q.in_order();
        let names: Vec<_> = o.iter().map(|i| i.path.display().to_string()).collect();
        assert_eq!(names, ["0.flac", "1.flac", "x.flac", "y.flac", "2.flac", "3.flac"]);
        assert_eq!(p, Some(1));
        q.remove(0);
        assert_eq!(name(q.current()), "1.flac");
        q.remove(0); // the current song: the next one becomes current
        assert_eq!(name(q.current()), "x.flac");
    }

    #[test]
    fn songs_added_to_an_empty_queue_can_be_played() {
        let mut q = q(1);
        q.append_last(vec![PathBuf::from("a.flac")]);
        q.append_last(vec![PathBuf::from("b.flac")]);
        assert_eq!(name(q.current()), "a.flac");
        q.play_next(vec![PathBuf::from("x.flac")]);
        assert_eq!(names(&q), ["a.flac", "x.flac", "b.flac"]);
        q.replace(Vec::<PathBuf>::new(), 0);
        q.play_next(vec![PathBuf::from("y.flac"), PathBuf::from("z.flac")]);
        assert_eq!(name(q.current()), "y.flac");
    }

    fn names(q: &Queue) -> Vec<String> {
        q.in_order().0.iter().map(|i| i.path.display().to_string()).collect()
    }

    #[test]
    fn play_now_comes_back_to_the_interrupted_song_where_it_stopped() {
        let mut q = q(1);
        q.replace(paths(3), 1);
        q.play_now(vec![Entry { path: "npr.mp3".into(), start_ms: 0, mark: Mark::default() }, Entry { path: "bbc.mp3".into(), start_ms: 60_000, mark: Mark::default() }], 95_000);
        assert_eq!(names(&q), ["0.flac", "npr.mp3", "bbc.mp3", "1.flac", "2.flac"]);
        let npr = q.current().unwrap().id;
        assert_eq!(q.take_start(npr), 0);
        let bbc = q.advance(false).unwrap().id;
        assert_eq!(q.take_start(bbc), 60_000);
        let song = q.advance(false).unwrap().id;
        assert_eq!(name(q.current()), "1.flac");
        assert_eq!(q.take_start(song), 95_000);
        assert_eq!(q.take_start(song), 0, "only the first start resumes");
    }

    #[test]
    fn play_now_on_an_empty_queue_just_plays() {
        let mut q = q(1);
        q.play_now(vec![PathBuf::from("npr.mp3")], 0);
        assert_eq!(name(q.current()), "npr.mp3");
    }

    #[test]
    fn moving_keeps_the_current_song_playing() {
        let mut q = q(1);
        q.replace(paths(5), 2);
        q.move_entry(4, 0);
        assert_eq!(names(&q), ["4.flac", "0.flac", "1.flac", "2.flac", "3.flac"]);
        assert_eq!(name(q.current()), "2.flac");
        q.move_entry(3, 4); // the current song itself
        assert_eq!(names(&q), ["4.flac", "0.flac", "1.flac", "3.flac", "2.flac"]);
        assert_eq!(name(q.current()), "2.flac");
        assert!(q.advance(false).is_none());
        // Shuffle off and on again keeps the moved order as the list order.
        q.set_shuffle(true);
        q.set_shuffle(false);
        assert_eq!(names(&q), ["4.flac", "0.flac", "1.flac", "3.flac", "2.flac"]);
    }

    #[test]
    fn moving_while_shuffled_changes_what_plays_next() {
        let mut q = q(5);
        q.set_shuffle(true);
        q.replace(paths(10), 0);
        let last = names(&q)[9].clone();
        q.move_entry(9, 1);
        assert_eq!(name(q.advance(false)), last);
        assert_eq!(q.len(), 10);
    }

    #[test]
    fn save_and_restore_keep_order_place_and_position() {
        let mut a = q(4);
        a.set_shuffle(true);
        a.replace(paths(8), 3);
        a.advance(false);
        let saved = a.save(42_000);
        let mut b = q(9);
        assert!(b.restore(saved.clone(), &[]));
        assert_eq!(names(&a), names(&b));
        assert!(b.shuffle());
        assert_eq!(name(a.current()), name(b.current()));
        let id = b.current().unwrap().id;
        assert_eq!(b.take_start(id), 42_000);
        // Nonsense is refused.
        let mut bad = saved;
        bad.order[0] = bad.order[1];
        assert!(!q(1).restore(bad, &[]));
    }

    #[test]
    fn marks_can_come_later() {
        let mut q = Queue::with_rng(StdRng::seed_from_u64(7));
        q.replace(marked(4, &[]), 0);
        assert_eq!(q.paths().len(), 4);
        q.set_marks(&[Mark::FILLER, Mark::default(), Mark::FILLER, Mark::default()]);
        assert_eq!(q.in_order().0.iter().filter(|i| i.mark.filler).count(), 2);
        // A list of the wrong length is ignored.
        q.set_marks(&[Mark::default()]);
        assert_eq!(q.in_order().0.iter().filter(|i| i.mark.filler).count(), 2);
    }

    fn marked(n: usize, filler: &[usize]) -> Vec<Entry> {
        paths(n)
            .into_iter()
            .enumerate()
            .map(|(i, path)| Entry { path, start_ms: 0, mark: if filler.contains(&i) { Mark::FILLER } else { Mark::default() } })
            .collect()
    }

    #[test]
    fn shuffle_leaves_out_filler() {
        let mut q = q(5);
        q.set_shuffle(true);
        q.set_repeat(Repeat::All);
        q.replace(marked(10, &[0, 4, 9]), 2);
        let (o, _) = q.in_order();
        let names: HashSet<String> = o.iter().map(|i| i.path.display().to_string()).collect();
        assert_eq!(o.len(), 7);
        assert!(!names.contains("0.flac") && !names.contains("4.flac") && !names.contains("9.flac"));
        assert_eq!(name(q.current()), "2.flac");
        // Next lap: still none.
        for _ in 0..20 {
            assert!(!["0.flac", "4.flac", "9.flac"].contains(&name(q.advance(false)).as_str()));
        }
        // A shuffled queue with filler left out still saves and comes back.
        let saved = q.save(0);
        let mut back = self::q(2);
        assert!(back.restore(saved, &[]));
        assert_eq!(back.in_order().0.len(), 7);
        // Shuffle off: back in album order, filler included.
        q.set_shuffle(false);
        assert_eq!(q.in_order().0.len(), 10);
    }

    #[test]
    fn picked_filler_plays_first_and_all_filler_still_plays() {
        let mut q = q(5);
        q.set_shuffle(true);
        q.replace(marked(5, &[3]), 3);
        assert_eq!(name(q.current()), "3.flac");
        assert_eq!(q.in_order().0.len(), 5);
        q.replace(marked(3, &[0, 1, 2]), 0);
        assert_eq!(q.in_order().0.len(), 3);
        // Turning shuffle on mid-album also drops it.
        let mut q2 = self::q(6);
        q2.replace(marked(6, &[1, 5]), 0);
        q2.set_shuffle(true);
        assert_eq!(q2.in_order().0.len(), 4);
        assert_eq!(name(q2.current()), "0.flac");
    }

    #[test]
    fn low_rated_songs_come_up_later_in_a_shuffle() {
        // Songs 0..10 rated 1 star (weight 25), 10..100 normal. Over many
        // shuffles the low ones sit far later on average, yet all still play.
        let entries = |n: usize| -> Vec<Entry> {
            paths(n)
                .into_iter()
                .enumerate()
                .map(|(i, path)| Entry { path, start_ms: 0, mark: Mark { weight: if i < 10 { 25 } else { 100 }, ..Mark::default() } })
                .collect()
        };
        let (mut low, mut normal) = (0usize, 0usize);
        let mut q = q(11);
        q.set_shuffle(true);
        for _ in 0..200 {
            q.replace(entries(100), 50);
            let (o, _) = q.in_order();
            assert_eq!(o.len(), 100);
            for (pos, it) in o.iter().enumerate() {
                let i: usize = it.path.display().to_string().trim_end_matches(".flac").parse().unwrap();
                if i < 10 {
                    low += pos;
                } else if i != 50 {
                    normal += pos;
                }
            }
        }
        let (low, normal) = (low as f64 / 2000.0, normal as f64 / (89.0 * 200.0));
        assert!(low > normal + 20.0, "low-rated average spot {low}, others {normal}");
        // In the first fifth of a shuffle, low-rated songs are rare.
        let mut early = 0;
        for _ in 0..200 {
            q.replace(entries(100), 50);
            early += q.in_order().0[..20].iter().filter(|it| it.mark.weight < 100).count();
        }
        assert!(early < 200, "{early} low-rated songs in the first 20 of 200 shuffles");
    }

    #[test]
    fn weighted_order_is_a_permutation() {
        let mut rng = StdRng::seed_from_u64(3);
        let mut o = weighted_order(&[100, 50, 25, 100, 1, 0], &mut rng);
        o.sort();
        assert_eq!(o, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn toggling_shuffle_keeps_the_current_song() {
        let mut q = q(9);
        q.replace(paths(20), 5);
        q.set_shuffle(true);
        assert_eq!(name(q.current()), "5.flac");
        q.advance(false);
        let cur = name(q.current());
        q.set_shuffle(false);
        assert_eq!(name(q.current()), cur);
        assert_eq!(name(q.advance(false)), format!("{}.flac", cur.trim_end_matches(".flac").parse::<usize>().unwrap() + 1));
    }
}

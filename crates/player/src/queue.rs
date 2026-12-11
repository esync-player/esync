//! The play queue.
//!
//! Shuffle is a fixed random order (a "lap"): every song plays once before
//! any repeats, songs added while shuffling go somewhere in the unplayed part
//! (never before the current song), and a new lap never starts with the song
//! that just ended.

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

    fn make_items(&mut self, paths: Vec<PathBuf>) -> Vec<Item> {
        paths
            .into_iter()
            .map(|path| {
                let id = self.next_id;
                self.next_id += 1;
                Item { id, path }
            })
            .collect()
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
    pub fn replace(&mut self, paths: Vec<PathBuf>, start: usize) {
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

    /// New random order with `first` at the front.
    fn shuffle_from(&mut self, first: usize) {
        let mut rest: Vec<usize> = (0..self.items.len()).filter(|&i| i != first).collect();
        rest.shuffle(&mut self.rng);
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
                    self.order.shuffle(&mut self.rng);
                }
            }
        } else {
            self.order = (0..self.items.len()).collect();
            self.pos = cur;
        }
    }

    /// Add to the end (or, shuffling, somewhere among the songs still to play).
    pub fn append(&mut self, paths: Vec<PathBuf>) {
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

    /// Insert right after the current song.
    pub fn play_next(&mut self, paths: Vec<PathBuf>) {
        let new = self.make_items(paths);
        let at_order = self.pos.map_or(0, |p| p + 1);
        // Keep `items` in display order too when not shuffling.
        let at_items = self.pos.map_or(0, |p| self.order[p] + 1);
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
                // New lap; don't start with the song that just played.
                let last = self.order[p];
                self.order.shuffle(&mut self.rng);
                if self.order[0] == last {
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
        q.play_next(vec!["x.flac".into(), "y.flac".into()]);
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

//! The buffer between the decoder thread and the output thread.

use crate::Format;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// How much decoded audio to keep ahead of the device (plus any extra
/// look-ahead the visualizer asks for, see [`Pipe::set_lookahead_ms`]).
pub const CAPACITY_MS: f64 = 1500.0;

#[derive(Debug, Clone)]
pub struct Chunk {
    /// Flush generation: chunks from before a seek/skip are dropped.
    pub gen: u64,
    /// Which track (engine sequence number) this belongs to.
    pub seq: u64,
    /// Frame position of the first sample within its track.
    pub start: u64,
    pub fmt: Format,
    /// ReplayGain for the track (linear).
    pub gain: f32,
    /// Running frame index within the generation, set by [`Pipe::push`].
    /// The visualizer's audio is indexed by it.
    pub pidx: u64,
    pub samples: Vec<f32>,
}

impl Chunk {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.fmt.channels.max(1) as usize
    }
    fn ms(&self) -> f64 {
        self.frames() as f64 * 1000.0 / self.fmt.rate as f64
    }
}

#[derive(Debug)]
pub enum Item {
    Audio(Chunk),
    /// Nothing more to play: drain the device, then report the end.
    End { gen: u64 },
}

#[derive(Default)]
pub struct Inner {
    pub items: VecDeque<Item>,
    buffered_ms: f64,
    pub gen: u64,
    pub paused: bool,
    pub shutdown: bool,
    /// Set when output settings change; the output reopens the device.
    pub reopen: bool,
    /// The output should let go of the device (stopped).
    pub release: bool,
    next_pidx: u64,
    popped_end: u64,
}

pub struct Pipe {
    inner: Mutex<Inner>,
    cv: Condvar,
    notify: Mutex<Option<Sender<crate::engine::Msg>>>,
    /// The decoder is waiting for room; tell it once there is.
    pub want_space: AtomicBool,
    lookahead_ms: AtomicU32,
}

impl Default for Pipe {
    fn default() -> Self {
        Self { inner: Mutex::new(Inner::default()), cv: Condvar::new(), notify: Mutex::new(None), want_space: AtomicBool::new(false), lookahead_ms: AtomicU32::new(0) }
    }
}

impl Pipe {
    pub fn set_notify(&self, tx: Sender<crate::engine::Msg>) {
        *self.notify.lock().unwrap() = Some(tx);
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    pub fn wake(&self) {
        self.cv.notify_all();
    }

    fn capacity(&self) -> f64 {
        CAPACITY_MS + self.lookahead_ms.load(Ordering::Relaxed) as f64
    }

    /// Decode this much further ahead (so the visualizer can draw ahead of
    /// what is heard, for a display that lags by seconds).
    pub fn set_lookahead_ms(&self, ms: u32) {
        self.lookahead_ms.store(ms, Ordering::Relaxed);
    }

    pub fn room(&self) -> bool {
        self.lock().buffered_ms < self.capacity()
    }

    /// Index just after the audio the output has taken.
    pub fn popped_end(&self) -> u64 {
        self.lock().popped_end
    }

    /// Index the next pushed chunk will get.
    pub fn next_pidx(&self) -> u64 {
        self.lock().next_pidx
    }

    pub fn push(&self, mut item: Item) {
        let mut g = self.lock();
        if let Item::Audio(c) = &mut item {
            g.buffered_ms += c.ms();
            c.pidx = g.next_pidx;
            g.next_pidx += c.frames() as u64;
        }
        g.items.push_back(item);
        g.release = false;
        drop(g);
        self.cv.notify_all();
    }

    /// Drop everything buffered and start a new generation. Returns it.
    pub fn flush(&self) -> u64 {
        let mut g = self.lock();
        g.items.clear();
        g.buffered_ms = 0.0;
        g.next_pidx = 0;
        g.popped_end = 0;
        g.gen += 1;
        let gen = g.gen;
        drop(g);
        self.cv.notify_all();
        gen
    }

    pub fn gen(&self) -> u64 {
        self.lock().gen
    }

    /// Output side: wait (up to `timeout`) for something to play. Returns
    /// `None` on timeout, pause, shutdown or a pending reopen.
    pub fn pop(&self, timeout: Duration) -> Option<Item> {
        let mut g = self.lock();
        if g.items.is_empty() && !g.paused && !g.shutdown && !g.reopen {
            g = self.cv.wait_timeout(g, timeout).unwrap().0;
        }
        if g.paused || g.shutdown || g.reopen {
            return None;
        }
        let item = g.items.pop_front()?;
        if let Item::Audio(c) = &item {
            g.buffered_ms = (g.buffered_ms - c.ms()).max(0.0);
            g.popped_end = c.pidx + c.frames() as u64;
        }
        let low = g.buffered_ms < self.capacity() / 2.0;
        drop(g);
        if low && self.want_space.swap(false, Ordering::AcqRel) {
            if let Some(tx) = self.notify.lock().unwrap().as_ref() {
                let _ = tx.send(crate::engine::Msg::Space);
            }
        }
        Some(item)
    }

    /// Take the next chunk without waiting, but only if it is audio of
    /// `fmt` from generation `gen` (used to fill an exclusive-mode buffer).
    /// Waits up to `timeout` if nothing is buffered yet (decoder catching up).
    pub fn pop_matching(&self, fmt: Format, gen: u64, timeout: Duration) -> Option<Chunk> {
        let mut g = self.lock();
        if g.items.is_empty() && !g.paused && !g.shutdown && !g.reopen && g.gen == gen {
            g = self.cv.wait_timeout_while(g, timeout, |i| i.items.is_empty() && !i.paused && !i.shutdown && !i.reopen && i.gen == gen).unwrap().0;
        }
        if g.paused || g.shutdown || g.reopen {
            return None;
        }
        match g.items.front() {
            Some(Item::Audio(c)) if c.fmt == fmt && c.gen == gen => {}
            _ => return None,
        }
        let Some(Item::Audio(c)) = g.items.pop_front() else { unreachable!() };
        g.buffered_ms = (g.buffered_ms - c.ms()).max(0.0);
        g.popped_end = c.pidx + c.frames() as u64;
        Some(c)
    }

    /// Keep only the audio of track `seq` (drop what was decoded ahead).
    /// Returns the index the next pushed chunk will get.
    pub fn keep_only(&self, seq: u64) -> u64 {
        let mut g = self.lock();
        g.items.retain(|i| matches!(i, Item::Audio(c) if c.seq == seq));
        g.buffered_ms = g.items.iter().map(|i| if let Item::Audio(c) = i { c.ms() } else { 0.0 }).sum();
        let kept_end = g.items.iter().filter_map(|i| if let Item::Audio(c) = i { Some(c.pidx + c.frames() as u64) } else { None }).max();
        g.next_pidx = kept_end.unwrap_or(g.popped_end);
        g.next_pidx
    }

    /// Format of the next queued audio, if any.
    pub fn next_format(&self) -> Option<Format> {
        self.lock().items.iter().find_map(|i| match i {
            Item::Audio(c) => Some(c.fmt),
            Item::End { .. } => None,
        })
    }

    /// Output side: block while paused (or idle and released).
    pub fn wait_while<F: Fn(&Inner) -> bool>(&self, cond: F, timeout: Duration) {
        let g = self.lock();
        if cond(&g) {
            let _ = self.cv.wait_timeout_while(g, timeout, |i| cond(i)).unwrap();
        }
    }
}

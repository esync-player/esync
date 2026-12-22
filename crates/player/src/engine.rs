//! The player: a decoder thread that keeps the buffer full, one track after
//! another, and an output thread that feeds the device and keeps the clock.

use crate::decode::Decoder;
use crate::dsp::{self, EqSettings, Equalizer, ReplayGainMode};
use crate::output::{Backend, DeviceError, OpenRequest, Opened};
use crate::pipe::{Chunk, Item, Pipe};
use crate::queue::{Queue, Repeat};
pub use crate::queue::{Entry, Mark, Saved};
use crate::Format;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerSettings {
    /// 0..=1.
    pub volume: f32,
    pub eq: EqSettings,
    pub replay_gain: ReplayGainMode,
    /// Gain for tracks without ReplayGain tags (dB), when ReplayGain is on.
    pub untagged_gain_db: f32,
    /// Exclusive, bit-perfect output.
    pub exclusive: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            volume: 0.8,
            eq: EqSettings::default(),
            replay_gain: ReplayGainMode::Off,
            untagged_gain_db: 0.0,
            exclusive: false,
            shuffle: false,
            repeat: Repeat::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayState {
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueueEntry {
    pub id: u64,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub state: PlayState,
    /// Queue entry that is playing (or would play).
    pub item_id: Option<u64>,
    pub path: Option<String>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub format: Option<Format>,
    pub codec: Option<String>,
    pub output: Option<Opened>,
    /// Exclusive mode is open at the file's own format with no processing.
    pub bit_perfect: bool,
    pub settings: PlayerSettings,
    /// Changes whenever the queue does.
    pub queue_version: u64,
    pub error: Option<String>,
}

/// Where [`Cmd::Enqueue`] puts things.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// At the end of the queue (the very end, even while shuffling).
    End,
    /// Right after the current song.
    Next,
    /// Now, then back to the song that was playing, where it stopped.
    Now,
}

#[derive(Debug)]
pub enum Cmd {
    PlayQueue { paths: Vec<PathBuf>, start: usize },
    Append(Vec<PathBuf>),
    PlayNext(Vec<PathBuf>),
    /// Add entries (each with its own start point) at `place`.
    Enqueue { entries: Vec<Entry>, place: Place },
    /// Move the entry at play position `from` to `to`.
    Move { from: usize, to: usize },
    /// Bring back a saved queue without playing it.
    Restore(Saved),
    /// Ask the mark check again for every queued song (the library or
    /// ratings changed, or weren't loaded yet when the queue came back).
    Remark,
    Remove(usize),
    Clear,
    Jump(usize),
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Prev,
    Seek(u64),
    Settings(PlayerSettings),
}

#[derive(Debug)]
pub enum Msg {
    Cmd(Cmd),
    /// The output took audio; there's room to decode more.
    Space,
    /// The output played everything up to the end of generation `gen`.
    Ended(u64),
    Shutdown,
}

#[derive(Debug, Clone)]
struct TrackInfo {
    item_id: u64,
    path: PathBuf,
    duration_ms: Option<u64>,
    format: Format,
    codec: String,
}

#[derive(Debug, Clone, Default)]
struct Clock {
    gen: u64,
    seq: Option<u64>,
    frame: u64,
    opened: Option<Opened>,
    error: Option<String>,
}

/// Queue and decode state, changed by the decode thread and read by the UI.
/// One lock, so a snapshot is consistent and there's no order to get wrong.
struct Core {
    queue: Queue,
    tracks: HashMap<u64, TrackInfo>,
    /// Seq of the track being decoded (may run ahead of what's heard).
    decode_seq: Option<u64>,
    queue_version: u64,
    error: Option<String>,
}

/// State shared by the UI, the decode thread and the output thread.
///
/// Locking rules: hold at most one of these locks at a time (copy what you
/// need out of one before taking another). The output thread only touches
/// `settings`, `clock`, `vis` and the pipe, never `core`, so a long queue
/// change can't stall the audio. A panic while holding a lock doesn't
/// poison the player: [`lock`] carries on with the data as it was.
struct Shared {
    pipe: Pipe,
    core: Mutex<Core>,
    /// [`PlayState`] as a number (see [`state_from`]).
    state: AtomicU8,
    settings: Mutex<PlayerSettings>,
    /// What the output thread says is being heard right now.
    clock: Mutex<Clock>,
    vis: Mutex<crate::vis::VisRing>,
    /// Monotonic counter and condition variable woken whenever status changes.
    events: (Mutex<u64>, std::sync::Condvar),
    /// Says how shuffle treats queued songs.
    marks: Mutex<Option<MarkCheck>>,
}

/// Given songs about to be queued, how shuffle treats each: album filler
/// (intros, outros, skits, silence) is left out, low-rated songs come up
/// less often. Called with no player lock held.
pub type MarkCheck = Arc<dyn Fn(&[PathBuf]) -> Vec<Mark> + Send + Sync>;

/// Lock, ignoring poisoning: a panic elsewhere shouldn't take the player down.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn state_from(v: u8) -> PlayState {
    match v {
        1 => PlayState::Playing,
        2 => PlayState::Paused,
        _ => PlayState::Stopped,
    }
}

fn state_to(s: PlayState) -> u8 {
    match s {
        PlayState::Stopped => 0,
        PlayState::Playing => 1,
        PlayState::Paused => 2,
    }
}

impl Shared {
    fn core(&self) -> MutexGuard<'_, Core> {
        lock(&self.core)
    }

    fn state(&self) -> PlayState {
        state_from(self.state.load(Ordering::SeqCst))
    }

    fn notify_change(&self) {
        let mut seq = lock(&self.events.0);
        *seq = seq.wrapping_add(1);
        drop(seq);
        self.events.1.notify_all();
    }
}

pub struct Player {
    tx: Sender<Msg>,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Player {
    /// Start a player on the system's audio output.
    pub fn new(settings: PlayerSettings) -> Self {
        Self::with_backend(settings, crate::output::system_backend())
    }

    pub fn with_backend(settings: PlayerSettings, backend: Box<dyn Backend>) -> Self {
        let mut queue = Queue::default();
        queue.set_shuffle(settings.shuffle);
        queue.set_repeat(settings.repeat);
        let shared = Arc::new(Shared {
            pipe: Pipe::default(),
            core: Mutex::new(Core { queue, tracks: HashMap::new(), decode_seq: None, queue_version: 0, error: None }),
            state: AtomicU8::new(state_to(PlayState::Stopped)),
            clock: Mutex::new(Clock::default()),
            settings: Mutex::new(settings),
            vis: Mutex::new(crate::vis::VisRing::default()),
            events: (Mutex::new(0), std::sync::Condvar::new()),
            marks: Mutex::new(None),
        });
        let (tx, rx) = channel();
        shared.pipe.set_notify(tx.clone());
        let s1 = shared.clone();
        let decode = std::thread::Builder::new().name("player-decode".into()).spawn(move || Engine::new(s1, rx).run()).expect("spawn decoder");
        let s2 = shared.clone();
        let tx2 = tx.clone();
        let output = std::thread::Builder::new()
            .name("player-output".into())
            .spawn(move || output_thread(s2, backend, tx2))
            .expect("spawn output");
        Self { tx, shared, threads: vec![decode, output] }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(Msg::Cmd(cmd));
    }

    /// Monotonic counter bumped whenever playback state, track, queue, settings or errors change.
    pub fn change_seq(&self) -> u64 {
        *lock(&self.shared.events.0)
    }

    /// Wake everyone waiting in [`Self::wait_change`]: something they show
    /// besides the player itself changed (e.g. the playing song's rating).
    pub fn poke(&self) {
        self.shared.notify_change();
    }

    /// Block until the player's state changes after `seen` (or `timeout` elapses).
    pub fn wait_change(&self, seen: u64, timeout: Option<Duration>) -> u64 {
        let g = lock(&self.shared.events.0);
        if *g != seen {
            return *g;
        }
        match timeout {
            Some(d) => {
                let (ng, _) = self.shared.events.1.wait_timeout_while(g, d, |v| *v == seen).unwrap_or_else(PoisonError::into_inner);
                *ng
            }
            None => *self.shared.events.1.wait_while(g, |v| *v == seen).unwrap_or_else(PoisonError::into_inner),
        }
    }

    pub fn settings(&self) -> PlayerSettings {
        lock(&self.shared.settings).clone()
    }

    /// Set how shuffle treats songs (album filler, low ratings).
    pub fn set_mark_check(&self, check: MarkCheck) {
        *lock(&self.shared.marks) = Some(check);
    }

    pub fn queue(&self) -> (Vec<QueueEntry>, Option<usize>) {
        let core = self.shared.core();
        let (items, pos) = core.queue.in_order();
        (items.into_iter().map(|i| QueueEntry { id: i.id, path: i.path.display().to_string() }).collect(), pos)
    }

    /// Update queued and playing track paths after files were moved or renamed.
    pub fn rename_paths(&self, pairs: &[(PathBuf, PathBuf)]) {
        if pairs.is_empty() {
            return;
        }
        let map: HashMap<PathBuf, PathBuf> = pairs.iter().cloned().collect();
        let mut changed = false;
        {
            let mut core = self.shared.core();
            if core.queue.rename_paths(&map) {
                changed = true;
            }
            for info in core.tracks.values_mut() {
                if let Some(to) = map.get(&info.path) {
                    if &info.path != to {
                        info.path = to.clone();
                        changed = true;
                    }
                }
            }
            if changed {
                core.queue_version = core.queue_version.wrapping_add(1);
            }
        }
        if changed {
            self.shared.notify_change();
        }
    }

    /// The queue as it should be saved: at the song being heard, where it is.
    pub fn saved_queue(&self) -> Saved {
        let st = self.status();
        let core = self.shared.core();
        let heard = st.item_id.and_then(|id| core.queue.position_of(id).map(|p| (id, p)));
        let ms = match heard {
            Some(_) if st.state != PlayState::Stopped => st.position_ms,
            Some((id, _)) => core.queue.in_order().0.iter().find(|i| i.id == id).map_or(0, |i| i.start_ms),
            None => 0,
        };
        let mut saved = core.queue.save(ms);
        if let Some((_, p)) = heard {
            saved.pos = Some(p);
        }
        saved
    }

    /// Audio for the visualizer: `n` frames ending `lead_ms` after what's
    /// heard now, as unsigned bytes (left then right).
    pub fn vis_bytes(&self, n: usize, lead_ms: u32) -> Vec<u8> {
        lock(&self.shared.vis).bytes(n, lead_ms)
    }

    /// Where the visualizer audio is, `lead_ms` after what is heard now.
    pub fn vis_now(&self, lead_ms: u32) -> crate::vis::VisNow {
        lock(&self.shared.vis).now(lead_ms)
    }

    /// Decoded audio (before volume) from stream frame `from`, for the TV
    /// stream; None once a seek or new queue started another generation.
    pub fn vis_pcm(&self, gen: u64, from: u64, n: usize) -> Option<Vec<f32>> {
        lock(&self.shared.vis).pcm(gen, from, n)
    }

    /// Decode `ms` further ahead than usual, so [`Player::vis_bytes`] can
    /// look that far ahead (0 when nothing needs it).
    pub fn set_vis_lookahead(&self, ms: u32) {
        self.shared.pipe.set_lookahead_ms(ms.min(15_000));
        let _ = self.tx.send(Msg::Space);
    }

    pub fn status(&self) -> Status {
        let sh = &self.shared;
        let clock = lock(&sh.clock).clone();
        let state = sh.state();
        let settings = lock(&sh.settings).clone();
        let gen = sh.pipe.gen();
        let core = sh.core();
        // What's heard, else what's being decoded, else the queue's current.
        let heard = clock.seq.filter(|_| clock.gen == gen).and_then(|s| core.tracks.get(&s).map(|t| (t, clock.frame)));
        let decoding = core.decode_seq.and_then(|s| core.tracks.get(&s).map(|t| (t, 0)));
        let (info, frame) = match heard.or(decoding) {
            Some((t, f)) => (Some(t.clone()), f),
            None => (None, 0),
        };
        let (item_id, path) = match &info {
            Some(t) => (Some(t.item_id), Some(t.path.display().to_string())),
            None => (core.queue.current().map(|i| i.id), core.queue.current().map(|i| i.path.display().to_string())),
        };
        let queue_version = core.queue_version;
        let error = core.error.clone();
        drop(core);
        let position_ms = info.as_ref().map_or(0, |t| frame * 1000 / t.format.rate.max(1) as u64);
        let bit_perfect = match (&clock.opened, &info) {
            (Some(o), Some(t)) => o.exclusive && t.format.bits > 0 && o.valid_bits >= t.format.bits && o.rate == t.format.rate,
            _ => false,
        };
        Status {
            state,
            item_id,
            path,
            position_ms,
            duration_ms: info.as_ref().and_then(|t| t.duration_ms),
            format: info.as_ref().map(|t| t.format),
            codec: info.map(|t| t.codec),
            output: if state == PlayState::Stopped { None } else { clock.opened },
            bit_perfect,
            settings,
            queue_version,
            error: error.or(clock.error),
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
        self.shared.pipe.lock().shutdown = true;
        self.shared.pipe.wake();
        self.shared.notify_change();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

struct Engine {
    sh: Arc<Shared>,
    rx: Receiver<Msg>,
    decoder: Option<Decoder>,
    seq: u64,
    next_seq: u64,
    frame: u64,
    gain: f32,
    /// Open the queue's next song once the buffer has room.
    pending_advance: bool,
}

impl Engine {
    fn new(sh: Arc<Shared>, rx: Receiver<Msg>) -> Self {
        Self { sh, rx, decoder: None, seq: 0, next_seq: 1, frame: 0, gain: 1.0, pending_advance: false }
    }

    fn state(&self) -> PlayState {
        self.sh.state()
    }

    fn set_state(&self, s: PlayState) {
        self.sh.state.store(state_to(s), Ordering::SeqCst);
        let mut p = self.sh.pipe.lock();
        p.paused = s == PlayState::Paused;
        if s == PlayState::Stopped {
            p.release = true;
        }
        drop(p);
        self.sh.pipe.wake();
        self.sh.notify_change();
    }

    fn bump_queue(&self) {
        self.sh.core().queue_version += 1;
        self.sh.notify_change();
    }

    fn run(mut self) {
        loop {
            let busy = self.state() != PlayState::Stopped && (self.decoder.is_some() || self.pending_advance);
            let msg = if busy && self.sh.pipe.room() {
                self.rx.try_recv().ok()
            } else {
                if busy {
                    self.sh.pipe.want_space.store(true, Ordering::Release);
                    if self.sh.pipe.room() {
                        continue;
                    }
                }
                match self.rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            match msg {
                Some(Msg::Shutdown) => return,
                Some(Msg::Cmd(c)) => self.command(c),
                Some(Msg::Ended(gen)) => {
                    if gen == self.sh.pipe.gen() && self.decoder.is_none() && !self.pending_advance {
                        self.set_state(PlayState::Stopped);
                    }
                }
                Some(Msg::Space) | None => {}
            }
            if self.state() != PlayState::Stopped && self.sh.pipe.room() {
                self.fill_one();
            }
        }
    }

    /// Decode one chunk, moving on to the next song at the end of a file.
    fn fill_one(&mut self) {
        if self.pending_advance {
            self.pending_advance = false;
            let next = self.sh.core().queue.advance(false).cloned();
            self.bump_queue();
            match next {
                Some(item) => self.open_item(item, 0),
                None => {
                    self.sh.core().decode_seq = None;
                    let gen = self.sh.pipe.gen();
                    self.sh.pipe.push(Item::End { gen });
                }
            }
            return;
        }
        let Some(dec) = self.decoder.as_mut() else { return };
        let mut buf = Vec::with_capacity(8192);
        match dec.next_chunk(&mut buf) {
            Ok(true) => {
                let frames = buf.len() as u64 / dec.format.channels.max(1) as u64;
                let gen = self.sh.pipe.gen();
                // The visualizer gets audio as it's decoded (ahead of the device).
                let pidx = self.sh.pipe.next_pidx();
                lock(&self.sh.vis).push(gen, pidx, dec.format.rate, &buf, dec.format.channels.max(1) as usize);
                let chunk = Chunk { gen, seq: self.seq, start: self.frame, fmt: dec.format, gain: self.gain, pidx, samples: buf };
                self.frame += frames;
                self.sh.pipe.push(Item::Audio(chunk));
            }
            Ok(false) => {
                self.decoder = None;
                self.pending_advance = true;
            }
            Err(e) => {
                self.sh.core().error = Some(e.to_string());
                self.sh.notify_change();
                self.decoder = None;
                self.pending_advance = true;
            }
        }
    }

    /// Start decoding `item` at `ms`. Unplayable files are skipped.
    fn open_item(&mut self, item: crate::queue::Item, ms: u64) {
        let mut item = item;
        let mut tries = self.sh.core().queue.len();
        loop {
            // A saved spot (podcast, interrupted song) applies once.
            let start = self.sh.core().queue.take_start(item.id);
            let ms = if ms == 0 { start } else { ms };
            match Decoder::open_to_play(&item.path) {
                Ok(mut dec) => {
                    let mut frame = 0;
                    if ms > 0 {
                        frame = dec.seek(ms).unwrap_or(0);
                    }
                    self.seq = self.next_seq;
                    self.next_seq += 1;
                    let (mode, untagged) = {
                        let s = lock(&self.sh.settings);
                        (s.replay_gain, s.untagged_gain_db)
                    };
                    self.gain = dsp::replay_gain(mode, &dec.replay_gain, untagged);
                    let mut core = self.sh.core();
                    core.tracks.insert(
                        self.seq,
                        TrackInfo { item_id: item.id, path: item.path.clone(), duration_ms: dec.duration_ms(), format: dec.format, codec: dec.codec.clone() },
                    );
                    // Forget tracks long gone.
                    let keep_from = self.seq.saturating_sub(8);
                    core.tracks.retain(|&s, _| s >= keep_from);
                    core.decode_seq = Some(self.seq);
                    drop(core);
                    self.frame = frame;
                    self.decoder = Some(dec);
                    self.sh.notify_change();
                    return;
                }
                Err(e) => {
                    // Said once, plainly; the next song plays instead.
                    let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| item.path.display().to_string());
                    self.sh.core().error = Some(format!("Can't play {name}, so it was skipped ({e})."));
                    tries = tries.saturating_sub(1);
                    let next = if tries > 0 { self.sh.core().queue.advance(true).cloned() } else { None };
                    self.bump_queue();
                    match next {
                        Some(n) => item = n,
                        None => {
                            self.decoder = None;
                            self.sh.core().decode_seq = None;
                            self.set_state(PlayState::Stopped);
                            return;
                        }
                    }
                }
            }
        }
    }

    /// The track being heard (seq and queue entry id), if any.
    fn heard(&self) -> Option<(u64, u64, u64)> {
        let (gen, seq, frame) = {
            let c = lock(&self.sh.clock);
            (c.gen, c.seq, c.frame)
        };
        if gen != self.sh.pipe.gen() {
            return None;
        }
        let seq = seq?;
        let core = self.sh.core();
        let info = core.tracks.get(&seq)?;
        Some((seq, info.item_id, frame * 1000 / info.format.rate.max(1) as u64))
    }

    /// If decoding has run ahead into the next song, drop that and point the
    /// queue back at the song being heard, so queue changes apply after it.
    fn resync(&mut self) {
        let decode_seq = self.sh.core().decode_seq;
        if let Some((seq, item_id, _)) = self.heard() {
            if decode_seq != Some(seq) {
                let end = self.sh.pipe.keep_only(seq);
                let gen = self.sh.pipe.gen();
                lock(&self.sh.vis).truncate(gen, end);
                let mut core = self.sh.core();
                if let Some(p) = core.queue.position_of(item_id) {
                    core.queue.jump(p);
                }
                core.decode_seq = Some(seq);
                drop(core);
                self.decoder = None;
                self.pending_advance = true;
            }
        }
    }

    /// Restart output with the queue's current song at `ms`.
    fn start_current(&mut self, ms: u64) {
        self.sh.pipe.flush();
        self.pending_advance = false;
        self.sh.core().error = None;
        let cur = self.sh.core().queue.current().cloned();
        self.bump_queue();
        match cur {
            Some(item) => {
                self.set_state(PlayState::Playing);
                self.open_item(item, ms);
            }
            None => {
                self.decoder = None;
                self.sh.core().decode_seq = None;
                self.set_state(PlayState::Stopped);
            }
        }
    }

    /// Point the queue at the song being heard (before Next/Prev).
    fn queue_to_heard(&mut self) -> u64 {
        if let Some((_, item_id, ms)) = self.heard() {
            let mut core = self.sh.core();
            if let Some(p) = core.queue.position_of(item_id) {
                core.queue.jump(p);
            }
            return ms;
        }
        0
    }

    fn marks(&self, paths: &[PathBuf]) -> Vec<Mark> {
        let check = lock(&self.sh.marks).clone();
        check.map(|f| f(paths)).unwrap_or_default()
    }

    /// Paths as queue entries with their shuffle marks.
    fn entries(&self, paths: Vec<PathBuf>) -> Vec<Entry> {
        let marks = self.marks(&paths);
        paths
            .into_iter()
            .enumerate()
            .map(|(i, path)| Entry { path, start_ms: 0, mark: marks.get(i).copied().unwrap_or_default() })
            .collect()
    }

    /// Fill in shuffle marks for entries that came without them.
    fn mark_entries(&self, mut entries: Vec<Entry>) -> Vec<Entry> {
        let paths: Vec<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
        let marks = self.marks(&paths);
        for (e, m) in entries.iter_mut().zip(marks) {
            if e.mark == Mark::default() {
                e.mark = m;
            }
        }
        entries
    }

    fn command(&mut self, c: Cmd) {
        match c {
            Cmd::PlayQueue { paths, start } => {
                let entries = self.entries(paths);
                self.sh.core().queue.replace(entries, start);
                self.start_current(0);
            }
            Cmd::Append(paths) => {
                self.resync();
                let entries = self.entries(paths);
                self.sh.core().queue.append(entries);
                self.bump_queue();
            }
            Cmd::PlayNext(paths) => {
                self.resync();
                let entries = self.entries(paths);
                self.sh.core().queue.play_next(entries);
                self.bump_queue();
            }
            Cmd::Enqueue { entries, place } => match (self.mark_entries(entries), place) {
                (entries, Place::End) => {
                    self.resync();
                    self.sh.core().queue.append_last(entries);
                    self.bump_queue();
                }
                (entries, Place::Next) => {
                    self.resync();
                    self.sh.core().queue.play_next(entries);
                    self.bump_queue();
                }
                (entries, Place::Now) => {
                    self.resync();
                    let ms = if self.state() == PlayState::Stopped { 0 } else { self.queue_to_heard() };
                    self.sh.core().queue.play_now(entries, ms);
                    self.start_current(0);
                }
            },
            Cmd::Move { from, to } => {
                self.resync();
                self.sh.core().queue.move_entry(from, to);
                self.bump_queue();
            }
            Cmd::Restore(saved) => {
                if self.state() == PlayState::Stopped && self.sh.core().queue.is_empty() {
                    let marks = self.marks(&saved.paths);
                    let (shuffle, repeat) = {
                        let s = lock(&self.sh.settings);
                        (s.shuffle, s.repeat)
                    };
                    let mut core = self.sh.core();
                    if core.queue.restore(saved, &marks) {
                        core.queue.set_shuffle(shuffle);
                        core.queue.set_repeat(repeat);
                    }
                    drop(core);
                    self.bump_queue();
                }
            }
            Cmd::Remark => {
                let paths = self.sh.core().queue.paths();
                let marks = self.marks(&paths);
                let mut core = self.sh.core();
                // Unchanged meanwhile (a command can't run in between, but be safe).
                if core.queue.paths() == paths {
                    core.queue.set_marks(&marks);
                }
            }
            Cmd::Remove(pos) => {
                self.resync();
                let heard = self.heard().map(|h| h.1);
                let mut core = self.sh.core();
                let removing_heard = core.queue.in_order().0.get(pos).map(|i| i.id) == heard && heard.is_some();
                core.queue.remove(pos);
                drop(core);
                self.bump_queue();
                if removing_heard && self.state() != PlayState::Stopped {
                    self.start_current(0);
                }
            }
            Cmd::Clear => {
                self.sh.core().queue.clear();
                self.sh.pipe.flush();
                self.decoder = None;
                self.pending_advance = false;
                self.sh.core().decode_seq = None;
                self.set_state(PlayState::Stopped);
                self.bump_queue();
            }
            Cmd::Jump(pos) => {
                self.sh.core().queue.jump(pos);
                self.start_current(0);
            }
            Cmd::Play => match self.state() {
                PlayState::Paused => self.set_state(PlayState::Playing),
                PlayState::Stopped => self.start_current(0),
                PlayState::Playing => {}
            },
            Cmd::Pause => {
                if self.state() == PlayState::Playing {
                    self.set_state(PlayState::Paused);
                }
            }
            Cmd::Toggle => match self.state() {
                PlayState::Playing => self.set_state(PlayState::Paused),
                PlayState::Paused => self.set_state(PlayState::Playing),
                PlayState::Stopped => self.start_current(0),
            },
            Cmd::Stop => {
                self.queue_to_heard();
                self.sh.pipe.flush();
                self.decoder = None;
                self.pending_advance = false;
                self.sh.core().decode_seq = None;
                self.set_state(PlayState::Stopped);
                self.bump_queue();
            }
            Cmd::Next => {
                self.queue_to_heard();
                let next = self.sh.core().queue.advance(true).cloned();
                if next.is_some() {
                    self.start_current(0);
                } else {
                    self.command(Cmd::Stop);
                }
            }
            Cmd::Prev => {
                let ms = self.queue_to_heard();
                if ms < 3000 {
                    self.sh.core().queue.retreat();
                }
                self.start_current(0);
            }
            Cmd::Seek(ms) => {
                if self.state() != PlayState::Stopped {
                    self.queue_to_heard();
                    let paused = self.state() == PlayState::Paused;
                    self.start_current(ms);
                    if paused {
                        self.set_state(PlayState::Paused);
                    }
                    self.sh.notify_change();
                }
            }
            Cmd::Settings(new) => {
                let old = std::mem::replace(&mut *lock(&self.sh.settings), new.clone());
                if old.shuffle != new.shuffle || old.repeat != new.repeat {
                    self.resync();
                    let mut core = self.sh.core();
                    core.queue.set_shuffle(new.shuffle);
                    core.queue.set_repeat(new.repeat);
                    drop(core);
                    self.bump_queue();
                }
                let reopen = old.exclusive != new.exclusive;
                let regain = old.replay_gain != new.replay_gain || old.untagged_gain_db != new.untagged_gain_db;
                if (reopen || regain) && self.state() != PlayState::Stopped {
                    if reopen {
                        self.sh.pipe.lock().reopen = true;
                        self.sh.pipe.wake();
                    }
                    let ms = self.queue_to_heard();
                    let paused = self.state() == PlayState::Paused;
                    self.start_current(ms);
                    if paused {
                        self.set_state(PlayState::Paused);
                    }
                }
                self.sh.notify_change();
            }
        }
    }
}

/// Where each stretch written to the device came from, so the clock can
/// say what is being heard right now.
struct Written {
    start: u64,
    frames: u64,
    seq: Option<u64>,
    track_frame: u64,
    /// Stream index of the first frame (real audio only).
    pidx: u64,
}

struct Out {
    sh: Arc<Shared>,
    be: Box<dyn Backend>,
    opened: Option<(OpenRequest, Opened)>,
    started: bool,
    written_total: u64,
    history: VecDeque<Written>,
    gen: u64,
    eq: Equalizer,
}

impl Out {
    fn close(&mut self) {
        if self.opened.take().is_some() {
            self.be.close();
        }
        self.started = false;
        self.written_total = 0;
        self.history.clear();
    }

    fn publish(&mut self) {
        let queued = if self.opened.is_some() { self.be.queued().unwrap_or(0) as u64 } else { 0 };
        let heard = self.written_total.saturating_sub(queued);
        while self.history.len() > 1 && self.history[0].start + self.history[0].frames <= heard {
            // Keep the last stretch that started before `heard`.
            if self.history[1].start > heard {
                break;
            }
            self.history.pop_front();
        }
        let mut c = lock(&self.sh.clock);
        let prev_seq = c.seq;
        let prev_opened = c.opened.clone();
        c.gen = self.gen;
        let mut vis_heard = None;
        if let Some(w) = self.history.iter().rev().find(|w| w.start <= heard && w.seq.is_some()) {
            let into = (heard - w.start).min(w.frames);
            c.seq = w.seq;
            c.frame = w.track_frame + into;
            vis_heard = Some((w.pidx + into, self.started && heard < w.start + w.frames));
        } else if let Some(w) = self.history.iter().find(|w| w.seq.is_some()) {
            // Silence before the first real audio is heard.
            vis_heard = Some((w.pidx, false));
        }
        let new_opened = self.opened.as_ref().map(|o| o.1.clone());
        let changed = c.seq != prev_seq || new_opened != prev_opened;
        c.opened = new_opened;
        drop(c);
        if changed {
            self.sh.notify_change();
        }
        if let Some((pos, running)) = vis_heard {
            lock(&self.sh.vis).set_heard(self.gen, pos, running);
        }
    }

    fn set_error(&self, e: Option<String>) {
        let mut c = lock(&self.sh.clock);
        let changed = c.error != e;
        c.error = e;
        drop(c);
        if changed {
            self.sh.notify_change();
        }
    }

    /// Let what's queued play out (end of the queue, or before a format change).
    fn drain(&mut self) {
        let Some((_, o)) = &self.opened else { return };
        let exclusive = o.exclusive;
        let channels = o.channels as usize;
        if !self.started {
            let _ = self.be.start();
            self.started = true;
        }
        for _ in 0..400 {
            match self.be.wait_writable(50) {
                Ok(n) if exclusive => {
                    // Exclusive buffers must be refilled every period.
                    let _ = self.be.write(&vec![0.0; n * channels]);
                    self.written_total += n as u64;
                    self.history.push_back(Written { start: self.written_total - n as u64, frames: n as u64, seq: None, track_frame: 0, pidx: 0 });
                }
                Ok(_) => {}
                Err(_) => break,
            }
            self.publish();
            match self.be.queued() {
                Ok(q) if exclusive => {
                    // Everything real has been heard once only silence is queued.
                    let heard = self.written_total.saturating_sub(q as u64);
                    let last_real = self.history.iter().rev().find(|w| w.seq.is_some()).map_or(0, |w| w.start + w.frames);
                    if heard >= last_real {
                        break;
                    }
                }
                Ok(0) => break,
                Ok(_) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
    }

    fn run(&mut self, tx: Sender<Msg>) {
        let mut cur: Option<(Chunk, usize)> = None;
        let mut out = Vec::new();
        let mut retry_at: Option<std::time::Instant> = None;
        loop {
            // Control flags.
            {
                let mut p = self.sh.pipe.lock();
                if p.shutdown {
                    drop(p);
                    self.close();
                    return;
                }
                if p.reopen {
                    p.reopen = false;
                    drop(p);
                    cur = None;
                    self.close();
                    continue;
                }
                if p.release && p.items.is_empty() {
                    drop(p);
                    cur = None;
                    self.close();
                    self.publish();
                    self.sh.pipe.wait_while(|i| i.release && i.items.is_empty() && !i.shutdown, Duration::from_millis(500));
                    continue;
                }
                if p.paused {
                    drop(p);
                    if self.started {
                        let _ = self.be.stop();
                        self.started = false;
                    }
                    self.publish();
                    self.sh.pipe.wait_while(|i| i.paused && !i.shutdown, Duration::from_millis(500));
                    continue;
                }
                let gen = p.gen;
                drop(p);
                if gen != self.gen {
                    self.gen = gen;
                    if self.opened.is_some() {
                        let _ = self.be.reset();
                    }
                    self.started = false;
                    self.written_total = 0;
                    self.history.clear();
                    if cur.as_ref().is_some_and(|(c, _)| c.gen != gen) {
                        cur = None;
                    }
                }
            }

            if cur.is_none() {
                match self.sh.pipe.pop(Duration::from_millis(100)) {
                    Some(Item::Audio(c)) => {
                        if c.gen == self.sh.pipe.gen() {
                            cur = Some((c, 0));
                        }
                    }
                    Some(Item::End { gen }) => {
                        if gen == self.sh.pipe.gen() {
                            self.gen = gen;
                            self.drain();
                            self.publish();
                            self.close();
                            let _ = tx.send(Msg::Ended(gen));
                        }
                        continue;
                    }
                    None => {
                        // Underrun or idle. Exclusive buffers need feeding.
                        if self.started && self.opened.as_ref().is_some_and(|o| o.1.exclusive) {
                            if let Ok(n) = self.be.wait_writable(20) {
                                let ch = self.opened.as_ref().map_or(2, |o| o.1.channels as usize);
                                let _ = self.be.write(&vec![0.0; n * ch]);
                                self.written_total += n as u64;
                                self.history.push_back(Written { start: self.written_total - n as u64, frames: n as u64, seq: None, track_frame: 0, pidx: 0 });
                            }
                        }
                        self.publish();
                        continue;
                    }
                }
                continue;
            }

            let (chunk, _) = cur.as_ref().expect("checked above");
            let exclusive_wanted = lock(&self.sh.settings).exclusive;
            let req = OpenRequest { rate: chunk.fmt.rate, channels: chunk.fmt.channels, bits: chunk.fmt.bits, exclusive: exclusive_wanted };

            // Open, or reopen for a new format / device.
            let device_moved = self.opened.is_some() && self.be.default_changed();
            if device_moved || self.opened.as_ref().is_none_or(|o| o.0 != req) {
                if let Some(t) = retry_at {
                    if std::time::Instant::now() < t {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                }
                if !device_moved && self.opened.is_some() {
                    self.drain();
                }
                self.close();
                match self.be.open(&req) {
                    Ok(o) => {
                        self.opened = Some((req, o));
                        self.set_error(None);
                        retry_at = None;
                    }
                    Err(e) => {
                        self.set_error(Some(format!("Can't open the audio device: {e}")));
                        retry_at = Some(std::time::Instant::now() + Duration::from_secs(1));
                        continue;
                    }
                }
            }

            let n = match self.be.wait_writable(200) {
                Ok(n) => n,
                Err(e) => {
                    self.set_error(Some(e.to_string()));
                    self.close();
                    if matches!(e, DeviceError::Lost(_)) {
                        retry_at = Some(std::time::Instant::now() + Duration::from_millis(500));
                    }
                    continue;
                }
            };
            if n == 0 {
                self.publish();
                continue;
            }
            let (_, opened) = self.opened.as_ref().expect("opened above");
            let exclusive = opened.exclusive;
            let fmt = chunk.fmt;
            let ch = fmt.channels as usize;

            // Fill up to n frames: this chunk, then following chunks of the
            // same format (exclusive mode must fill the whole period).
            out.clear();
            let mut pieces: Vec<Written> = Vec::new();
            let settings = lock(&self.sh.settings).clone();
            self.eq.set(settings.eq.clone());
            let vol = dsp::volume_gain(settings.volume);
            while out.len() / ch < n {
                let Some((c, off)) = cur.as_mut() else {
                    if exclusive {
                        if let Some(next) = self.sh.pipe.pop_matching(fmt, self.gen, Duration::from_millis(15)) {
                            cur = Some((next, 0));
                            continue;
                        }
                    }
                    break;
                };
                let avail = c.frames() - *off;
                let take = avail.min(n - out.len() / ch);
                let start = out.len();
                out.extend_from_slice(&c.samples[*off * ch..(*off + take) * ch]);
                if !exclusive {
                    let g = c.gain * vol;
                    if (g - 1.0).abs() > 1e-6 {
                        for s in &mut out[start..] {
                            *s *= g;
                        }
                    }
                }
                pieces.push(Written { start: 0, frames: take as u64, seq: Some(c.seq), track_frame: c.start + *off as u64, pidx: c.pidx + *off as u64 });
                *off += take;
                if *off >= c.frames() {
                    cur = None;
                    if !exclusive {
                        break;
                    }
                }
            }
            if !exclusive && self.eq.enabled() {
                self.eq.process(fmt.rate, ch, &mut out);
            }
            if exclusive && out.len() / ch < n {
                out.resize(n * ch, 0.0);
            }
            if !exclusive {
                for s in &mut out {
                    *s = s.clamp(-1.0, 1.0);
                }
            }
            if let Err(e) = self.be.write(&out) {
                self.set_error(Some(e.to_string()));
                self.close();
                continue;
            }
            let total_written = (out.len() / ch) as u64;
            let mut real = 0;
            for mut p in pieces {
                p.start = self.written_total;
                self.written_total += p.frames;
                real += p.frames;
                self.history.push_back(p);
            }
            if total_written > real {
                let pad = total_written - real;
                self.history.push_back(Written { start: self.written_total, frames: pad, seq: None, track_frame: 0, pidx: 0 });
                self.written_total += pad;
            }
            if !self.started {
                if let Err(e) = self.be.start() {
                    self.set_error(Some(e.to_string()));
                }
                self.started = true;
            }
            self.publish();
        }
    }
}

fn output_thread(sh: Arc<Shared>, be: Box<dyn Backend>, tx: Sender<Msg>) {
    let eq = Equalizer::new(lock(&sh.settings).eq.clone());
    let mut out = Out { sh, be, opened: None, started: false, written_total: 0, history: VecDeque::new(), gen: 0, eq };
    out.run(tx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::tests::{ramp, write_wav};
    use crate::output::null::Null;
    use std::time::Instant;

    fn wait_for(p: &Player, what: impl Fn(&Status) -> bool) -> Status {
        let t = Instant::now();
        loop {
            let s = p.status();
            if what(&s) {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "timed out; last status {s:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn album_plays_gapless_and_bit_exact() {
        let dir = tempfile::tempdir().unwrap();
        let mut expected = Vec::new();
        let mut paths = Vec::new();
        // Odd lengths, so track boundaries fall mid-buffer.
        for (i, frames) in [30_011usize, 17_389, 44_101].iter().enumerate() {
            let p = dir.path().join(format!("{i}.wav"));
            let s = ramp(*frames, 2, 24, i as i32);
            write_wav(&p, 96_000, 2, 24, &s);
            expected.extend(s);
            paths.push(p);
        }
        let (null, rec) = Null::realtime_recorder();
        let settings = PlayerSettings { volume: 0.3, exclusive: true, ..Default::default() };
        let p = Player::with_backend(settings, Box::new(null));
        p.send(Cmd::PlayQueue { paths, start: 0 });
        wait_for(&p, |s| s.state == PlayState::Playing);
        wait_for(&p, |s| s.state == PlayState::Stopped);
        let r = rec.lock().unwrap();
        assert_eq!(r.opens.len(), 1, "same format: the device stays open across tracks");
        let got: Vec<i32> = r.samples.iter().map(|&x| crate::decode::to_int(x, 24) >> 8).collect();
        // Exclusive mode fills whole periods, so silence follows the end.
        assert!(got.len() >= expected.len(), "{} < {}", got.len(), expected.len());
        if let Some(i) = got.iter().zip(&expected).position(|(a, b)| a != b) {
            panic!("first difference at sample {i} of {}: got {:?} want {:?}", expected.len(), &got[i..i + 6], &expected[i..i + 6]);
        }
        assert!(got[..expected.len()] == expected[..], "exclusive output must be bit-exact and gapless (volume ignored)");
        assert!(got[expected.len()..].iter().all(|&x| x == 0));
    }

    #[test]
    fn shared_mode_applies_volume_and_reopens_on_rate_change() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.wav");
        let b = dir.path().join("b.wav");
        write_wav(&a, 44_100, 2, 16, &ramp(5000, 2, 16, 1));
        write_wav(&b, 48_000, 2, 16, &ramp(5000, 2, 16, 2));
        let (null, rec) = Null::recorder();
        let p = Player::with_backend(PlayerSettings { volume: 1.0, ..Default::default() }, Box::new(null));
        p.send(Cmd::PlayQueue { paths: vec![a, b.clone()], start: 0 });
        let b = b.display().to_string();
        wait_for(&p, |s| s.state == PlayState::Stopped && s.path.as_deref() == Some(b.as_str()));
        let r = rec.lock().unwrap();
        assert_eq!(r.opens.iter().map(|o| o.rate).collect::<Vec<_>>(), [44_100, 48_000]);
        assert_eq!(r.samples.len(), 20_000);
    }

    #[test]
    fn next_skips_and_status_follows() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for i in 0..3 {
            let p = dir.path().join(format!("{i}.wav"));
            write_wav(&p, 44_100, 2, 16, &ramp(44_100 * 20, 2, 16, i));
            paths.push(p);
        }
        // Real-time output, so songs don't race past.
        let p = Player::with_backend(PlayerSettings::default(), Box::new(Null::realtime()));
        p.send(Cmd::PlayQueue { paths: paths.clone(), start: 0 });
        let s = wait_for(&p, |s| s.state == PlayState::Playing && s.position_ms > 50);
        assert_eq!(s.path.as_deref(), Some(paths[0].display().to_string().as_str()));
        assert_eq!(s.duration_ms, Some(20_000));
        p.send(Cmd::Next);
        wait_for(&p, |s| s.path.as_deref() == Some(paths[1].display().to_string().as_str()) && s.position_ms > 20);
        p.send(Cmd::Seek(15_000));
        wait_for(&p, |s| s.position_ms >= 15_000 && s.position_ms < 16_000);
        p.send(Cmd::Pause);
        let a = wait_for(&p, |s| s.state == PlayState::Paused).position_ms;
        std::thread::sleep(Duration::from_millis(300));
        let b = p.status().position_ms;
        assert!(b.abs_diff(a) < 250, "position moved while paused: {a} -> {b}");
        p.send(Cmd::Toggle);
        wait_for(&p, |s| s.state == PlayState::Playing && s.position_ms > b + 50);
        p.send(Cmd::Stop);
        wait_for(&p, |s| s.state == PlayState::Stopped);
    }

    #[test]
    fn news_now_then_back_to_the_song_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let wav = |name: &str, secs: usize, v: i32| {
            let p = dir.path().join(name);
            write_wav(&p, 44_100, 2, 16, &ramp(44_100 * secs, 2, 16, v));
            p
        };
        let song = wav("song.wav", 20, 1);
        let later = wav("later.wav", 20, 2);
        let npr = wav("npr.wav", 1, 3);
        let bbc = wav("bbc.wav", 20, 4);
        let p = Player::with_backend(PlayerSettings::default(), Box::new(Null::realtime()));
        p.send(Cmd::PlayQueue { paths: vec![song.clone(), later.clone()], start: 0 });
        p.send(Cmd::Seek(5_000));
        wait_for(&p, |s| s.state == PlayState::Playing && s.position_ms > 5_100);
        let entries = vec![Entry::at(npr.clone(), 0), Entry::at(bbc.clone(), 18_000)];
        p.send(Cmd::Enqueue { entries, place: Place::Now });
        let is = |s: &Status, f: &PathBuf| s.path.as_deref() == Some(f.display().to_string().as_str());
        wait_for(&p, |s| is(s, &npr));
        // The BBC picks up at its saved spot, then the song where it stopped.
        let s = wait_for(&p, |s| is(s, &bbc));
        assert!(s.position_ms >= 17_900, "{}", s.position_ms);
        let s = wait_for(&p, |s| is(s, &song) && s.position_ms > 0);
        assert!((5_000..8_000).contains(&s.position_ms), "{}", s.position_ms);
        let (q, _) = p.queue();
        assert_eq!(q.len(), 4);

        // Saved and brought back: same song, same spot, nothing playing.
        p.send(Cmd::Pause);
        let at = wait_for(&p, |s| s.state == PlayState::Paused).position_ms;
        let saved = p.saved_queue();
        assert_eq!(saved.paths[saved.order[saved.pos.unwrap()]], song);
        assert!(saved.position_ms.abs_diff(at) < 300);
        p.send(Cmd::Stop);
        let p2 = Player::with_backend(PlayerSettings::default(), Box::new(Null::realtime()));
        p2.send(Cmd::Restore(saved));
        wait_for(&p2, |s| s.queue_version > 0 && is(s, &song));
        p2.send(Cmd::Play);
        let s = wait_for(&p2, |s| s.state == PlayState::Playing && s.position_ms > 0);
        assert!(s.position_ms.abs_diff(at) < 1_000, "{} vs {at}", s.position_ms);
        p2.send(Cmd::Stop);
    }

    #[test]
    fn moving_the_next_song_changes_what_plays_next() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for i in 0..3 {
            let p = dir.path().join(format!("{i}.wav"));
            write_wav(&p, 44_100, 2, 16, &ramp(44_100 / 2, 2, 16, i));
            paths.push(p);
        }
        let p = Player::with_backend(PlayerSettings::default(), Box::new(Null::realtime()));
        p.send(Cmd::PlayQueue { paths: paths.clone(), start: 0 });
        wait_for(&p, |s| s.state == PlayState::Playing && s.position_ms > 50);
        // The decoder has likely run ahead into 1.wav; moving 2.wav up must win.
        p.send(Cmd::Move { from: 2, to: 1 });
        let two = paths[2].display().to_string();
        let one = paths[1].display().to_string();
        wait_for(&p, |s| s.path.as_deref() == Some(two.as_str()));
        wait_for(&p, |s| s.path.as_deref() == Some(one.as_str()));
        p.send(Cmd::Stop);
    }

    #[test]
    fn visualizer_can_see_seconds_ahead() {
        let dir = tempfile::tempdir().unwrap();
        let p0 = dir.path().join("quiet-then-loud.wav");
        // 3 s of silence, then 5 s at a constant +0.5.
        let mut samples = vec![0i32; 44_100 * 2 * 3];
        samples.extend(std::iter::repeat_n(16_384, 44_100 * 2 * 5));
        write_wav(&p0, 44_100, 2, 16, &samples);
        let p = Player::with_backend(PlayerSettings::default(), Box::new(Null::realtime()));
        p.set_vis_lookahead(4000);
        p.send(Cmd::PlayQueue { paths: vec![p0], start: 0 });
        wait_for(&p, |s| s.state == PlayState::Playing && s.position_ms > 200);
        std::thread::sleep(Duration::from_millis(300));
        let s = p.status();
        assert!(s.position_ms < 2000, "{}", s.position_ms);
        // Now: silence. 3.5 s ahead: the loud part, already decoded.
        assert_eq!(p.vis_bytes(64, 0)[..64], [128u8; 64]);
        let ahead = p.vis_bytes(64, 3500);
        assert!(ahead.iter().all(|&b| b == 192), "{:?}", &ahead[..8]);
        p.send(Cmd::Stop);
    }

    #[test]
    fn notifies_subscribers_without_polling() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("t.wav");
        write_wav(&wav, 44_100, 2, 16, &ramp(44_100 * 5, 2, 16, 1));
        let p = Player::with_backend(PlayerSettings::default(), Box::new(Null::realtime()));

        let mut seq = p.change_seq();
        // Idle: wait_change times out cleanly when nothing changes.
        assert_eq!(p.wait_change(seq, Some(Duration::from_millis(30))), seq);

        // Settings update wakes wait_change immediately.
        p.send(Cmd::Settings(PlayerSettings { volume: 0.42, ..Default::default() }));
        let next = p.wait_change(seq, Some(Duration::from_secs(2)));
        assert_ne!(next, seq);
        assert_eq!(p.status().settings.volume, 0.42);
        seq = next;

        // Play, pause and stop each push an immediate notification.
        p.send(Cmd::PlayQueue { paths: vec![wav], start: 0 });
        while p.status().state != PlayState::Playing {
            let next = p.wait_change(seq, Some(Duration::from_secs(2)));
            assert_ne!(next, seq);
            seq = next;
        }
        p.send(Cmd::Pause);
        while p.status().state != PlayState::Paused {
            let next = p.wait_change(seq, Some(Duration::from_secs(2)));
            assert_ne!(next, seq);
            seq = next;
        }
        p.send(Cmd::Stop);
        while p.status().state != PlayState::Stopped {
            let next = p.wait_change(seq, Some(Duration::from_secs(2)));
            assert_ne!(next, seq);
            seq = next;
        }
    }
}

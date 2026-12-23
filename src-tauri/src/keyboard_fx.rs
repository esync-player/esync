//! Keyboard light show: listens to the music itself and lights every key on
//! its own. Kicks send shockwaves rolling out across the keys, snares slash
//! across the board, hi-hats spark single keys, and a slow flowing colour
//! field sits underneath, glowing with the bass. A drop (loud after quiet)
//! flashes the whole board and changes the colours.
//!
//! Pure code (no G HUB, no app): `keyboard.rs` feeds it audio and sends the
//! keys it returns to the keyboard.

use std::f32::consts::PI;

pub const W: usize = 21;
pub const H: usize = 6;
pub const KEYS: usize = W * H;
/// The analysis window (samples, mono).
pub const WIN: usize = 2048;
/// Extra lights outside the 21 x 6 grid: G1-G5 down the left, then the logo.
pub const EXTRA: usize = 6;

/// Where each key of Logitech's 21 x 6 bitmap sits on a full-size keyboard
/// (G815 layout), in key widths from the top left. Grid cells with no key
/// are left out.
pub fn key_positions() -> Vec<(usize, f32, f32)> {
    let mut v = Vec::new();
    let mut row = |y: f32, keys: &[(usize, f32)]| {
        for &(i, x) in keys {
            v.push((i, x, y));
        }
    };
    // Esc, F1-F12, Print Screen, Scroll Lock, Pause.
    let mut r0 = vec![(0, 0.5)];
    for k in 0..4 {
        r0.push((1 + k, 2.5 + k as f32));
        r0.push((5 + k, 7.0 + k as f32));
        r0.push((9 + k, 11.5 + k as f32));
    }
    r0.extend([(13, 15.75), (14, 16.75), (15, 17.75)]);
    row(0.0, &r0);
    // ` 1-0 - = Backspace, Insert Home PgUp, Num / * -.
    let mut r1: Vec<(usize, f32)> = (0..13).map(|k| (21 + k, 0.5 + k as f32)).collect();
    r1.extend([(34, 14.0), (35, 15.75), (36, 16.75), (37, 17.75), (38, 19.0), (39, 20.0), (40, 21.0), (41, 22.0)]);
    row(1.5, &r1);
    // Tab Q-P [ ] \, Delete End PgDn, Num 7 8 9 +.
    let mut r2 = vec![(42, 0.75)];
    r2.extend((0..12).map(|k| (43 + k, 2.0 + k as f32)));
    r2.extend([(55, 14.25), (56, 15.75), (57, 16.75), (58, 17.75), (59, 19.0), (60, 20.0), (61, 21.0), (62, 22.0)]);
    row(2.5, &r2);
    // Caps A-L ; ' Enter, Num 4 5 6.
    let mut r3 = vec![(63, 0.875)];
    r3.extend((0..11).map(|k| (64 + k, 2.25 + k as f32)));
    r3.extend([(76, 13.875), (80, 19.0), (81, 20.0), (82, 21.0)]);
    row(3.5, &r3);
    // Shift Z-M , . / Shift, Up, Num 1 2 3 Enter.
    let mut r4 = vec![(84, 1.125)];
    r4.extend((0..10).map(|k| (86 + k, 2.75 + k as f32)));
    r4.extend([(96, 13.625), (98, 16.75), (100, 19.0), (101, 20.0), (102, 21.0), (103, 22.0)]);
    row(4.5, &r4);
    // Ctrl Win Alt Space Alt Win Menu Ctrl, Left Down Right, Num 0 .
    row(
        5.5,
        &[(105, 0.625), (106, 1.875), (107, 3.125), (111, 6.875), (114, 10.625), (115, 11.875), (116, 13.125), (117, 14.375), (118, 15.75), (119, 16.75), (120, 17.75), (121, 19.5), (123, 21.0)],
    );
    v
}

/// Positions of the extra lights (G1-G5, logo), same units.
pub fn extra_positions() -> [(f32, f32); EXTRA] {
    [(-1.25, 1.5), (-1.25, 2.5), (-1.25, 3.5), (-1.25, 4.5), (-1.25, 5.5), (-1.25, 0.0)]
}

// ---------------------------------------------------------------- analysis

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -2.0 * PI / len as f32;
        let (wr, wi) = (a.cos(), a.sin());
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (ur, ui) = (re[s + k], im[s + k]);
                let (xr, xi) = (re[s + k + len / 2], im[s + k + len / 2]);
                let (vr, vi) = (xr * cr - xi * ci, xr * ci + xi * cr);
                re[s + k] = ur + vr;
                im[s + k] = ui + vi;
                re[s + k + len / 2] = ur - vr;
                im[s + k + len / 2] = ui - vi;
                let t = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = t;
            }
        }
        len <<= 1;
    }
}

/// One frequency range followed over time: its level against its own
/// recent loudest (so quiet songs light up as much as loud ones), and its
/// onsets (sudden rises).
#[derive(Default, Clone)]
struct Band {
    /// Loudest lately (fast fall) and loudest in the song so far (slow
    /// fall): a quiet intro can't make its own murmurs look like hits.
    peak: f32,
    long: f32,
    prev: f32,
    flux_avg: f32,
    env: f32,
    since: f32,
}

impl Band {
    /// `e`: this frame's energy, `share`: its part of the whole spectrum's.
    /// Returns an onset strength (0 = none).
    #[allow(clippy::too_many_arguments)]
    fn step(&mut self, e: f32, share: f32, dt: f32, attack: f32, release: f32, gap: f32, sens: f32, min_share: f32, min_level: f32) -> f32 {
        self.long = (self.long * (1.0 - 0.03 * dt)).max(e);
        self.peak = (self.peak * (1.0 - 0.25 * dt)).max(e).max(self.long * 0.08).max(1e-9);
        let n = (e / self.peak).sqrt().min(1.0);
        let k = if n > self.env { attack } else { release };
        self.env += (n - self.env) * (1.0 - (-dt / k).exp());
        let flux = (n - self.prev).max(0.0);
        self.prev = n;
        self.flux_avg += (flux - self.flux_avg) * (1.0 - (-dt / 0.5).exp());
        self.since += dt;
        if self.since > gap && flux > 0.12 && flux > self.flux_avg * sens && share >= min_share && e >= self.long * min_level {
            self.since = 0.0;
            return (0.4 + flux * 1.5).clamp(0.4, 1.0);
        }
        0.0
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Hits {
    pub kick: f32,
    pub snare: f32,
    pub hat: f32,
    pub drop: bool,
}

struct Analyzer {
    win: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    kick: Band,
    snare: Band,
    hat: Band,
    bass: Band,
    mid: Band,
    high: Band,
    loud_short: f32,
    loud_long: f32,
    drop_since: f32,
}

impl Analyzer {
    fn new() -> Self {
        let win = (0..WIN).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / WIN as f32).cos()).collect();
        Analyzer {
            win,
            re: vec![0.0; WIN],
            im: vec![0.0; WIN],
            kick: Band::default(),
            snare: Band::default(),
            hat: Band::default(),
            bass: Band::default(),
            mid: Band::default(),
            high: Band::default(),
            loud_short: 0.0,
            loud_long: 0.0,
            drop_since: 10.0,
        }
    }

    fn step(&mut self, mono: &[f32], rate: u32, dt: f32) -> Hits {
        let n = mono.len().min(WIN);
        let off = WIN - n;
        for i in 0..WIN {
            self.re[i] = if i >= off { mono[i - off] * self.win[i] } else { 0.0 };
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let hz = rate.max(1) as f32 / WIN as f32;
        let band = |re: &[f32], im: &[f32], lo: f32, hi: f32| {
            let (a, b) = (((lo / hz) as usize).max(1), ((hi / hz) as usize).min(WIN / 2 - 1));
            let mut s = 0.0;
            for i in a..=b.max(a) {
                s += re[i] * re[i] + im[i] * im[i];
            }
            s / (b.max(a) - a + 1) as f32
        };
        let (re, im) = (&self.re, &self.im);
        let e_kick = band(re, im, 35.0, 110.0);
        let e_snare = band(re, im, 1500.0, 5000.0);
        let e_hat = band(re, im, 7000.0, 15000.0);
        let e_bass = band(re, im, 30.0, 250.0);
        let e_mid = band(re, im, 250.0, 3000.0);
        let e_high = band(re, im, 3000.0, 15000.0);
        let all = band(re, im, 20.0, 16000.0).max(1e-12);
        // A kick is mostly low end; a snare or clap spreads into the highs.
        let mut h = Hits {
            kick: self.kick.step(e_kick, e_kick / all, dt, 0.005, 0.12, 0.18, 2.0, 4.0, 0.3),
            snare: self.snare.step(e_snare, e_snare / all, dt, 0.005, 0.10, 0.14, 2.2, 0.02, 0.25),
            hat: self.hat.step(e_hat, e_hat / all, dt, 0.003, 0.06, 0.07, 1.9, 0.002, 0.1),
            drop: false,
        };
        self.bass.step(e_bass, 1.0, dt, 0.01, 0.18, 1.0, 99.0, 0.0, 0.0);
        self.mid.step(e_mid, 1.0, dt, 0.03, 0.35, 1.0, 99.0, 0.0, 0.0);
        self.high.step(e_high, 1.0, dt, 0.01, 0.15, 1.0, 99.0, 0.0, 0.0);
        // Loud right after a quieter stretch: a drop.
        let rms = (mono.iter().map(|v| v * v).sum::<f32>() / n.max(1) as f32).sqrt();
        self.loud_short += (rms - self.loud_short) * (1.0 - (-dt / 0.25).exp());
        self.loud_long += (rms - self.loud_long) * (1.0 - (-dt / 5.0).exp());
        self.drop_since += dt;
        if self.drop_since > 6.0 && self.loud_short > 0.06 && self.loud_short > self.loud_long * 1.7 && h.kick > 0.0 {
            h.drop = true;
            self.drop_since = 0.0;
        }
        h
    }
}

// ----------------------------------------------------------------- drawing

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

impl Rgb {
    fn scale(self, k: f32) -> Rgb {
        Rgb(self.0 * k, self.1 * k, self.2 * k)
    }
    fn add(&mut self, o: Rgb) {
        self.0 += o.0;
        self.1 += o.1;
        self.2 += o.2;
    }
    fn mix(self, o: Rgb, t: f32) -> Rgb {
        Rgb(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t)
    }
}

/// Fully saturated colour for a hue (0..1).
fn hue(h: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let f = |n: f32| {
        let k = (n + h).rem_euclid(6.0);
        1.0 - (k.min(4.0 - k).clamp(0.0, 1.0))
    };
    Rgb(f(5.0), f(3.0), f(1.0))
}

const WHITE: Rgb = Rgb(1.0, 1.0, 1.0);

/// The light show's looks. Each reacts to the same hits in its own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Kicks roll shockwaves across the board, snares slash across.
    Shockwave,
    /// Every hit drops a ripple somewhere, like rain on dark water.
    Ripples,
    /// Comets race along the rows and leave long tails.
    Comets,
    /// Flames rise from the space bar, fed by the bass.
    Fire,
    /// Slow curtains of light sway across, shimmering on the beat.
    Aurora,
    /// Changes to another look on each drop and every 40 seconds or so.
    Mix,
}

const LOOKS: [Style; 5] = [Style::Shockwave, Style::Ripples, Style::Comets, Style::Fire, Style::Aurora];

struct Wave {
    x: f32,
    y: f32,
    age: f32,
    power: f32,
    hue: f32,
    speed: f32,
    width: f32,
    life: f32,
}

struct Slash {
    age: f32,
    dir: f32,
    hue: f32,
    power: f32,
}

struct Comet {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    hue: f32,
    power: f32,
    age: f32,
}

/// Simple repeatable random numbers (no allocation, no seeding fuss).
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Fire's heat grid: one cell per half key, a row past each edge.
const FW: usize = 50;
const FH: usize = 8;

pub struct Show {
    an: Analyzer,
    pos: Vec<(usize, f32, f32)>,
    t: f32,
    style: Style,
    /// The look being shown (Mix moves between them).
    look: Style,
    look_for: f32,
    /// The album cover's hues, when the colours follow it.
    cover: Option<Vec<f32>>,
    /// The palette's turn: drifts slowly and jumps on drops.
    base: f32,
    waves: Vec<Wave>,
    slashes: Vec<Slash>,
    comets: Vec<Comet>,
    heat: Vec<f32>,
    spark: [f32; KEYS + EXTRA],
    spark_hue: [f32; KEYS + EXTRA],
    flash: f32,
    kick_glow: f32,
    kicks: u32,
    last: [Rgb; KEYS + EXTRA],
    rng: Rng,
}

/// The keyboard's frame: Logitech's BGRA bitmap plus the extra lights
/// (0-100 per channel, as the SDK wants).
pub struct Frame {
    pub bitmap: [u8; KEYS * 4],
    pub extra: [[i32; 3]; EXTRA],
}

/// Bytes in a visualizer's own keyboard frame: r, g, b for every light.
pub const LIGHTS: usize = (KEYS + EXTRA) * 3;

/// Fades between the light show here and the frames a visualizer draws for
/// the keyboard itself (`src/vis/keys`), which come 15 to 60 times a second.
pub struct Matched {
    /// 0 = the light show, 1 = the visualizer's.
    mix: f32,
    shown: [f32; LIGHTS],
}

impl Default for Matched {
    fn default() -> Self {
        Matched { mix: 0.0, shown: [0.0; LIGHTS] }
    }
}

impl Matched {
    /// Put the visualizer's newest frame (None: it has none now) over `frame`.
    pub fn apply(&mut self, frame: &mut Frame, target: Option<&[u8; LIGHTS]>, dt: f32) {
        if let Some(t) = target {
            for (s, t) in self.shown.iter_mut().zip(t) {
                // Up at once, down softly: hits stay sharp, steps don't show.
                let t = *t as f32;
                let k = if t > *s || self.mix == 0.0 { 1.0 } else { 1.0 - (-dt / 0.035).exp() };
                *s += (t - *s) * k;
            }
        }
        let step = dt / 0.5;
        self.mix = if target.is_some() { (self.mix + step).min(1.0) } else { (self.mix - step).max(0.0) };
        if self.mix == 0.0 {
            return;
        }
        for (i, c) in self.shown.chunks_exact(3).enumerate() {
            for (n, v) in c.iter().enumerate() {
                if i < KEYS {
                    let b = &mut frame.bitmap[i * 4 + 2 - n];
                    *b = (*b as f32 + (v - *b as f32) * self.mix).round() as u8;
                } else {
                    let b = &mut frame.extra[i - KEYS][n];
                    *b = (*b as f32 + (v / 2.55 - *b as f32) * self.mix).round() as i32;
                }
            }
        }
    }
}

impl Default for Show {
    fn default() -> Self {
        Show::new(Style::Shockwave)
    }
}

impl Show {
    pub fn new(style: Style) -> Self {
        Show {
            an: Analyzer::new(),
            pos: key_positions(),
            t: 0.0,
            style,
            look: if style == Style::Mix { Style::Shockwave } else { style },
            look_for: 0.0,
            cover: None,
            base: 0.62,
            waves: Vec::new(),
            slashes: Vec::new(),
            comets: Vec::new(),
            heat: vec![0.0; FW * FH],
            spark: [0.0; KEYS + EXTRA],
            spark_hue: [0.0; KEYS + EXTRA],
            flash: 0.0,
            kick_glow: 0.0,
            kicks: 0,
            last: [Rgb(0.0, 0.0, 0.0); KEYS + EXTRA],
            rng: Rng(0x9e37_79b9),
        }
    }

    pub fn set_style(&mut self, style: Style) {
        if style != self.style {
            self.style = style;
            self.switch(if style == Style::Mix { self.look } else { style });
        }
    }

    /// Colours from the album cover (hues, strongest first), or None for
    /// eSync's own drifting colours.
    pub fn set_cover(&mut self, hues: Option<Vec<f32>>) {
        self.cover = hues.filter(|h| !h.is_empty());
    }

    fn switch(&mut self, look: Style) {
        self.look = look;
        self.look_for = 0.0;
        self.waves.clear();
        self.slashes.clear();
        self.comets.clear();
        self.heat.iter_mut().for_each(|h| *h = 0.0);
    }

    /// A colour of the palette: `off` 0..1 moves through it. With a cover,
    /// its hues (a single-colour cover also gets its opposite); otherwise a
    /// rainbow turning slowly.
    fn pal(&self, off: f32) -> Rgb {
        match &self.cover {
            None => hue(self.base + off),
            Some(h) => {
                let two;
                let h: &[f32] = if h.len() == 1 {
                    two = [h[0], h[0] + 0.5];
                    &two
                } else {
                    h
                };
                let p = (off + self.base).rem_euclid(1.0) * h.len() as f32;
                let i = p as usize % h.len();
                let f = p.fract();
                let f = f * f * (3.0 - 2.0 * f);
                hue(h[i]).mix(hue(h[(i + 1) % h.len()]), f)
            }
        }
    }

    fn random_key(&mut self) -> (f32, f32) {
        let p = self.pos[(self.rng.next() * self.pos.len() as f32) as usize % self.pos.len()];
        (p.1, p.2)
    }

    /// One frame: `mono` is the newest audio (up to [`WIN`] samples, what
    /// is being heard right now at the end), `dt` seconds since the last.
    pub fn step(&mut self, mono: &[f32], rate: u32, dt: f32) -> (Frame, Hits) {
        let dt = dt.clamp(0.001, 0.1);
        self.t += dt;
        self.look_for += dt;
        let h = self.an.step(mono, rate, dt);
        let bass = self.an.bass.env;
        let mid = self.an.mid.env;
        let high = self.an.high.env;
        self.base = (self.base + dt * 0.012 + high * dt * 0.01).rem_euclid(1.0);
        if self.style == Style::Mix && (h.drop || (self.look_for > 40.0 && h.kick > 0.0)) {
            let now = LOOKS.iter().position(|l| *l == self.look).unwrap_or(0);
            let next = (now + 1 + (self.rng.next() * 3.0) as usize) % LOOKS.len();
            self.switch(LOOKS[next]);
        }
        if h.drop {
            self.flash = 1.0;
            self.base = (self.base + 0.33 + self.rng.next() * 0.2).rem_euclid(1.0);
        }
        if h.kick > 0.0 {
            self.kicks += 1;
            self.kick_glow = self.kick_glow.max(h.kick);
        }
        match self.look {
            Style::Shockwave | Style::Mix => self.hits_shockwave(&h),
            Style::Ripples => self.hits_ripples(&h),
            Style::Comets => self.hits_comets(&h, mid),
            Style::Fire => self.hits_fire(&h, bass, dt),
            Style::Aurora => {}
        }
        if h.hat > 0.0 {
            let n = 2 + (high * 10.0) as usize;
            for _ in 0..n {
                let k = (self.rng.next() * (KEYS + EXTRA) as f32) as usize % (KEYS + EXTRA);
                self.spark[k] = 1.0;
                self.spark_hue[k] = 0.12 + self.rng.next() * 0.1;
            }
        }
        for w in &mut self.waves {
            w.age += dt;
        }
        self.waves.retain(|w| w.age < w.life);
        for s in &mut self.slashes {
            s.age += dt;
        }
        self.slashes.retain(|s| s.age < 0.6);
        for c in &mut self.comets {
            c.age += dt;
            c.x += c.vx * dt;
            c.y += c.vy * dt;
        }
        self.comets.retain(|c| c.age < 3.0 && (-6.0..30.0).contains(&c.x) && (-3.0..9.0).contains(&c.y));
        let decay = (-dt / 0.09).exp();
        for s in &mut self.spark {
            *s *= decay;
        }

        let mut frame = Frame { bitmap: [0; KEYS * 4], extra: [[0; 3]; EXTRA] };
        let extras = extra_positions();
        let cells: Vec<(usize, f32, f32)> =
            self.pos.iter().copied().chain(extras.iter().enumerate().map(|(k, &(x, y))| (KEYS + k, x, y))).collect();
        // Comets and fire keep longer tails; the rest stay punchy.
        let tail = match self.look {
            Style::Comets => 0.22,
            Style::Fire | Style::Aurora => 0.12,
            _ => 0.07,
        };
        let trail = (-dt / tail).exp();
        for (slot, x, y) in cells {
            let mut c = match self.look {
                Style::Fire => self.fire_at(x, y),
                Style::Aurora => self.aurora_at(x, y, bass, mid),
                Style::Ripples => self.water_at(x, y, bass, mid),
                _ => self.field(x, y, bass, mid),
            };
            for w in &self.waves {
                let d = ((x - w.x).powi(2) + ((y - w.y) * 1.3).powi(2)).sqrt();
                let r = w.age * w.speed;
                let fade = (1.0 - w.age / w.life).max(0.0);
                let ring = (-((d - r) / w.width).powi(2)).exp() * fade * fade * w.power;
                let core = (-d / 1.6).exp() * (-w.age * 12.0).exp() * w.power;
                let col = self.pal(w.hue + d * 0.015).mix(WHITE, (ring * ring * 0.45).min(0.4));
                c.add(col.scale(ring * 1.5 + core * 1.3));
            }
            for s in &self.slashes {
                // A thin bright line sweeping across, leaning like a stroke.
                let u = if s.dir > 0.0 { x + (5.5 - y) * 0.8 } else { 23.0 - x + (5.5 - y) * 0.8 };
                let front = s.age * 55.0 - 2.0;
                let line = (-((u - front) / 1.3).powi(2)).exp() * (-s.age * 4.0).exp() * s.power;
                c.add(self.pal(s.hue).mix(WHITE, 0.15).scale(line * 1.4));
            }
            for k in &self.comets {
                let (dx, dy) = (x - k.x, (y - k.y) * 1.6);
                let head = (-(dx * dx + dy * dy) / 0.5).exp();
                c.add(self.pal(k.hue).mix(WHITE, 0.5 * head).scale(head * 1.8 * k.power));
            }
            let sp = self.spark[slot];
            if sp > 0.01 {
                // Fire's own sparks are embers, not rainbow colours.
                let col = if self.look == Style::Fire && self.cover.is_none() { Rgb(1.0, 0.75, 0.3) } else { self.pal(self.spark_hue[slot]) };
                c.add(col.mix(WHITE, 0.5 * sp * sp).scale(sp * 1.4));
            }
            if self.flash > 0.0 {
                c.add(WHITE.scale(self.flash * 1.2));
            }
            // Keep a short glow trail so hits read as motion, not blinks.
            let p = self.last[slot];
            let c = Rgb(c.0.max(p.0 * trail), c.1.max(p.1 * trail), c.2.max(p.2 * trail));
            self.last[slot] = c;
            // Soft clip on the brightest channel only, so piled-up colours
            // get brighter without washing out to white.
            let m = c.0.max(c.1).max(c.2);
            let k = if m > 1e-4 { (1.0 - (-m * 1.8).exp()) / m } else { 0.0 };
            let (r, g, b) = ((c.0 * k).min(1.0), (c.1 * k).min(1.0), (c.2 * k).min(1.0));
            if slot < KEYS {
                frame.bitmap[slot * 4] = (b * 255.0).round() as u8;
                frame.bitmap[slot * 4 + 1] = (g * 255.0).round() as u8;
                frame.bitmap[slot * 4 + 2] = (r * 255.0).round() as u8;
                frame.bitmap[slot * 4 + 3] = 255;
            } else {
                frame.extra[slot - KEYS] = [r, g, b].map(|v| (v * 100.0).round() as i32);
            }
        }
        self.flash = (self.flash - dt / 0.18).max(0.0);
        self.kick_glow *= (-dt / 0.15).exp();
        (frame, h)
    }

    fn hits_shockwave(&mut self, h: &Hits) {
        if h.kick > 0.0 {
            // Where it starts: the space bar, either side, or anywhere.
            let (x, y) = match self.kicks % 4 {
                0 => (6.9, 5.5),
                1 => (-1.0, 3.0),
                2 => (23.0, 3.0),
                _ => self.random_key(),
            };
            let hue = if self.kicks.is_multiple_of(2) { 0.0 } else { 0.5 };
            let w = |x, y, hue| Wave { x, y, age: 0.0, power: h.kick, hue, speed: 26.0, width: 0.85, life: 1.4 };
            self.waves.push(w(x, y, hue));
            // Big hits come from both sides at once and collide.
            if h.kick > 0.8 && self.kicks % 4 == 1 {
                self.waves.push(w(23.0, 3.0, hue + 0.5));
            }
        }
        if h.snare > 0.0 {
            let dir = if self.rng.next() < 0.5 { 1.0 } else { -1.0 };
            self.slashes.push(Slash { age: 0.0, dir, hue: 0.25, power: h.snare });
        }
    }

    fn hits_ripples(&mut self, h: &Hits) {
        let drops = [(h.kick, 0.0, 9.0, 0.9, 1.6), (h.snare, 0.33, 12.0, 0.6, 1.0), (h.hat * 0.6, 0.66, 14.0, 0.45, 0.6)];
        for (power, hue, speed, width, life) in drops {
            if power > 0.0 {
                let (x, y) = self.random_key();
                self.waves.push(Wave { x, y, age: 0.0, power, hue: hue + self.rng.next() * 0.1, speed, width, life });
            }
        }
    }

    fn hits_comets(&mut self, h: &Hits, mid: f32) {
        let speed = 14.0 + 22.0 * mid;
        if h.kick > 0.0 {
            for _ in 0..1 + (h.kick > 0.75) as usize {
                let y = (self.rng.next() * 6.0).floor().min(5.0) + if self.rng.next() < 0.5 { 0.0 } else { 0.5 };
                let right = self.rng.next() < 0.5;
                let (x, vx) = if right { (-2.0, speed) } else { (24.0, -speed) };
                let hue = self.rng.next() * 0.5;
                self.comets.push(Comet { x, y, vx, vy: 0.0, hue, power: h.kick, age: 0.0 });
            }
        }
        if h.snare > 0.0 {
            // Up the board from a random key column.
            let x = self.rng.next() * 22.0;
            self.comets.push(Comet { x, y: 7.0, vx: 0.0, vy: -speed * 0.6, hue: 0.5, power: h.snare, age: 0.0 });
        }
    }

    fn hits_fire(&mut self, h: &Hits, bass: f32, dt: f32) {
        // Feed the bottom row, more on kicks; heat rises and cools.
        let feed = 0.2 + 1.0 * bass * bass + 1.4 * h.kick;
        let t = self.t;
        for x in 0..FW {
            // Separate tongues of flame that wander along the bottom.
            let xf = x as f32;
            let tongue = ((xf * 0.45 + t * 1.7).sin() * (xf * 0.23 - t * 1.1).cos()).max(0.0);
            let flicker = 0.6 + 0.8 * self.rng.next();
            let i = (FH - 1) * FW + x;
            self.heat[i] = (self.heat[i] * 0.3 + feed * (0.15 + 1.9 * tongue) * flicker * 0.7).min(1.6);
        }
        let rise = (dt * 60.0).min(3.0);
        let cool = 0.16 + 0.10 * (1.0 - bass);
        for y in 0..FH - 1 {
            for x in 0..FW {
                let below = (y + 1) * FW;
                let l = self.heat[below + (x + FW - 1) % FW];
                let m = self.heat[below + x];
                let r = self.heat[below + (x + 1) % FW];
                let up = (l + 6.0 * m + r) / 8.0 - cool * (0.3 + self.rng.next() * 1.4);
                let i = y * FW + x;
                self.heat[i] += (up.max(0.0) - self.heat[i]) * (0.5 * rise).min(1.0);
            }
        }
        if h.snare > 0.0 {
            // A burst of sparks shooting up.
            for _ in 0..3 {
                let x = (self.rng.next() * FW as f32) as usize % FW;
                self.heat[(FH - 2) * FW + x] = 1.6;
            }
        }
    }

    fn fire_at(&self, x: f32, y: f32) -> Rgb {
        let gx = (((x + 1.5) * 2.0) as usize).min(FW - 1);
        let gy = ((y + 1.0) as usize).min(FH - 1);
        let t = self.heat[gy * FW + gx].clamp(0.0, 1.6) / 1.6;
        // Black, deep colour, bright colour, white-hot.
        let (deep, hot) = match &self.cover {
            Some(_) => (self.pal(0.0), self.pal(0.5)),
            None => (Rgb(0.9, 0.05, 0.0), Rgb(1.0, 0.55, 0.0)),
        };
        if t < 0.35 {
            deep.scale(t / 0.35 * 0.7)
        } else if t < 0.75 {
            deep.scale(0.7).mix(hot, (t - 0.35) / 0.4)
        } else {
            hot.mix(Rgb(1.0, 0.95, 0.7), (t - 0.75) / 0.25).scale(1.0 + (t - 0.75) * 2.0)
        }
    }

    fn aurora_at(&self, x: f32, y: f32, bass: f32, mid: f32) -> Rgb {
        let t = self.t;
        let kick = self.kick_glow;
        let mut c = Rgb(0.0, 0.0, 0.0);
        for (i, (speed, freq, off)) in [(0.23f32, 0.31f32, 0.0f32), (-0.17, 0.47, 0.33), (0.11, 0.21, 0.66)].into_iter().enumerate() {
            let sway = (t * 0.4 + i as f32 * 2.1).sin() * 2.0 + kick * (x * 0.6 + t * 9.0).sin() * 0.8;
            let band = ((x + sway) * freq + t * speed * 6.0).sin() * 0.5 + 0.5;
            let curtain = band.powi(6);
            // Brightest high up, fading toward the space bar.
            let fall = (1.0 - y / 7.0).max(0.0).powf(0.8);
            c.add(self.pal(off + x * 0.01).scale(curtain * fall));
        }
        c.scale(0.25 + 0.6 * mid + 0.4 * bass * bass + 0.8 * kick)
    }

    fn water_at(&self, x: f32, y: f32, bass: f32, mid: f32) -> Rgb {
        let t = self.t;
        let n = ((x * 0.5 + t * 0.7).sin() * (y * 0.9 - t * 0.5).cos() * 0.5 + 0.5).powi(3);
        self.pal(0.55 + n * 0.1).scale(n * (0.04 + 0.2 * bass * bass + 0.08 * mid))
    }

    /// The bed under the hits: two colours flowing across the keys, glowing
    /// brighter with the bass and mids, with dark gaps so hits stand out.
    fn field(&self, x: f32, y: f32, bass: f32, mid: f32) -> Rgb {
        let t = self.t;
        let wx = x * 0.32 + (y * 0.7 + t * 0.6).sin() * 0.9;
        let wy = y * 0.45 + (x * 0.25 - t * 0.45).cos() * 0.8;
        let n = ((wx + t * 0.5).sin() * (wy - t * 0.35).cos() + (wx * 0.6 - wy * 1.3 + t * 0.8).sin()) * 0.25 + 0.5;
        let n = n.clamp(0.0, 1.0);
        let col = self.pal(n * 0.18).mix(self.pal(0.5), (n - 0.5).max(0.0) * 1.2);
        let lit = 0.05 + 0.40 * bass * bass + 0.15 * mid;
        col.scale(n * n * n * lit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone_burst(rate: u32, f: f32, n: usize, amp: f32) -> Vec<f32> {
        (0..n).map(|i| (2.0 * PI * f * i as f32 / rate as f32).sin() * amp).collect()
    }

    #[test]
    fn every_bitmap_cell_is_a_real_key_once() {
        let p = key_positions();
        let mut seen = [false; KEYS];
        for &(i, x, y) in &p {
            assert!(i < KEYS && !seen[i], "{i}");
            seen[i] = true;
            assert!((0.0..=23.0).contains(&x) && (0.0..=5.5).contains(&y));
        }
        // A full-size board: 104 keys on the grid (G keys and logo extra).
        assert_eq!(p.len(), 104);
    }

    #[test]
    fn fft_finds_a_tone() {
        let mut re = tone_burst(48_000, 48_000.0 / 2048.0 * 40.0, 2048, 1.0);
        let mut im = vec![0.0; 2048];
        fft(&mut re, &mut im);
        let mag: Vec<f32> = (0..1024).map(|i| re[i].hypot(im[i])).collect();
        let top = (0..1024).max_by(|a, b| mag[*a].total_cmp(&mag[*b])).unwrap();
        assert_eq!(top, 40);
    }

    #[test]
    fn a_kick_after_quiet_sends_a_wave_that_lights_far_keys_later() {
        let rate = 48_000;
        let mut s = Show::default();
        let quiet = vec![0.0f32; WIN];
        for _ in 0..30 {
            s.step(&quiet, rate, 1.0 / 60.0);
        }
        let (dark, _) = s.step(&quiet, rate, 1.0 / 60.0);
        assert!(dark.bitmap.chunks(4).all(|p| p[0] < 60 && p[1] < 60 && p[2] < 60), "silence stays dim");
        // A 60 Hz thump.
        let kick = tone_burst(rate, 60.0, WIN, 0.9);
        let (_, h) = s.step(&kick, rate, 1.0 / 60.0);
        assert!(h.kick > 0.0, "{h:?}");
        // The wave starts at one place and reaches the far side later: at
        // some frame many keys are bright and others still dark (per key,
        // not all at once).
        let mut mixed = false;
        for _ in 0..40 {
            let (f, _) = s.step(&kick, rate, 1.0 / 60.0);
            let lum: Vec<u32> = f.bitmap.chunks(4).map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32).collect();
            let keys: Vec<u32> = key_positions().iter().map(|&(i, _, _)| lum[i]).collect();
            let bright = keys.iter().filter(|&&v| v > 300).count();
            let dim = keys.iter().filter(|&&v| v < 120).count();
            if bright > 5 && dim > 5 {
                mixed = true;
            }
        }
        assert!(mixed, "keys should light individually, not all together");
    }

    #[test]
    fn a_visualizers_own_frames_take_over_and_hand_back() {
        let dark = || Frame { bitmap: [0; KEYS * 4], extra: [[0; 3]; EXTRA] };
        let mut own = [0u8; LIGHTS];
        own[5 * 3] = 200; // red on slot 5
        own[(KEYS + 1) * 3 + 2] = 255; // blue on G2
        let mut m = Matched::default();
        let mut f = dark();
        m.apply(&mut f, None, 1.0 / 60.0);
        assert!(f.bitmap.iter().all(|b| *b == 0));
        for _ in 0..60 {
            f = dark();
            m.apply(&mut f, Some(&own), 1.0 / 60.0);
        }
        assert_eq!(&f.bitmap[20..23], &[0, 0, 200], "blue, green, red");
        assert_eq!(f.extra[1], [0, 0, 100]);
        for _ in 0..60 {
            f = dark();
            m.apply(&mut f, None, 1.0 / 60.0);
        }
        assert!(f.bitmap.iter().all(|b| *b == 0), "the light show is back");
    }

    #[test]
    fn hats_spark_single_keys() {
        let rate = 48_000;
        let mut s = Show::default();
        let quiet = vec![0.0f32; WIN];
        for _ in 0..30 {
            s.step(&quiet, rate, 1.0 / 60.0);
        }
        let hat = tone_burst(rate, 10_000.0, WIN, 0.3);
        let (_, h) = s.step(&hat, rate, 1.0 / 60.0);
        assert!(h.hat > 0.0, "{h:?}");
        assert!(s.spark.iter().filter(|&&v| v > 0.7).count() >= 2);
    }

    #[test]
    fn every_look_lights_keys_and_cover_colours_lead() {
        let rate = 48_000;
        let kick = tone_burst(rate, 60.0, WIN, 0.9);
        let quiet = vec![0.0f32; WIN];
        for look in LOOKS.into_iter().chain([Style::Mix]) {
            let mut s = Show::new(look);
            s.set_cover(Some(vec![0.0, 0.66]));
            let mut lit = 0;
            for f in 0..240 {
                let a = if f % 28 < 4 { &kick } else { &quiet };
                let (fr, _) = s.step(a, rate, 1.0 / 60.0);
                lit = lit.max(fr.bitmap.chunks(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 200).count());
            }
            assert!(lit > 5, "{look:?} lit only {lit} keys");
        }
        // With a red and blue cover, the palette stays red or blue.
        let mut s = Show::new(Style::Shockwave);
        s.set_cover(Some(vec![0.0, 0.66]));
        for off in [0.0, 0.25, 0.5, 0.75] {
            let c = s.pal(off);
            assert!(c.1 < 0.6, "no green in a red/blue palette: {off}");
        }
    }
}


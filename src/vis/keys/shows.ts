// Keyboard shows made for one visualizer each. They read the running visualizer's own
// state (where its flowers are being sewn, which way its eye looks, which magnet just
// fired), so the keys do what the screen does, at the same moment. They aren't a copy
// of the picture's pixels: a hundred keys show a scaled-down picture badly, so each
// one is redrawn for a keyboard.
//
// To give another visualizer one: write a KeyShow here and add it to KEY_SHOWS under
// the visualizer's name.
import type { AudioFrame } from "../originals/dsp";
import { Board, KEYS, keyAt, RGB } from "./board";

/** The running visualizer (its state is untyped, see originals/*.ts). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Viz = any;

export interface KeyShow {
  /** Called after each step of the visualizer. asp: its picture's width / height. */
  frame(b: Board, viz: Viz, a: AudioFrame, t: number, dt: number, asp: number): void;
}

const { abs, sin, cos, exp, floor, hypot, max, min, PI, atan2 } = Math;
const TAU = PI * 2;
const clamp = (x: number, a = 0, b = 1) => min(b, max(a, x));
const smooth = (a: number, b: number, x: number) => {
  const t = clamp((x - a) / (b - a));
  return t * t * (3 - 2 * t);
};
const mix = (a: ArrayLike<number>, b: ArrayLike<number>, t: number): RGB => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
const fract = (x: number) => x - floor(x);
const hash = (x: number, y: number) => fract(sin(x * 127.1 + y * 311.7) * 43758.5453);
const noise = (x: number, y: number) => {
  const i = floor(x);
  const j = floor(y);
  const f = smooth(0, 1, x - i);
  const g = smooth(0, 1, y - j);
  const top = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * f;
  const bot = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * f;
  return top + (bot - top) * g;
};
/** Closed loop of colours, h = 0..1 once round (as the visualizers' own pal()). */
const loop = (cs: RGB[], h: number): RGB => {
  const p = fract(h) * cs.length;
  const i = floor(p) % cs.length;
  return mix(cs[i], cs[(i + 1) % cs.length], smooth(0, 1, p - floor(p)));
};
/** Lights look pale where a screen doesn't: push a colour away from grey. */
const vivid = (c: ArrayLike<number>, k = 0.6): RGB => {
  const m = min(c[0], c[1], c[2]) * k;
  return [c[0] - m, c[1] - m, c[2] - m];
};

/** Colours laid down on the keys that stay there until something covers them. */
class Cloth {
  readonly col = KEYS.map((): RGB => [0, 0, 0]);
  /** 1 just laid .. 0 old. */
  readonly fresh = new Float32Array(KEYS.length);
  private sum = new Float32Array(KEYS.length * 4);

  lay(u: number, v: number, c: ArrayLike<number>, w = 1) {
    const i = keyAt(u, v);
    if (i < 0) return -1;
    this.sum[i * 4] += c[0] * w;
    this.sum[i * 4 + 1] += c[1] * w;
    this.sum[i * 4 + 2] += c[2] * w;
    this.sum[i * 4 + 3] += w;
    return i;
  }
  /** Take in what was laid this step. hold: how much it takes to cover a key. */
  settle(dt: number, hold: number, fade: number) {
    for (let i = 0; i < KEYS.length; i++) {
      const w = this.sum[i * 4 + 3];
      if (w > 0) {
        const c = [this.sum[i * 4] / w, this.sum[i * 4 + 1] / w, this.sum[i * 4 + 2] / w];
        this.col[i] = mix(this.col[i], c, 1 - exp(-w / hold));
      }
      this.fresh[i] *= exp(-dt / fade);
    }
    this.sum.fill(0);
  }
}

/** Thread Garden: the same stitches, sewn key by key. A white needle point leads each
 *  thread, new stitches gleam, and the lamp's sheen slides over the silk. */
class ThreadKeys implements KeyShow {
  private cloth = new Cloth();
  frame(b: Board, z: Viz, a: AudioFrame, _t: number, dt: number, asp: number) {
    const uv = (x: number, y: number): [number, number] => [(x / z.ww - 0.5) * z.k + 0.5, (y / z.wh - 0.5) * z.k + 0.5];
    (z.sewn as [number, number, number, number, number, RGB][]).forEach(([x0, y0, x1, y1, , c], n) => {
      const ground = n < z.sewnGround;
      for (const f of ground ? [0.5] : [0.1, 0.5, 0.9]) {
        const i = this.cloth.lay(...uv(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f), vivid(c), ground ? 0.5 : 1);
        if (i >= 0 && !ground) this.cloth.fresh[i] = 1;
      }
    });
    this.cloth.settle(dt, 6, 0.45);
    const lx = asp * (0.5 + 0.42 * sin(z.lamp * 0.8));
    const ly = 0.55 + 0.4 * cos(z.lamp * 0.53);
    KEYS.forEach((k, i) => {
      const px = k.u * asp;
      const d = hypot(px - lx, (k.v - ly) * 0.7);
      let light = 0.22 + 0.75 * exp(-d * d * 3.2) + 0.25 * a.kick;
      // Hits snap the cloth: a fold of light runs out from where the flower is.
      for (const r of z.rips) {
        const x = hypot(px - r.x, k.v - r.y) - r.r;
        light += 1.5 * min(1, r.a) * exp(-x * x * 90);
      }
      const f = this.cloth.fresh[i];
      const c = this.cloth.col[i];
      b.add(i, c, (light + 1.5 * f) * (1 - 0.65 * a.sil));
    });
    for (const h of z.heads) {
      if (!h.last || h.i >= h.list.length) continue;
      const i = keyAt(...uv(h.last[2], h.last[3]));
      if (i >= 0) b.add(i, [1, 1, 1], 1.6);
    }
  }
}

/** Wet Oil: every brush stroke crosses the keys it crosses on the canvas. Loaded strokes
 *  land wet and bright; the palette knife scrapes whole slabs of the next picture across. */
class OilKeys implements KeyShow {
  private cloth = new Cloth();
  frame(b: Board, z: Viz, a: AudioFrame, _t: number, dt: number, asp: number) {
    for (const s of z.laid as { x: number; y: number; a: number; w: number; c: RGB; body: number; knife: number }[]) {
      const heavy = s.knife || (s.body >= 1.2 && s.w > 0.015);
      for (const o of heavy ? [-0.9, 0, 0.9] : [0]) {
        const i = this.cloth.lay((s.x - sin(s.a) * s.w * o) / asp, s.y + cos(s.a) * s.w * o, vivid(s.c, 0.85), s.knife ? 14 : heavy ? 5 : 1);
        if (i >= 0 && heavy) this.cloth.fresh[i] = max(this.cloth.fresh[i], s.knife ? 1 : 0.75);
      }
    }
    this.cloth.settle(dt, 5, 0.4);
    const lx = asp * (0.5 + 0.75 * cos(z.lamp * 0.7 + 2.2));
    const ly = 0.62 + 0.7 * sin(z.lamp * 0.7 + 2.2);
    KEYS.forEach((k, i) => {
      const f = this.cloth.fresh[i];
      const px = k.u * asp;
      const d2 = (px - lx) ** 2 + (k.v - ly) ** 2;
      let light = 0.16 + 0.42 * exp(-d2 * 2.2) + 0.3 * a.kick + 2 * f;
      // The new picture spreads out from where the knife hit: its edge is wet.
      if (z.sweep > 0) light += 0.9 * exp(-(((hypot(px - z.cx, k.v - z.cy) - z.sweep) / 0.09) ** 2));
      b.add(i, this.cloth.col[i], light * (1 - 0.6 * a.sil));
      b.add(i, [1, 0.96, 0.88], 0.15 * f * f);
    });
  }
}

/** Cuttlefish: every key is a pigment sac, and the number pad is the eye. It looks where
 *  the eye on screen looks, blinks when it blinks, and its pupil opens on the bass. */
class CuttlefishKeys implements KeyShow {
  private waves: { x: number; y: number; r: number; p: number }[] = [];
  private pat(kind: number, x: number, y: number, flow: number) {
    if (kind === 0) return smooth(-0.25, 0.35, sin(x * 0.75 + y * 1.0 + 2.2 * noise(x * 0.3, y * 0.4) - flow * 2)); // zebra
    if (kind === 1) {
      // eyespots
      const i = floor(x / 5);
      const cx = i * 5 + 2.5 + sin(flow + i * 2.4);
      const cy = 2.7 + 1.3 * sin(flow * 0.8 + i * 1.9);
      const d = hypot(x - cx, (y - cy) * 1.1);
      return max(smooth(0.9, 0.3, d), smooth(0.7, 0.2, abs(d - 2.3 - 0.3 * sin(flow * 2 + i))));
    }
    if (kind === 2) return smooth(-0.1, 0.6, sin(hypot(x - 20.5, y - 3.5) * 0.85 - flow * 4)); // passing clouds
    return smooth(0.42, 0.62, noise(x * 0.42 - flow * 0.9, y * 0.55 + flow * 0.4)); // flame mottle
  }
  frame(b: Board, z: Viz, a: AudioFrame, t: number, dt: number, asp: number) {
    for (const s of z.fired as number[][]) {
      // A slam starts its wave from the eye itself.
      if (s[3] > 0) this.waves.push({ x: 20.5, y: 3.5, r: 2, p: 1.3 });
      else this.waves.push({ x: (s[0] / asp) * 24.25 - 1.75, y: (1 - s[1]) * 6.5 - 0.5, r: 0, p: s[2] > 0.02 ? 1 : 0.35 });
    }
    for (const w of this.waves) w.r += dt * 15;
    this.waves = this.waves.filter((w) => w.r < 26).slice(-6);
    const m = z.mx * z.mx * (3 - 2 * z.mx);
    KEYS.forEach((k, i) => {
      const shut = 1 - z.lid;
      const dx = (k.x - 20.5) / 2.1;
      const dy = (3.5 - k.y) / 2.3;
      const eye = k.x > 18.5 && k.y > 1;
      if (eye && abs(dy) < 0.12 + shut) {
        // The pupil: a dark slot, a glowing gold rim, then hot pink out to the lids.
        const gx = dx - z.g[0] * 1.7;
        const gy = dy - z.g[1] * 1.8;
        const pd = max(abs(gx) - 0.3 - 0.3 * z.pu, abs(gy) - 0.1 - 0.4 * z.pu);
        const rim = exp(-max(0, pd - 0.25) * 6);
        const c = mix([0.8, 0.0, 0.3], [1.5, 0.62, 0.0], rim);
        b.add(i, c, smooth(-0.02, 0.14, pd) * (0.55 + 0.8 * rim + 0.7 * a.kick));
        return;
      }
      // Under the pigment: shifting mother-of-pearl.
      const film = noise(k.x * 0.22 + t * 0.1, k.y * 0.4) * 1.3 + z.hue + a.cent * 0.35;
      const pearl = loop([[0, 0.55, 0.65], [0, 0.12, 0.9], [0.85, 0.06, 0.6], [0.05, 0.9, 0.5]], film);
      const p = eye ? 1 : this.pat(z.pat, k.x, k.y, z.flow) * (1 - m) + this.pat(z.pat2, k.x, k.y, z.flow) * m;
      const live = 1 - 0.75 * a.sil;
      let c = mix(pearl.map((v) => v * (0.22 + 0.4 * a.mid)), [0.2 + 0.25 * a.sub, 0.0, 0.03], p * live);
      // Single sacs twitch on the hi-hats.
      if (hash(k.slot, floor(t * 14)) < a.high * 0.12) c = mix(c, [0.3, 1.3, 1.1], 0.8);
      for (const w of this.waves) {
        const x = hypot(k.x - w.x, (k.y - w.y) * 1.2) - w.r;
        const fade = min(1, w.p * exp(-w.r * 0.07));
        if (x < 0 && x > -4) c = mix(c, [1.0, 0.38, 0.0], 0.8 * exp(x * 1.1) * fade); // golden wake
        c = mix(c, [2.2, 0.75, 0.6], exp(-x * x * 3) * fade);
      }
      b.add(i, c, 1 - 0.4 * a.sil);
    });
  }
}

const LOOPS: RGB[] = [[0.03, 0.05, 0.75], [0, 0.45, 1], [0.15, 1, 0.55], [1, 0.55, 0.05], [1, 0.04, 0.12], [0.6, 0, 0.85]];

/** Every Loop Is Linked: a few of the same loops, turned through the same four dimensions,
 *  as threads of light crossing the board. On a hit a white spark runs once round each. */
class LinkedKeys implements KeyShow {
  frame(b: Board, z: Viz, a: AudioFrame, _t: number, _dt: number, asp: number) {
    const turn = (p: number[], i: number, j: number, an: number) => {
      const c = cos(an);
      const s = sin(an);
      [p[i], p[j]] = [c * p[i] - s * p[j], s * p[i] + c * p[j]];
    };
    const best = new Float32Array(KEYS.length);
    const col = KEYS.map((): RGB => [0, 0, 0]);
    const N = 72;
    const camB = 0.5 + 0.35 * sin(z.t * 0.13);
    for (let f = 0; f < z.fam; f++) {
      const ph = TAU * (0.13 + f * 0.31) + z.t * 0.12;
      const lat = -0.86 + (1.72 * (f + 0.5)) / z.fam;
      const ct = clamp(lat + (0.1 + 0.16 * z.wob) * sin(ph * (2 + (f % 3)) + z.t * 0.6 + f * 1.9), -0.985, 0.985);
      const A = Math.sqrt(0.5 + 0.5 * ct);
      const B = Math.sqrt(0.5 - 0.5 * ct);
      for (let n = 0; n < N; n++) {
        const s = (TAU * n) / N;
        const q = [A * cos(s), A * sin(s), B * cos(s + ph), B * sin(s + ph)];
        turn(q, 0, 3, z.a);
        turn(q, 1, 2, z.b);
        turn(q, 2, 3, z.c);
        const d = 1.0001 - q[3];
        const p = [q[0] / d, q[1] / d, q[2] / d];
        turn(p, 0, 2, z.t * 0.11);
        turn(p, 1, 2, camB);
        const dep = p[2] + 1.75 - 0.3 * z.z;
        if (dep < 0.15) continue;
        const x = (0.5 + (p[0] * 0.775) / asp / dep) * 24.25 - 1.75;
        const y = 5.5 - (0.5 + (p[1] * 0.775) / dep) * 6.5 + 0.5;
        if (x < -3 || x > 24 || y < -1.5 || y > 7) continue;
        const near = exp(-max(dep - 1, 0) * 0.45);
        const w = fract(s / TAU - z.pl + f * 0.13 + 0.5) - 0.5;
        const spark = exp(-w * w * 200) * (1 - z.pl);
        const c = mix(loop(LOOPS, z.hue + (f / z.fam) * 0.85 + 0.06 * sin(s)), [1.3, 1.3, 1.3], 0.75 * spark);
        KEYS.forEach((k, i) => {
          const dx = k.x - x;
          const dy = k.y - y;
          if (abs(dx) > 2 || abs(dy) > 2) return;
          // The nearest loop wins a key, so crossings stay two threads, not a mix.
          const g = exp(-(dx * dx + dy * dy) * 1.7) * near * (0.75 + 0.35 * a.kick + 2.2 * spark);
          if (g > best[i]) {
            best[i] = g;
            col[i] = c;
          }
        });
      }
    }
    KEYS.forEach((_, i) => b.add(i, col[i], best[i] * 1.25 * (1 - 0.5 * a.sil)));
  }
}

const PELT: RGB[] = [[0.02, 0.02, 0.28], [0.32, 0, 0.8], [1, 0.02, 0.36], [1, 0.3, 0], [1, 0.68, 0.22], [0, 0.6, 0.55]];
const FW = 27;
const FH = 8;

/** Fur Without an Animal: the keys are the coat. Each has a direction it's combed in, which
 *  gives its colour; every kick twists a handful into a whorl and silence strokes it flat. */
class FurKeys implements KeyShow {
  // The coat's direction as (cos 2a, sin 2a), one per key width (as in fur.ts, much coarser).
  private q = Float32Array.from({ length: FW * FH * 2 }, (_, n) => {
    const i = n >> 1;
    const an = TAU * 1.3 * noise((i % FW) * 0.22 + 3, floor(i / FW) * 0.3);
    return n % 2 ? sin(an) : cos(an);
  });
  private next = new Float32Array(FW * FH * 2);
  frame(b: Board, z: Viz, a: AudioFrame, t: number, dt: number, asp: number) {
    const tx = (z.tw[0] / asp + 0.5) * (FW - 1);
    const ty = (0.5 - z.tw[1]) * (FH - 1);
    const size = 1.6 + z.tw[3] * 11;
    const q = this.q;
    for (let y = 0; y < FH; y++)
      for (let x = 0; x < FW; x++) {
        const at = (i: number, j: number, n: number) => q[(clamp(j, 0, FH - 1) * FW + clamp(i, 0, FW - 1)) * 2 + n];
        const o = (y * FW + x) * 2;
        let c = q[o];
        let s = q[o + 1];
        const relax = min(0.24, dt * 1.6);
        c += (at(x - 1, y, 0) + at(x + 1, y, 0) + at(x, y - 1, 0) + at(x, y + 1, 0) - 4 * q[o]) * relax * 0.5;
        s += (at(x - 1, y, 1) + at(x + 1, y, 1) + at(x, y - 1, 1) + at(x, y + 1, 1) - 4 * q[o + 1]) * relax * 0.5;
        // The kick's twist, and the coat's own slow wandering.
        const g = exp(-((x - tx) ** 2 + (y - ty) ** 2) / (size * size));
        const an = -z.te * 0.5 * g * dt * 30 + (noise(x * 0.35 + t * 0.4, y * 0.5 - t * 0.3) - 0.5) * dt * (0.6 + 6 * a.mid) * (1 - a.sil);
        [c, s] = [c * cos(an) - s * sin(an), c * sin(an) + s * cos(an)];
        c += (cos(0.8) - c) * z.comb * 1.5;
        s += (sin(0.8) - s) * z.comb * 1.5;
        const l = hypot(c, s) || 1;
        const k = 1 + (1 / l - 1) * 0.3;
        this.next[o] = c * k;
        this.next[o + 1] = s * k;
      }
    [this.q, this.next] = [this.next, this.q];
    const li = 0.9 * cos(t * 0.5);
    KEYS.forEach((k, i) => {
      const o = (clamp(floor(k.y + 1), 0, FH - 1) * FW + clamp(floor(k.x + 2), 0, FW - 1)) * 2;
      const an = 0.5 * atan2(this.q[o + 1], this.q[o]);
      // Locks: light and dark strands lying along the coat, gleaming where they face the lamp.
      const lock = 0.5 + 0.5 * sin((-k.x * sin(an) + k.y * cos(an)) * 2.1 + noise(k.x, k.y) * 1.5 + t * (0.6 + a.mid));
      const sheen = abs(cos(an - li)) ** 6;
      const whorl = exp(-((k.x + 2 - tx) ** 2 + (k.y + 1 - ty) ** 2) / (size * size)) * min(1, abs(z.te) * 1.5);
      const h = z.hue + an / PI + 0.08 * lock;
      b.add(i, loop(PELT, h), (0.12 + 0.75 * lock * lock) * (0.5 + 0.6 * a.mid + 0.5 * a.kick) + 1.8 * whorl * (0.4 + 0.6 * lock));
      b.add(i, loop(PELT, h + 0.09), 0.55 * sheen * lock * (0.4 + a.high));
    });
    for (let i = 0; i < b.rgb.length; i++) b.rgb[i] *= 1 - 0.55 * a.sil;
  }
}

/** Ferrofluid Altar: a black board with three magnets under it, the ones on screen. Spikes of
 *  bright metal jump up on every other key around the one that fires, and ring as they settle. */
class FerroKeys implements KeyShow {
  private h = new Float32Array(KEYS.length);
  private vel = new Float32Array(KEYS.length);
  private rings: { x: number; y: number; r: number; p: number }[] = [];
  frame(b: Board, z: Viz, a: AudioFrame, t: number, dt: number) {
    const mag = (z.pos as [number, number][]).map(([x, y], i) => ({ x: (x / 2.4 + 0.5) * 24.25 - 1.75, y: 2.75 - (y + 0.15) * 3.4, s: z.mag[i] as number }));
    if (a.hit > 0) {
      const m = mag[a.beats % 3];
      this.rings.push({ x: m.x, y: m.y, r: 0, p: a.hit });
    }
    for (const r of this.rings) r.r += dt * 22;
    this.rings = this.rings.filter((r) => r.r < 26);
    KEYS.forEach((k, i) => {
      let field = 0;
      for (const m of mag) field += m.s * exp(-(((k.x - m.x) / 4.2) ** 2) - ((k.y - m.y) / 3) ** 2);
      field = min(field, 1.3) * (1 - a.sil);
      // Every other key is a peak, staggered from row to row like the spikes.
      const peak = (floor(k.x) + floor(k.y + 0.6)) % 2 === 0;
      const ex = max(0, field - 0.14);
      const n = 4;
      for (let s = 0; s < n; s++) {
        this.vel[i] += ((ex * (peak ? 1 : 0.12) * (0.8 + 0.4 * a.sub) - this.h[i]) * 170 - this.vel[i] * 9) * (dt / n);
        this.h[i] += this.vel[i] * (dt / n);
      }
      const h = max(0, this.h[i]);
      const film = [0, 0.33, 0.67].map((o) => 0.5 + 0.5 * cos(TAU * (h * 0.9 + a.cent * 1.2 + k.x * 0.02 + o)));
      b.add(i, mix([0.8, 0.9, 1.1], film, 0.5), 3.4 * h * h + 0.45 * h);
      // The red light in the valleys, and a breath of steel so the pool isn't gone in quiet parts.
      b.add(i, [0.95, 0.0, 0.12], ex * (peak ? 0.1 : 0.75 + 1.1 * a.kick));
      b.add(i, [0.1, 0.25, 0.7], 0.07 * noise(k.x * 0.35 + t * 0.5, k.y * 0.6 - t * 0.3) ** 4 * (1 + 2 * a.mid));
      if (h > 0.15 && hash(k.slot, floor(t * 16)) < a.high * 0.25) b.add(i, [1, 1, 1], 0.7);
      for (const r of this.rings) {
        const x = hypot(k.x - r.x, (k.y - r.y) * 1.2) - r.r;
        b.add(i, [0.45, 0.65, 1], 1.1 * r.p * exp(-x * x * 1.4) * exp(-r.r * 0.11));
      }
    });
  }
}

/** Which visualizers have a keyboard show of their own, by their name in the preset list. */
export const KEY_SHOWS: Record<string, new () => KeyShow> = {
  "eSync · Ferrofluid Altar": FerroKeys,
  "eSync · Fur Without an Animal": FurKeys,
  "eSync · Thread Garden": ThreadKeys,
  "eSync · Wet Oil": OilKeys,
  "eSync · Cuttlefish": CuttlefishKeys,
  "eSync · Every Loop Is Linked": LinkedKeys,
};

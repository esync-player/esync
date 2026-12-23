// One shared audio analysis for eSync's own visualizers, run every frame on the same
// audio the player is sending to the speakers (1024 samples a channel, as bytes).
// Every visualizer gets the same meanings, so none of them maps "volume" to "size":
//  kick   0..1 envelope that jumps on each detected beat onset and falls off physically
//  hit    onset strength on the frame of the onset, else 0
//  slam   0..1 on the onset frame when the hit is much harder than the song's usual hits
//  sub/mid/high  attack/release envelopes of the bass, mids and highs, auto-gained
//  cent   spectral centroid (dark 0 .. bright 1)
//  phase  0..1 position between the last two beats; beats = beats so far; period = seconds a beat
//  sil    0 = music, 1 = silence (slow)
//  spec   64 log-spaced bands 40 Hz..16 kHz, 0..1, for shaders that want detail

export interface AudioFrame {
  kick: number;
  hit: number;
  slam: number;
  sub: number;
  mid: number;
  high: number;
  cent: number;
  phase: number;
  sil: number;
  beats: number;
  /** Seconds per beat (median of the recent onset gaps; 0.47 until known). */
  period: number;
  spec: number[];
}

const N = 1024;
/** The player's stream rate is usually 44.1 or 48 kHz; the bands are wide enough
 *  that assuming 44.1 kHz is fine. */
const RATE = 44100;
const BIN = RATE / N;

export function silentFrame(): AudioFrame {
  return { kick: 0, hit: 0, slam: 0, sub: 0, mid: 0, high: 0, cent: 0.5, phase: 1, sil: 1, beats: 0, period: 0.47, spec: new Array(64).fill(0) };
}

/** In-place radix-2 FFT (re, im of length N, a power of two). */
function fft(re: Float32Array, im: Float32Array) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      [re[i], re[j]] = [re[j], re[i]];
      [im[i], im[j]] = [im[j], im[i]];
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const ang = (-2 * Math.PI) / len;
    const wr = Math.cos(ang);
    const wi = Math.sin(ang);
    for (let i = 0; i < n; i += len) {
      let cr = 1;
      let ci = 0;
      for (let k = 0; k < len / 2; k++) {
        const a = i + k;
        const b = a + len / 2;
        const tr = re[b] * cr - im[b] * ci;
        const ti = re[b] * ci + im[b] * cr;
        re[b] = re[a] - tr;
        im[b] = im[a] - ti;
        re[a] += tr;
        im[a] += ti;
        const nr = cr * wr - ci * wi;
        ci = cr * wi + ci * wr;
        cr = nr;
      }
    }
  }
}

const median = (v: number[]) => {
  const s = [...v].sort((a, b) => a - b);
  return s.length ? s[s.length >> 1] : 0;
};

export class LiveDsp {
  private re = new Float32Array(N);
  private im = new Float32Array(N);
  private mag = new Float32Array(N / 2);
  private win = Float32Array.from({ length: N }, (_, i) => 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (N - 1)));
  private prevK: Float32Array | null = null;
  private flux: { t: number; v: number }[] = [];
  private hits: number[] = [];
  /** Loudness at recent onsets (for slam: log flux saturates on big hits, level doesn't). */
  private hitLevels: number[] = [];
  private beatTimes: number[] = [];
  private lastHit = -1;
  private peaks = { sub: 1e-6, mid: 1e-6, high: 1e-6 };
  private specPeak = 1e-3;
  private time = 0;
  private out = silentFrame();
  // Band edges for the 64-band spectrum.
  private edges = Array.from({ length: 65 }, (_, i) => 40 * (16000 / 40) ** (i / 64));

  /** Analyse one block. l, r: unsigned bytes (128 = silence). dt: seconds since the last call. */
  feed(l: Uint8Array, r: Uint8Array, dt: number): AudioFrame {
    dt = Math.min(Math.max(dt, 1 / 240), 0.25);
    this.time += dt;
    const o = this.out;
    let sq = 0;
    for (let i = 0; i < N; i++) {
      const x = ((l[i] ?? 128) + (r[i] ?? 128) - 256) / 256;
      sq += x * x;
      this.re[i] = x * this.win[i];
      this.im[i] = 0;
    }
    fft(this.re, this.im);
    for (let k = 0; k < N / 2; k++) this.mag[k] = (Math.hypot(this.re[k], this.im[k]) / N) * 4;

    const band = (lo: number, hi: number) => {
      let p = 0;
      for (let k = Math.max(1, Math.floor(lo / BIN)); k < Math.min(N / 2, Math.ceil(hi / BIN)); k++) p += this.mag[k] * this.mag[k];
      return Math.sqrt(p);
    };
    const sub = band(30, 110);
    const mid = band(250, 2500);
    const high = band(4000, 14000);
    // Onsets: spectral flux in the kick band.
    const k0 = Math.max(1, Math.floor(40 / BIN));
    const k1 = Math.ceil(150 / BIN);
    const lk = new Float32Array(k1 - k0);
    for (let k = k0; k < k1; k++) lk[k - k0] = Math.log1p(this.mag[k] * 200);
    let flux = 0;
    if (this.prevK) for (let i = 0; i < lk.length; i++) flux += Math.max(0, lk[i] - this.prevK[i]);
    this.prevK = lk;
    // Centroid over 150 Hz..10 kHz.
    let cw = 0;
    let cp = 0;
    for (let k = Math.ceil(150 / BIN); k < Math.min(N / 2, 10000 / BIN); k++) {
      const p = this.mag[k] * this.mag[k];
      cw += k * BIN * p;
      cp += p;
    }
    const cen = cw / (cp + 1e-12);

    // Adaptive onset threshold over the last half second, 250 ms refractory.
    this.flux.push({ t: this.time, v: flux });
    while (this.flux.length && this.time - this.flux[0].t > 0.5) this.flux.shift();
    const fv = this.flux.map((f) => f.v);
    const mean = fv.reduce((a, b) => a + b, 0) / fv.length;
    const std = Math.sqrt(fv.reduce((a, b) => a + (b - mean) * (b - mean), 0) / fv.length);
    const th = median(fv) + 1.5 * std + 0.5;
    let hit = 0;
    let slam = 0;
    if (flux > th && this.time - this.lastHit > 0.25 && sub > 1e-3) {
      this.lastHit = this.time;
      const past = this.hits.length ? this.hits : [flux];
      const level = Math.sqrt(sq / N);
      const typ = median(this.hitLevels);
      slam = this.hitLevels.length >= 8 && typ > 0 ? Math.min(1, Math.max(0, (level / typ - 1.2) / 0.5)) : 0;
      this.hitLevels.push(level);
      if (this.hitLevels.length > 64) this.hitLevels.shift();
      const p90 = [...past].sort((a, b) => a - b)[Math.floor(past.length * 0.9)] ?? flux;
      hit = Math.min(1, flux / Math.max(p90, 1e-6));
      this.hits.push(flux);
      if (this.hits.length > 64) this.hits.shift();
      this.beatTimes.push(this.time);
      if (this.beatTimes.length > 9) this.beatTimes.shift();
      if (this.beatTimes.length >= 5) {
        const gaps = this.beatTimes.slice(1).map((b, k) => b - this.beatTimes[k]);
        o.period = Math.min(1.2, Math.max(0.25, median(gaps)));
      }
      o.beats += 1;
    }

    // Envelopes (rates given per 1/30 s, as in the preview build).
    const rate = (c: number) => 1 - Math.pow(1 - c, dt * 30);
    const env = (y: number, x: number, att: number, rel: number) => y + (x - y) * rate(x > y ? att : rel);
    const agc = (key: "sub" | "mid" | "high", x: number) => {
      this.peaks[key] = Math.max(x, this.peaks[key] * Math.pow(0.997, dt * 30), 1e-6);
      return x / this.peaks[key];
    };
    const rms = Math.sqrt(sq / N);
    const silent = 20 * Math.log10(rms + 1e-9) < -48 ? 1 : 0;
    o.sil = env(o.sil, silent, 0.05, 0.25);
    const gate = 1 - o.sil;
    o.sub = env(o.sub, agc("sub", sub) * gate, 0.55, 0.1);
    o.mid = env(o.mid, agc("mid", mid) * gate, 0.2, 0.05);
    o.high = env(o.high, agc("high", high) * gate, 0.6, 0.18);
    const cn = Math.min(1, Math.max(0, (Math.log2(cen + 1) - Math.log2(300)) / (Math.log2(6000) - Math.log2(300))));
    o.cent = env(o.cent, cn, 0.1, 0.05);
    o.kick = Math.max(o.kick * Math.exp(-dt / 0.22), hit);
    o.hit = hit;
    o.slam = slam;
    const bt = this.beatTimes;
    if (bt.length >= 2) o.phase = Math.min(1, (this.time - bt[bt.length - 1]) / Math.max(bt[bt.length - 1] - bt[bt.length - 2], 0.2));
    else if (bt.length) o.phase = Math.min(1, (this.time - bt[0]) / 0.47);
    else o.phase = 1;

    // 64-band log spectrum, normalised by a slowly falling peak.
    let top = 0;
    for (let j = 0; j < 64; j++) {
      const a = this.edges[j] / BIN;
      const b = this.edges[j + 1] / BIN;
      let m = 0;
      let c = 0;
      for (let k = Math.floor(a); k <= Math.ceil(b) && k < N / 2; k++) {
        m += this.mag[k];
        c++;
      }
      const v = Math.log1p((m / Math.max(c, 1)) * 300);
      o.spec[j] = v;
      top = Math.max(top, v);
    }
    this.specPeak = Math.max(top, this.specPeak * Math.pow(0.995, dt * 30), 1e-3);
    for (let j = 0; j < 64; j++) o.spec[j] = Math.min(1, o.spec[j] / this.specPeak);
    return o;
  }
}

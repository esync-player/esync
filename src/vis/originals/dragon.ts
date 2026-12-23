// SILK DRAGON: an embroidered dragon that swims through the cloth. The sky behind it is sewn
// once, stitch by stitch, into persistent buffers (see thread.js); the dragon is about 6,000
// live stitches fixed to its own body, re-laid every frame along the path its head has flown,
// so scales, belly, mane and claws keep their silk direction and flash as it turns.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import { POST_FS } from "./post";
import { THREADKIT } from "./thread";
const T = THREADKIT, { hex, mix, ramp } = T;
const COPY = 'uniform sampler2D tA;void main(){O=texelFetch(tA,ivec2(gl_FragCoord.xy),0);}';
const SCALE = [['#5a0010', '#c2061f', '#ff3a1e', '#ffc23a'], ['#003a4a', '#00808a', '#1fd0a0', '#f0f07a'], ['#2a0a6a', '#7a1fd0', '#ff4fb8', '#ffe0a0']].map(p => p.map(hex));
const GOLD = ['#8a4a00', '#e08a0a', '#ffc83a', '#fff2b0'].map(hex), FIRE = ['#ff2a0a', '#ff7a0a', '#ffc81e', '#fff8c8'].map(hex);
const MANE = [['#0a4a9a', '#0fa0d0', '#8af0ff'], ['#c2123a', '#ff5a2a', '#ffd07a'], ['#0a8a5a', '#6ae07a', '#f8ffa0']].map(p => p.map(hex));
const CLOUD = [['#2a1a8a', '#4a5ae0', '#9ac0ff', '#f4faff'], ['#7a0f5a', '#e03a8a', '#ff9ac0', '#fff0f4'], ['#0a4a5a', '#12a0a0', '#8af0d0', '#f8fff0'], ['#8a3a00', '#ff8a1e', '#ffd06a', '#fff8e0']].map(p => p.map(hex));
const NIGHT = ['#0a0c4a', '#062a6a', '#07506e', '#2a1078', '#5a0f6a'].map(hex);
// The base that Dragon Parade builds on; not listed as a visualizer of its own.
export const dragon = {
  title: 'Silk Dragon', keeps: ['col', 'dir'],
  setup(E) {
    const k = this.k = 1.10; this.ww = Math.round(E.W * k); this.wh = Math.round(E.H * k); this.H = this.wh; this.asp = this.ww / this.wh;
    for (const b of ['col', 'dir', 'col2', 'dir2']) E.buffer(b, this.ww, this.wh); E.buffer('scn', E.W, E.H);
    E.program('sewc', T.SEWC, T.VS, T.ATTR); E.program('sewd', T.SEWD, T.VS, T.ATTR); E.program('show', T.SHOW); E.program('final', T.FINAL); E.program('copy', COPY);
    let s = 9; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.S = E.H / 720; this.rips = []; this.jobs = []; this.lamp = 1; this.slack = 0; this.skin = 0; this.mixk = 9; this.pulse = []; this.fire = 0; this.since = 0; this.flames = [];
    this.fit = Math.max(.62, Math.min(1, this.asp / 1.5)); this.len = 3.5 * this.fit;
    // flight: head follows a slow figure that visits the whole cloth
    this.ph = 0; this.tr = []; for (let i = 0; i < 900; i++) this.tr.push(this.path(-i * .0042)); this.ph = 0; this.jaw = 0; this.first = true;
    this.build();
  },
  path(p) { const a = this.asp; return [a * (.5 + .34 * Math.sin(p * 1.9 + .6) + .055 * Math.sin(p * 5.1)), .5 + .26 * Math.sin(p * 2.9 + 1.9) + .045 * Math.cos(p * 6.3)]; },
  /** Body stitches in body coordinates: s = 0 (neck) .. 1 (tail tip), v = -1 .. 1 across. */
  build() {
    const r = this.rnd, B = this.body = [], rows = 92;
    for (let i = rows - 1; i >= 0; i--) { const s = (i + .5) / rows, m = 7;
      for (let j = 0; j < m; j++) { const v = ((j + (i % 2 ? .5 : 0)) / (m - .5)) * 1.62 - .62; if (v > 1.02) continue;    // scales on the back and flank
        for (let k = 0; k < 5; k++) { const o = (k - 2) / 2; const L = .0125 - .0042 * o * o; B.push({ s0: s - .0030, s1: s - .0030 + L * .62, v0: v + o * .045, v1: v + o * .090, w: .0066, t: .05 + .10 * r(), e: r() }, { s0: s - .0030 + L * .50, s1: s - .0030 + L, v0: v + o * .085, v1: v + o * .118, w: .0066, t: .56 + .24 * (1 - Math.abs(o)) + .14 * r(), e: r() }); }
        B.push({ s0: s + .0070, s1: s + .0112, v0: v - .09, v1: v + .02, w: .0036, gold: 1, e: r() }, { s0: s + .0112, s1: s + .0070, v0: v + .02, v1: v + .13, w: .0036, gold: 1, e: r() }); }
      for (let k = 0; k < 4; k++) B.push({ s0: s - .0040 + k * .0024, s1: s - .0015 + k * .0024, v0: -1.02, v1: -.60, w: .0060, belly: 1, e: k / 4 }); }
  },
  prof(s) { return .060 * this.fit * (s < .10 ? .72 + 2.8 * s : 1) * Math.pow(Math.max(0, 1 - Math.pow(s, 2.3)), .75) + .0035; },
  spine() { // resample the flown path into even steps, add the swimming wave
    const n = 260, P = [], st = this.len / n; let acc = 0, j = 0, p = this.tr[0]; P.push(p);
    for (let i = 1; i <= n; i++) { let need = st; while (j < this.tr.length - 1) { const q = this.tr[j + 1], d = Math.hypot(q[0] - p[0], q[1] - p[1]); if (d >= need) { p = [p[0] + (q[0] - p[0]) * need / d, p[1] + (q[1] - p[1]) * need / d]; break; } need -= d; p = q; j++; } P.push(p); }
    const Q = P.map((q, i) => { const A = P[Math.max(0, i - 3)], B = P[Math.min(n, i + 3)], a = Math.atan2(A[1] - B[1], A[0] - B[0]), s = i / n, o = (.020 + .030 * this.slack) * this.fit * Math.min(1, s * 6) * Math.sin(s * 21 - this.t * 4.2); return [q[0] - Math.sin(a) * o, q[1] + Math.cos(a) * o]; });
    this.sp = Q.map((q, i) => { const A = Q[Math.max(0, i - 2)], B = Q[Math.min(n, i + 2)]; return [q[0], q[1], Math.atan2(B[1] - A[1], B[0] - A[0])]; }); this.n = n;
  },
  at(s, v) { const u = Math.max(0, Math.min(.9999, s)) * this.n, i = Math.floor(u), g = u - i, A = this.sp[i], B = this.sp[i + 1], w = this.prof(s) * v; let d = B[2] - A[2]; d = Math.atan2(Math.sin(d), Math.cos(d)); const a = A[2] + d * g; return [(A[0] + (B[0] - A[0]) * g + Math.sin(a) * w), (A[1] + (B[1] - A[1]) * g - Math.cos(a) * w), a]; },
  /** Which side of the body is the back: the back faces up, blended through turns. */
  dragon(out) {
    const H = this.H, sk = SCALE[this.skin], old = SCALE[this.prev ?? 0], put = (p, q, w, c) => out.push([p[0] * H, p[1] * H, q[0] * H, q[1] * H, w * H, c]);
    // when it turns, the roll starts at the head and twists its way down to the tail
    const F = s => { const x = this.want * Math.max(-1, Math.min(1, (this.front - s) / .035)); return Math.abs(x) < .5 ? (x < 0 ? -.5 : .5) : x; }, f = F(0);
    const glow = s => { let g = 0; for (const p of this.pulse) g += p.a * Math.exp(-(((s - p.s) / .045) ** 2)); return g; };
    const palAt = s => s < this.mixk ? sk : old;
    // shadow on the cloth
    const L = [.022, -.034]; for (let i = 0; i < 90; i++) { const s = i / 90; for (const v of [-.6, 0, .6]) { const p = this.at(s, v), q = this.at(Math.min(1, s + .016), v); put([p[0] + L[0], p[1] + L[1]], [q[0] + L[0], q[1] + L[1]], this.prof(s) * .75, [.004, .004, .020]); } }
    // legs behind and before the body
    const leg = (s, side, ph) => { const f = F(s) < 0 ? -1 : 1; const b = this.at(s, side * .5 * f), a = b[2] + side * f * -1.05 + .45 * Math.sin(this.t * 4 + ph), k = this.fit, sw = .5 * Math.sin(this.t * 4 + ph + 1);
      const kn = [b[0] + Math.cos(a) * .085 * k, b[1] + Math.sin(a) * .085 * k], a2 = a + side * f * (1.2 + sw), ft = [kn[0] + Math.cos(a2) * .070 * k, kn[1] + Math.sin(a2) * .070 * k], P = palAt(s);
      const limb = (A, B, w0, w1) => { const an = Math.atan2(B[1] - A[1], B[0] - A[0]), n = 13; for (let i = 0; i < n; i++) { const g = i / (n - 1), w = w0 + (w1 - w0) * g, x = A[0] + (B[0] - A[0]) * g, y = A[1] + (B[1] - A[1]) * g; put([x - Math.sin(an - .5) * w, y + Math.cos(an - .5) * w], [x + Math.sin(an - .5) * w, y - Math.cos(an - .5) * w], .0085 * k, ramp(P, .35 + .4 * ((i * .37) % 1) + .5 * glow(s))); } };
      limb(b, kn, .030 * k, .019 * k); limb(kn, ft, .020 * k, .012 * k);
      for (let i = 0; i < 4; i++) { const c = a2 + (i - 1.5) * .52, m = [ft[0] + Math.cos(c) * .024 * k, ft[1] + Math.sin(c) * .024 * k], t = [m[0] + Math.cos(c + .5 * side * f) * .026 * k, m[1] + Math.sin(c + .5 * side * f) * .026 * k]; put(ft, m, .011 * k, ramp(P, .7)); put(m, t, .0065 * k, GOLD[3]); }
      for (let i = 0; i < 6; i++) { const c = a + Math.PI + .9 * side * f + (i - 2.5) * .16; put(kn, [kn[0] + Math.cos(c) * (.05 + .012 * (i % 3)) * k, kn[1] + Math.sin(c) * (.05 + .012 * (i % 3)) * k], .006 * k, ramp(MANE[this.skin], i / 6)); } };
    if (!this.carried) { leg(.62, 1, 2.2); leg(.23, 1, 0); }
    // dorsal fin: satin flames along the back
    for (let i = 74; i >= 1; i--) { const s = .035 + i / 74 * .93, f = F(s), h = (.75 + .55 * Math.sin(i * 1.9)) * (.55 + .35 * this.slack), p = this.at(s, .85 * f), a = p[2] + f * -1.0 + .22 * Math.sin(s * 30 - this.t * 6), w = this.prof(s) * h, M = MANE[this.skin], g = glow(s); for (let k = 0; k < 5; k++) { const b = this.at(s + (k - 2) * .0024, .85 * f), l = w * (1 - .16 * Math.abs(k - 2)) * 1.15; put(b, [b[0] + Math.cos(a) * l, b[1] + Math.sin(a) * l], .0068 * this.fit, mix(ramp(M, .15 + k * .19), GOLD[3], Math.min(1, g))); } }
    // tail flame
    { const p = this.at(.985, 0); for (let i = 0; i < 26; i++) { const g = i / 25 * 2 - 1, a = p[2] + g * .75 + .25 * Math.sin(this.t * 6 + i * .5), l = (.10 + .045 * Math.sin(i * 2.3)) * this.fit * (1 - .4 * g * g); put(p, [p[0] + Math.cos(a) * l, p[1] + Math.sin(a) * l], .0075 * this.fit, ramp(MANE[this.skin], (i * .618) % 1)); } }
    // scales
    for (const q of this.body) { const s = q.s0, f = F(s), P = palAt(s), g = glow(s), a = this.at(q.s0, q.v0 * f), b = this.at(q.s1, q.v1 * f);
      const c = q.belly ? mix(ramp(GOLD, .45 + .5 * q.e), [1, .98, .9], .25) : q.gold ? mix(GOLD[2], GOLD[3], q.e) : ramp(P, (q.t * .92 + .05) * (1 - .30 * Math.max(0, -q.v0)) - .10 * q.v0 * q.v0);
      put(a, b, q.w * this.fit * Math.min(1, .35 + this.prof(s) / this.fit * 11), g > .02 ? mix(c, [1.25, .80, .16], Math.min(.80, g)) : c); }
    if (!this.carried) { leg(.60, -1, .6); leg(.21, -1, 3.4); }
    this.head(put, f);
  },
  head(put, f) {
    const k = this.fit * 1.28, A = this.sp[0], B = this.sp[7], a = Math.atan2(A[1] - B[1], A[0] - B[0]), c = Math.cos(a), s = Math.sin(a), o = [A[0] - c * .02 * k, A[1] - s * .02 * k], P = SCALE[this.skin], M = MANE[this.skin], jaw = this.jaw;
    const at = (x, y) => [o[0] + (x * c + y * f * s * -1) * k, o[1] + (x * s + y * f * c) * k];       // x forward, y up
    // satin(): fill between two curves with parallel stitches
    const satin = (n, lo, hi, w, col) => { for (let i = 0; i < n; i++) { const g = (i + .5) / n; put(at(...lo(g)), at(...hi(g)), w * k, col(g, i)); } };
    const lerp = (p, q, g) => [p[0] + (q[0] - p[0]) * g, p[1] + (q[1] - p[1]) * g], poly = (L, g) => { const u = Math.min(.9999, g) * (L.length - 1), i = Math.floor(u); return lerp(L[i], L[i + 1], u - i); };
    const t = this.t, r01 = i => (i * .618) % 1;
    // mane: two banks of flying silk
    const mane = (n, x0, len) => { for (let i = 0; i < n; i++) { const g = i / (n - 1), y = .070 - .135 * g, l = len + .09 * r01(i * 3) + .05 * this.slack, an = Math.PI + (g - .42) * -1.7 + .22 * Math.sin(t * 5 + i * .45); const p = [x0 - .02 * r01(i), y], q = [p[0] + Math.cos(an) * l * .55, p[1] + Math.sin(an) * l * .55], z = [q[0] + Math.cos(an + .35 * Math.sin(t * 4 + i)) * l * .5, q[1] + Math.sin(an + .35 * Math.sin(t * 4 + i)) * l * .5], C = ramp(M, r01(i)); put(at(...p), at(...q), .0085 * k, C); put(at(...q), at(...z), .0060 * k, mix(C, M[2], .45)) } };
    mane(74, -.005, .15);
    // antlers
    for (const [ox, sh] of [[-.006, .6], [.014, 1]]) { const L = [[ox + .010, .055], [ox - .035, .105], [ox - .085, .135], [ox - .140, .175]], T2 = [[ox - .050, .112], [ox - .050, .160], [ox - .072, .195]]; for (const Q of [L, T2]) for (let i = 0; i < Q.length - 1; i++) for (let j = 0; j < 3; j++) { const d = (j - 1) * .006 * (1 - i * .25); put(at(Q[i][0], Q[i][1] + d), at(Q[i + 1][0], Q[i + 1][1] + d * .6), .0085 * (1 - i * .2) * k, GOLD[1 + j].map(z => z * sh)); } }
    // lower jaw, tongue and mouth
    const jr = (x, y) => { const q = .42 * jaw, X = x - .015, Y = y + .015; return [.015 + X * Math.cos(q) + Y * Math.sin(q), -.015 - X * Math.sin(q) + Y * Math.cos(q)]; };
    if (jaw > .08) { satin(16, g => jr(.02 + g * .125, -.022), g => [.02 + g * .135, .004], .0105, () => [.22, .004, .02]); satin(5, g => jr(.03, -.012 + g * .006), g => { const p = jr(.135 + .03 * jaw, -.004); return [p[0], p[1] + g * .010 + .012 * Math.sin(t * 9)]; }, .0055, () => hex('#ff5a7a')); }
    satin(24, g => jr(...poly([[-.025, -.035], [.02, -.058], [.06, -.058], [.11, -.046], [.150, -.026]], g)), g => jr(...poly([[-.015, -.020], [.05, -.020], [.11, -.018], [.155, -.012]], g)), .0092, (g, i) => ramp(P, .28 + .35 * g + .12 * r01(i)));
    for (let i = 0; i < 6; i++) { const x = .055 + i * .017, p = jr(x, -.018), q = jr(x + .004, .006 + (i === 4 ? .012 : 0)); put(at(...p), at(...q), .0055 * k, [1, .98, .9]); }
    for (let i = 0; i < 11; i++) { const p = jr(.0 + i * .008, -.056), an = -2.2 + .3 * Math.sin(t * 5 + i); put(at(...p), at(p[0] + Math.cos(an) * .055, p[1] + Math.sin(an) * (.05 + .02 * r01(i))), .0055 * k, ramp(M, r01(i))); }
    // skull and snout
    satin(40, g => poly([[-.050, -.010], [-.020, -.030], [.06, -.008], [.12, -.004], [.182, .004]], g), g => poly([[-.050, .020], [-.018, .066], [.012, .074], [.045, .060], [.09, .038], [.14, .046], [.186, .030]], g), .0092, (g, i) => ramp(P, .22 + .42 * g + .22 * r01(i)));
    satin(22, g => poly([[.03, -.006], [.10, .000], [.180, .006]], g), g => poly([[.03, .010], [.10, .013], [.184, .018]], g), .0075, () => GOLD[2]);
    for (let i = 0; i < 7; i++) { const x = .060 + i * .0175; put(at(x, .002), at(x + .003, -.016 - (i === 5 ? .016 : 0)), .0060 * k, [1, .98, .9]); }
    mane(46, -.004, .075);
    // nostril, brow, eye
    for (let i = 0; i < 9; i++) { const g = i / 9 * 6.28; put(at(.160 + .004 * Math.cos(g), .036 + .004 * Math.sin(g)), at(.160 + .014 * Math.cos(g), .036 + .013 * Math.sin(g)), .0050 * k, i % 2 ? GOLD[2] : P[2]); } put(at(.158, .036), at(.163, .037), .008 * k, [.02, .0, .01]);
    for (let i = 0; i < 14; i++) { const g = i / 14 * 6.28, R = .0215; put(at(.048 + .008 * Math.cos(g), .044 + .008 * Math.sin(g)), at(.048 + R * Math.cos(g), .044 + R * .85 * Math.sin(g)), .0070 * k, i % 2 ? [1, .97, .8] : [1, .85, .3]); }
    put(at(.050, .034), at(.052, .054), .0105 * k, [.01, .005, .02]); put(at(.055, .050), at(.058, .052), .0050 * k, [1.2, 1.2, 1.2]);
    for (let i = 0; i < 15; i++) { const g = i / 14, x = .012 + g * .075, y = .062 + .016 * Math.sin(g * 3.0), an = 2.2 - g * .7; put(at(x, y), at(x + Math.cos(an) * .034, y + Math.sin(an) * .034), .0066 * k, ramp(M, .35 + .6 * g)); }
    // whiskers
    for (const sd of [0, 1]) { let p = [.165, .018 - sd * .010], an = -.5 + sd * .7; for (let i = 0; i < 15; i++) { an += -.02 + (sd ? .16 : -.20) * (i < 6 ? 1 : .2) + .16 * Math.sin(t * 4.5 - i * .55 + sd * 2) + (i > 4 ? .5 * Math.sin(Math.PI - an) * .5 : 0); const q = [p[0] + Math.cos(an) * .021, p[1] + Math.sin(an) * .021]; put(at(...p), at(...q), .0062 * (1 - i / 19) * k, GOLD[2 + (i % 2)]); p = q; } }
    this.mouth = at(.17, -.012); this.ma = a;
  },
  cloud(x, y, R, pal) { // auspicious cloud: spirals of satin bands
    (this.sky = this.sky || []).push({ x, y, R });
    const out = [], r = this.rnd, H = this.H, curl = (cx, cy, rr, dir, a0, turns) => { const n = Math.round(turns * 6.283 * rr * H / (4.4 * this.S) * .62), w = rr * .30; for (let i = 0; i < n; i++) { const g = i / n, a = a0 + dir * turns * 6.283 * g, q = rr * (1 - .80 * g); for (let b = 0; b < 3; b++) { const i0 = q - w * (b / 3) * (1 - .5 * g), i1 = q - w * ((b + 1.15) / 3) * (1 - .5 * g); out.push([(cx + Math.cos(a) * i0) * H, (cy + Math.sin(a) * i0) * H, (cx + Math.cos(a + .05 * dir) * i1) * H, (cy + Math.sin(a + .05 * dir) * i1) * H, 4.8 * this.S, ramp(pal, .97 - b * .32 - .10 * r()).map(z => z * .82)]); } } };
    const tail = (x0, y0, l, th, dir) => { const n = Math.round(l * H / (4.6 * this.S)); for (let i = 0; i < n; i++) { const g = i / n, X = x0 + dir * l * g, w = th * Math.pow(1 - g, .7), Y = y0 + .012 * Math.sin(g * 6); for (let b = 0; b < 3; b++) out.push([X * H, (Y + w * (.5 - b / 3)) * H, (X + dir * .004) * H, (Y + w * (.5 - (b + 1.15) / 3)) * H, 4.8 * this.S, ramp(pal, .95 - b * .32 - .1 * r()).map(z => z * .82)]); } };
    const d = r() < .5 ? 1 : -1; tail(x + d * R * .3, y - R * .62, R * 2.6, R * .42, d); tail(x - d * R * .3, y - R * .75, R * 1.6, R * .30, -d);
    curl(x + d * R * .95, y - R * .20, R * .62, -d, d > 0 ? -1.2 : 4.3, 1.5); curl(x - d * R * .85, y - R * .25, R * .55, d, d > 0 ? 4.4 : -1.2, 1.4); curl(x, y, R, d, -1.5, 1.9);
    return out;
  },
  geo(list) {
    const v = new Float32Array(list.length * 66); let o = 0;
    for (let i = 0; i < list.length; i++) { const [x0, y0, x1, y1, w, c] = list[i], dx = x1 - x0, dy = y1 - y0, l = Math.hypot(dx, dy) || 1, tx = dx / l, ty = dy / l, h = w * .725, nx = -ty * h, ny = tx * h, sd = (i * .618) % 1;
      for (const [u, s] of [[0, -1], [1, -1], [1, 1], [0, -1], [1, 1], [0, 1]]) { v[o++] = x0 + dx * u + nx * s; v[o++] = y0 + dy * u + ny * s; v[o++] = u; v[o++] = s; v[o++] = tx; v[o++] = ty; v[o++] = c[0]; v[o++] = c[1]; v[o++] = c[2]; v[o++] = Math.max(1, l / w); v[o++] = sd; } }
    return v;
  },
  sew(E, list, C, D) { if (!list.length) return; const v = this.geo(list), u = { uWorld: [this.ww, this.wh] }; E.draw('sewc', C, v, {}, u); E.draw('sewd', D, v, {}, u, null); },
  frame(E, a, t, dt) {
    const r = this.rnd, H = this.H, S = this.S, asp = this.asp, sil = 1 - a.sil, now = []; this.t = (this.t || 0) + dt * (.35 + 1.1 * a.mid * sil + .8 * a.kick);
    if (this.first) { this.first = false; const g = [], w = 5.2 * S, len = 36 * S;
      for (let y = 0; y < this.wh; y += w * .80) for (let x = -len * (1 + r()); x < this.ww + len; x += len * .64) { const X = x / H + r() * .02, Y = y / H, an = .45 * Math.sin(X * 2.2 + 1.4 * Math.sin(Y * 3.1)) + .30 * Math.cos(Y * 5 - X), l = len * (.75 + .5 * r()), b = .5 + .5 * Math.sin(X * 2.4 + 2.4 * Math.sin(Y * 2.6 + 1)), q = b * 3.99, i = Math.floor(q); g.push([x - Math.cos(an) * l / 2, y - Math.sin(an) * l / 2, x + Math.cos(an) * l / 2, y + Math.sin(an) * l / 2, w, mix(NIGHT[i], NIGHT[i + 1], q - i).map(z => z * (.8 + .7 * r()))]); }
      this.sew(E, g, 'col', 'dir'); this.bed = g; const c = []; for (let i = 0; i < 7; i++) c.push(...this.cloud(asp * ((i * .618) % 1), .10 + .82 * ((i * .37 + .1) % 1), (.080 + .050 * r()) * this.fit, CLOUD[i % 4])); this.sew(E, c, 'col', 'dir'); }
    // flight
    const v = (.13 + .34 * a.mid + .75 * a.kick) * (.22 + .78 * sil); this.ph += dt * v; const h = this.tr[0], np = this.path(this.ph); if (Math.hypot(np[0] - h[0], np[1] - h[1]) > .004) { this.tr.unshift(np); if (this.tr.length > 1500) this.tr.pop(); } else this.tr[0] = np;
    this.slack += ((.25 + 1.0 * a.sub) * sil - this.slack) * .12; this.fire = Math.max(0, this.fire - dt); this.jaw += (Math.max(this.fire > 0 ? 1.25 : 0, .8 * a.kick * sil) - this.jaw) * .35;
    this.spine(); const hd = this.sp[0], bk = this.sp[8], hx = Math.cos(Math.atan2(hd[1] - bk[1], hd[0] - bk[0])), want = hx > .15 ? 1 : hx < -.15 ? -1 : (this.want || 1); if (want !== this.want) this.front = this.want === undefined ? 2 : 0; this.want = want; this.front = Math.min(2, this.front + dt * 1.15);
    if (a.hit > .3) { this.since++; this.pulse.push({ s: 0, a: .55 + .5 * a.hit }); if (this.pulse.length > 6) this.pulse.shift();
      const R = (.070 + .06 * r()) * this.fit; if (a.hit > .6 && (this.odd = !this.odd)) { if (this.sky.length > 8) { const o = this.sky.shift(); this.jobs.push({ l: this.bed.filter(b => Math.abs((b[0] + b[2]) / 2 / H - o.x) < o.R * 3.2 && Math.abs((b[1] + b[3]) / 2 / H - o.y) < o.R * 1.25 && !this.sky.some(q => Math.abs(b[0] / H - q.x) < q.R * 2.6 && Math.abs(b[1] / H - q.y) < q.R * 1.1)), i: 0 }); }
        this.jobs.push({ l: this.cloud(r() * asp, .06 + .88 * r(), R, CLOUD[Math.floor(r() * 4)]), i: 0 }); }
      if (a.slam > .5) { this.fire = .75; this.prev = this.skin; this.skin = (this.skin + 1) % 3; this.mixk = 0; }
      this.rips.push({ x: hd[0] / asp * asp, y: hd[1], r: 0, a: .25 + .35 * a.hit + 1.2 * a.slam }); if (this.rips.length > 5) this.rips.shift(); }
    this.mixk += dt * 1.3;
    for (const p of this.pulse) { p.s += dt * 1.25; p.a *= Math.exp(-dt * .8); }
    // clouds are sewn in; the night is sewn back over old ones
    for (const j of this.jobs) for (let k = 0; k < 130 * sil + 4 && j.i < j.l.length; k++) now.push(j.l[j.i++]); this.jobs = this.jobs.filter(j => j.i < j.l.length);
    this.sew(E, now, 'col', 'dir');
    // everything live: fire behind, dragon, sparks
    const live = [];
    if (this.fire > 0 && this.mouth) for (let i = 0; i < 46; i++) this.flames.push({ x: this.mouth[0], y: this.mouth[1], a: this.ma + .55 * (r() - .5), v: 1.0 + 1.5 * r(), t: 0, l: .45 + .5 * r(), c: r(), k: (r() - .5) * 3 });
    if (this.mouth && a.kick > .5 && this.fire <= 0) for (let i = 0; i < 5; i++) this.flames.push({ x: this.mouth[0], y: this.mouth[1], a: this.ma + .5 * (r() - .5), v: .5 + .5 * r(), t: 0, l: .22 + .2 * r(), c: r(), k: (r() - .5) * 4 });
    this.dragon(live);
    for (const f of this.flames) { f.t += dt; f.a += f.k * dt; f.v *= Math.exp(-dt * 1.6); f.x += Math.cos(f.a) * f.v * dt; f.y += (Math.sin(f.a) * f.v + .10) * dt; const g = f.t / f.l, L = (.020 + .065 * Math.sin(Math.min(1, g * 1.4) * 2.6)) * this.fit, w = .0085 * (1 - g * .6) * this.fit; live.push([f.x * H, f.y * H, (f.x + Math.cos(f.a + .4 * Math.sin(f.t * 14 + f.c * 9)) * L) * H, (f.y + Math.sin(f.a + .4 * Math.sin(f.t * 14 + f.c * 9)) * L) * H, w * H, ramp(FIRE, 1 - g * .95).map(z => z * 1.15)]); }
    this.flames = this.flames.filter(f => f.t < f.l);
    E.pass('copy', 'col2', { tA: 'col' }); E.pass('copy', 'dir2', { tA: 'dir' }); this.sew(E, live, 'col2', 'dir2');
    for (const q of this.rips) { q.r += dt * 1.15; q.a *= Math.exp(-dt * 1.9); } const rip = []; for (let i = 0; i < 5; i++) { const q = this.rips[i]; rip.push(...(q ? [q.x, q.y, q.r, q.a] : [0, 0, 0, 0])); }
    this.lamp += dt * (.35 + .9 * a.mid + 1.6 * a.kick); const sa = E.W / E.H;
    E.pass('show', 'scn', { tCol: 'col2', tDir: 'dir2' }, { uRip: rip, uView: [.5, .5, (1 - .03 * a.kick) / this.k * 1.02], uLamp: [sa * (.5 + .42 * Math.sin(this.lamp * .8)), .55 + .4 * Math.cos(this.lamp * .53)], uSlack: .3 + .8 * a.sub });
    E.pass('final', null, { tScn: 'scn' });
  },
};

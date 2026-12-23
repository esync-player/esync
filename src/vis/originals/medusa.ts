// MEDUSA: grown from The Sitter. The same sculpted, singing face, but the hair is alive: two
// dozen oil-paint snakes rooted in the scalp that writhe with the bass, strike on the kicks
// and flick their tongues on the highs. On a very hard hit her eyes blaze and everything she
// looks at, snakes and all, turns to marble; the next strong beat breaks the stone and a new
// Medusa comes out of it.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { OILKIT } from "./oil";
import { OilCanvas } from "./oilcanvas";
const { hex, mix, ramp, n1 } = OILKIT;
const WHO = [
  { skin: ['#03202e', '#07564e', '#12a06a', '#8fd84a', '#f2ee7a', '#fffce0'], hair: ['#5a0a2a', '#d0143a', '#ff6a1e', '#ffd84a'], snake: [['#6a0a1a', '#e8202e', '#ff8a2a', '#ffe06a'], ['#5a1a00', '#e06a0a', '#ffc21e', '#fff4a0'], ['#4a0a4a', '#c21a8a', '#ff6ab8', '#ffd0e8']], bg: ['#0a0630', '#2a0f7a', '#5a1fb0', '#b03ad0'], eye: '#ffc81e', lip: '#b0062c', rim: '#c07aff', coat: ['#ffb21a', '#ff7a12', '#c2123a'], w: .74, jaw: .26, nose: .95, brow: .27 },
  { skin: ['#2a0a4a', '#7a1a6a', '#d0402a', '#f0902a', '#ffce6a', '#fff4d0'], hair: ['#04304a', '#0a8aa0', '#2ae0c0', '#c8ffd0'], snake: [['#03304a', '#0a8ac2', '#3ae0e8', '#d8fff4'], ['#044a2a', '#0fae5a', '#8af04a', '#f4ffb0'], ['#0a1a7a', '#2a5af0', '#7ab8ff', '#eaf4ff']], bg: ['#3a0420', '#a00f3a', '#f0402a', '#ffa03a'], eye: '#3affc8', lip: '#c2104a', rim: '#3ad8ff', coat: ['#0a3a9a', '#2a7aff', '#7ae0ff'], w: .72, jaw: .29, nose: .9, brow: .28 },
  { skin: ['#08124a', '#2a2a9a', '#7a3ad0', '#e06ac0', '#ffb8c8', '#fff0f0'], hair: ['#4a3a00', '#c2920a', '#ffe03a', '#fffbc0'], snake: [['#4a3000', '#d09a0a', '#ffe23a', '#fffcd0'], ['#5a0a3a', '#f01f7a', '#ff8ab0', '#ffe8f0'], ['#4a1000', '#f0501a', '#ffa05a', '#ffeac0']], bg: ['#02242e', '#04605a', '#0fa88a', '#6af0b0'], eye: '#ff3a4a', lip: '#e0104a', rim: '#6affd0', coat: ['#6a0a6a', '#c21fa0', '#ff7ad0'], w: .76, jaw: .22, nose: 1.0, brow: .26 },
].map(o => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, Array.isArray(v) ? v.map(q => Array.isArray(q) ? q.map(hex) : hex(q)) : typeof v === 'string' ? hex(v) : v])));
const G = (x, s) => Math.exp(-(x * x) / (s * s)), sm = (a, b, x) => { x = Math.max(0, Math.min(1, (x - a) / (b - a))); return x * x * (3 - 2 * x); };
// everything seen by her: the colour becomes veined marble of the same brightness
const stone = (c, k = 1) => { const l = Math.min(1.1, .30 * c[0] + .55 * c[1] + .15 * c[2]), g = .10 + .95 * Math.pow(Math.max(0, l), .62); return mix(c, [g * .93, g * .95, g * 1.0], k); };
const viz: OriginalViz = {
  title: 'Medusa', fixedRate: 30, keeps: OilCanvas.keeps,
  setup(E) {
    const O = this.O = new OilCanvas(E, 91); this.asp = O.asp; this.t = 0; this.first = true; this.who = 0; this.old = 0; this.sweep = 9; this.since = 0;
    this.R = Math.min(.365, this.asp * .42); this.yaw = 0; this.nod = 0; this.open = 0; this.gx = 0; this.gy = 0; this.lid = 1; this.blink = 2; this.tilt = 0; this.look = [0, 0]; this.la = 0; this.br = 0; this.sway = 0; this.petr = 9; this.stoned = false; this.st = 0; this.blaze = 0; this.w = 0; this.snakes();
  },
  half(v, P) { return (P.w - P.jaw * sm(.1, -.95, v) - .06 * sm(.5, 1, v)) * Math.sqrt(Math.max(0, 1 - (v / 1.04) ** 2 * (v < 0 ? .86 : 1))); },
  height(u, v, P) {
    const w = this.half(v, P); if (w < .02 || Math.abs(u) >= w) return 0;
    const y = this.yaw, c = u - y * .16, m = this.open;                      // features slide over the skull as it turns
    let h = Math.sqrt(1 - (u / w) ** 2) * .62;
    h += .22 * P.nose * G(c - y * .06, .085 + .05 * sm(.2, -.2, v)) * sm(.34, -.10, v) * sm(-.26, -.16, v) + .07 * G(c, .16) * G(v + .16, .07);
    for (const s of [-1, 1]) { const e = c - s * .30; h -= .15 * G(e, .17) * G(v - .16, .10); h += .075 * G(e, .11) * G(v - .145, .07) + .06 * G(e, .20) * G(v - .34, .06) + .08 * G(c - s * .42, .17) * G(v + .13, .13) - .035 * G(c - s * .26, .05) * G(v + .33, .14); }
    h += .075 * G(c, .20) * (G(v + .43 - .02 * m, .035) + G(v + .53 + .09 * m, .045)) - .05 * G(c, .16) * G(v + .62 + .1 * m, .03) + .10 * G(c, .17) * G(v + .80 + .05 * m, .10);
    return h;
  },
  /** 0..1: how far this place has turned to stone (it spreads out from her eyes). */
  hard(x, y) { if (this.stoned) return sm(this.petr + .06, this.petr - .06, Math.hypot(x - this.asp / 2, y - .57)); return 0; },
  at(x, y, r) {
    const k = this.look0(x, y, r), h = this.hard(x, y); if (h > 0) { const v = Math.abs(n1(x * 5 + 7, y * 5 + 2 * n1(x * 3, y * 3))) < .035 ? .55 : 1; k.c = stone(k.c.map(z => z * v), h); } return k;
  },
  look0(x, y, r) {
    const cx = this.asp / 2 + .02 * this.yaw, cy = .52 + this.nod, d0 = Math.hypot(x - this.asp / 2, y - .5), P = WHO[d0 < this.sweep ? this.who : this.old];
    const ct = Math.cos(this.tilt), st = Math.sin(this.tilt), X = (x - cx) / this.R, Y = (y - cy) / this.R, u = X * ct + Y * st, v = -X * st + Y * ct, t = this.t, c = u - this.yaw * .16, m = this.open;
    const w = v > -1.1 && v < 1.03 ? this.half(v, P) : 0;
    // fringe line: hair falls over the brow in a wave
    const fr = .66 - .10 * u * u + .03 * Math.sin(u * 14);
    const S = [this.asp, 1];
    if (Math.abs(u) < w && v < fr) {
      for (const s of [-1, 1]) {
        const e = c - s * .30, ey = v - .15, lidH = .072 * this.lid * Math.sqrt(Math.max(0, 1 - (e / .150) ** 2));
        if (Math.abs(e) < .150 && ey < lidH && ey > -lidH * .72) {
          const ix = e - this.gx * .055, iy = ey - this.gy * .025 - .004, q = Math.hypot(ix, iy);
          if (Math.hypot(ix + .022, iy - .022) < .015) return { c: [1.1, 1.1, 1.05], a: r * 6, L: .010, w: .30, body: 1.7, f: 1 };
          if (q < .030) return { c: [.01, .01, .03], a: r * 6, L: .014, w: .4, f: 1 };
          if (q < .066) return { c: P.eye.map(z => z * (.7 + .9 * r)), a: Math.atan2(iy, ix) + 1.57, L: .018, w: .30, f: 1 };
          return { c: mix([.95, .95, .92], P.skin[1], .15 + .5 * sm(.0, .06, ey) * r), a: 0, L: .022, w: .34, f: 1 };
        }
        const top = Math.abs(ey - lidH - .006); if (Math.abs(e) < .175 && top < .020) return { c: P.skin[0].map(z => z * .5), a: -Math.sign(e) * .5 * Math.min(1, Math.abs(e) / .15) + this.tilt, L: .040, w: .34, f: 1 };
        const by = P.brow + .075 + .07 * this.br - .42 * (e * s - .02) ** 2 * 2.2 - .10 * e * s * (P.jaw - .2); if (Math.abs(e) < .19 && Math.abs(v - by) < .026) return { c: mix(P.hair[0], P.skin[0], r).map(z => z * .7), a: -s * (e * s) * 1.6 + this.tilt, L: .050, w: .42, body: .9, f: 1 };
      }
      if (Math.abs(c) < .035 + .03 && Math.abs(c) > .035 && Math.abs(v + .215) < .016) return { c: P.skin[0], a: 0, L: .014, w: .35, f: 1 };
      // mouth: opens with the tune
      const mw = .215 - .045 * m, k = 1 - (c / mw) ** 2; if (k > 0) {
        const my = -.475 - .01 * m, up = .045 * Math.sqrt(k) * (1 - .35 * G(c, .035)) + .055 * m * k, lo = .050 * Math.sqrt(k) + .13 * m * k, iu = .048 * m * k, il = .10 * m * k, q = v - my;
        if (q < iu && q > -il && m > .12) return q > iu - .030 * m - .012 && Math.abs(c) < mw * .8 ? { c: [1, .97, .88], a: this.tilt, L: .020, w: .36, f: 1 } : { c: r < .3 && q < -il * .4 ? P.lip.map(z => z * .5) : [.05, .005, .03], a: this.tilt, L: .024, w: .4, f: 1 };
        if (q < up && q > -lo) return { c: Math.abs(q) < .010 && m < .12 ? P.lip.map(z => z * .25) : mix(P.lip.map(z => z * (q > 0 ? .62 : 1)), [1, .75, .7], q < -.01 && r > .72 ? .6 : 0), a: -c * (q > 0 ? 1.6 : -2.2) + this.tilt, L: .036, w: .40, body: .9, f: 1 };
      }
      // skin: light on the sculpture picks the colour
      const e = .022, h = this.height(u, v, P), gx = (this.height(u + e, v, P) - this.height(u - e, v, P)) / (2 * e), gy = (this.height(u, v + e, P) - this.height(u, v - e, P)) / (2 * e), n = 1 / Math.sqrt(1 + gx * gx + gy * gy);
      const lx = Math.cos(this.la) * .62, ly = .45 + .15 * Math.sin(this.la * .7), li = Math.max(0, (-gx * lx - gy * ly + .62) * n / 1.05), ri = Math.max(0, (gx * lx * 1.3 - .25) * n);
      let col = ramp(P.skin, .06 + .92 * li + .17 * (r - .5) + .10 * G(Math.abs(c) - .42, .13) * G(v + .15, .12) * -1);
      if (ri > .25 && r < .75) col = mix(col, P.rim, Math.min(1, ri * 1.3));
      // scales come through at the temples, cheeks and brow
      const eg = sm(.62, .86, Math.abs(u) / w) + sm(.50, .70, v); if (eg > .2) { const X2 = u * 15, Y2 = v * 13, q = Math.hypot(((X2 + (Math.floor(Y2) % 2 ? .5 : 0)) % 1 + 1) % 1 - .5, ((Y2 % 1) + 1) % 1 - .5); col = mix(col, q < .36 ? mix(P.snake[1][2], col, .35) : P.skin[0], Math.min(.62, eg * .5)); }
      const g = Math.hypot(gx, gy); return { c: col, a: (g > .12 ? Math.atan2(gy, gx) + 1.57 : .5) + this.tilt, L: .055 + .035 * r, w: .85, body: .7, f: 0 };
    }
    // neck and collar
    if (v < -.55 && Math.abs(u) < .36 + .12 * sm(-1.05, -1.4, v) && v > -1.36 + .5 * u * u) { const li = .42 - .55 * Math.sign(Math.cos(this.la)) * -u - .5 * G(v + .85, .22); return { c: ramp(P.skin, li + .2 * (r - .5)), a: 1.5 + .5 * u, L: .09, w: .9 }; }
    if (v < -1.08 - .28 * Math.abs(u) + .12 * G(Math.abs(u) - .5, .2)) return { c: ramp(P.coat, .5 + .5 * n1(u * 3, v * 4) + .5 * (r - .5)), a: (u > 0 ? -.75 : .75) + .3 * n1(u * 2, v * 2), L: .14, w: 1.2, body: 1 };
    // a nest of small coils on the scalp, then a whirling sky behind the snakes
    const ang = Math.atan2(v - .15, u), rad = Math.hypot(u, v - .15), sw = this.sway;
    if (rad < 1.22 + .10 * Math.sin(ang * 13) && v > -.75) { const b = .5 + .5 * Math.sin(ang * 17 + rad * 9 - t * 1.1), S1 = P.snake[Math.floor(Math.abs(ang * 2.7 + 40)) % 3]; return { c: ramp(S1, b * .75 + .2 * (r - .5)).map(z => z * (.22 + .40 * sm(.85, 1.25, rad))), a: ang + .9 * Math.sin(rad * 9 - t * 1.1 + ang * 3), L: .09, w: .85, body: .9 }; }
    const f = ang + 1.57 + .5 * n1(u * 1.3, v * 1.3 + t * .3) + .25, band = .5 + .5 * Math.sin(rad * 4.2 - t * .9 + ang * 2 + 2 * n1(u * .9, v * .9)), halo = Math.exp(-((rad - 1.25) ** 2) * 1.3);
    return { c: ramp(P.bg, .10 + .50 * band + .32 * halo + .20 * (r - .5) + .3 * this.kick * halo).map(z => z * (.45 + .55 * halo + .18 * band)), a: f, L: .17, w: 1.1, body: .7 };
  },
  features() {
    if (this.sweep < .22) return;
    const O = this.O, P = WHO[this.who], hd = this.stoned ? sm(.02, .14, this.petr) : 0, SC = c => hd ? stone(c, hd) : c, bz = this.blaze, R = this.R, cx = this.asp / 2 + .02 * this.yaw, cy = .52 + this.nod, ct = Math.cos(this.tilt), st = Math.sin(this.tilt), o = this.yaw * .16;
    const at = (u, v) => [cx + R * ((u + o) * ct - v * st), cy + R * ((u + o) * st + v * ct)];
    const line = (f, w, c, c2, s, b = .8, n = 6) => { const p = []; for (let i = 0; i <= n; i++) p.push(at(...f(i / n))); O.put(p.map((q, i) => { const A = p[Math.max(0, i - 1)], B = p[Math.min(n, i + 1)]; return [q[0], q[1], Math.atan2(B[1] - A[1], B[0] - A[0])]; }), w * R, SC(c), SC(c2), s, b); };
    const dark = P.skin[0].map(z => z * .35), blk = [.008, .006, .02];
    for (const s of [-1, 1]) {
      const ex = s * .30, ey = .15, W = .158, H = .070 * this.lid, up = e => H * Math.pow(Math.max(0, 1 - e * e), .6) + .012 * s * e, lo = e => -H * .62 * Math.pow(Math.max(0, 1 - e * e), .7) + .012 * s * e;
      if (this.lid > .25) {
        for (let k = 0; k < 6; k++) { const g = (k + .5) / 6; line(t => { const e = (t * 2 - 1) * .93; return [ex + e * W, ey + lo(e) + (up(e) - lo(e)) * g]; }, .017 * (.6 + .4 * this.lid), k > 3 ? [.55, .60, .72] : [.93, .93, .90], [1, 1, .97], k / 6 + .05, .45); }
        const ix = ex + this.gx * .058, iy = ey + .004 + this.gy * .022;
        const clipY = (x, y) => { const e = Math.max(-.98, Math.min(.98, (x - ex) / W)); return Math.max(ey + lo(e), Math.min(ey + up(e), y)); };
        line(t => [ix + (t - .5) * .075, clipY(ix, iy)], .062, P.eye.map(z => z * (.30 + .8 * bz)), P.eye.map(z => z * (.45 + 1.2 * bz)), .2, .4, 3);
        for (let k = 0; k < 13; k++) { const b = k / 13 * 6.283; line(t => { const q = .030 + .034 * t, x = ix + Math.cos(b + .25 * t) * q, y = iy + Math.sin(b + .25 * t) * q; return [x, clipY(x, y)]; }, .020, P.eye.map(z => z * (.70 + .8 * (k % 3) / 2 + 1.1 * bz)), mix(P.eye, [1, 1, .8], .3), k / 13, .5, 3); }
line(t => { const y = iy + (t - .5) * .118; return [ix, clipY(ix, y)]; }, .0125 * (1 - .3 * bz), blk, blk, .4, .5, 4);
        line(t => [ix - .026 + (t - .5) * .016, clipY(ix, iy + .026)], .011, [1.1, 1.1, 1.05], [1.1, 1.1, 1.1], .7, 1.2, 2);
      }
      line(t => { const e = (t * 2 - 1) * 1.08; return [ex + e * W, ey + up(Math.max(-1, Math.min(1, e))) + .008]; }, .017, blk, dark, .3, .9, 8);
      line(t => { const e = (t * 2 - 1) * .9; return [ex + e * W, ey + lo(e) - .006]; }, .008, dark, P.skin[1], .6, .6, 7);
      line(t => { const e = (t * 2 - 1) * .95; return [ex + e * W * 1.05, ey + .035 + .115 * Math.pow(1 - e * e * .8, .7) * (.75 + .25 * this.lid)]; }, .011, P.skin[1], P.skin[2], .8, .7, 7);
      for (let k = 0; k < 5; k++) { const t0 = k / 5; line(t => { const e = t0 + t * .32; return [ex + s * (-.17 + .40 * e), P.brow + .075 + .075 * this.br + .055 * Math.sin(Math.min(1, e * 1.05) * 2.6) - .035 * e]; }, .021 * (1 - .10 * k), mix(P.hair[0], dark, .5), P.hair[1], (k * .37) % 1, 1, 4); }
    }
    // mouth
    const m = this.open, mw = .215 - .045 * m, my = -.475 - .01 * m, K = c => Math.max(0, 1 - c * c);
    if (m > .06) { for (let k = 0; k < 6; k++) { const g = (k + .5) / 6; line(t => { const c = (t * 2 - 1) * .94; return [c * mw, my + (.052 * m + .004 - (.16 * m) * g) * K(c)]; }, .010 + .022 * m, k === 0 && m > .25 ? [.98, .95, .86] : k > 3 ? P.lip.map(z => z * .45) : [.05, .004, .02], k === 0 && m > .25 ? [1, 1, .95] : [.08, .01, .03], k / 6, .3); } }
    if (m > .12) for (const q of [-1, 1]) line(t => [q * (.070 - .006 * t), my + (.050 * m + .006) * .9 - t * (.025 + .045 * m)], .019, [.96, .94, .84], [1.1, 1.1, 1], .5, 1.3, 3);
    if (m > .12) for (const q of [-1, 1]) line(t => [q * .066, my + (.050 * m + .006) * .9 - t * (.045 + .105 * m)], .009, [.96, .94, .84], [1.1, 1.1, 1], .5, 1.3, 3);
    const lipU = c => my + .052 * m * K(c) + .024, lipL = c => my - .115 * m * K(c) - .028;
    for (let k = 0; k < 3; k++) line(t => { const c = (t * 2 - 1) * (1.04 - .06 * k); return [c * mw, lipU(c) - .024 + (.010 + .017 * k) * Math.pow(K(c), .5) * (1 - .30 * G(c, .16) * (k / 2))]; }, .014, P.lip.map(z => z * (.42 + .16 * k)), P.lip, k / 3 + .1, .9, 9);
    for (let k = 0; k < 4; k++) line(t => { const c = (t * 2 - 1) * (.98 - .09 * k); return [c * mw, lipL(c) + .028 - (.008 + .016 * k) * Math.pow(K(c), .5)]; }, .015, P.lip.map(z => z * (1.05 - .12 * k)), mix(P.lip, [1, .8, .75], .55), k / 4 + .05, 1.0, 9);
    for (const s of [-1, 1]) line(t => [s * (.045 + .03 * t), -.215 + .012 * Math.sin(t * 3)], .013, dark, dark, .5, .6, 3);
  },
  // ---- the snakes
  snakes() {
    const r = this.O.rnd, L = this.sn = [], N = 25;
    for (let i = 0; i < N; i++) { const g = (i + .5) / N, back = i % 2, th = -.42 + (Math.PI + .84) * g, side = Math.cos(th); L.push({ th, back, len: (back ? .80 : .56) * (.85 + .35 * r()) * (.72 + .42 * Math.abs(side) * Math.min(1.25, this.asp / 1.6)), w: (back ? .0215 : .0255) * (.85 + .35 * r()), ph: r() * 6.28, f: .8 + .5 * r(), k: 1.5 + 1.1 * r(), c: i % 3, sd: r(), hit: 0, sgn: r() < .5 ? -1 : 1 }); }
    for (let i = 0; i < 5; i++) L.push({ th: 1.57 + (i - 2) * .40, back: 0, fr: 1, len: .20 + .06 * r(), w: .0145, ph: r() * 6.28, f: 1.2, k: 2.2, c: (i + 1) % 3, sd: r(), hit: 0, sgn: i % 2 ? 1 : -1 });
    L.sort((a, b) => b.back - a.back);
  },
  snake(q, P) {
    const O = this.O, R = this.R, ct = Math.cos(this.tilt), st = Math.sin(this.tilt), cx = this.asp / 2 + .02 * this.yaw, cy = .52 + this.nod, w = this.w, n = 30, strike = q.hit;
    const ru = Math.cos(q.th) * (q.fr ? .42 : .60), rv = .20 + Math.sin(q.th) * (q.fr ? .46 : .50); let x = cx + R * (ru * ct - rv * st), y = cy + R * (ru * st + rv * ct), a = q.th + this.tilt;
    // the body is grown from the root by bending: slow waves run out along it, a strike straightens it
    const len = q.len * (.84 + .16 * this.sway + .20 * strike), ds = len / n, pts = [[x, y, a]], calm = 1 - .72 * strike, amp = q.k * (3.0 + 2.6 * this.sway) * calm;
    for (let i = 1; i <= n; i++) { const s = i / n; let k = amp * (.25 + s) * Math.sin(s * 7.0 / (1 + .2 * q.k) * 1.6 - w * q.f * 1.6 + q.ph) + 2.2 * q.sgn * s * s * calm - 1.2 * Math.cos(a) * (.3 + .4 * s);
      const dx = (x - cx) / R, dy = (y - cy) / R, d = Math.hypot(dx / .92, (dy + .05) / 1.12); if (d < 1.12 && !q.fr) { const o = Math.atan2(dy, dx) - a; k += 16 * (1.15 - d) * Math.sin(o) * 3; }
      if (y > .97) k += -14 * Math.cos(a) * (y - .94) * 8 ; if (y < .04) k += 14 * Math.cos(a) * (.07 - y) * 8; if (x < .04) k += -Math.sin(a) * 9; if (x > this.asp - .04) k += Math.sin(a) * 9;
      a += Math.max(-.42, Math.min(.42, k * ds)); x += Math.cos(a) * ds; y += Math.sin(a) * ds; pts.push([x, y, a]); }
    const wd = s => q.w * (.92 + .38 * Math.sin(Math.min(1, s * 1.15) * 2.7)) * (s > .86 ? 1 - (s - .86) * 3.0 : 1), C = P.snake[q.c], hdn = this.hard(pts[14][0], pts[14][1]), SC = c => hdn ? stone(c, hdn) : c, blk = [.012, .006, .03];
    const strip = (i0, i1, o, ww, c, c2, sd, b) => { const p = []; for (let i = i0; i <= i1; i += 2) { const z = pts[i], W = wd(i / n) * o; p.push([z[0] - Math.sin(z[2]) * W, z[1] + Math.cos(z[2]) * W, z[2]]); } O.put(p, ww, SC(c), SC(c2), sd, b); };
    { const p = []; for (let i = 0; i <= n; i += 2) p.push([pts[i][0] + .010, pts[i][1] - .014, pts[i][2]]); O.put(p, q.w * 1.12, SC(P.bg[0].map(z => z * .5)), SC(P.bg[0].map(z => z * .6)), .5, .1); }
    for (let k = 0; k < 3; k++) strip(k * 10, k * 10 + 10, 0, q.w * [1.12, 1.24, 1.0][k], C[0], C[1], .3, .5);
    // scales: slanting dabs, three across, in bands
    const M = Math.round(len / .0125); for (let i = 1; i < M - 1; i++) { const s = i / M, f = s * n, j = Math.floor(f), g = f - j, A = pts[j], B = pts[Math.min(n, j + 1)], X = A[0] + (B[0] - A[0]) * g, Y = A[1] + (B[1] - A[1]) * g, an = A[2], W = wd(s), band = Math.sin(i * .62 + q.ph) > .25;
      for (const e of [-1, 0, 1]) { const px = X - Math.sin(an) * W * e * .62, py = Y + Math.cos(an) * W * e * .62, li = .5 + .5 * (Math.cos(an) * e * .8 + .3), da = an - e * .75, L = W * .78, pul = Math.max(0, 1 - Math.abs(s - this.wave) * 9), c = ramp(C, (band ? .10 : .44) + .30 * li + .15 * Math.sin(i * 2.1 + e) + .5 * pul); O.put([[px - Math.cos(da) * L * .6, py - Math.sin(da) * L * .6, da], [px, py, da], [px + Math.cos(da) * L * .6, py + Math.sin(da) * L * .6, da]], W * .36, SC(c), SC(mix(c, C[3], .22)), (i * .37 + e * .2 + 1) % 1, 1.1); } }
    // head: wedge, brow ridge, eyes, tongue
    const h = pts[n], ha = h[2], hs = q.w * (q.fr ? 1.55 : 1.62), at = (u, v) => [h[0] + (Math.cos(ha) * u - Math.sin(ha) * v) * hs, h[1] + (Math.sin(ha) * u + Math.cos(ha) * v) * hs], line = (L, ww, c, c2, sd, b) => { const p = L.map(z => at(z[0], z[1])); O.put(p.map((z, i) => { const A = p[Math.max(0, i - 1)], B = p[Math.min(p.length - 1, i + 1)]; return [z[0], z[1], Math.atan2(B[1] - A[1], B[0] - A[0])]; }), ww * hs, SC(c), SC(c2), sd, b); };
    const jaw = .15 + .75 * strike, tg = Math.max(0, Math.sin(w * 2.6 + q.ph * 3)) * (.5 + this.hi) + strike;
    if (tg > .25) { const wv = .25 * Math.sin(w * 9 + q.ph); line([[1.7, 0], [2.3, .1 * wv], [2.3 + .8 * tg, wv]], .10, [.9, .02, .12], [1, .2, .3], .4, .6); for (const e of [-1, 1]) line([[2.25 + .8 * tg, wv], [2.6 + .9 * tg, wv + .30 * e]], .07, [.9, .02, .12], [1, .2, .3], .6, .6); }
    if (strike > .15) { line([[.2, 0], [1.6, 0]], .42 + .3 * strike, [.35, .01, .06], [.6, .05, .1], .2, .3); for (const e of [-1, 1]) line([[1.35, e * jaw * .75], [1.45, e * jaw * .15]], .09, [1, 1, .9], [1.1, 1.1, 1], .5, 1.4); }
    for (const e of [-1, 1]) { line([[-.7, e * .35], [.1, e * (.62 + .4 * jaw)], [1.0, e * (.42 + .55 * jaw)], [1.85, e * (.10 + .55 * jaw)]], .36, ramp(C, .35 + .2 * e * Math.cos(ha)), C[2], .3 + .2 * e, 1); line([[-.4, e * .16], [.5, e * (.30 + .3 * jaw)], [1.6, e * (.12 + .42 * jaw)]], .24, ramp(C, .72), C[3], .6 + .2 * e, 1.2); }
    if (strike < .4) line([[-.5, 0], [.6, 0], [1.7, 0]], .26, ramp(C, .80), C[3], .8, 1.2);
    for (const e of [-1, 1]) { line([[.35, e * .52], [.85, e * .50]], .22, blk, blk, .3, .8); line([[.42, e * .52], [.78, e * .50]], .14, P.eye.map(z => z * (1 + .8 * this.kick)), [1, 1, .8], .5, 1.3); line([[.60, e * .42], [.60, e * .60]], .05, blk, blk, .5, .6); }
  },
  brush(n, sp, face) {
    const O = this.O, r = O.rnd, dir = (x, y) => this.at(x, y, .5).a, cx = this.asp / 2, cy = .52 + this.nod, R = this.R;
    const one = (x, y, s) => { const k = this.at(x, y, r()), v = .86 + .28 * r(); O.stroke(x, y, k.a + (k.f ? .06 : .16) * (r() - .5), k.L * (k.f ? R / .365 : 1) * (.8 + .5 * r()) * s, .0145 * k.w * (.75 + .5 * r()) * s, k.c.map(c => c * v), { dir: k.L > .12 ? dir : null, body: k.body ?? .55, sp, c2: k.f ? k.c.map(c => c * 1.15) : undefined, n: k.L > .12 ? 8 : 5 }); };
    for (let i = 0; i < n; i++) one(r() * this.asp, r(), 1);
    for (let i = 0; i < face; i++) { const z = r();
      if (z < .45) one(cx + R * .84 * (r() * 2 - 1), cy + R * (r() * 1.75 - 1.05), .82);
      else { const s = r() < .5 ? -1 : 1, mouth = z > .78, u = (mouth ? .24 * (r() * 2 - 1) : s * .30 + .19 * (r() * 2 - 1)) + this.yaw * .16, v = mouth ? -.49 + .15 * (r() * 2 - 1) : .20 + .17 * (r() * 2 - 1), c = Math.cos(this.tilt), q = Math.sin(this.tilt); one(cx + .02 * this.yaw + R * (u * c - v * q), cy + R * (u * q + v * c), .8); } }
  },
  /** The marble breaks: slabs are knocked off and the next Medusa is painted underneath. */
  crack(a) {
    const O = this.O, r = O.rnd; this.stoned = false; this.petr = 9; this.since = 0; this.old = this.who; this.who = (this.who + 1) % WHO.length; this.sweep = 0; const P = WHO[this.who];
    for (let i = 0; i < 26; i++) { const b = i / 26 * 6.283 + .3 * r(), q = .10 + .75 * Math.sqrt(r()), g = .35 + .6 * r(); O.knife(this.asp / 2 + q * Math.cos(b) * 1.2, .52 + q * Math.sin(b), b + .5 * (r() - .5), .14 + .22 * r(), .020 + .030 * r(), i % 3 ? [g, g, g * 1.05] : P.snake[i % 3 ? 0 : (i / 3 | 0) % 3][2], i % 3 ? [g * .6, g * .6, g * .7] : P.snake[(i / 3 | 0) % 3][3]); }
    for (const q of this.sn) q.hit = 1;
  },
  frame(E, a, t, dt) {
    const O = this.O, r = O.rnd, sil = 1 - a.sil; this.t += dt * (.35 + 1.5 * a.mid * sil + 1.4 * a.kick); this.kick = a.kick;
    const sing = Math.max(0, Math.min(1, (a.mid - .35) * 1.7)) * (.45 + .55 * Math.sin(t * 7.5) * Math.sin(t * 3.1 + 1)) * sil;
    this.open += (Math.max(0, Math.min(1, sing + .55 * a.kick * sil)) - this.open) * .30; this.sway += (.15 + .95 * a.sub * sil - this.sway) * .1; this.hi = a.high * sil;
    const live = this.stoned ? 1 - sm(.1, .5, this.petr) : 1; this.w += dt * (.45 + 1.7 * a.mid * sil + 2.2 * a.kick) * live; this.wave = (this.wave ?? 2) + dt * 1.9; for (const q of this.sn) q.hit *= Math.exp(-dt * 5 * live);
    this.blaze += ((this.stoned && this.petr < .7 ? 1.3 : .35 * a.kick * live) - this.blaze) * .4; if (this.stoned) { this.petr += dt * 1.9; this.st += dt; } this.br += ((.3 * a.high + .9 * a.kick) * sil - this.br) * .2;
    this.la += dt * (.18 + .5 * a.kick); if (this.look2 === undefined || t > this.look2) { this.look2 = t + .8 + 1.8 * r(); this.look = [r() * 2 - 1, (r() * 2 - 1) * .7]; }
    this.gx += (this.look[0] - this.gx) * .25; this.gy += (this.look[1] - this.gy) * .25; this.yaw += (.75 * this.look[0] * .8 - this.yaw) * .035; this.tilt += (.10 * Math.sin(t * 3.14) * a.mid * sil + .05 * this.look[0] - this.tilt) * .06; this.nod += (-.018 * a.kick - this.nod) * .3;
    this.blink -= dt; if (this.blink < 0) this.blink = 1.6 + 3 * r(); const tl = a.sil > .6 ? .16 : this.blink < .16 ? .05 : 1 + .25 * a.kick; this.lid += (tl - this.lid) * (tl < this.lid ? .6 : .4);
    if (this.stoned) { this.open += (.55 - this.open) * .3; this.lid = 1.25; }
    if (this.first) { this.first = false; this.kick = 0; this.brush(4200, 9, 2600); }
    if (a.hit > .3) { this.since++;
      this.wave = 0; if (!this.stoned) for (let i = 0; i < 3 + 5 * a.hit; i++) this.sn[Math.floor(r() * this.sn.length)].hit = .55 + .45 * a.hit;
      if (this.stoned && this.st > .95) this.crack(a);
      else if (!this.stoned && (a.slam > .5 || this.since >= 17)) { this.since = 0; this.stoned = true; this.petr = 0; this.st = 0; this.look = [0, 0]; this.look2 = t + 2.5; } }
    if (this.stoned && this.st > 2.6) this.crack(a);
    if (this.sweep < 3) { this.sweep += dt * 1.7; if (this.sweep > 2.4) { this.old = this.who; this.sweep = 9; } }
    const rush = this.sweep < 3 || (this.stoned && this.petr < 1.6) ? 2.6 : 1; this.brush(Math.round((26 + 40 * a.mid + 30 * a.kick) * sil * rush + 2), 3, Math.round((80 + 90 * a.mid + 60 * a.kick) * (.35 + .65 * sil) * rush));
    for (const q of this.sn) if (q.back) this.snake(q, WHO[this.who]); this.features(); for (const q of this.sn) if (!q.back) this.snake(q, WHO[this.who]); O.paint(a, dt, { drag: .0022 });
  },
};

export default viz;

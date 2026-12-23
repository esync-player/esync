// MIDNIGHT RAIN: a wet boulevard at night in palette-knife oils. Lamps, windows and trees are
// a lighting model the brushes ask for colour; the street is the same scene looked up in a
// shaking mirror, so every light that flares above also burns in the puddles. Kicks flare the
// lamps, the tune shimmers the windows, very hard hits are lightning that repaints the city.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { OILKIT } from "./oil";
import { OilCanvas } from "./oilcanvas";
const { hex, mix, ramp, n1 } = OILKIT;
const TH = [
  { lamp: '#ffb347', core: '#fff3c8', haze: ['#0a0f3a', '#3a1a78', '#c2307a', '#ff8a3a'], leaf: ['#3a0f4a', '#c21a3a', '#ff6a12', '#ffd23a'], win: ['#ffc83a', '#ff8a1e', '#fff0a0', '#3fd0e0'] },
  { lamp: '#36e0ff', core: '#eaffff', haze: ['#080a34', '#1a2a9a', '#8a1fc2', '#ff3fa8'], leaf: ['#0a1a5a', '#4a1fc2', '#e01f9a', '#ff8ad0'], win: ['#36e0ff', '#ff4fb8', '#f0f4ff', '#ffd23a'] },
  { lamp: '#ffe45a', core: '#ffffe0', haze: ['#04182a', '#0a4a5a', '#1f9a6a', '#ffd23a'], leaf: ['#06303a', '#0f8a5a', '#9ad61e', '#fff07a'], win: ['#ffe45a', '#ff7a3a', '#b0ffd0', '#ff4f6d'] },
].map(t => Object.fromEntries(Object.entries(t).map(([k, v]) => [k, Array.isArray(v) ? v.map(hex) : hex(v)])));
const add = (a, b, k) => a.map((v, i) => v + b[i] * k);
const h2 = (x, y) => { const s = Math.sin(x * 127.1 + y * 311.7) * 43758.5453; return s - Math.floor(s); };
const viz: OriginalViz = {
  title: 'Midnight Rain', fixedRate: 30, keeps: OilCanvas.keeps,
  setup(E) {
    const O = this.O = new OilCanvas(E, 57), asp = this.asp = O.asp; this.t = 0; this.first = true; this.th = 0; this.old = 0; this.sweep = -9; this.fl = 0; this.bolt = 0; this.since = 0;
    this.hz = .43; this.cx = asp * .5; const k = Math.max(.55, Math.min(1, asp / 1.5));
    // lamps in pairs down the street (z = distance)
    this.lamps = []; for (let i = 0; i < 6; i++) for (const s of [-1, 1]) { const z = 1 + i * .95; this.lamps.push({ x: this.cx + s * .66 * k / z, y: this.hz + .33 / z, R: .17 / z, base: this.hz - .24 / z, z, f: 1, s }); }
    this.lamps.sort((a, b) => b.z - a.z);
    this.k = k; this.walk = []; for (let i = 0; i < 5; i++) this.walk.push({ x: (i - 2) * .17 + .05 * O.rnd(), z: 1.25 + .75 * i * (.7 + .4 * O.rnd()), v: i % 2 ? .13 : -.10, ph: O.rnd() * 6, a: i % 2 ? 1 : -1, duo: i === 0 || i === 3, b: [hex('#1a3ac2'), hex('#c2102a'), hex('#e08a0a'), hex('#0a8a7a'), hex('#8a1fb0')][i], b2: [hex('#d01a4a'), 0, 0, hex('#f0a81e'), 0][i], c: [hex('#ff1f3a'), hex('#ffc21a'), hex('#1fd0c0'), hex('#ff5ab0'), hex('#4a7aff')][i], s: O.rnd() });
  },
  /** Colour, brush direction and size for a point above the street. */
  city(x, y, r, th) {
    const T = TH[th], dx = x - this.cx, ax = Math.abs(dx) + 1e-4, hz = this.hz, v = (y - hz), t = this.t;
    let gl = 0, near = null, nd = 9;
    for (const l of this.lamps) { const d = Math.hypot(x - l.x, y - l.y); gl += l.f * Math.exp(-d / (l.R * .85)) * .9; if (d / l.R < nd) { nd = d / l.R; near = l; } }
    if (nd < .17 * (.8 + .4 * near.f)) return { c: mix(T.core, T.lamp, nd * 2.4).map(z => z * (1 + .5 * near.f)), a: Math.atan2(y - near.y, x - near.x) + 1.57, L: .02 + near.R * .16, w: .8, body: 1.6 };
    const hr = .95 + .35 * near.f; if (nd < hr) { const q = nd / hr, g = (1 - q) * (.75 + .5 * near.f); if (r < .35 + .75 * (1 - q)) return { c: mix(ramp(T.haze, .55 + .3 * (1 - q)), T.lamp, Math.min(1, .25 + g)).map(z => z * (.45 + .85 * (1 - q)) * (.7 + .5 * near.f)), a: Math.atan2(y - near.y, x - near.x) + 1.57, L: .015 + near.R * .38 * q, w: .35 + .75 / near.z, body: .8 }; }
    for (const l of this.lamps) if (Math.abs(x - l.x) < .010 / l.z + .002 && y < l.y && y > l.base) return { c: r < .3 ? T.lamp : [.015, .012, .04], a: 1.57, L: .10 / l.z + .02, w: .35 / l.z + .15 };
    // light haze at the end of the street
    const end = Math.exp(-(dx * dx * 9 + v * v * 14));
    // trees: crowns over the pavements, leaning in
    const crown = n1(x * 5 + 1.3, y * 5.4) * .13 + .30 * ax / this.k - Math.abs(v - .42 - .25 * ax) * .62 + .10;
    if (crown > 0.04 && ax > .07) { const lit = Math.min(1, .10 + .85 * gl + .18 * n1(x * 9, y * 9)); return { c: ramp(T.leaf, lit + .42 * (r - .5)).map(z => z * (.22 + 1.05 * lit)), a: n1(x * 4 + .3 * t, y * 4) * 2 + r * 1.6, L: .040 + .02 * r, w: 1.0, body: 1.15 }; }
    // house fronts running to the vanishing point
    const wall = v / ax; if (ax > .055 && wall < 1.5 - .16 * h2(Math.floor(1.3 / ax), 3) * 3) {
      const u = 1 / ax, iu = Math.floor(u * 1.55 + 40), iv = Math.floor(wall * 5.5), fu = (u * 1.55 + 40) % 1, fv = (wall * 5.5) % 1, on = h2(iu + (dx > 0 ? 50 : 0), iv);
      const base = ramp(T.haze, .10 + .30 * end + .25 * gl + .12 * (r - .5)).map(z => z * (.30 + .30 * h2(iu, 9) + .5 * end));
      if (fu > .22 && fu < .80 && fv > .2 && fv < .82 && on > .32) { const tw = .75 + .5 * this.mid * Math.sin(t * 5 + on * 90); return { c: T.win[Math.floor(on * 37) % 4].map(z => z * tw * (1 + .4 * this.fl)), a: 1.57, L: .02 + .05 * ax, w: .35 + .9 * ax, body: 1.1 }; }
      return { c: base, a: r < .5 ? 1.57 : Math.atan2(v, dx), L: .06 + .06 * ax, w: .8 }; }
    // sky
    const l = .06 + .75 * end + .22 * gl + .14 * n1(x * 2 - t * .15, y * 3) + .16 * (r - .5) + .55 * this.bolt;
    return { c: ramp(T.haze, l), a: .5 * n1(x * 2.2 - t * .2, y * 2.6) + .35, L: .16, w: 1.1 };
  },
  at(x, y, r) {
    const th = Math.hypot(x - this.cx, y - this.hz) < this.sweep ? this.th : this.old;
    if (y >= this.hz) return this.city(x, y, r, th);
    // the wet street: a mirror broken by paving, puddles and rain rings
    const d = this.hz - y, wob = (.010 + .05 * d) * n1(x * 9 + this.t * 1.5, y * 34 - this.t * 2.2) * (1 + this.mid), c = this.city(x + wob, this.hz + d * 1.12, r, th), T = TH[th];
    // lamps leave long shaking streaks; everything else sinks into the dark road
    let st = 0; for (const l of this.lamps) st = Math.max(st, (.55 + .6 * l.f) * Math.exp(-(((x + wob - l.x) / (.016 / l.z + .006 + .04 * d)) ** 2)) * Math.exp(-Math.max(0, d - (l.y - this.hz) * 1.25) * 7));
    const lum = Math.max(...c.c), wet = .20 + .50 * Math.min(1, lum) + .10 * n1(x * 5, y * 22), flat = n1(x * 5 + 2, y * 34 + .4 * this.t) > -.20;
    let col = c.c.map((z, i) => z * wet * (1 - .55 * d) + T.haze[0][i] * .30);
    if (st > .22 && r < .30 + .9 * st) return { c: mix(T.lamp, T.core, st * r * .9).map(z => z * Math.min(1.15, .35 + st)), a: r < .55 ? .03 : 1.57, L: r < .55 ? .025 + .10 * d : .03 + .12 * d, w: .28 + .75 * d, body: .75 };
    return { c: col, a: flat ? .04 * Math.sin(x * 9) : 1.57, L: flat ? .05 + .30 * d : .03 + .12 * d, w: .32 + .95 * d, body: .45 };
  },
  /** People built like people: a coat of long strokes over shoulders and hips, legs that step
   *  toward us or away (feet lift, they do not scissor), an arm up to the umbrella, lamp light
   *  on the side of the coat that faces the nearest lamp. */
  figure(p) {
    const O = this.O, S = 1.45 / p.z, X0 = this.cx + p.x * 1.9 / p.z * this.k, foot = this.hz - .30 / p.z, H = .345 * S, T = TH[this.th], dk = [.012, .010, .035], sn = Math.sin(p.ph), bob = .010 * H * Math.cos(p.ph * 2);
    let near = this.lamps[0], nd = 9; for (const l of this.lamps) { const d = Math.abs(l.x - X0) + .15 * Math.abs(l.z - p.z); if (d < nd) { nd = d; near = l; } } const side = near.x > X0 ? 1 : -1, glow = (.55 + .55 * near.f);
    const path = (L, w, c, c2, s, b = .8) => O.put(L.map((q, i) => { const A = L[Math.max(0, i - 1)], B = L[Math.min(L.length - 1, i + 1)]; return [q[0], q[1], Math.atan2(B[1] - A[1], B[0] - A[0])]; }), w, c, c2, s, b);
    const body = (X, h, C, hair, sd, arm) => {
      const at = (u, v) => [X + u * h + .012 * h * sn * (1 - v), foot + v * h + bob], tr = mix(C, dk, .90);
      // legs in trousers, with boots
      for (const q of [-1, 1]) { const up = Math.max(0, q * sn) * .055, fx = q * (.040 + .010 * sn * q); for (let k = 0; k < 3; k++) path([at(q * .038 + (k - 1) * .018, .36), at(fx + (k - 1) * .015, .18 + up * .8), at(fx + (k - 1) * .011, .035 + up)], .0125 * h, mix(tr, T.lamp, (k - 1) * side > 0 ? .30 * glow : 0), mix(tr, C, .35), k / 3 + .1, .8); path([at(fx - .026, .022 + up), at(fx + .026, .022 + up)], .017 * h, dk, mix(dk, T.lamp, .35), .4, .9); }
      // coat: shoulders, waist, flared hem swinging with the step
      const wd = v => v > .70 ? .132 - .040 * Math.pow((v - .70) / .12, 2) : v > .55 ? .112 + .020 * (v - .55) / .15 : .112 + .062 * Math.pow((.55 - v) / .30, .8), n = 10;
      for (let k = 0; k < n; k++) { const u = (k + .5) / n * 2 - 1, li = Math.max(0, u * side), c = mix(C.map(z => z * (.16 + .46 * (1 - Math.abs(u - .15 * side)) + (k % 2 ? .05 : 0))), mix(T.lamp, C, .35), Math.min(.9, li * li * 1.05 * glow)), sw = .020 * Math.sin(p.ph - .6 + u) ; path([.815 - .035 * u * u, .68, .55, .38, .205 + .012 * Math.sin(k * 2.3)].map((v, i) => at(u * wd(v) + (i > 2 ? sw * (i - 2) * .5 : 0), v)), .0205 * h, c, mix(c, T.core, .08 + .30 * li), (k * .37 + sd) % 1, .95); }
      path([at(-.106, .555), at(.106, .555)], .010 * h, mix(C, dk, .8), mix(C, dk, .4), .6, .9);
      // sleeves
      const sl = (q, e, w2) => { for (let k = 0; k < 2; k++) path([at(q * (.126 - .016 * k), .775), at(e[0], e[1]), at(w2[0], w2[1])], .0215 * h, mix(C.map(z => z * (.26 + .22 * k)), T.lamp, q === side ? .45 * glow : .05), mix(C, T.lamp, q === side ? .6 : .15), (k * .4 + .2 + sd) % 1, 1); path([at(w2[0] - .010, w2[1] - .008), at(w2[0] + .010, w2[1] + .008)], .013 * h, [.55, .28, .16], [.9, .55, .35], .5, 1); };
      if (arm) { sl(-arm, [-arm * .162, .60 + .02 * sn], [-arm * .152, .46 + .03 * sn]); sl(arm, [arm * .170, .66], [arm * .070, .790]); } else { sl(1, [.162, .60 - .02 * sn], [.146, .46]); sl(-1, [-.162, .60 + .02 * sn], [-.146, .46]); }
      // scarf, head, hair
      path([at(-.045, .835), at(0, .820), at(.045, .835)], .020 * h, mix(T.win[1], dk, .2), T.win[1], .3, 1.1);
      for (let k = 0; k < 5; k++) { const v = k / 4 * 2 - 1, w = .052 * Math.sqrt(1.1 - v * v); path([at(-w, .905 + v * .054), at(w, .905 + v * .054)], .0145 * h, hair, mix(hair, T.lamp, .22), k / 5, .8); }
      for (let k = 0; k < 5; k++) { const b = .35 + k * .61; path([at(Math.cos(b) * .030, .925 + Math.sin(b) * .035), at(Math.cos(b) * .058, .915 + Math.sin(b) * .056), at(Math.cos(b) * .066, .885 + Math.sin(b) * .040)], .014 * h, hair, mix(hair, T.lamp, Math.cos(b) * side > 0 ? .55 : .1), k / 5 + .1, .9); }
    };
    // the wet street holds them upside down, broken into dashes
    for (let i = 0; i < 16; i++) { const v = i / 15, y = foot - .010 * S - v * H * .88, sh = .016 * S * v * Math.sin(i * 2.1 + this.t * 5 + p.s * 9), w = (v < .30 ? .035 : v < .72 ? .075 : v < .80 ? .04 : .12) * S * (p.duo && v < .8 ? 1.7 : 1), c = (v < .30 ? dk : v < .72 ? p.b.map(z => z * .42) : p.c.map(z => z * .60)); path([[X0 - w * 1.15 + sh, y], [X0 + sh * .6, y + .001], [X0 + w * 1.15 + sh, y]], .0088 * S, c, mix(c, v > .75 ? p.c : T.haze[2], .4), (i * .13 + p.s) % 1, .4); }
    const off = p.duo ? .118 * H : 0, uh = foot + .885 * H + bob, ux = X0 + (p.duo ? 0 : .045 * H * p.a), R = (p.duo ? .172 : .138) * S;
    if (p.duo) body(X0 + off, H * .93, p.b2, hex('#5a2408'), .5, 0);
    path([[ux, foot + .74 * H], [ux, uh + .05 * H]], .0075 * H, dk, mix(dk, T.lamp, .5), .3, .9);
    body(X0 - off, H, p.b, hex('#160a14'), .1, p.a);
    // umbrella: eight taut panels with scalloped rim, tilted, glowing where the lamp shines through
    const tl = .10 * p.a + .03 * sn, um = (a, q) => { const x = Math.cos(a) * R * Math.sin(q * 1.5), y = R * (.60 * Math.cos(q * 1.5) - .07 * (q > .95 ? Math.abs(Math.sin(a * 4)) : 0)); return [ux + x * Math.cos(tl) - y * Math.sin(tl), uh + .02 * H + x * Math.sin(tl) + y * Math.cos(tl)]; };
    path([um(Math.PI, 1), um(Math.PI / 2, 1), um(0, 1)].map(q => [q[0], q[1] - .004 * S]), R * .085, p.c.map(z => z * .16), p.c.map(z => z * .30), .5, .3);
    for (let k = 0; k < 24; k++) { const a = Math.PI * (k + .5) / 24, x = Math.cos(a) * side, pan = Math.floor(k / 3) % 2, li = .34 + .22 * pan + .75 * Math.max(0, .35 + .65 * x) * glow, c = mix(p.c.map(z => z * li), T.lamp, Math.max(0, x) * .30 * glow); path([0, .3, .6, .85, 1].map(q => um(a, q)), R * .070, c, mix(c, T.core, .35 + .25 * Math.max(0, x)), (k * .37) % 1, 1.05); }
    path([um(Math.PI / 2, 0), [um(Math.PI / 2, 0)[0], um(Math.PI / 2, 0)[1] + .05 * H]], .010 * H, dk, T.lamp, .4, 1);
  },
  brush(n, sp) {
    const O = this.O, r = O.rnd; for (let i = 0; i < n; i++) { let x = r() * this.asp, y = r(); const z = r();
      if (z < .12) { const l = this.lamps[Math.floor(r() * this.lamps.length)], q = l.R * .5 * r(), b = r() * 6.28; x = l.x + q * Math.cos(b); y = l.y + q * Math.sin(b); } else if (z < .24) { x = this.cx + (x - this.cx) * r(); y = this.hz + (y - this.hz) * r(); }
      const k = this.at(x, y, r()), v = .80 + .40 * r(); O.stroke(x, y, k.a + .12 * (r() - .5), k.L * (.8 + .5 * r()), .0135 * k.w * (.7 + .6 * r()), k.c.map(c => c * v), { body: k.body ?? .6, sp, n: 6 }); }
  },
  frame(E, a, t, dt) {
    const O = this.O, r = O.rnd, sil = 1 - a.sil; this.t += dt * (.4 + 1.2 * a.mid * sil); this.mid = a.mid * sil;
    this.fl += (a.kick * 1.0 - this.fl) * (a.kick > this.fl ? .8 : .22); this.bolt *= Math.exp(-dt * 4);
    this.lamps.forEach((l, i) => { l.f = (.55 + .25 * sil) + 1.0 * this.fl * (Math.floor(a.beats + l.z) % 2 ? 1 : .45); });
    if (this.first) { this.first = false; this.sweep = 9; this.brush(4200, 9); }
    if (a.hit > .3) {
      this.since++;
      // the lamps flare: paint their light again, above and in the street
      for (const l of this.lamps) if (Math.floor(a.beats + l.z) % 2) { const T = TH[this.th]; for (let i = 0; i < 9; i++) { const b = i / 9 * 6.28 + r(), q = l.R * (.22 + .22 * r()); O.stroke(l.x + q * Math.cos(b), l.y + q * Math.sin(b), b + 1.57 * (r() < .5), l.R * .30, .010 / l.z + .003, mix(T.lamp, T.core, r()), { body: 1.3, sp: 4 }); }
        for (let i = 0; i < 5; i++) { const y = this.hz - (l.y - this.hz) / 1.12 * (.6 + .8 * r()); O.stroke(l.x + .02 * (r() - .5), y, r() < .5 ? 0 : 1.57, l.R * .5, .009 / l.z + .003, mix(T.lamp, T.core, .5 * r()), { body: .9, sp: 4 }); } }
      if (a.slam > .5 || this.since >= 14) { const big = a.slam > .5; this.since = 0; this.old = this.th; this.th = (this.th + 1) % TH.length; this.sweep = 0; const T = TH[this.th];
        if (big) { this.bolt = 1;     // lightning: a jagged run of white knife strokes, and its twin in the street
          let x = this.asp * (.25 + .5 * r()), y = 1.02; const sg = x < this.cx ? 1 : -1; for (let i = 0; i < 9; i++) { const nx = x + sg * .02 + .15 * (r() - .5), ny = y - .066, an = Math.atan2(ny - y, nx - x), L = Math.hypot(nx - x, ny - y) * 1.35; O.stroke((x + nx) / 2, (y + ny) / 2, an, L, .013 * (1.2 - i * .08), [1.1, 1.1, 1.1], { c2: [1, 1, 1], body: 1.4, sp: 9 }); O.stroke((x + nx) / 2, this.hz - (y - this.hz) * .8, .02, .10, .010, mix(T.lamp, [1, 1, 1], .6), { body: .8, sp: 9 });
            if (r() < .5) { const b = an + (r() < .5 ? .8 : -.8); O.stroke(nx + .05 * Math.cos(b), ny + .05 * Math.sin(b), b, .13, .005, [1, 1, 1], { c2: T.lamp, body: 1.4, sp: 9 }); } x = nx; y = ny; }
          for (let i = 0; i < 26; i++) { const X = r() * this.asp, d = .02 + .40 * r(); O.stroke(X, this.hz - d, .02, .08 + .5 * d, .006 + .022 * d, mix(T.lamp, [1, 1, 1], r()).map(z => z * .9), { body: 1, sp: 4 }); } } }
    }
    if (this.sweep > -5 && this.sweep < 8) { this.sweep += dt * (.8 + 1.4 * a.mid); if (this.sweep > 2.4) { this.old = this.th; this.sweep = 9; } }
    this.brush(Math.round((34 + 62 * a.mid + 40 * a.kick) * sil + 3), 3);
    // rain: thin slanted strokes in the wet paint, rings where it lands
    const m = Math.round((3 + 9 * a.high + 8 * a.kick) * (.35 + .65 * sil)); for (let i = 0; i < m; i++) { O.stroke(r() * this.asp, r(), 1.36, .05 + .07 * r(), .0022 + .0016 * r(), mix(TH[this.th].core, [.6, .75, 1], r()).map(z => z * .9), { body: .7, sp: 8, n: 3 }); if (i % 2) { const y = this.hz * r() * .95, R = .010 + .05 * (this.hz - y); O.stroke(r() * this.asp, y, 0, R * 2, .003 + .006 * (this.hz - y), mix(TH[this.th].lamp, TH[this.th].haze[1], .45), { body: .9, sp: 8, curl: .22, n: 5 }); } }
    this.walk.sort((p, q) => q.z - p.z);
    for (const p of this.walk) { const sp = (.5 + 1.3 * a.mid) * (.25 + .75 * sil); p.z += p.v * dt * sp; p.ph += dt * 5.5 * sp; if (p.z < 1.12) p.v = Math.abs(p.v); if (p.z > 4.6) p.v = -Math.abs(p.v); this.figure(p); }
    O.paint(a, dt, { drag: .0028 });
  },
};

export default viz;

// KOI IN OIL: a pond painted in oils, seen from above. The water is wet canvas, repainted all
// the time; each fish is about 200 brush strokes fixed to its own body, bent along a swimming
// spine, so the paint itself swims. Hits send rings through the water and make the fish dart.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { OILKIT } from "./oil";
import { OilCanvas } from "./oilcanvas";
const { hex, mix, ramp, P, n1 } = OILKIT;
const C = P({ water: ['#041238', '#06307a', '#0a63a8', '#0fa3b8', '#5fe6cf'], sky: ['#6a1f9c', '#e0317a', '#ff7a2e', '#ffd05a'], pad: ['#06402c', '#128a3a', '#8fd61e', '#e8f06a'], lotus: ['#c2126a', '#ff4f9a', '#ffb0cf', '#fff2e6'] });
const COATS = [['#fff6ea', '#ff3a12', '#e1062c'], ['#ff8a0a', '#ffc21a', '#ff5a00'], ['#fff2dc', '#ff5a1e', '#141024'], ['#ffd21a', '#fff0a0', '#ff9a00'], ['#8fc8ff', '#fff4ea', '#ff4a1a'], ['#ff2a1a', '#ff6a3a', '#fff0e0']].map(c => c.map(hex));
const viz: OriginalViz = {
  fixedRate: 30, // tuned at 30 steps a second
  title: 'Koi in Oil', keeps: OilCanvas.keeps,
  setup(E) {
    const O = this.O = new OilCanvas(E, 31), r = O.rnd, asp = this.asp = O.asp; this.t = 0; this.rings = []; this.first = true; this.en = 0;
    const small = Math.min(1, asp / 1.2);
    this.pads = []; const n = asp > 1 ? 8 : 6;
    for (let i = 0; i < n; i++) { const edge = i / n * 6.28 + .3; this.pads.push({ x: asp / 2 + asp * .50 * Math.cos(edge) * (.86 + .2 * r()), y: .5 + .47 * Math.sin(edge) * (.9 + .15 * r()), R: (.10 + .065 * r()) * small, a: r() * 6.28, lotus: i % 3 === 1 }); }
    this.fish = [];
    for (let i = 0; i < 9; i++) this.fish.push(this.spawn(i, small));
  },
  spawn(i, small) {
    const r = this.O.rnd, L = (.30 + .20 * r()) * (.55 + .45 * small), a = r() * 6.28, f = { x: this.asp * (.15 + .7 * r()), y: .15 + .7 * r(), a, v: .15, ph: r() * 6, L, coat: COATS[i % COATS.length], st: [], tr: [], turn: 0, s1: r() * 50 };
    // body strokes, tail to nose, so they overlap like scales
    const N = 150;
    for (let k = 0; k < N; k++) { const s = .90 - .88 * (k / N) + .02 * r(), v = (r() * 2 - 1) * .86; const p = n1(s * 7 + f.s1, v * 1.6 + f.s1), q = n1(s * 11 + f.s1 * 2, v * 2.2);
      const c = p > .30 ? f.coat[1] : q > .52 ? f.coat[2] : f.coat[0]; f.st.push({ s, v, l: .10 + .06 * r(), w: .0105 + .006 * r(), c: c.map(z => z * (.82 + .3 * r()) * (1 - .35 * v * v)), q: r() }); }
    for (let k = 0; k < 130; k++) f.tr.push([f.x - Math.cos(a) * k * .01, f.y - Math.sin(a) * k * .01]);
    return f;
  },
  water(x, y, r) {
    for (const p of this.pads) { const dx = x - p.x, dy = y - p.y, d = Math.hypot(dx, dy) / p.R;
      if (p.lotus && d < .62) { const an = Math.atan2(dy, dx), k = Math.abs(((an * 9 / 6.283 + (d > .34 ? .5 : 0)) % 1 + 1) % 1 - .5) * 2; return { c: d < .12 ? hex('#ffc81e') : ramp(C.lotus, .15 + 1.1 * d * (1 - .45 * k) + .25 * (r - .5)), a: an, L: .035 + .05 * d, w: .6, body: 1.5 }; }
      if (d < 1) { const an = Math.atan2(dy, dx), g = Math.abs(Math.atan2(Math.sin(an - p.a), Math.cos(an - p.a))); if (g > .22 * d) return { c: ramp(C.pad, .20 + .42 * d * (.7 + .3 * Math.cos(an * 9)) + .30 * (r - .5) + (d > .9 ? .3 : 0)), a: d > .88 ? an + 1.57 : an, L: .05 + .05 * d, w: .6, body: .9 }; }
      if (d < 1.22 && dy < 0) return { c: C.water[0], a: Math.atan2(dy, dx) + 1.57, L: .1, w: .7 }; }
    const t = this.t, w = n1(x * 2.1 + .22 * t, y * 2.6 - .1 * t), w2 = n1(x * 4.3 - .3 * t, y * 5.2 + 2);
    let a = .5 * w2 + .3 * Math.sin(x * 2 + t * .3), l = .34 + .25 * w + .16 * w2 + .20 * (r - .5), hot = 0;
    for (const g of this.rings) { const d = Math.hypot(x - g.x, y - g.y), k = Math.exp(-(((d - g.r) / (.022 + .05 * g.r)) ** 2)) * g.a; if (k > .12) { a = Math.atan2(y - g.y, x - g.x) + 1.57; l += .75 * k; hot = Math.max(hot, k); } }
    // the evening sky lies on the water in slow patches
    const sky = n1(x * 1.3 - .12 * t + 3, y * 1.7 + .09 * t);
    if (sky > .28 && r < .72 && hot < .3) return { c: ramp(C.sky, (sky - .28) * 1.5 + .35 * r), a, L: .15, w: .75 };
    return { c: hot > .55 && r > .5 ? [1, .97, .86] : ramp(C.water, l), a, L: .19, w: 1 };
  },
  brushWater(n, sp) {
    const O = this.O, r = O.rnd, dir = (x, y) => this.water(x, y, .9).a;
    for (let i = 0; i < n; i++) { let x = r() * this.asp, y = r(); if (r() < .22) { const p = this.pads[Math.floor(r() * this.pads.length)], q = Math.sqrt(r()) * p.R, b = r() * 6.28; x = p.x + q * Math.cos(b); y = p.y + q * Math.sin(b); }
      const k = this.water(x, y, r()), v = .82 + .36 * r(); O.stroke(x, y, k.a + .16 * (r() - .5), k.L * (.8 + .5 * r()), .0165 * (k.w || 1) * (.7 + .6 * r()), k.c.map(z => z * v), { dir: k.L > .12 ? dir : null, body: k.body || .5, sp }); }
  },
  swim(a, dt) {
    const asp = this.asp, r = this.O.rnd, F = this.fish;
    for (const f of F) {
      let tx = asp / 2 - f.x, ty = .5 - f.y; const far = Math.hypot(tx / asp, ty) > .27;
      let want = far ? Math.atan2(ty, tx) : Math.atan2(tx, -ty) + .5 * Math.sin(this.t * .5 + f.s1);      // circle the middle
      for (const g of F) if (g !== f) { const dx = f.x - g.x, dy = f.y - g.y, d = Math.hypot(dx, dy); if (d < .20) want += .9 * Math.sin(Math.atan2(dy, dx) - f.a) * (1 - d / .2); }
      const d = Math.atan2(Math.sin(want - f.a), Math.cos(want - f.a)); f.turn += (d * (far ? 2.6 : 1.3) - f.turn) * Math.min(1, dt * 5);
      if (f.flee > 0 && far) f.flee = 0; if (f.flee > 0) { f.flee -= dt; f.turn = 5 * Math.sin(f.fa - f.a); }
      const lim = 2.5 * Math.max(f.v, .06) / f.L; f.a += Math.max(-lim, Math.min(lim, f.turn * (1 + 2.5 * f.v))) * dt; f.v += ((.07 + .20 * a.mid) * (1 - .7 * a.sil) - f.v) * dt * 2.2;
      f.ph += dt * (3.5 + 26 * f.v);
      const st = f.v * dt; f.x += Math.cos(f.a) * st; f.y += Math.sin(f.a) * st;
      const h = f.tr[0]; if (Math.hypot(f.x - h[0], f.y - h[1]) > .004) { f.tr.unshift([f.x, f.y]); if (f.tr.length > 170) f.tr.pop(); }
    }
  },
  draw(f) {
    const O = this.O, L = f.L, n = 26, sp = []; let acc = 0, j = 0, p = [f.x, f.y];
    // spine: the path the nose took, plus the tail beat
    for (let i = 0; i <= n; i++) { const want = i / n * L * 1.0; while (j < f.tr.length - 1) { const q = f.tr[j], d = Math.hypot(q[0] - p[0], q[1] - p[1]); if (acc + d >= want) break; acc += d; p = q; j++; } const q = f.tr[j], d = Math.hypot(q[0] - p[0], q[1] - p[1]) || 1, k = Math.min(1, (want - acc) / d); sp.push([p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k]); }
    const amp = L * (.030 + .20 * Math.min(f.v, .5)), nrm = [];
    for (let i = 0; i <= n; i++) { const A = sp[Math.max(0, i - 1)], B = sp[Math.min(n, i + 1)], a = Math.atan2(A[1] - B[1], A[0] - B[0]); nrm.push(a); }
    const mid = sp.map((q, i) => { const s = i / n, o = amp * s * s * 1.5 * Math.sin(f.ph - s * 4.6); return [q[0] - Math.sin(nrm[i]) * o, q[1] + Math.cos(nrm[i]) * o]; });
    const W = s => L * .122 * Math.pow(Math.sin(Math.PI * Math.min(1, Math.pow(Math.max(s, 0), .62) * .93 + .055)), .8);
    const at = (s, v) => { const u = Math.max(0, Math.min(.9999, s)) * n, i = Math.floor(u), g = u - i, A = mid[i], B = mid[i + 1], a = Math.atan2(A[1] - B[1], A[0] - B[0]), w = W(s) * v, e = s > 1 ? (s - 1) * L : 0; return [A[0] + (B[0] - A[0]) * g - Math.sin(a) * w - Math.cos(a) * e, A[1] + (B[1] - A[1]) * g + Math.cos(a) * w - Math.sin(a) * e, a + Math.PI]; };
    const sh = [.006, .014, .06], off = [.020, -.030];
    for (let k = 0; k < 9; k++) { const v = (k - 4) / 4.4, pts = [0, .25, .5, .75, .98].map(s => { const q = at(s, v); return [q[0] + off[0], q[1] + off[1], q[2]]; }); O.put(pts, L * .030, sh, sh, k / 9, .12); }
    const fan = (s, v, a0, a1, len, m, c, flap) => { const b = at(s, v); for (let k = 0; k < m; k++) { const g = k / (m - 1), an = b[2] + a0 + (a1 - a0) * g + flap, l = len * (.72 + .28 * Math.sin(g * Math.PI)); const pts = [0, 1, 2, 3].map(i => { const z = i / 3; return [b[0] + Math.cos(an + .3 * z * (g - .5)) * l * z, b[1] + Math.sin(an + .3 * z * (g - .5)) * l * z, an]; }); O.put(pts, L * .021, mix(c, [1, .97, .9], .35 + .3 * g), c, k / m, .5); } };
    const fl = .30 * Math.sin(f.ph * .5), tail = .55 * Math.sin(f.ph - 5.0) * Math.min(1, .4 + 3 * f.v);
    for (const q of [-1, 1]) { fan(.27, q * .85, q * .55, q * 1.25, L * .33, 9, f.coat[1], q * fl); fan(.62, q * .8, q * .45, q * .95, L * .19, 6, f.coat[1], q * fl * .6); }
    fan(.97, 0, -.52, .52, L * .34, 13, f.coat[1], tail);
    for (const q of f.st) { const l = q.l, pts = [q.s + l * .5, q.s + l * .17, q.s - l * .17, q.s - l * .5].map(s => at(Math.max(.005, Math.min(1, s)), q.v)); O.put(pts, q.w * L / .4, q.c, q.c.map(z => Math.min(1.1, z * 1.35 + .05)), q.q, .9); }
    for (let k = 0; k < 5; k++) { const pts = [.16, .36, .55, .74].map(s => at(s + k * .02, (k - 2) * .035)); if (k !== 2) O.put(pts, L * .010, [1, .98, .92], [1, 1, 1], k / 5, 1.2); }
    for (const q of [-1, 1]) { const e = at(.075, q * .72); O.put([[e[0] - .001, e[1], e[2]], [e[0] + .001, e[1], e[2]]].map((z, i) => [e[0] + (i - .5) * L * .035, e[1], 0]), L * .017, [.01, .01, .02], [.01, .01, .02], .3, 1.6); }
  },
  frame(E, a, t, dt) {
    const O = this.O, r = O.rnd, sil = 1 - a.sil; this.t += dt * (.4 + 1.4 * a.mid * sil + 1.2 * a.kick);
    if (this.first) { this.first = false; this.brushWater(3200, 9); }
    if (a.hit > .3) {
      const x = this.asp * (.15 + .7 * r()), y = .15 + .7 * r(), big = a.slam > .5; this.rings.push({ x, y, r: .01, a: .6 + .5 * a.hit + a.slam, v: big ? 1.05 : .55 }); if (this.rings.length > 5) this.rings.shift();
      for (const f of this.fish) { const dx = f.x - x, dy = f.y - y, d = Math.hypot(dx, dy); f.v = Math.min(1.1, f.v + (big ? .75 : .30 * a.hit * (.4 + Math.exp(-d * 2)))); if (big || d < .35) { f.fa = Math.atan2(dy, dx); f.flee = big ? .5 : .3; } }
      // splash: fat strokes thrown outward
      const n = big ? 90 : 12; for (let i = 0; i < n; i++) { const b = r() * 6.28, q = (big ? .34 : .08) * Math.sqrt(r()) + .02; O.stroke(x + q * Math.cos(b), y + q * Math.sin(b), b, (big ? .20 : .06) * (.5 + r()), big ? .017 : .009, r() < .55 ? [1, .97, .9] : ramp(C.water, .7 + .3 * r()), { body: 1.35, sp: 3 }); }
    }
    for (const g of this.rings) { g.r += dt * g.v; g.a *= Math.exp(-dt * 1.35);
      const m = Math.round(20 * Math.min(1, g.a) * sil); for (let i = 0; i < m; i++) { const b = r() * 6.28, x = g.x + g.r * Math.cos(b), y = g.y + g.r * Math.sin(b); if (x < 0 || x > this.asp || y < 0 || y > 1) continue; const lead = r() < .6; O.stroke(x + (lead ? 0 : -.03 * Math.cos(b)), y + (lead ? 0 : -.03 * Math.sin(b)), b + 1.57, .05 + .16 * g.r, .0085, lead ? ramp(C.water, .8 + .2 * r()) : C.water[Math.floor(r() * 2)], { curl: (.05 + .16 * g.r) / 8 / Math.max(g.r, .05), body: 1.0, sp: 8 }); } }
    this.brushWater(Math.round((22 + 50 * a.mid + 30 * a.kick) * sil + 2), 3);
    this.swim(a, dt); for (const f of this.fish) this.draw(f);
    O.paint(a, dt);
  },
};

export default viz;

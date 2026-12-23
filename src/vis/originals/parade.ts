// DRAGON PARADE: the silk dragon carried through a festival street at night, right to left.
// Everything is stitches. Houses, sky and paving are sewn once into a wide cloth that wraps
// around and scrolls; the dragon, the people under it and the other marchers are live
// stitches. One march clock, locked to the beat, moves every foot, pole and lantern, and the
// street passes at exactly the length of a step, so nobody slides.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { THREADKIT } from "./thread";
import { dragon } from "./dragon";
const T = THREADKIT, { hex, mix, ramp } = T, H = a => a.map(hex);
const COPY = `uniform sampler2D tA;uniform float uNear,uFar,uCurb;
void main(){ivec2 s=textureSize(tA,0);float o=gl_FragCoord.y<uCurb?uNear:uFar;int x=int(mod(floor(gl_FragCoord.x)+floor(o),float(s.x)));O=texelFetch(tA,ivec2(x,int(gl_FragCoord.y)),0);}`;
const GOLD = H(['#8a4a00', '#e08a0a', '#ffc83a', '#fff2b0']), SKIN = H(['#7a3a1e', '#c87a4a', '#f0b080']), INK = [.012, .008, .03];
const SKY = H(['#070a40', '#0a2a78', '#2a1488', '#6a128a', '#c2247a']);
const WALL = [['#8a1030', '#e0304a'], ['#0a4a6a', '#1fa0b0'], ['#a04a08', '#ffa02a'], ['#4a1a8a', '#9a4ae0'], ['#0a5a3a', '#3ac07a'], ['#a01a6a', '#ff5aa8']].map(H);
const ROOF = [['#04303a', '#0f8a8a', '#7af0d0'], ['#4a0a1a', '#c2202a', '#ffb04a'], ['#1a1a6a', '#4a5ae0', '#a0d0ff']].map(H);
const COAT = [['#a00a1e', '#ff3a2a'], ['#0a3a9a', '#3a9aff'], ['#a03a00', '#ffa01e'], ['#0a6a4a', '#3ae09a'], ['#7a0f8a', '#ff5ad0'], ['#8a6a00', '#ffe04a']].map(H);
const PANTS = H(['#1a2ad0', '#a0127a', '#0a8a7a', '#c25a0a']);
const sm = (a, b, x) => { x = Math.max(0, Math.min(1, (x - a) / (b - a))); return x * x * (3 - 2 * x); };
const viz: OriginalViz = Object.assign(Object.create(dragon), {
  title: 'Dragon Parade', fixedRate: 30, keeps: ['col', 'dir'], carried: true,
  setup(E) {
    const k = this.k = 1.10; this.ww = Math.round(E.W * k); this.wh = Math.round(E.H * k); this.H = this.wh; this.asp = this.ww / this.wh; this.S = E.H / 720;
    this.bw = Math.round(this.wh * Math.max(3.2, this.asp * 1.6));
    // a tall screen can ask for a street wider than the GPU allows: sew everything at a lower resolution instead
    const fit = Math.min(1, E.gl.getParameter(E.gl.MAX_TEXTURE_SIZE) / this.bw);
    if (fit < 1) { this.ww = Math.floor(this.ww * fit); this.wh = this.H = Math.floor(this.wh * fit); this.bw = Math.floor(this.bw * fit); this.S *= fit; }
    for (const b of ['col', 'dir']) E.buffer(b, this.bw, this.wh); for (const b of ['col2', 'dir2']) E.buffer(b, this.ww, this.wh); E.buffer('scn', E.W, E.H);
    E.program('sewc', T.SEWC, T.VS, T.ATTR); E.program('sewd', T.SEWD, T.VS, T.ATTR); E.program('show', T.SHOW); E.program('final', T.FINAL); E.program('copy', COPY);
    let s = 21; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.rips = []; this.lamp = 1; this.slack = 0; this.skin = 0; this.prev = 0; this.mixk = 9; this.pulse = []; this.fire = 0; this.since = 0; this.flames = []; this.bursts = [];
    this.fit = 1; this.len = 2.05; this.jaw = 0; this.first = true; this.want = -1; this.front = 2; this.t = 0;
    this.g = 0; this.gt = 0; this.hx = this.asp * .74; this.off = 0; this.hop = 0; this.rear = 0; this.build();
    this.row = []; let x = -.1; const kinds = ['drum', 'flag', 'lantern', 'fan', 'flag', 'drum', 'fan', 'lantern', 'cymbal']; for (let i = 0; i < 9; i++) { this.row.push({ x, kind: kinds[i], c: COAT[(i * 5 + 1) % 6], p: PANTS[(i + 1) % 4], f: COAT[[0, 4, 2, 0, 1, 3, 4, 0, 5][i]], s: this.rnd() }); x += .34; } this.span = x + .1;
  },
  // ---- the street, sewn once
  street() {
    const r = this.rnd, out = [], H = this.H, W = this.bw / H, S = this.S / 1.1 / 720 * 1.1, w = 5.0 / 792;
    const st = (x0, y0, x1, y1, wd, c) => out.push([x0 * H, y0 * H, x1 * H, y1 * H, wd * H, c]);
    for (let y = .15; y < 1.02; y += w * .85) for (let x = -.05 * r(); x < W; x += .030) { const X = x + r() * .02, an = .35 * Math.sin(X * 6.283 / W * 2 + 3 * Math.sin(y * 3)), l = .022 + .02 * r(), q = Math.max(0, Math.min(3.99, 4.3 * (1 - y) + .9 * Math.sin(X * 6.283 / W * 3 + y * 5) + .4 * (r() - .5))), i = Math.floor(q); st(X, y, X + Math.cos(an) * l, y + Math.sin(an) * l, w, mix(SKY[i], SKY[i + 1], q - i).map(z => z * (.75 + .5 * r()))); }
    // moon in rings of satin
    for (let R = .012; R < .092; R += w * .9) { const n = Math.ceil(6.283 * R / .020); for (let i = 0; i < n; i++) { const a = i / n * 6.283, b = a + 6.283 / n * 1.2; st(.9 + R * Math.cos(a), .80 + R * Math.sin(a), .9 + R * Math.cos(b), .80 + R * Math.sin(b), w * 1.05, mix([1, .95, .75], [1, .62, .28], R / .092 + .3 * (r() - .5))); } }
    for (let i = 0; i < 5; i++) for (const q of this.cloudAt((i + .55) / 5 * W, .72 + .16 * ((i * .618) % 1), .055 + .02 * r(), i)) out.push(q);
    // houses
    let x = 0, i = 0; const n = Math.round(W / .40), bw = W / n;
    const block = (a, b, y0, y1, P, dk = 1) => { for (let X = a + w / 2; X < b; X += w * .86) for (let y = y0 - .02 * r(); y < y1; y += .026) { const l = Math.min(.031, y1 - y); if (l > .006) st(X, Math.max(y0, y), X, y + l, w, mix(P[0], P[1], .25 + .5 * r() * (.5 + .5 * (y - y0) / (y1 - y0))).map(z => z * dk)); } };
    const roof = (cx, y, hw, h, P) => { const m = Math.ceil(hw * 2 / (w * .82)); for (let j = 0; j <= m; j++) { const u = j / m * 2 - 1, au = Math.abs(u), lo = y + .045 * au ** 3.2, hi = y + h * Math.pow(1 - au, .55) + .052 * au ** 3.2 + .010; for (let q = 0; q < 3; q++) { const A = lo + (hi - lo) * q / 3, B = lo + (hi - lo) * (q + 1.25) / 3; if (B - A > .002) st(cx + u * hw, A, cx + u * hw * .985, B, w, ramp(P, .15 + .27 * q + .25 * r() + (j % 4 === 0 ? .3 : 0))); } }
      for (let j = 0; j < m / 2; j++) { const u = j / (m / 2) * 2 - 1, v = u + 4.6 / m, f = z => y + .045 * Math.abs(z) ** 3.2 - .002; st(cx + u * hw, f(u), cx + v * hw, f(v), w * .95, GOLD[2]); } };
    const win = (cx, y, hw, h) => { for (let X = -hw; X <= hw; X += w * .84) st(cx + X, y, cx + X * .98, y + h, w, mix(GOLD[2], [1, .55, .15], .75 * r())); for (const q of [-.33, .33]) st(cx + q * hw * 2 * .5, y - .002, cx + q * hw * 2 * .5, y + h + .002, w * .6, [.10, .02, .03]); st(cx - hw, y + h * .5, cx + hw, y + h * .5, w * .6, [.10, .02, .03]); for (const Y of [y - .004, y + h + .004]) st(cx - hw - .006, Y, cx + hw + .006, Y, w * .9, [.5, .10, .06]); };
    for (i = 0; i < n; i++, x += bw) { const P = WALL[i % 6], Q = ROOF[(i * 2 + 1) % 3], h1 = .40 + .03 * r(), h2 = h1 + .12 + .04 * r(), c = x + bw / 2;
      if (i % 3 !== 1) { block(x + .055, x + bw - .055, h1 + .02, h2, WALL[(i + 2) % 6], .8); for (const u of [-1, 0, 1]) win(c + u * .090, h1 + .055, .026, .055); roof(c, h2, bw * .48, .075, ROOF[(i + 1) % 3]); }
      block(x + .010, x + bw - .010, .17, h1, P, .85); for (const u of [-1, 1]) win(c + u * .118, .245, .040, .095); 
      for (let X = -.042; X <= .042; X += w * .84) st(c + X, .175, c + X, .325, w, mix([.30, .02, .05], [.65, .06, .06], r())); for (const X of [-.046, .046]) st(c + X, .172, c + X, .335, w * 1.2, GOLD[1]);
      roof(c, h1, bw * .54, .062, Q);
      const sx = x + .012, SC = WALL[(i + 3) % 6]; for (let y = .235; y < .375; y += w * .84) st(sx - .020, y, sx + .020, y, w, SC[1]); for (let q = 0; q < 4; q++) { const y = .255 + q * .032; st(sx - .010, y, sx + .010, y + .008 * (r() - .5), w * .8, GOLD[3]); st(sx + .012 * (r() - .5), y - .010, sx + .012 * (r() - .5), y + .012, w * .8, GOLD[3]); } }
    // kerb and paving, lit by windows
    for (let y = -.01; y < .172; y += w * .84) for (let X = -.04 * r(); X < W; X += .040) { const l = .030 + .012 * r(), li = Math.exp(-(((((X / bw) % 1) - .5) / .22) ** 2)) * (.3 + 2.2 * y), k = Math.floor(X / .11 + Math.floor(y / .034) * .5) + Math.floor(y / .034) * 7, b = .75 + .5 * ((Math.sin(k * 91.7) * 43758.5) % 1 + 1) % 1; st(X, y, X + l, y, w, mix(mix(hex('#1a1266'), hex('#7a1f8a'), y * 5 * r()), [1, .52, .16], Math.min(.7, li * .8)).map(z => z * b)); }
    for (let X = 0; X < W; X += .022) for (const y of [.172, .178]) st(X, y, X + .026, y, w * 1.1, y > .175 ? GOLD[1] : GOLD[0]);
    // stitches that cross the join are sewn on both ends, in the same order, so the wrap is invisible
    const all = []; for (const q of out) { all.push(q); const lo = Math.min(q[0], q[2]), hi = Math.max(q[0], q[2]); if (hi > this.bw - 8) all.push([q[0] - this.bw, q[1], q[2] - this.bw, q[3], q[4], q[5]]); if (lo < 8) all.push([q[0] + this.bw, q[1], q[2] + this.bw, q[3], q[4], q[5]]); }
    return all;
  },
  cloudAt(x, y, R, i) { this.sky = []; const C = [['#2a1a8a', '#4a5ae0', '#9ac0ff', '#f4faff'], ['#7a0f5a', '#e03a8a', '#ff9ac0', '#fff0f4'], ['#0a4a5a', '#12a0a0', '#8af0d0', '#f8fff0'], ['#8a3a00', '#ff8a1e', '#ffd06a', '#fff8e0']].map(H); return this.cloud(x, y, R, C[i % 4]); },
  // ---- the dragon rides on its poles
  rise(s) { return Math.PI * (this.g - s * 5.2); },
  spine() {
    const n = this.n = 260, P = [];
    for (let i = 0; i <= n; i++) { const s = i / n, nk = Math.exp(-s * 13), A = (.050 + .028 * this.slack) * (1 - .55 * nk), ph = this.rise(s);
      P.push([this.hx + s * this.len * .93 + .018 * Math.sin(ph * 2) - nk * .04 * this.rear, .635 + A * Math.sin(ph) + .012 * Math.abs(Math.cos(Math.PI * this.g)) + nk * (.045 + .05 * Math.sin(this.t * 1.3) + .06 * this.rear) + this.hop * .035 * Math.sin(3.14 * Math.min(1, s * 1.2)) - .06 * sm(.75, 1, s)]); }
    this.sp = P.map((q, i) => { const A = P[Math.max(0, i - 2)], B = P[Math.min(n, i + 2)]; return [q[0], q[1], Math.atan2(B[1] - A[1], B[0] - A[0])]; });
  },
  /** One marcher in profile, facing left. ph: march phase; hands: where the two hands go. */
  person(put, x, y0, h, ph, o) {
    const dir = -1, sn = Math.sin(Math.PI * ph), lift = Math.abs(sn), dim = o.dim || 1, C = o.c.map(c => c.map(z => z * dim)), PC = o.p.map(z => z * dim), SK = SKIN.map(c => c.map(z => z * dim)), GD = GOLD.map(c => c.map(z => z * dim));
    const bob = (.020 * lift + (o.hop || 0) * .10) * h, hip = [x, y0 + .47 * h + bob], sh = [x + .015 * h * dir, y0 + .79 * h + bob];
    const limb = (A, B, w0, w1, c0, c1, n) => { const an = Math.atan2(B[1] - A[1], B[0] - A[0]), L = Math.hypot(B[0] - A[0], B[1] - A[1]); n = n || Math.max(3, Math.ceil(L / .0072)); for (let i = 0; i <= n; i++) { const g = i / n, w = w0 + (w1 - w0) * g, X = A[0] + (B[0] - A[0]) * g, Y = A[1] + (B[1] - A[1]) * g; put([X - Math.sin(an - .45) * w, Y + Math.cos(an - .45) * w], [X + Math.sin(an - .45) * w, Y - Math.cos(an - .45) * w], .0092, mix(c0, c1, .5 + .5 * Math.sin(i * 2.4))); } };
    const leg = (sg, sh2) => { const q = sg * sn, up = Math.max(0, q), th = -Math.PI / 2 + dir * (1.05 * up - .42 * Math.max(0, -q)) , kn = [hip[0] + Math.cos(th) * .235 * h, hip[1] + Math.sin(th) * .235 * h], a2 = th - dir * (1.35 * up + .06), ft = [kn[0] + Math.cos(a2) * .215 * h, Math.max(y0, kn[1] + Math.sin(a2) * .215 * h)], c = PC.map(z => z * sh2);
      limb(hip, kn, .058 * h, .052 * h, c, mix(c, [1, 1, 1], .10)); limb(kn, ft, .052 * h, .036 * h, mix(c, [1, 1, 1], .08), c); limb([ft[0], ft[1] + .035 * h], [ft[0], ft[1] + .012 * h], .036 * h, .036 * h, [.9 * dim, .9 * dim, .85 * dim], GD[2], 2);
      for (let k = 0; k < 3; k++) put([ft[0] + .040 * h, ft[1] + (.004 + .013 * k) * h], [ft[0] - (.095 - .022 * k) * h, ft[1] + (.002 + .013 * k) * h], .0088, k ? C[0] : INK); };
    leg(-1, .6);
    const hands = o.hands ? o.hands(sh) : null, arm = (hd, k) => { const sx = [sh[0] + (k ? .02 : -.02) * h, sh[1] - .03 * h], dx = hd[0] - sx[0], dy = hd[1] - sx[1], D = Math.min(.36 * h, Math.hypot(dx, dy)), a = Math.atan2(dy, dx), b = Math.acos(Math.min(1, D / (.37 * h))), el = [sx[0] + Math.cos(a + b * (k ? 1 : -1)) * .185 * h, sx[1] + Math.sin(a + b * (k ? 1 : -1)) * .185 * h], e = [sx[0] + Math.cos(a) * D, sx[1] + Math.sin(a) * D], c = C[k ? 0 : 1]; limb(sx, el, .046 * h, .040 * h, c, C[1]); limb(el, e, .040 * h, .032 * h, C[1], c); put([e[0] - .024 * h, e[1] - .008 * h], [e[0] + .024 * h, e[1] + .012 * h], .018 * h + .004, SK[2]); };
    if (hands && hands[1]) arm(hands[1], 1);
    leg(1, 1);
    // jacket: a full tunic with a swinging skirt, sash and gold edge
    const sk = .035 * h * Math.sin(Math.PI * ph + .8);
    for (let i = 0; i < 9; i++) { const u = i / 8 * 2 - 1; put([sh[0] + u * .076 * h, sh[1] + (.022 - .045 * u * u) * h], [hip[0] + u * .066 * h, hip[1] + .06 * h], .0105 * h / .3, mix(C[0], C[1], .30 + .55 * (1 - Math.abs(u + .35)) + .2 * (i % 2))); put([hip[0] + u * .066 * h, hip[1] + .06 * h], [hip[0] + u * .125 * h + sk, hip[1] - (.115 - .02 * u * u) * h], .0125 * h / .3, mix(C[0], C[1], .18 + .55 * (1 - Math.abs(u + .3)) + .25 * (i % 2))); }
    for (let k = 0; k < 2; k++) put([hip[0] - .076 * h, hip[1] + (.050 + .026 * k) * h], [hip[0] + .076 * h, hip[1] + (.050 + .026 * k) * h], .0092, GD[2 - k]);
    for (let k = 0; k < 4; k++) { const u = k / 4 * 2 - 1; put([hip[0] + u * .125 * h + sk, hip[1] - .108 * h], [hip[0] + (u + .5) * .125 * h + sk, hip[1] - .108 * h], .008, GD[2]); }
    // head and headband or straw hat
    const hd = [sh[0] + .012 * h * dir, sh[1] + .115 * h];
    put([sh[0], sh[1]], [hd[0], hd[1]], .045 * h, SK[1]);
    for (let i = 0; i < 9; i++) { const v = i / 8 * 2 - 1, w = .066 * h * Math.sqrt(1.06 - v * v); put([hd[0] - w * 1.02, hd[1] + v * .072 * h], [hd[0] + w * .96, hd[1] + v * .072 * h], .0092 * h / .3, mix(SK[2], SK[1], .5 * (i % 2) + .2 * -v)); }
    put([hd[0] - .066 * h, hd[1] - .002 * h], [hd[0] - .086 * h, hd[1] - .012 * h], .020 * h, SK[2]);
    put([hd[0] - .040 * h, hd[1] - .004 * h], [hd[0] - .040 * h, hd[1] + .022 * h], .013 * h, INK); put([hd[0] - .056 * h, hd[1] - .038 * h], [hd[0] - .026 * h, hd[1] - .034 * h], .011 * h, [.6 * dim, .06, .05]);
    if (o.hat) { for (let i = 0; i < 13; i++) { const u = i / 12 * 2 - 1; put([hd[0] + u * .020 * h, hd[1] + .125 * h], [hd[0] + u * .130 * h, hd[1] + .030 * h - .012 * h * (1 - u * u)], .0086 * h / .3, mix(GD[1], GD[3], .5 + .4 * Math.sin(i * 2.3))); } }
    else { for (let i = 0; i < 9; i++) { const g = i / 8, a = .1 + g * 2.6; put([hd[0] + Math.cos(a) * .030 * h, hd[1] + .02 * h + Math.sin(a) * .030 * h], [hd[0] + Math.cos(a - .3) * .082 * h, hd[1] + .008 * h + Math.sin(a - .3) * .084 * h], .0092 * h / .3, i % 2 ? INK : [.10, .03, .10]); } put([hd[0] - .068 * h, hd[1] + .034 * h], [hd[0] + .070 * h, hd[1] + .030 * h], .010, C[1]); for (const q of [0, 1]) put([hd[0] + .068 * h, hd[1] + .030 * h], [hd[0] + (.15 + .02 * q) * h, hd[1] + (.01 + .05 * q + .03 * Math.sin(this.t * 6 + q)) * h], .008, C[1]); }
    if (hands) arm(hands[0], 0);
    return { hip, sh, hd };
  },
  marcher(put, m, x, y0, h, a) {
    const ph = this.g + (m.s > .5 ? 1 : 0), t = this.t, dim = .80, K = this.kk, o = { c: m.c, p: m.p, dim, hop: this.hop * .5, hat: m.s > .55 };
    const F = m.f, silk = (P0, ang, L, W, n) => { // a banner that ripples along its length
      for (let i = 0; i < n; i++) { const v = i / (n - 1), pt = u => [P0[0] + u * L * Math.cos(ang), P0[1] - v * W + u * L * Math.sin(ang) + .10 * L * u * Math.sin(u * 5.5 - t * 7) + .03 * L * u * Math.sin(u * 11 - t * 9 + v * 2)]; let A = pt(0); for (let q = 1; q <= 5; q++) { const B = pt(q / 5); put(A, B, .0088, mix(F[0], F[1], .35 + .6 * (.5 + .5 * Math.sin(q * 1.3 - t * 7)) + (i === 0 || i === n - 1 ? 0 : .05)).map((z, k) => (i < 1 || i > n - 2 ? GOLD[2][k] : z) * .92)); A = B; } } };
    if (m.kind === 'flag') { const top = [x + .02 + .05 * Math.sin(ph * 3.14), y0 + 1.72 * h], bot = [x - .055, y0 + .55 * h]; put(bot, top, .009, GOLD[1]); silk(top, .12 + .10 * Math.sin(t * 2), .26, .13, 13); this.person(put, x, y0, h, ph, { ...o, hands: s => [[bot[0] + (top[0] - bot[0]) * .16, bot[1] + (top[1] - bot[1]) * .16], [bot[0] + (top[0] - bot[0]) * .34, bot[1] + (top[1] - bot[1]) * .34]] }); }
    else if (m.kind === 'lantern') { const tip = [x - .16, y0 + 1.42 * h]; put([x - .02, y0 + .62 * h], tip, .008, GOLD[1]); this.lantern(put, tip[0], tip[1] - .012, 1.05, m.f, .18 * Math.sin(ph * 3.14), .75 + .5 * K); this.person(put, x, y0, h, ph, { ...o, hands: s => [[x - .065, y0 + .87 * h], [x - .04, y0 + .72 * h]] }); }
    else if (m.kind === 'fan') { const fan = (c, a0) => { for (let i = 0; i < 15; i++) { const b = a0 + (i / 14 - .5) * 2.5; put(c, [c[0] + Math.cos(b) * .085, c[1] + Math.sin(b) * .085], .0095, mix(F[0], F[1], .3 + .7 * (i % 2))); put([c[0] + Math.cos(b - .09) * .087, c[1] + Math.sin(b - .09) * .087], [c[0] + Math.cos(b + .09) * .087, c[1] + Math.sin(b + .09) * .087], .008, GOLD[2]); } }; const q = Math.sin(ph * 3.14), A = [x - .085, y0 + (.95 + .20 * q) * h], B = [x + .095, y0 + (.95 - .20 * q) * h]; fan(B, .9 - .6 * q); this.person(put, x, y0, h, ph, { ...o, hands: () => [A, B] }); fan(A, 2.2 - .6 * q); }
    else { const c = [x - .098, y0 + .56 * h + .008 * Math.abs(Math.sin(ph * 3.14))], hit = K, stick = k => [c[0] + .035 + .03 * k, c[1] + .075 + .055 * (1 - hit) * (k ? 1 : .6)];
      if (m.kind === 'cymbal') { const g = .055 * (1 - hit) + .006; this.person(put, x, y0, h, ph, { ...o, hands: s => [[x - .075 - g, y0 + .80 * h], [x - .075 + g, y0 + .80 * h]] }); for (const sd of [-1, 1]) for (let i = 0; i < 12; i++) { const b = i / 12 * 6.283; put([x - .075 + sd * g, y0 + .80 * h], [x - .075 + sd * g + Math.cos(b) * .018, y0 + .80 * h + Math.sin(b) * .055], .008, mix(GOLD[1], GOLD[3], (i % 3) / 2)); } return; }
      this.person(put, x, y0, h, ph, { ...o, hands: () => [stick(0), stick(1)] });
      const R = .080 * (1 + .05 * hit); for (let i = 0; i < 30; i++) { const b = i / 30 * 6.283; put([c[0] + Math.cos(b) * R, c[1] + Math.sin(b) * R], [c[0] + Math.cos(b) * R * .72, c[1] + Math.sin(b) * R * .72], .0165, i % 3 === 0 ? GOLD[2] : mix(F[0], F[1], .4 + .4 * (i % 2))); } for (let i = -6; i <= 6; i++) { const u = i / 6.5, hh = R * .74 * Math.sqrt(1 - u * u); put([c[0] + u * R * .74, c[1] - hh], [c[0] + u * R * .74, c[1] + hh], .0095, mix([.95, .78, .50], [1, .40, .12], (Math.abs(u) < .45 ? .55 : .1) + .15 * (i & 1) + .35 * hit)); }
      for (const k of [0, 1]) { const s = stick(k); put(s, [c[0] - .01 + .03 * k, c[1] + .02 + .07 * (1 - hit)], .0085, GOLD[3]); } }
  },
  lantern(put, x, y, s, C, sw, lit) {
    const c = Math.cos(sw), q = Math.sin(sw), at = (u, v) => [x + (u * c + v * q) * s, y + (-u * q + v * c) * s]; put(at(0, 0), at(0, -.018), .005, GOLD[1]);
    for (let i = -5; i <= 5; i++) { const u = i / 5.4, h = .030 * Math.sqrt(1 - u * u); put(at(u * .036, -.047 - h), at(u * .036, -.047 + h), .0086 * s, mix(C[0], mix(C[1], [1, .9, .5], .55 * (1 - Math.abs(u))), .35 + .65 * (1 - Math.abs(u))).map(z => z * lit)); }
    for (const v of [-.018, -.077]) put(at(-.016, v), at(.016, v), .0085 * s, GOLD[2]); for (const u of [-.008, 0, .008]) put(at(u * .6, -.080), at(u * 1.4 + .006 * Math.sin(this.t * 5), -.115), .0055 * s, C[1]);
  },
  frame(E, a, t, dt) {
    const r = this.rnd, H = this.H, asp = this.asp, sil = 1 - a.sil; this.t += dt * (.35 + 1.0 * a.mid * sil + .6 * a.kick); this.kk = a.kick * sil;
    if (this.first) { this.first = false; this.W0 = [this.bw, this.wh]; const ww = this.ww; this.ww = this.bw; this.sew(E, this.street(), 'col', 'dir'); this.ww = ww; this.g = this.gt = a.beats + a.phase; }
    // march clock: follows the beat grid, one step per beat, planted on the beat
    const want = a.beats + a.phase; if (want > this.gt && a.sil < .7) this.gt = Math.max(want, this.gt); const p0 = this.g; this.g += Math.max(0, Math.min(.16, (this.gt - this.g) * .45)); const step = this.g - p0, STEP = .105;
    // the dragon comes in from the right, then the street does the moving
    const goal = asp * (.45 + .04 * Math.sin(this.t * .31)), mv = Math.max(-step * STEP * .8, Math.min(step * STEP * .5, goal - this.hx)); this.hx += mv; this.off += step * STEP + mv;
    this.slack += ((.2 + 1.0 * a.sub) * sil - this.slack) * .12; this.fire = Math.max(0, this.fire - dt); this.jaw += (Math.max(this.fire > 0 ? 1.25 : 0, .85 * a.kick * sil) - this.jaw) * .35; this.rear += ((this.fire > 0 ? 1 : .35 * a.kick) - this.rear) * .22; this.hop += ((a.slam > .5 ? 1.6 : .35 * a.kick) * sil - this.hop) * (a.slam > .5 ? .9 : .16);
    if (a.hit > .3) { this.since++; this.pulse.push({ s: 0, a: .5 + .45 * a.hit }); if (this.pulse.length > 6) this.pulse.shift();
      if (a.slam > .5) { this.fire = .85; this.prev = this.skin; this.skin = (this.skin + 1) % 3; this.mixk = 0; for (let i = 0; i < 3; i++) this.bursts.push({ x: asp * (.30 + .28 * i + .1 * r()), y: .84 + .08 * r(), t: -.10 * i, R: .15 + .07 * r(), c: COAT[Math.floor(r() * 6)], s: r() * 6 }); }
      this.rips.push({ x: this.hx, y: .6, r: 0, a: .18 + .22 * a.hit + .9 * a.slam }); if (this.rips.length > 5) this.rips.shift(); }
    this.mixk += dt * 1.3; for (const p of this.pulse) { p.s += dt * 1.25; p.a *= Math.exp(-dt * .8); }
    this.spine();
    const live = [], put = (p, q, w, c) => live.push([p[0] * H, p[1] * H, q[0] * H, q[1] * H, w * H, c]);
    // fireworks open like sewn chrysanthemums
    for (const b of this.bursts) { b.t += dt; if (b.t < 0) continue; const o = 1 - Math.exp(-b.t * 5), f = Math.max(0, 1 - b.t / 1.5); for (let k = 0; k < 3; k++) for (let i = 0; i < 22; i++) { const g = i / 22 * 6.283 + b.s + k * .14, R0 = b.R * o * (.25 + .27 * k), R1 = R0 + b.R * o * .30 * (.3 + .7 * f), dr = -.05 * b.t * b.t; put([b.x + Math.cos(g) * R0, b.y + Math.sin(g) * R0 + dr], [b.x + Math.cos(g) * R1, b.y + Math.sin(g) * R1 + dr], .011 * Math.sqrt(f) + .001, k === 0 ? GOLD[3] : k === 1 ? mix(b.c[1], [1, .9, .6], .3) : b.c[1]); } } this.bursts = this.bursts.filter(b => b.t < 1.45);
    // lantern strings over the street
    const sp = .92, o2 = this.off * .8, i0 = Math.floor(-o2 / sp) - 1; for (let i = i0; i < i0 + Math.ceil(asp / sp) + 3; i++) { const x0 = i * sp + o2, cat = u => [x0 + u * sp, .985 - .075 * (1 - (2 * u - 1) ** 2) - .008 * this.kk]; for (let k = 0; k < 14; k++) put(cat(k / 14), cat((k + 1.1) / 14), .005, [.30, .12, .22]); for (let k = 0; k < 5; k++) { const p = cat((k + .5) / 5), id = ((i * 5 + k) % 6 + 6) % 6, on = (Math.floor(this.g) + k + i) % 2 ? 1 : .35; this.lantern(put, p[0], p[1], .92, COAT[id], .22 * Math.sin(Math.PI * this.g + k) * (.3 + .7 * sil), .70 + .75 * this.kk * on + .2 * a.high); } }
    // the back row marches a little faster than the camera and keeps passing, right to left
    for (const m of this.row) { m.x -= step * STEP * .42 + dt * .004; if (m.x < -.35) m.x += this.span; if (m.x < asp + .35) this.marcher(put, m, m.x, .165, .27, a); }
    // poles, dragon, bearers
    const nB = 8, bear = []; for (let i = 0; i < nB; i++) { const s = .045 + i * .128, p = this.at(Math.min(.97, s), 0); bear.push({ p, x: p[0] + .058, i }); }
    for (const b of bear) { put([b.x - .062, .235], [b.p[0], b.p[1]], .012, GOLD[1]); put([b.x - .060, .235], [b.p[0] + .003, b.p[1]], .005, GOLD[3]); }
    this.dragon(live);
    for (const b of bear) { const ph = this.g + b.i, q = k => [b.x - .062 + (b.p[0] - b.x + .062) * k, .235 + (b.p[1] - .235) * k]; this.person(put, b.x, .035 + .012 * (b.i % 2), .345, ph, { c: COAT[(b.i * 1 + this.skin * 2) % 6], p: PANTS[(b.i + 1) % 4], hop: this.hop, hat: b.i % 3 === 1, hands: () => [q(.10), q(.33)] }); }
    // the pearl bearer dances ahead and teases the dragon
    { const x = this.hx - .335 + .02 * Math.sin(this.t * 2), y = .040, h = .345, pr = [x - .02 + .07 * Math.sin(this.t * 2.6), .60 + .07 * Math.sin(this.t * 3.7) + .03 * this.hop], ph = this.g + 1, q = k => [x - .05 + (pr[0] - x + .05) * k, .24 + (pr[1] - .24) * k];
      put(q(0), pr, .010, GOLD[1]); this.person(put, x, y, h, ph, { c: COAT[(5 + this.skin) % 6], p: PANTS[0], hop: this.hop, hat: false, hands: () => [q(.36), q(.14)] });
      const R = .040; for (let k = 3; k > 0; k--) { const n = 8 * k; for (let i = 0; i < n; i++) { const b = i / n * 6.283 + this.t * 1.5, b2 = b + 6.283 / n * 1.25, R1 = R * k / 3; put([pr[0] + Math.cos(b) * R1, pr[1] + Math.sin(b) * R1], [pr[0] + Math.cos(b2) * R1, pr[1] + Math.sin(b2) * R1], .013, ramp([hex('#ff7ac0'), hex('#9ad8ff'), [1, 1, .95]], 1 - k / 3 + .4 * (i / n))); } }
      for (let i = 0; i < 9; i++) { const b = 1.57 + (i - 4) * .5 + .2 * Math.sin(this.t * 6 + i), l = .030 + .022 * Math.sin(i * 2.4 + this.t * 5) + .03 * this.kk; put([pr[0] + Math.cos(b) * R * 1.05, pr[1] + Math.sin(b) * R * 1.05], [pr[0] + Math.cos(b + .3) * (R + l), pr[1] + Math.sin(b + .3) * (R + l)], .010, ramp([hex('#ff2a0a'), hex('#ffc81e'), hex('#fff8c8')], (i * .37) % 1)); } }
    // fire
    if (this.fire > 0) for (let i = 0; i < 52; i++) this.flames.push({ x: this.mouth[0], y: this.mouth[1], a: this.ma + .60 * (r() - .5), v: 1.1 + 1.6 * r(), t: 0, l: .45 + .5 * r(), c: r(), k: (r() - .5) * 3 });
    else if (a.kick > .5 && sil > .5) for (let i = 0; i < 6; i++) this.flames.push({ x: this.mouth[0], y: this.mouth[1], a: this.ma + .5 * (r() - .5), v: .5 + .5 * r(), t: 0, l: .22 + .2 * r(), c: r(), k: (r() - .5) * 4 });
    const FI = [hex('#ff2a0a'), hex('#ff7a0a'), hex('#ffc81e'), hex('#fff8c8')];
    for (const f of this.flames) { f.t += dt; f.a += f.k * dt; f.v *= Math.exp(-dt * 1.6); f.x += Math.cos(f.a) * f.v * dt; f.y += (Math.sin(f.a) * f.v + .10) * dt; const g = f.t / f.l, L = .020 + .065 * Math.sin(Math.min(1, g * 1.4) * 2.6), an = f.a + .4 * Math.sin(f.t * 14 + f.c * 9); put([f.x, f.y], [f.x + Math.cos(an) * L, f.y + Math.sin(an) * L], .0095 * (1 - g * .6), ramp(FI, 1.05 - g * 1.0 + .15 * (f.c - .5))); } this.flames = this.flames.filter(f => f.t < f.l);
    const px = v => ((-v * H) % this.bw + this.bw) % this.bw, u = { uNear: px(this.off), uFar: px(this.off * .55), uCurb: .181 * H };
    E.pass('copy', 'col2', { tA: 'col' }, u); E.pass('copy', 'dir2', { tA: 'dir' }, u); this.count = live.length; this.sew(E, live, 'col2', 'dir2');
    for (const q of this.rips) { q.r += dt * 1.15; q.a *= Math.exp(-dt * 1.9); } const rip = []; for (let i = 0; i < 5; i++) { const q = this.rips[i]; rip.push(...(q ? [q.x, q.y, q.r, q.a] : [0, 0, 0, 0])); }
    this.lamp += dt * (.3 + .7 * a.mid + 1.0 * a.kick); const sa = E.W / E.H;
    E.pass('show', 'scn', { tCol: 'col2', tDir: 'dir2' }, { uRip: rip, uView: [.5, .5, (1 - .025 * a.kick) / this.k * 1.04], uLamp: [sa * (.46 + .34 * Math.sin(this.lamp * .6)), .62 + .28 * Math.cos(this.lamp * .43)], uSlack: .25 + .55 * a.sub });
    E.pass('final', null, { tScn: 'scn' });
  },
});

export default viz;

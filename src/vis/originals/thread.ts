// THREAD GARDEN: free-hand silk embroidery. Every stitch is a real object (two needle holes,
// a colour, a direction) that is sewn once into two persistent buffers: thread colour, and
// thread direction + position on the thread. The light is computed from the direction, the way
// silk really shines (Kajiya-Kay), so the whole cloth flashes as the light moves over it. The
// cloth itself is a travelling-wave height field: hits snap it like a shaken sheet.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const ATTR = [['aPos', 2], ['aUV', 2], ['aDir', 2], ['aCol', 3], ['aLen', 2]];
const VS = `in vec2 aPos;in vec2 aUV;in vec2 aDir;in vec3 aCol;in vec2 aLen;uniform vec2 uWorld;
out vec2 vUV;flat out vec2 vDir;flat out vec3 vCol;flat out vec2 vLen;
void main(){vUV=aUV;vDir=aDir;vCol=aCol;vLen=aLen;gl_Position=vec4(aPos/uWorld*2.-1.,0,1);}`;
const SEWC = `in vec2 vUV;flat in vec2 vDir;flat in vec3 vCol;flat in vec2 vLen; // vLen: length/width, seed
void main(){float v=vUV.y*1.45,u=vUV.x;                 // |v|<1 is thread, beyond is its shadow
 float en=min(u,1.-u)*vLen.x*2.;                        // distance to the needle hole, in widths
 float r=en<1.?length(vec2(1.-en,v)):abs(v);
 float a=smoothstep(1.,.82,r);
 float sh=smoothstep(1.45,.95,r)*.55;
 float ply=.5+.5*sin((u*vLen.x*1.5+v*.9)*3.1+vLen.y*30.);  // twisted strands
 vec3 c=vCol*(.80+.26*ply)*(.55+.45*smoothstep(0.,2.2,en));
 float al=max(a,sh);O=vec4(c*a,al);}`;
const SEWD = `in vec2 vUV;flat in vec2 vDir;flat in vec3 vCol;flat in vec2 vLen;
void main(){float v=vUV.y*1.45,u=vUV.x,en=min(u,1.-u)*vLen.x*2.;
 if((en<1.?length(vec2(1.-en,v)):abs(v))>1.)discard;
 O=vec4(vDir,v,u*2.-1.);}`;
const SHOW = `uniform sampler2D tCol,tDir;uniform vec4 uRip[5];uniform vec3 uView;uniform vec2 uLamp;uniform float uSlack;
float asp;
float cloth(vec2 p){float h=.030*uSlack*(noise(p*2.3+vec2(uTime*.35,uTime*.1))+.5*noise(p*4.7-vec2(uTime*.4,0.)));
 for(int i=0;i<5;i++){float d=length(p-uRip[i].xy),x=d-uRip[i].z;h+=uRip[i].w*.035*exp(-x*x*55.)*cos(x*17.);}
 return h;}
void main(){vec2 uv=gl_FragCoord.xy/uRes;asp=uRes.x/uRes.y;vec2 p=uv*vec2(asp,1.);
 float e=.006,h=cloth(p);vec2 g=vec2(cloth(p+vec2(e,0))-h,cloth(p+vec2(0,e))-h)/e;
 vec2 w=(uv-.5)*uView.z+uView.xy-g*.018/vec2(asp,1.);
 vec2 sz=vec2(textureSize(tCol,0));
 vec4 c=texture(tCol,w),d=texture(tDir,w);
 // bare ground: indigo linen, over-under weave
 vec2 wv=w*sz/3.4;float over=mod(floor(wv.x)+floor(wv.y),2.);vec2 f=abs(fract(wv)-.5);
 vec3 lin=vec3(.030,.028,.085)*(.55+.8*mix(1.-f.x*1.6,1.-f.y*1.6,over))*(.8+.4*noise(wv*.3));
 vec2 T2=d.xy;float tl=length(T2);
 vec3 N0=normalize(vec3(-g*1.5,1.));
 vec3 L=normalize(vec3(uLamp-p,.62)),V=vec3(0,0,1),H=normalize(L+V);
 vec3 col;
 float fold=dot(N0,L);
 vec3 linen=lin*(fold*1.5+.2);
 T2=tl>1e-3?T2/tl:vec2(1,0);
 vec3 T=normalize(vec3(T2,-d.w*.55));T=normalize(T-N0*dot(T,N0)*.6+vec3(-g*0.,0.));
 vec3 B=vec3(-T2.y,T2.x,0.);vec3 N=normalize(N0+B*clamp(d.z,-1.,1.)*.75);
 float df=max(dot(N,L),0.);
 float th=dot(T,H+vec3(-g*.9,0.)*.5);float sil=pow(max(1.-th*th,0.),26.);
 float th2=dot(T,normalize(L*.6+V+vec3(g*.6,0.)));float sil2=pow(max(1.-th2*th2,0.),7.);
 float at=1./(1.+.9*dot(uLamp-p,uLamp-p))*.88;
 vec3 th3=c.rgb*(.16+.95*df*at+.75*sil2*at)+(c.rgb*.75+.25)*sil*at*(.34+.45*uKick+.4*uHigh);
 th3*=.55+.6*fold;
 // hue shift of the thread shade in folds
 float mask=clamp(length(c.rgb)*60.,0.,1.)*step(.02,c.a);
 col=mix(linen*(1.-c.a),th3,smoothstep(.5,.9,tl)*mask);
 O=vec4(col*(1.+.18*uKick),1);}`;
const NEEDLE = `in vec2 vUV;flat in vec2 vDir;flat in vec3 vCol;flat in vec2 vLen;
void main(){float u=vUV.x,v=vUV.y;
 if(vCol.r<-.5){float a=smoothstep(1.,.0,length(vec2(v,(u-.5)*2.)))*.5;O=vec4(0,0,0,a);return;}   // shadow
 float wd=vLen.y<.5?mix(.25,1.,smoothstep(0.,.55,u))*smoothstep(1.02,.97,u):1.;
 float x=abs(v)/max(wd,.01);if(x>1.)discard;
 vec3 c;if(vLen.y<.5){float eye=length(vec2((u-.9)*vLen.x*.35,v*.9));if(eye<.35)discard;
  float n=v/wd;c=vec3(.25,.27,.32)+vec3(1.3)*pow(max(1.-abs(n+.35)*1.8,0.),3.)+.35*max(n,0.);}
 else c=vCol*(.5+.6*sqrt(max(1.-v*v,0.)));
 float a=smoothstep(1.,.75,x);O=vec4(c*a,a);}`;
const FINAL = `uniform sampler2D tScn;
vec3 aces(vec3 x){return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5;vec3 c=texture(tScn,uv).rgb,b=vec3(0);
 for(int i=0;i<14;i++){float a=float(i)*2.4,r=sqrt((float(i)+.5)/14.)*.03;b+=max(texture(tScn,uv+vec2(cos(a)*uRes.y/uRes.x,sin(a))*r).rgb-.75,0.);}
 c+=b/14.*.8;c*=1.-.6*dot(d,d);c=aces(c*1.25);float l=dot(c,vec3(.3,.59,.11));c=mix(vec3(l),c,1.12);
 O=vec4(pow(max(c,0.),vec3(1./2.2)),1);}`;

const hex = h => [1, 3, 5].map(i => (parseInt(h.slice(i, i + 2), 16) / 255) ** 2.2);
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
// petal shading from the heart outwards
const SILKS = [['#7a0018', '#e1062c', '#ff7a5c', '#ffd9c2'], ['#8a1a00', '#ff6a00', '#ffb21a', '#fff0a8'], ['#5a0060', '#d0189a', '#ff6fc4', '#ffe0f2'],
  ['#1c1a8c', '#3f5bff', '#62c4ff', '#e2f8ff'], ['#3a0a78', '#8a3cff', '#c89aff', '#f6eaff'], ['#a01038', '#ff4f6d', '#ffc0a0', '#fffbe6']].map(p => p.map(hex));
const LEAF = [['#04391f', '#0d8a3c', '#9be03c'], ['#003a3c', '#00907e', '#7af0c0'], ['#2e4a00', '#7aa800', '#f0f06a']].map(p => p.map(hex));
const GROUND = ['#1a1470', '#3a1a96', '#0a4a9e', '#006f94', '#6a1486', '#12206e'].map(hex);
const ramp = (p, t) => { t = Math.max(0, Math.min(.9999, t)) * (p.length - 1); const i = Math.floor(t); return mix(p[i], p[i + 1], t - i); };

// shared with the other thread pieces (Living Loom, Koi in Oil)
export const THREADKIT = { ATTR, VS, SEWC, SEWD, SHOW, FINAL, hex, mix, ramp };
const viz: OriginalViz = {
  title: 'Thread Garden', fixedRate: 30, keeps: ['col', 'dir'],
  setup(E) {
    const k = 1.16; this.k = k; this.ww = Math.round(E.W * k); this.wh = Math.round(E.H * k);
    E.buffer('col', this.ww, this.wh); E.buffer('dir', this.ww, this.wh); E.buffer('scn', E.W, E.H);
    E.program('sewc', SEWC, VS, ATTR); E.program('sewd', SEWD, VS, ATTR); E.program('show', SHOW); E.program('needle', NEEDLE, VS, ATTR); E.program('final', FINAL);
    let s = 21; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.S = E.H / 720;                      // stitch sizes are in 720p pixels
    this.heads = []; this.past = []; this.rips = []; this.n = 0; this.ground();
    this.lamp = 0; this.slack = 0;
  },
  /** Ground: long stitches following a swirl, queued outward from the middle. */
  ground() {
    const S = this.S, w = 5.2 * S, len = 34 * S, rnd = this.rnd, g = [];
    const nx = Math.ceil(this.ww / (len * .62)), ny = Math.ceil(this.wh / (w * .80));
    for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) {
      const x = (i + (j % 5) / 5 + .3 * rnd()) * len * .62, y = (j + .5) * w * .80;
      const a = this.flow(x, y), l = len * (.75 + .5 * rnd()), X = x / this.wh, Y = y / this.wh;
      const band = .5 + .5 * Math.sin(X * 3.1 + 2.2 * Math.sin(Y * 3.3 + 1.) + a * 1.3) + .12 * (rnd() - .5);
      const i0 = Math.max(0, Math.min(.999, band)) * 5, c = mix(GROUND[Math.floor(i0)], GROUND[Math.floor(i0) + 1], i0 % 1).map(v => v * (.75 + .6 * rnd()));
      g.push({ s: [x - Math.cos(a) * l / 2, y - Math.sin(a) * l / 2, x + Math.cos(a) * l / 2, y + Math.sin(a) * l / 2, w, c], o: Math.hypot(x - this.ww * .5, (y - this.wh * .5) * 1.3) + 60 * S * rnd() + 90 * S * Math.sin(3 * Math.atan2(y - this.wh * .5, x - this.ww * .5)) });
    }
    g.sort((a, b) => a.o - b.o); this.base = g.map(q => q.s); this.bi = 0;
  },
  flow(x, y) { const X = x / this.wh, Y = y / this.wh; return 1.1 * Math.sin(X * 2.6 + 1.7 * Math.sin(Y * 2.9)) + .9 * Math.cos(Y * 3.4 - X * 1.3); },
  // ---- motifs: each returns stitches in sewing order ----
  petal(out, cx, cy, ang, r0, r1, wide, pal, w, curl) {
    const S = this.S, rnd = this.rnd, L = r1 - r0, bands = Math.max(2, Math.round(L / (24 * S))), n = Math.max(3, Math.ceil(wide * 2 / (w * .74)));
    const pt = (t, s) => { // t along the petal, s across
      const prof = Math.pow(Math.sin(Math.PI * Math.min(1, .10 + .74 * t)), .62), y = s * wide * prof, x = r0 + L * t * (1 - .16 * s * s * (t > .5 ? 1 : 0) + .05 * (1 - s * s)), a = ang + curl * t * t;
      return [cx + x * Math.cos(a) - y * Math.sin(a), cy + x * Math.sin(a) + y * Math.cos(a)]; };
    for (let b = bands - 1; b >= 0; b--) for (let i = 0; i < n; i++) {
      const s = (i + .5) / n * 2 - 1, j = (rnd() - .5) * .5 / bands, t0 = Math.max(0, (b - .28) / bands + (b ? j : 0)), t1 = Math.min(1, (b + 1) / bands + (b < bands - 1 ? j + .1 / bands : 0));
      const p = pt(t0, s), q = pt(t1, s), c = ramp(pal, (t0 + t1) / 2 * .95 + .05 + .16 * (rnd() - .5) + .10 * Math.abs(s)).map(v => v * (.86 + .28 * rnd()));
      out.push([p[0], p[1], q[0], q[1], w, c]);
    }
  },
  flower(x, y, R, pal, kind) {
    const out = [], rnd = this.rnd, w = 4.6 * this.S, rot = rnd() * 7;
    const rings = kind === 1 ? [[13, .22, 1, .15]] : R > 130 * this.S ? [[11, .5, 1, .26], [9, .34, .80, .27], [7, .2, .60, .24], [5, .08, .40, .2]] : [[8, .38, 1, .33], [6, .2, .72, .30], [5, .06, .44, .22]];
    rings.forEach(([n, r0, r1, wd], k) => { for (let i = 0; i < n; i++) this.petal(out, x, y, rot + (i + k * .5) / n * 6.283, r0 * R, r1 * R * (.93 + .14 * rnd()), wd * R, k ? pal.map((c, q) => mix(c, pal[Math.max(0, q - 1)], .22 * k)) : pal, w, .28 * (kind ? .3 : 1)); });
    const g = hex('#ffc21a'), g2 = hex('#ff7a00');               // french knots
    const kn = Math.round(26 * (R / (90 * this.S)) ** 1.2);
    for (let i = 0; i < kn; i++) { const r = R * (kind === 1 ? .22 : .13) * Math.sqrt((i + .5) / kn), a = i * 2.4, kx = x + r * Math.cos(a), ky = y + r * Math.sin(a), b = rnd() * 6.28, l = 3.4 * this.S; out.push([kx - l * Math.cos(b), ky - l * Math.sin(b), kx + l * Math.cos(b), ky + l * Math.sin(b), 6.6 * this.S, mix(g, g2, rnd())]); }
    return out;
  },
  leaf(out, x, y, a, L, pal) {
    const S = this.S, w = 4.4 * S, n = Math.ceil(L / (w * .72)), W = L * .24;
    const at = t => [x + L * t * Math.cos(a + .5 * t), y + L * t * Math.sin(a + .5 * t), a + .85 * t];
    for (const side of [-1, 1]) for (let i = 0; i < n; i++) {
      const t = (i + .5) / n, m = at(t), h = W * Math.pow(Math.sin(Math.PI * Math.pow(t, .75)), .85), sl = .95, d = m[2] + side * sl;
      const c = ramp(pal, (side > 0 ? .5 : .12) + .42 * t + .14 * (this.rnd() - .5));
      out.push([m[0], m[1], m[0] + h * 1.25 * Math.cos(d), m[1] + h * 1.25 * Math.sin(d), w, c]);
    }
    for (let i = 0; i < 7; i++) { const p = at(i / 7), q = at((i + 1.15) / 7); out.push([p[0], p[1], q[0], q[1], 3.6 * S, pal[2]]); }
  },
  vine(x, y, a, len, pal) {
    const out = [], S = this.S, st = 15 * S, rnd = this.rnd; let k = (rnd() - .5) * .16;
    for (let i = 0; i < len; i++) {
      k += (rnd() - .5) * .07; k = Math.max(-.17, Math.min(.17, k)); a += k;
      const nx = x + st * Math.cos(a), ny = y + st * Math.sin(a), ox = -Math.sin(a) * 2.6 * S, oy = Math.cos(a) * 2.6 * S;
      if (i % 5 === 3) this.leaf(out, x, y, a + (i % 2 ? .85 : -1.25), (46 + 44 * rnd()) * S, pal);
      out.push([x + ox, y + oy, nx + ox * .3, ny + oy * .3, 4.6 * S, pal[1]], [x - ox, y - oy, nx - ox * .3, ny - oy * .3, 4.6 * S, pal[2]]);
      x = nx; y = ny;
    }
    return out;
  },
  butterfly(x, y, R, pal) {
    const out = [], a = this.rnd() * 6.28, w = 4.2 * this.S, p2 = [pal[3], pal[2], pal[1], pal[0]];
    for (const s of [-1, 1]) { this.petal(out, x, y, a + s * 2.15, R * .08, R * .74, R * .30, pal, w, s * .3); this.petal(out, x, y, a + s * 1.05, R * .06, R * 1.05, R * .36, p2, w, -s * .25);
      this.petal(out, x + R * .5 * Math.cos(a + s * .95), y + R * .5 * Math.sin(a + s * .95), a + s, 0, R * .3, R * .12, pal, w, 0); }
    for (let i = 0; i < 9; i++) { const t = (i / 9 - .45) * R * .8, bx = x + t * Math.cos(a), by = y + t * Math.sin(a), h = R * .06; out.push([bx - h * Math.sin(a), by + h * Math.cos(a), bx + h * Math.sin(a), by - h * Math.cos(a), 6 * this.S, hex(i % 2 ? '#15101e' : '#ffb21a')]); }
    return out;
  },
  /** The emptiest or oldest spot out of a few candidates. */
  spot(R) {
    let best = null, bs = -1e9; const m = this.wh * .10;
    for (let i = 0; i < 26; i++) { const x = m + this.rnd() * (this.ww - 2 * m), y = m + this.rnd() * (this.wh - 2 * m); let s = 0;
      for (const p of this.past) { const d = Math.hypot(p.x - x, p.y - y) / (p.R + R); if (d < 1.15) s -= (1.15 - d) * 6 * Math.max(.12, 1 - (this.n - p.n) / 26); }
      if (s > bs) { bs = s; best = [x, y]; } }
    this.past.push({ x: best[0], y: best[1], R, n: this.n++ }); if (this.past.length > 60) this.past.shift(); return best;
  },
  sew(E, list) {
    if (!list.length) return;
    const v = new Float32Array(list.length * 66); let o = 0;
    for (const [x0, y0, x1, y1, w, c] of list) {
      const dx = x1 - x0, dy = y1 - y0, l = Math.hypot(dx, dy) || 1, tx = dx / l, ty = dy / l, h = w * .5 * 1.45, nx = -ty * h, ny = tx * h, sd = this.rnd();
      for (const [u, s] of [[0, -1], [1, -1], [1, 1], [0, -1], [1, 1], [0, 1]]) {
        v[o++] = x0 + dx * u + nx * s; v[o++] = y0 + dy * u + ny * s; v[o++] = u; v[o++] = s; v[o++] = tx; v[o++] = ty; v[o++] = c[0]; v[o++] = c[1]; v[o++] = c[2]; v[o++] = l / w; v[o++] = sd; }
    }
    const u = { uWorld: [this.ww, this.wh] };
    E.draw('sewc', 'col', v, {}, u); E.draw('sewd', 'dir', v, {}, u, null);
  },
  frame(E, a, t, dt) {
    const S = this.S, rnd = this.rnd, asp = E.W / E.H, add = (list, rate) => this.heads.push({ list, i: 0, rate });
    const pal = () => SILKS[(this.pi = ((this.pi || 0) + 1 + Math.floor(rnd() * 2)) % SILKS.length)];
    if (a.hit > .3) {
      const big = a.slam > .5, R = (big ? 235 : 62 + 62 * a.hit * (.6 + .5 * rnd())) * S, [x, y] = big ? [this.ww * (.36 + .28 * rnd()), this.wh * (.42 + .16 * rnd())] : this.spot(R);
      if (big) this.past.push({ x, y, R, n: this.n++ });
      if (!big && a.hit > .6) { const r2 = (50 + 34 * rnd()) * S, [u, v] = this.spot(r2); add(this.flower(u, v, r2, pal(), rnd() < .5 ? 1 : 0), 90); }
      add(rnd() < .22 && !big ? this.butterfly(x, y, R * 1.15, pal()) : this.flower(x, y, R, pal(), !big && rnd() < .3 ? 1 : 0), big ? 520 : 190);
      this.rips.push({ x: (x / this.ww - .5) * this.k * asp + asp / 2, y: (y / this.wh - .5) * this.k + .5, r: 0, a: .35 + .45 * a.hit + 1.5 * a.slam }); if (this.rips.length > 5) this.rips.shift();
    }
    // the tune sews vines, in from the last flower
    this.vt = (this.vt || 0) + dt * a.mid * (1 - a.sil) * 4.4;
    if (this.vt > 1) { this.vt -= 1; const p = this.past.length && rnd() < .7 ? this.past[this.past.length - 1] : null, an = rnd() * 6.28;
      const x = p ? p.x + p.R * .95 * Math.cos(an) : rnd() * this.ww, y = p ? p.y + p.R * .95 * Math.sin(an) : rnd() * this.wh; add(this.vine(x, y, an, 12 + Math.floor(12 * rnd()), LEAF[Math.floor(rnd() * 3)]), 34); }
    if (rnd() < a.high * .5) { const [x, y] = [rnd() * this.ww, rnd() * this.wh], c = pal()[2], o = []; for (let i = 0; i < 9; i++) { const q = i / 9 * 6.28; o.push([x + 3 * S * Math.cos(q), y + 3 * S * Math.sin(q), x + 13 * S * Math.cos(q), y + 13 * S * Math.sin(q), 4 * S, c]); } add(o, 5); }
    // sew: ground first (so later motifs sit on it), then every open motif in turn
    const sil = 1 - a.sil, gq = this.base.slice(this.bi, this.bi += Math.round((60 + 230 * a.mid + 260 * a.kick) * sil)), now = gq;
    this.sewnGround = gq.length; this.sewn = now; // for the keyboard show (keys/shows.ts)
    for (const h of this.heads) { const k = Math.ceil(h.rate * Math.max(sil, .12)); for (let j = 0; j < k && h.i < h.list.length; j++) now.push(h.last = h.list[h.i++]); }
    this.sew(E, now);
    for (const r of this.rips) { r.r += dt * 1.15; r.a *= Math.exp(-dt * 1.9); }
    const rip = []; for (let i = 0; i < 5; i++) { const r = this.rips[i]; rip.push(...(r ? [r.x, r.y, r.r, r.a] : [0, 0, 0, 0])); }
    this.lamp += dt * (.35 + .9 * a.mid + 1.8 * a.kick); this.slack += (.35 + 1.1 * a.sub - this.slack) * .12;
    const z = (1 - .035 * a.kick) / this.k, view = [.5 + .035 * Math.sin(t * .21), .5 + .035 * Math.cos(t * .27), z];
    E.pass('show', 'scn', { tCol: 'col', tDir: 'dir' }, { uRip: rip, uView: view, uLamp: [asp * (.5 + .42 * Math.sin(this.lamp * .8)), .55 + .4 * Math.cos(this.lamp * .53)], uSlack: this.slack });
    // needles, drawn live above the cloth
    const nv = [], quad = (x0, y0, x1, y1, w, c, kind) => { const dx = x1 - x0, dy = y1 - y0, l = Math.hypot(dx, dy) || 1, nx = -dy / l * w, ny = dx / l * w; for (const [u, s] of [[0, -1], [1, -1], [1, 1], [0, -1], [1, 1], [0, 1]]) nv.push(x0 + dx * u + nx * s, y0 + dy * u + ny * s, u, s, dx / l, dy / l, ...c, l / w, kind); };
    const scr = (x, y) => [((x / this.ww - view[0]) / z + .5) * E.W, ((y / this.wh - view[1]) / z + .5) * E.H];
    for (const h of this.heads) if (h.last && h.i < h.list.length) {
      const [x, y] = scr(h.last[2], h.last[3]), [sx, sy] = scr(h.last[0], h.last[1]), an = .9 + .35 * Math.sin(h.i * .7 + t * 9), l = 92 * S, ex = x + l * Math.cos(an), ey = y + l * Math.sin(an);
      quad(x + 6 * S, y - 9 * S, ex + 26 * S, ey - 34 * S, 7 * S, [-1, 0, 0], 0);
      let px = x + .9 * l * Math.cos(an), py = y + .9 * l * Math.sin(an);
      for (let i = 1; i <= 12; i++) { const q = i / 12, bx = px * (1 - q) + sx * q, b2 = py * (1 - q) + sy * q, wob = Math.sin(q * 3.14) * 46 * S, X = bx + wob * Math.cos(t * 5 + h.rate), Y = b2 + wob * .8; if (i > 1) quad(h.qx, h.qy, X, Y, 1.7 * S, h.last[5], 1); h.qx = X; h.qy = Y; }
      quad(x, y, ex, ey, 3 * S, [1, 1, 1], 0);
    }
    this.heads = this.heads.filter(h => h.i < h.list.length);
    E.draw('needle', 'scn', new Float32Array(nv), {}, { uWorld: [E.W, E.H] });
    E.pass('final', null, { tScn: 'scn' });
  },
};

export default viz;

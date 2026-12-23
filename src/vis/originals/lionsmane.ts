// LION'S MANE: the largest jellyfish on Earth, swimming on the beat, its tentacles streaming
// over the camera with waves of living light running down them.
// Engine: position-based rope physics (JS: ~300 tentacles, 24 links each, in a moving water
// field) and a contracting parametric bell, rasterised as translucent HDR geometry.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
const BG = `uniform float uDepth;uniform vec2 uBell;
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<4;i++){s+=a*noise(p);p=rot(.5)*p*2.03+2.;a*=.5;}return s;}
void main(){vec2 uv=gl_FragCoord.xy/uRes;float asp=uRes.x/uRes.y;vec2 p=vec2((uv.x-.5)*asp,uv.y);
 vec3 c=mix(vec3(.020,.004,.085),vec3(.0,.10,.24),smoothstep(0.,.75,uv.y));c=mix(c,vec3(.01,.42,.50),pow(uv.y,3.5)*.8);
 vec2 s=p-vec2(.15,1.55);float a=atan(s.x,-s.y),r=length(s);                       // light shafts from the surface
 float sh=pow(noise(vec2(a*9.+uTime*.12,uTime*.15)),2.)*1.1+pow(noise(vec2(a*23.-uTime*.2,3.)),3.)*.8;
 c+=vec3(.05,.50,.55)*sh*exp(-r*1.15)*(1.2+.8*uMid);
 float m=fbm(p*2.2+vec2(uTime*.05,-uTime*.10)+fbm(p*3.-uTime*.06));
 c+=mix(vec3(.30,.0,.36),vec3(.0,.20,.42),uv.y)*m*m*(.45+.9*uSub);
 vec2 b=p-uBell;c+=vec3(.75,.10,.32)*exp(-dot(b,b)*2.6)*(.12+.45*uKick);
 O=vec4(c*vec3(.62,.42,.50),1);}`;
const LENS = `uniform sampler2D tScn;uniform vec4 uWave;
void main(){vec2 uv=gl_FragCoord.xy/uRes;float asp=uRes.x/uRes.y;vec2 d=(uv-uWave.xy)*vec2(asp,1);float r=length(d)+1e-3;
 float k=exp(-pow((r-uWave.z)*7.,2.))*uWave.w;                                      // pressure wave bends the light
 vec2 w=vec2(noise(uv*6.+uTime*.6),noise(uv*6.+9.-uTime*.5))-.5;
 vec2 o=d/r*k*.035/vec2(asp,1)+w*.004;
 vec3 c=vec3(texture(tScn,uv-o*1.25).r,texture(tScn,uv-o).g,texture(tScn,uv-o*.75).b);
 O=vec4(c*(1.+k*.35),1);}`;
const NT = 288, NL = 24, BT = 96, BS = 30;
const mixc = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
const PALT = [[.10, .85, 1.3], [.35, .28, 1.5], [1.25, .12, .85], [1.5, .30, .22], [1.45, .75, .12], [.15, 1.15, .65]];
const cyc = x => cyc0(x).map(v => v ** 1.7 * .9);
const cyc0 = x => { x = ((x % 6) + 6) % 6; const i = Math.floor(x); return mixc(PALT[i], PALT[(i + 1) % 6], x - i); };
const viz: OriginalViz = {
  title: "Lion's Mane", fixedRate: 30, blurb: 'A giant jellyfish swims on the beat; every hit sends light racing down its tentacles',
  setup(E) {
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale); E.buffer('fin', E.W * E.tier.scale, E.H * E.tier.scale);
    E.program('bg', BG); E.program('lens', LENS); E.program('post', POST_FS);
    this.st = new Strokes(E, 30000);
    E.geoProgram('bell', `in vec4 aP;in vec4 aQ;out vec4 vP;out vec4 vQ;uniform float uAsp;void main(){vP=aP;vQ=aQ;gl_Position=vec4(aP.x/uAsp*2.-1.,aP.y*2.-1.,0,1);}`,
    `in vec4 vP;in vec4 vQ;out vec4 O;uniform float uT,uK,uM,uSl,uAge,uAsp;
float h(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h(i),h(i+vec2(1,0)),f.x),mix(h(i+vec2(0,1)),h(i+1.),f.x),f.y);}
void main(){float s=vP.z,th=vP.w,fr=vQ.x,inn=vQ.y;                 // s: apex 0 to rim 1
 float lobe=abs(sin(th*8.)),ca=cos(th),sa=sin(th);
 float vein=pow(1.-abs(sin(th*16.+(n(vec2(ca*4.+s*5.,sa*4.))-.5)*2.4*s)),9.)*smoothstep(.12,.55,s);
 float net=pow(1.-abs(n(vec2(ca*9.+s*3.,sa*9.+s*8.))*2.-1.),10.)*smoothstep(.4,.9,s);
 float tex=n(vec2(ca*26.,sa*26.)*(.3+s))*.5+n(vec2(ca*11.+s*9.,sa*11.))*.5;
 vec3 skin=mix(vec3(1.25,.34,.05),vec3(1.05,.04,.24),smoothstep(.1,.75,s));skin=mix(skin,vec3(.50,.06,.85),smoothstep(.72,1.,s));
 float rim=pow(fr,2.2);
 vec3 c=skin*(.11+.18*tex)*(1.+uK*.8);
 c+=skin*skin*rim*.75+vec3(.10,.45,.9)*pow(fr,7.)*.45;
 c+=mix(vec3(1.3,.55,.12),vec3(1.2,.12,.55),s)*(vein*.55+net*.35)*(.45+1.1*uM+uK);
 float pw=exp(-pow((s-uAge*2.6)*7.,2.))*exp(-uAge*1.5);c+=vec3(.10,.85,1.35)*pw*(.8*tex+vein*1.6);          // the hit runs out from the crown
 c+=vec3(1.4,.5,.12)*exp(-pow(s*3.2,2.))*(.35+.9*uK);
 float edge=smoothstep(1.,.965,s+.05*(1.-lobe));
 float al=(.16+.42*rim+.25*vein*(1.-inn))*edge;c*=mix(1.,.62,inn)*(1.-.55*uSl);
 O=vec4(c*c*edge*.62+c*edge*.12,min(al*1.35,.9));}`);
    this.sd = 31; const r = () => this.r();
    this.c = 0; this.cv = 0; this.y = 0; this.vy = 0; this.x = 0; this.vx = 0; this.age = 9; this.pulses = []; this.wave = [.5, .7, 9, 0]; this.tilt = 0; this.bd = new Float32Array(BT * BS * 2 * 6 * 8);
    this.T = [];
    // phones get fewer tentacles (the rope solver runs in JS every step)
    const nt = E.tier.name === 'mobile' ? 150 : NT;
    for (let i = 0; i < nt; i++) { const arm = i < 36, cl = Math.floor(r() * 8), th = arm ? r() * 6.283 : (cl + .5 + (r() - .5) * .72) / 8 * 6.283, s = arm ? .16 + .3 * r() : .62 + .30 * r();
      const len = arm ? 2.2 + 1.6 * r() : 2.6 + 4.6 * r() ** 1.3, T = { th, s, arm, len: len / NL, hue: arm ? 2.6 + r() * 1.3 : cl * .75 + r() * .7, w: arm ? .055 + .05 * r() : .006 + .013 * r() ** 2, ph: r() * 6.28, sp: 1.6 + r() * 1.2, p: new Float32Array(NL * 3), o: new Float32Array(NL * 3), lit: r() };
      const a = this.bell(s, th); for (let k = 0; k < NL; k++) { const f = k * T.len; T.p[k * 3] = T.o[k * 3] = a[0] * (1 + .16 * f) + (r() - .5) * .05; T.p[k * 3 + 1] = T.o[k * 3 + 1] = a[1] - f * .85; T.p[k * 3 + 2] = T.o[k * 3 + 2] = a[2] * (1 + .16 * f); } this.T.push(T); }
    for (let i = 0; i < 90; i++) this.phys(1 / 30, i / 30 - 3, { sub: .3, mid: .3, kick: 0, sil: 0 });
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  /** bell surface point: s 0 (crown) .. 1 (rim); this.c = contraction 0..1 */
  bell(s, th) { const c = this.c, u = s * 1.72, R = 1.75 * (Math.sin(Math.min(u, 1.571)) - Math.max(0, u - 1.571) * .5) * (1 - .40 * c * s * s) * (1 + .035 * Math.sin(th * 8 + 1.57) * s * s), Y = (.78 + .30 * c) * Math.cos(u) - .22 * s * s * (1 + 1.4 * c) - .05 * Math.abs(Math.sin(th * 8)) * s ** 6;
    const x = R * Math.cos(th), z = R * Math.sin(th), a = this.tilt || 0, ca = Math.cos(a), sa = Math.sin(a); return [x * ca - Y * sa + (this.x || 0), x * sa + Y * ca + .95 + (this.y || 0), z]; },
  phys(dt, t, a) {
    const thrust = Math.max(0, this.cv), down = -thrust * .35 - .02;
    for (const T of this.T) { const p = T.p, o = T.o, A = this.bell(T.s, T.th); p[0] = A[0]; p[1] = A[1] - .02; p[2] = A[2];
      const drag = .90, cx = Math.cos(T.th), cz = Math.sin(T.th);
      for (let k = 1; k < NL; k++) { const i = k * 3, f = k / NL; let vx = (p[i] - o[i]) * drag, vy = (p[i + 1] - o[i + 1]) * drag, vz = (p[i + 2] - o[i + 2]) * drag; o[i] = p[i]; o[i + 1] = p[i + 1]; o[i + 2] = p[i + 2];
        const x = p[i], y = p[i + 1], z = p[i + 2], am = (.55 + 1.6 * a.mid) * (1 - .7 * a.sil) * (T.arm ? .5 : 1);
        const fx = Math.sin(y * 1.3 + t * .9 + z) * .9 + Math.sin(y * 2.9 - t * 1.7 + T.ph) * .45, fz = Math.cos(y * 1.1 - t * .7 + x) * .8 + Math.cos(y * 2.6 + t * 1.5 + T.ph) * .4;
        // the jet from the closing bell blasts the curtain outward
        const r = Math.hypot(x - this.x, z) + .1, jet = thrust * Math.exp(-(((y - this.y - .2 + 1.2 * f) * .6) ** 2)) * (T.arm ? .35 : 2.4);   // the heavy oral arms stay under the bell
        vx += (fx * am + (x - this.x) / r * jet + cx * (T.arm ? 0 : .35)) * dt * dt; vz += (fz * am + z / r * jet + cz * (T.arm ? 0 : .35) - .15) * dt * dt; vy += (-1.5 - thrust * 1.1 + .5 * Math.sin(t * .8 + T.ph + f * 4) * am) * dt * dt;
        p[i] += vx; p[i + 1] += vy; p[i + 2] += vz; }
      for (let it = 0; it < 5; it++) for (let k = 1; k < NL; k++) { const i = k * 3, j = i - 3, dx = p[i] - p[j], dy = p[i + 1] - p[j + 1], dz = p[i + 2] - p[j + 2], l = Math.hypot(dx, dy, dz) + 1e-6, e = (l - T.len) / l; if (k === 1) { p[i] -= dx * e; p[i + 1] -= dy * e; p[i + 2] -= dz * e; } else { const h = e * .5; p[i] -= dx * h; p[i + 1] -= dy * h; p[i + 2] -= dz * h; p[j] += dx * h; p[j + 1] += dy * h; p[j + 2] += dz * h; } } }
  },
  frame(E, a, t, dt) {
    const asp = E.W / E.H, r = () => this.r(), live = 1 - a.sil;
    this.age += dt;
    if (a.hit > .2) { this.cv += 3.6 + 6.5 * a.hit + 4 * a.slam; if (a.hit > .4) this.age = 0; this.pulses.push({ t: 0, k: .45 + a.hit + a.slam * .8, c: this.pulses.length * 1.7 + a.beats * .9 }); this.vx += (r() - .5) * .5; }
    this.cv += (-this.c * 46 - this.cv * 5.5) * dt; this.c = Math.max(-.12, Math.min(1, this.c + this.cv * dt));
    this.c += .0; const idle = .05 * Math.sin(t * 1.4) * a.sil;
    this.vy += (Math.max(0, this.cv) * .42 - this.y * 2.6 - .30 - this.vy * 1.5) * dt; this.y += this.vy * dt + idle * dt; this.vx += (-this.x * .9 - this.vx * .8) * dt; this.x += this.vx * dt; this.tilt = this.x * -.5 + .13 * Math.sin(t * .33) - this.vx * .1;
    this.phys(dt, t, a);
    // camera: just under the rim, looking up into the bell
    const ya = .22 * Math.sin(t * .11), pt = -.13 + .07 * Math.sin(t * .23), D = 3.5 / Math.min(1, asp * .85), cy = Math.cos(ya), sy = Math.sin(ya), cp = Math.cos(pt), sp = Math.sin(pt);
    const P = (x, y, z) => { y += -.10; const X = x * cy + z * sy, Z0 = -x * sy + z * cy, Y = y * cp - Z0 * sp * -1 * -1, Z = y * sp + Z0 * cp + D; const w = Math.max(Z, .25), f = 1.42 / w; return [(X * f + asp) * .5, (Y * f + 1) * .5, f * .5, Z]; };
    const bc = P(this.x, .95 + this.y, 0);
    if (a.hit > .5) this.wave = [bc[0] / asp, bc[1], .05, a.hit]; this.wave[2] += dt * 1.5; this.wave[3] *= Math.exp(-dt * 2.4);
    E.pass('bg', 'scn', {}, { uBell: [bc[0] - asp / 2, bc[1]] });
    for (const q of this.pulses) q.t += dt; this.pulses = this.pulses.filter(q => q.t < 3.2);
    const draw = (sel) => { for (const T of this.T) { if (!sel(T)) continue; const pts = []; const base = cyc(T.hue + t * .05), br = ((T.arm ? .10 : .13) * (.35 + .65 * live) + .08 * a.mid) * (.25 + 1.3 * T.lit * T.lit);
      for (let k = 0; k < NL; k++) { const i = k * 3, q = P(T.p[i], T.p[i + 1], T.p[i + 2]); if (q[3] < .55) break; const f = k / (NL - 1);
        let c = base, g = br * (1 - .55 * f) * (1 + a.high * .9 * Math.sin(k * 2.7 + t * 23 + T.ph)); const d = k * T.len;
        for (const u of this.pulses) { const x = (d - u.t * T.sp * 2.1 + .1 - T.lit * .5) * 4.2, e = Math.exp(-x * x) * u.k * Math.exp(-u.t * .55); if (e > .02) { c = mixc(c, cyc(u.c + T.hue * .3), Math.min(1, e)); g += e * (.18 + .55 * T.lit); } }
        const near = Math.max(0, 1 - q[3] / 2.2), wob = T.arm ? 1 + .30 * Math.sin(k * 1.3 + t * 2 + T.ph) : 1;     // close ones go soft and wide, like a real lens
        pts.push({ x: q[0], y: q[1], w: Math.max(.0011, T.w * (T.arm ? 1 : .8) * wob * (T.arm ? 1 - .6 * f : 1 - .5 * f) * q[2] * 2 * (1 + near * 3)), c, k: g * (1 - near * .75) * Math.min(1, k / 3) * Math.min(1, (q[3] - .55) * 2), a: (T.arm ? .55 : .62) * Math.min(1, k / 3) * (1 - near) }); }
      if (pts.length > 1) this.st.line(pts); } };
    const zb = T => T.p[2] * cy - T.p[0] * sy;
    draw(T => !T.arm && zb(T) >= 0); this.st.flush('scn', 'over', .45);
    // bell: far wall first, then the oral arms inside it, then the near wall
    const G = [], idx = (s, k) => s * (BT + 1) + k; for (let s = 0; s <= BS; s++) for (let k = 0; k <= BT; k++) { const S = .001 + s / BS * .999, th = k / BT * 6.28319, p = this.bell(S, th), q = P(...p); G.push([q, S, th, p]); }
    const eye = [(-D * -sy) * 0, 0, 0]; const half = near => { let n = 0; const d = this.bd; const V = (g, fr, inn) => { const o = n++ * 8; d[o] = g[0][0]; d[o + 1] = g[0][1]; d[o + 2] = g[1]; d[o + 3] = g[2]; d[o + 4] = fr; d[o + 5] = inn; d[o + 6] = 0; d[o + 7] = 0; };
      for (let s = 0; s < BS; s++) for (let k = 0; k < BT; k++) { const A = G[idx(s, k)], B = G[idx(s, k + 1)], C = G[idx(s + 1, k)], Dd = G[idx(s + 1, k + 1)], ar = (B[0][0] - A[0][0] + Dd[0][0] - C[0][0]) * (C[0][1] - A[0][1]) - (B[0][1] - A[0][1] + Dd[0][1] - C[0][1]) * (C[0][0] - A[0][0]); if ((ar > 0) !== near) continue;
        const fr = (g) => g.f; V(A, fr(A), near ? 0 : 1); V(B, fr(B), near ? 0 : 1); V(C, fr(C), near ? 0 : 1); V(C, fr(C), near ? 0 : 1); V(B, fr(B), near ? 0 : 1); V(Dd, fr(Dd), near ? 0 : 1); }
      E.drawGeo('bell', 'scn', d.subarray(0, n * 8), n, [['aP', 4], ['aQ', 4]], 'over', { uAsp: asp, uT: t, uK: a.kick, uM: a.mid, uSl: a.sil, uAge: this.age }); };
    // smooth fresnel from finite-difference normals and the view ray
    const cam = [D * cp * sy * 1, +.10 - D * sp, -D * cp * cy]; for (let s = 0; s <= BS; s++) for (let k = 0; k <= BT; k++) { const g = G[idx(s, k)], u = this.bell(g[1] + .02, g[2]), v = this.bell(Math.max(g[1], .03), g[2] + .04), b = this.bell(Math.max(g[1], .03), g[2]), p = g[3]; const e1 = [u[0] - p[0], u[1] - p[1], u[2] - p[2]], e2 = [v[0] - b[0], v[1] - b[1], v[2] - b[2]]; const nn = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]], vw = [cam[0] - p[0], cam[1] - p[1], cam[2] - p[2]]; g.f = 1 - Math.min(1, Math.abs(nn[0] * vw[0] + nn[1] * vw[1] + nn[2] * vw[2]) / (Math.hypot(...nn) * Math.hypot(...vw) + 1e-9)); }
    half(false); draw(T => T.arm); this.st.flush('scn', 'over', .25); half(true);
    draw(T => !T.arm && zb(T) < 0); this.st.flush('scn', 'over', .45);
    E.pass('lens', 'fin', { tScn: 'scn' }, { uWave: this.wave });
    E.pass('post', null, { tScn: 'fin' }, { uBloom: .5, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .7 });
  },
};

export default viz;

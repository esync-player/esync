// WET OIL: a canvas that never stops being painted. Bristle strokes are ribbons that follow
// the form of the subject; each leaves pigment AND relief in a persistent paint buffer, and
// drags the wet paint under it (a low-resolution velocity buffer advects the picture). The
// finished view lights the relief like real impasto: raking lamp, cast shadow, wet varnish.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const ATTR = [['aPos', 2], ['aUV', 2], ['aDir', 2], ['aCol', 3], ['aCol2', 3], ['aP', 4]];
const VS = `in vec2 aPos;in vec2 aUV;in vec2 aDir;in vec3 aCol;in vec3 aCol2;in vec4 aP;
out vec2 vUV;out vec2 vDir;flat out vec3 vC;flat out vec3 vC2;flat out vec4 vP;
void main(){vUV=aUV;vDir=aDir;vC=aCol;vC2=aCol2;vP=aP;gl_Position=vec4(aPos/vec2(uScreen.x/uScreen.y,1)*2.-1.,0,1);}`;
const BRUSH = `in vec2 vUV;in vec2 vDir;flat in vec3 vC;flat in vec3 vC2;flat in vec4 vP; // vP: seed, body, knife, half width
void main(){float u=vUV.x,v=vUV.y,s=vP.x*97.;
 float w=min(mix(7.,2.6,vP.z),vP.w*uRes.y*.062);   // no bristle finer than about 3 pixels
 float br=noise(vec2(v*w*2.2+s,u*1.3+s))*.6+noise(vec2(v*w*5.+s*2.,u*2.6))*.4;   // bristles
 float load=1.-.75*u*u;                                                        // paint runs out
 float bl=step(1.5,vP.y);float edge=mix(smoothstep(1.,.80,abs(v)+.16*(noise(vec2(u*7.,s))-.5)*2.),smoothstep(1.,.78,length(vec2(u*2.-1.,v))+.3*(noise(vec2(u*3.+s,v*2.))-.5)),bl);
 float rag=.10*(noise(vec2(v*5.+s,s*3.))-.5)+.07*v*v;
 float lead=smoothstep(.0,.05,u-.06*v*v-rag*.4)*smoothstep(1.,.93,u+rag+.05*v*v);
 float a=edge*lead*smoothstep(.10,.34,br*.75+load*.55-.18);
 if(a<.02)discard;
 float ridge=smoothstep(.55,.88,abs(v))*smoothstep(1.,.92,abs(v));                // paint squeezed to the sides
 float h=vP.y*(.25+.85*br+.75*ridge*(1.-.3*u)+.5*smoothstep(.75,.95,u))*load;
 h=mix(h,vP.y*(.55+.18*br+1.1*ridge),vP.z);
 vec3 c=mix(vC,vC2,smoothstep(.45,.75,noise(vec2(v*w*1.3+s*3.,u*1.1))));          // two colours on one brush
 O=vec4(c,h)*a;
 O.a=a; O.rgb=c*a; gl_FragDepth=0.;
}`;
// relief goes to its own buffer, blended by the same coverage
const RELIEF = BRUSH.replace('O.a=a; O.rgb=c*a;', 'O=vec4(h*a,0.,0.,a);').replace('O=vec4(c,h)*a;', '');
const VEL = `in vec2 vUV;in vec2 vDir;flat in vec3 vC;flat in vec3 vC2;flat in vec4 vP;
void main(){float a=smoothstep(1.,.2,abs(vUV.y));O=vec4(vDir*a*(.4+vP.z),0.,a);}`;
const DECAY = `uniform sampler2D tV;void main(){vec2 uv=gl_FragCoord.xy/uRes,e=1./uRes;
 vec4 c=texture(tV,uv)*.5+(texture(tV,uv+vec2(e.x,0))+texture(tV,uv-vec2(e.x,0))+texture(tV,uv+vec2(0,e.y))+texture(tV,uv-vec2(0,e.y)))*.125;O=c*.80;}`;
const DRAG = `uniform sampler2D tP,tV;uniform float uAmt,uRel;void main(){vec2 uv=gl_FragCoord.xy/uRes;
 vec2 v=texture(tV,uv).xy*uAmt/vec2(uRes.x/uRes.y,1.);
 if(dot(v,v)<1e-9){O=texelFetch(tP,ivec2(gl_FragCoord.xy),0);if(uRel>.5)O.r*=.996;return;}
 O=texture(tP,uv-v);if(uRel>.5)O.r*=.994;}`;
const LIGHT = `uniform sampler2D tP,tH;uniform vec3 uLamp;uniform float uZoom,uWet;
float H(vec2 u){return texture(tH,u).r;}
vec3 aces(vec3 x){return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
void main(){vec2 uv=(gl_FragCoord.xy/uRes-.5)*uZoom+.5,sz=vec2(textureSize(tH,0)),e=max(1.,floor(sz.y/720.+.5))/sz;float asp=uRes.x/uRes.y;
 vec2 p=gl_FragCoord.xy/uRes.y;
 float h=H(uv);
 vec2 g=vec2(H(uv+vec2(e.x,0))-H(uv-vec2(e.x,0)),H(uv+vec2(0,e.y))-H(uv-vec2(0,e.y)))*.5;
 vec2 g2=vec2(H(uv+vec2(3.*e.x,0))-H(uv-vec2(3.*e.x,0)),H(uv+vec2(0,3.*e.y))-H(uv-vec2(0,3.*e.y)))/6.;
 vec3 N=normalize(vec3(-(g*.75+g2*.5)*5.2,1.));
 vec3 L=normalize(vec3(uLamp.xy-p,uLamp.z));
 float sh=0.;for(int i=1;i<=7;i++){float s=float(i);sh=max(sh,(H(uv+L.xy*e*s*1.5)-h)-s*.055*L.z*2.);}
 sh=1.-.62*smoothstep(0.,.28,sh);
 float df=max(dot(N,L),0.)/max(L.z,.35);
 vec3 c=texture(tP,uv).rgb;c=max(c,0.);
 float cav=clamp(1.+(h-(H(uv+vec2(4.*e.x,0))+H(uv-vec2(4.*e.x,0))+H(uv+vec2(0,4.*e.y))+H(uv-vec2(0,4.*e.y)))*.25)*.9,.55,1.3);
 vec3 Hf=normalize(L+vec3(0,0,1));float nh=max(dot(N,Hf),0.);
 float sp=pow(nh,70.)*.42+pow(nh,14.)*.035;
 vec3 o=c*(.20+.92*df*sh)*cav+vec3(1.,.96,.88)*sp*sh*uWet;
 vec2 d=gl_FragCoord.xy/uRes-.5;o*=1.-.5*dot(d,d);
 o=aces(o*1.18);float l=dot(o,vec3(.3,.59,.11));o=mix(vec3(l),o,1.16);
 O=vec4(pow(max(o,0.),vec3(1./2.2)),1);}`;

const hex = h => [1, 3, 5].map(i => (parseInt(h.slice(i, i + 2), 16) / 255) ** 2.2);
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const P = o => { for (const k in o) o[k] = o[k].map(hex); return o; };
const ramp = (p, t) => { t = Math.max(0, Math.min(.9999, t)) * (p.length - 1); const i = Math.floor(t); return mix(p[i], p[i + 1], t - i); };
const C = P({ dusk: ['#ffd23a', '#ff8a1e', '#f5373c', '#c2207e', '#5a2aa8', '#2340b8'], field: ['#0b3d1e', '#1f7a2e', '#9ab81e', '#ffc81e'], poppy: ['#ff2a12', '#e1062c', '#ff5a1e', '#ff86a0'],
  sea: ['#04143c', '#0a3f8c', '#0a8aa8', '#3fe0c0', '#f4fff4'], storm: ['#1a1240', '#4a2288', '#a83a9c', '#ff7a5a', '#ffd86a'],
  fire: ['#7a0c1e', '#d8281a', '#ff7a12', '#ffc21a', '#fff07a'], wood: ['#1a0c2a', '#4a1e5a', '#f0dcd0'], lake: ['#06225a', '#1050b0', '#1ea0c8', '#ff8a2a', '#ffcf3a'] });
const trunk = (i, yy, asp, t, e) => asp * (.06 + .147 * i + .03 * Math.sin(i * 7.3)) + .10 * (yy - .3) * Math.sin(i * 4 + 1) + .02 * e * Math.sin(t * 1.3 + i) * yy;
const n1 = (x, y) => Math.sin(x * 1.7 + 1.3 * Math.sin(y * 2.1 + .7)) * .5 + Math.sin(y * 2.9 - x * 1.1 + 2.1 * Math.sin(x * .9)) * .5;
// each subject: colour and stroke direction at a point. e = energy of the music in the picture
const SUBJECTS = [
  // poppies under a rolling dusk
  (x, y, t, e, asp, r) => {
    const hz = .40 + .03 * Math.sin(x * 2.2 + 1);
    if (y > hz) {
      const sx = asp * .68, sy = .60, d = Math.hypot(x - sx, y - sy);
      if (d < .11) return { c: mix(C.dusk[0], [1, .95, .6], .6 * r), a: Math.atan2(y - sy, x - sx) + 1.57, L: .12 + 4.4 * d };
      // two counter-turning swells of cloud
      const vx = asp * .27 + .05 * Math.sin(t * .4), vy = .76, d2 = Math.hypot(x - vx, y - vy), sw = Math.exp(-d2 * 3.2), a1 = Math.atan2(y - vy, x - vx) + 1.35, a0 = .35 * Math.sin(x * 3 + t * .5) + .25 * Math.cos(y * 7);
      const a = sw > .28 ? a1 : Math.exp(-d * 4) > .3 ? Math.atan2(y - sy, x - sx) + 1.45 : a0;
      return { c: ramp(C.dusk, d * .95 + .13 * Math.sin(d2 * 26 - t * (1.5 + 3 * e)) * (sw + .35) + .12 * (r - .5)), a, L: Math.min(1, .15 + 6 * d2) };
    }
    const dep = (hz - y) / hz, row = Math.sin((x - asp / 2) / (.12 + dep) * 5 + .8 * Math.sin(t * .8 + x * 3) * e);
    const wind = 1.57 + (.35 + .5 * e) * Math.sin(x * 4 - t * 2.2 + y * 6);
    if (r < .20 + .30 * dep * (row > -.2 ? 1 : 0)) return { c: C.poppy[Math.floor(r * 53) % 4], a: r * 60, L: .13 + .19 * dep, w: .5 + 1.05 * dep, fat: 3.6 };
    return { c: ramp(C.field, .15 + .55 * (1 - dep) + .22 * row + .3 * (r - .5)), a: wind, L: .3 + .5 * dep, w: .3 + .4 * dep };
  },
  // heavy sea under a storm
  (x, y, t, e, asp, r) => {
    for (let i = 0; i < 6; i++) {
      const y0 = .60 - i * .115, k = 3.6 - i * .32, ph = x * k + i * 1.9 + t * (.9 + .15 * i) * (i % 2 ? 1 : .7), am = (.032 + .013 * i) * (1 + 1.1 * e);
      const w = y0 + am * Math.sin(ph + .55 * Math.sin(ph)), nx = i < 5 ? y0 - .115 + am * 1.2 * Math.sin(x * (k - .32) + (i + 1) * 1.9 + t * (.9 + .15 * (i + 1)) * ((i + 1) % 2 ? 1 : .7)) : -1;
      if (y < w && y >= nx) { const u = (w - y) / .15, sl = Math.atan(am * k * Math.cos(ph + .55 * Math.sin(ph)) * (1 + .55 * Math.cos(ph)));
        if (u < .13 + .2 * Math.max(0, Math.sin(ph)) * (.5 + r)) return { c: ramp(C.sea, .84 + .2 * r), a: sl + .5 * (r - .5), L: .42, fat: 1.7, w: .7 };
        return { c: ramp(C.sea, .76 - u * .85 + .22 * (r - .5)), a: sl - .5 * Math.min(u, 1), L: .9 }; }
    }
    const cx = asp * .36, cy = .86, d = Math.hypot((x - cx) * .8, y - cy);
    return { c: ramp(C.storm, .92 - d * 1.15 + .24 * Math.sin(d * 21 - t * 1.4 + 2 * n1(x * 2, y * 3)) * .7 + .14 * (r - .5)), a: Math.atan2(y - cy, (x - cx)) + 1.3 + .4 * Math.min(1, d * 4) * n1(x * 3, y * 3), L: Math.min(1.05, .15 + 5 * d) };
  },
  // birches on fire with autumn, over a lake
  (x, y, t, e, asp, r) => {
    const sh = .30, refl = y < sh, yy = refl ? sh + (sh - y) * 1.5 : y, xx = refl ? x + .02 * Math.sin(y * 60 + t * 3) * (1 + 2 * e) : x;
    let tr = 9; for (let i = 0; i < 7; i++) { tr = Math.min(tr, Math.abs(xx - trunk(i, yy, asp, t, e)) / (.019 + .007 * Math.sin(i * 5))); }
    if (tr < 1 && r < .8) return { c: refl ? mix(C.wood[2], C.lake[1], .5) : r < .16 ? C.wood[0] : mix(C.wood[2], C.wood[1], r * .6), a: refl ? 0 : r < .16 ? .1 : 1.62, L: refl ? .3 : r < .16 ? .13 : .7, w: .5 };
    const cl = n1(xx * 3.3 + .15 * t, yy * 4.2), glow = Math.exp(-((xx - asp * .55) ** 2 * 1.8 + (yy - .62) ** 2 * 3));
    const f = ramp(C.fire, .16 + .34 * cl + .55 * glow + .34 * (r - .5));
    if (refl) return { c: r < .42 ? ramp(C.lake, .1 + .5 * r + .1 * cl) : mix(f, C.lake[2], .22), a: .12 * Math.sin(x * 5 + t), L: .75, w: .5 };
    return { c: r > .93 ? C.lake[2] : f, a: 2.2 * n1(xx * 2.4 + t * .15, yy * 2.6) + 1.2, L: .34, w: .8, fat: 1.35 };
  },
];
// shared with the other oil pieces (Living Loom, Koi in Oil)
export const OILKIT = { ATTR, VS, BRUSH: BRUSH.replace('gl_FragDepth=0.;', ''), RELIEF: RELIEF.replace('gl_FragDepth=0.;', ''), VEL, DECAY, DRAG, LIGHT, hex, mix, ramp, P, n1 };
const viz: OriginalViz = {
  title: 'Wet Oil', fixedRate: 30, keeps: ['paint', 'rel', 'vel'],
  setup(E) {
    const k = E.tier.scale; E.buffer('paint', E.W * k, E.H * k); E.buffer('rel', E.W * k, E.H * k); E.buffer('vel', E.W / 6, E.H / 6);
    E.program('brush', BRUSH.replace('gl_FragDepth=0.;', ''), VS, ATTR); E.program('relief', RELIEF.replace('gl_FragDepth=0.;', ''), VS, ATTR); E.program('velp', VEL, VS, ATTR);
    E.program('decay', DECAY); E.program('drag', DRAG); E.program('light', LIGHT);
    let s = 77; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.asp = E.W / E.H; this.live = []; this.sub = 0; this.old = 0; this.sweep = -9; this.since = 0; this.time = 0; this.en = 0; this.lamp = 0; this.zoom = 0; this.first = true;
  },
  at(x, y, r) { // the picture; during a change, the new subject spreads out from where the knife hit
    const d = Math.hypot(x - this.cx, y - this.cy), k = d < this.sweep ? this.sub : this.old;
    return SUBJECTS[k](x, y, this.time, this.en, this.asp, r);
  },
  stroke(x, y, len, wid, o = {}) {
    const r = this.rnd(), q = this.at(x, y, r), n = 9, L = len * (q.L || 1) * (.7 + .6 * this.rnd()), pts = []; let a = (o.a ?? q.a) + .18 * (this.rnd() - .5); if (this.rnd() < .5 && o.a === undefined) a += Math.PI;
    let px = x - Math.cos(a) * L / 2, py = y - Math.sin(a) * L / 2;
    for (let i = 0; i <= n; i++) { pts.push([px, py, a]); if (o.a === undefined && (q.L || 1) > .5) { let b = this.at(px, py, .5).a; const d = Math.atan2(Math.sin(2 * (b - a)), Math.cos(2 * (b - a))) / 2; a += d * .30; } else a += o.curl || 0; px += Math.cos(a) * L / n; py += Math.sin(a) * L / n; }
    const v = .80 + .42 * this.rnd(), c = (o.c || q.c).map(k => k * v), c2 = mix(c, o.c2 || (this.rnd() < .5 ? c.map((k, i) => Math.min(1, k * 1.9 + [.02, .05, .10][i])) : this.at(x + .12 * (this.rnd() - .5), y + .12 * (this.rnd() - .5), this.rnd()).c), .38);
    this.live.push({ pts, w: wid * (q.w || 1) * (.75 + .5 * this.rnd()), c, c2, s: this.rnd(), body: (o.body || .55) * (q.fat || 1), knife: o.knife || 0, i: 0, sp: o.sp || 3 });
  },
  frame(E, a, t, dt) {
    const asp = this.asp, rnd = this.rnd, sil = 1 - a.sil;
    this.time += dt * (.35 + 1.3 * a.mid * sil + 1.6 * a.kick); this.en += ((a.sub * .6 + a.mid * .5) * sil - this.en) * .1; this.lamp += dt * (.25 + 1.2 * a.kick);
    const rate = this.first ? 1500 : Math.round((14 + 46 * a.mid + 30 * a.kick) * sil + 1);
    if (this.first) { this.cx = asp / 2; this.cy = .5; for (let i = 0; i < 900; i++) this.stroke(rnd() * asp, rnd(), .34, .034, { sp: 9 }); }
    for (let i = 0; i < rate; i++) { const z = rnd(); let X = rnd() * asp, Y = rnd(); if (this.sub === 2 && rnd() < .20) { X = trunk(Math.floor(rnd() * 7), Y, asp, this.time, this.en) + .02 * (rnd() - .5); Y = Math.max(.3, Y); }
      this.stroke(X, Y, z < .25 ? .30 : .19, z < .25 ? .026 : .0145, { body: .45 + .4 * a.sub, sp: this.first ? 9 : 3 }); }
    this.first = false;
    if (a.hit > .3) {
      this.since++; this.zoom += .5 * a.hit + 1.2 * a.slam;
      // a loaded brush slaps the canvas: a cluster of fat strokes
      const x = asp * (.1 + .8 * rnd()), y = .1 + .8 * rnd(), n = Math.round(16 * a.hit);
      for (let i = 0; i < n; i++) { const r = .24 * Math.sqrt(rnd()), b = rnd() * 6.28; this.stroke(x + r * Math.cos(b), y + r * Math.sin(b), .40, .040, { body: 1.25, sp: 4 }); }
      if (a.slam > .5 || this.since >= 14) {
        this.old = this.sub; this.sub = (this.sub + 1) % SUBJECTS.length; this.since = 0; this.sweep = 0; this.cx = x; this.cy = y;
        // palette knife: slabs of the coming picture's colours scraped right across
        const m = a.slam > .5 ? 9 : 4, dir = (rnd() < .5 ? .45 : -.45) + .3 * (rnd() - .5);
        for (let i = 0; i < m; i++) { const k = (i + .5) / m - .5, X = asp / 2 - Math.sin(dir) * k * 1.3 + .3 * (rnd() - .5), Y = .5 + Math.cos(dir) * k * 1.15;
          const c = SUBJECTS[this.sub](rnd() * asp, rnd(), t, 0, asp, rnd()).c, c2 = SUBJECTS[this.sub](rnd() * asp, rnd(), t, 0, asp, rnd()).c;
          this.stroke(X, Y, 1.7, .085 + .03 * rnd(), { a: dir + (i % 2 ? Math.PI : 0), curl: .05 * (rnd() - .5), c, c2, knife: 1, body: 1.15, sp: 1.6 }); this.live[this.live.length - 1].w = .075 + .03 * rnd(); }
      }
    }
    if (this.sweep > -5) { this.sweep += dt * (.35 + 1.6 * a.mid); if (this.sweep > 2.6) { this.old = this.sub; this.sweep = -9; } }
    for (let i = 0; i < 10; i++) if (rnd() < a.high) this.stroke(rnd() * asp, rnd(), .07, .010, { body: 1.45, c: mix(this.at(rnd() * asp, rnd(), rnd()).c, [1, .95, .7], .55) });
    // lay down the next piece of every live stroke
    const v = [];
    this.laid = []; // for the keyboard show (keys/shows.ts)
    for (const k of this.live) {
      const n = k.pts.length - 1, e = Math.min(n, k.i + k.sp);
      const pt = f => { const i = Math.min(n - 1, Math.floor(f)), g = f - i, p = k.pts[i], q = k.pts[i + 1]; return [p[0] + (q[0] - p[0]) * g, p[1] + (q[1] - p[1]) * g, p[2] + (q[2] - p[2]) * g]; };
      const vert = (f, s) => { const [x, y, an] = pt(f), cs = Math.cos(an), sn = Math.sin(an); v.push(x - sn * s * k.w, y + cs * s * k.w, f / n, s, cs, sn, ...k.c, ...k.c2, k.s, k.body, k.knife, k.w); };
      for (let f = k.i; f < e - 1e-3;) { const g = Math.min(e, Math.floor(f + 1 + 1e-6)); vert(f, -1); vert(g, -1); vert(g, 1); vert(f, -1); vert(g, 1); vert(f, 1); f = g; }
      for (let f = k.i + .5; f < e; f++) { const [x, y, an] = pt(f); this.laid.push({ x, y, a: an, w: k.w, c: k.c, body: k.body, knife: k.knife }); }
      k.i = e;
    }
    this.live = this.live.filter(k => k.i < k.pts.length - 1 - 1e-3);
    const data = new Float32Array(v);
    E.pass('decay', 'vel', { tV: 'vel' }); E.draw('velp', 'vel', data);
    const amt = .0035 * sil;
    E.pass('drag', 'paint', { tP: 'paint', tV: 'vel' }, { uAmt: amt, uRel: 0 }); E.pass('drag', 'rel', { tP: 'rel', tV: 'vel' }, { uAmt: amt, uRel: 1 });
    E.draw('brush', 'paint', data); E.draw('relief', 'rel', data);
    this.zoom *= Math.exp(-dt * 5);
    E.pass('light', null, { tP: 'paint', tH: 'rel' }, { uLamp: [asp * (.5 + .75 * Math.cos(this.lamp * .7 + 2.2)), .62 + .7 * Math.sin(this.lamp * .7 + 2.2), .62], uZoom: .985 - .016 * Math.min(this.zoom, 1.5), uWet: .8 + .6 * a.kick });
  },
};

export default viz;

// SPELLWORK: four pens of light draw the song. Each pen is played by one part of the band (drums,
// bass, melody, hi-hats), so its line is that part written out: corners on kicks, curls on bass,
// curves that follow the pitch, squiggles on the hats. Every bead remembers how loud it was.
// Engine: CPU pens (heading + speed) in 3D, a ring of trail samples per wisp, drawn as additive sprites
// (beads, fine thread, depth-of-field discs near the lens, star flares at the heads).
// The state lives on `this` (one object per running copy, made with Object.create), which
// TypeScript can't follow, so this file is not type-checked; the engine and the audio
// analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";

const N = 420; // trail samples per wisp
const WISPS = 4;
const PAL = [
  [[1, .55, .16], [.25, 1, .45], [1, .3, .85], [.3, .8, 1]],
  [[1, .85, .3], [.4, .45, 1], [1, .35, .25], [.3, 1, .8]],
  [[1, .45, .7], [.3, .9, 1], [.95, 1, .3], [.85, .4, 1]],
];

const BG = `uniform float uOrb,uTw;uniform vec2 uOrbP;
void main(){vec2 uv=gl_FragCoord.xy/uRes,p=(gl_FragCoord.xy-.5*uRes)/uRes.y;
 vec3 c=mix(vec3(.002,.001,.008),vec3(.012,.008,.03),uv.y);
 // a far, cold sky: sparse stars that twinkle with the highs
 for(int k=0;k<2;k++){vec2 g=p*(k==0?38.:71.)+float(k)*17.,i=floor(g),f=fract(g)-.5;float h=hash(i+float(k)*9.);
  if(h>.93){vec2 o=vec2(hash(i+3.),hash(i+7.))-.5;float d=length(f-o*.6);float tw=.6+.4*sin(uTime*(2.+h*5.)+h*40.)*uTw;
   c+=vec3(.75,.8,1.)*smoothstep(.09,.0,d)*(k==0?1.2:.7)*tw;}}
 // the moon of the scene: a soft violet orb that breathes with the bass
 float d=length(p-uOrbP);c+=vec3(.3,.15,1.)*(smoothstep(.028,.02,d)*.9+exp(-d*d*400.)*.25)*uOrb;
 O=vec4(c,1);}`;

const VS = `layout(location=0) in vec4 aP;layout(location=1) in vec4 aC;out vec2 vU;out vec4 vC;
void main(){vU=aP.zw;vC=aC;gl_Position=vec4(aP.xy,0,1);}`;
// kind (vC.a): 0 bead, 1 thread, 2 out-of-focus disc, 3 star flare
const FS = `in vec2 vU;in vec4 vC;
void main(){float d=length(vU),k=vC.a;vec3 c=vC.rgb;float a;
 if(k<.5){float body=smoothstep(1.,.86,d);float z=sqrt(max(0.,1.-d*d));vec3 N=vec3(vU,z);float lam=max(0.,dot(N,normalize(vec3(-.4,.5,.8))));
  float spc=pow(max(0.,dot(reflect(vec3(0,0,-1),N),normalize(vec3(-.4,.5,.8)))),24.);
  O=vec4((c*(.25+.9*lam)+vec3(1)*spc*1.2)*body+c*exp(-d*d*1.5)*.35*(1.-body),0);return;}
 else if(k<1.5){a=smoothstep(1.,0.,abs(vU.y))*.9;}
 else if(k<2.5){a=smoothstep(1.,.9,d)*.22+smoothstep(.95,.85,d)*smoothstep(.7,.9,d)*.12;}
 else{float an=atan(vU.y,vU.x);float ray=pow(abs(cos(an*4.)),60.)*exp(-d*2.2)*1.6+pow(abs(cos(an*4.+.3926)),120.)*exp(-d*4.)*.8;a=exp(-d*d*60.)*4.+exp(-d*d*8.)*.8+ray;c=mix(c,vec3(1),.6);}
 O=vec4(c*a,0);}`;

const viz: OriginalViz = {
  title: "Spellwork",
  sub: "Four pens of light, one each for the drums, bass, melody and hi-hats, draw the song as beaded lines",
  fixedRate: 60,
  setup(E) {
    const s = E.tier.scale;
    E.buffer("scn", E.W * s, E.H * s);
    E.program("bg", BG);
    E.program("spr", FS, VS, [["aP", 4], ["aC", 4]]);
    E.program("post", POST_FS);
    this.mob = E.tier.name === "mobile";
    this.n = this.mob ? 200 : N;
    let sd = 7;
    const r = () => (sd = (sd * 16807) % 2147483647) / 2147483647;
    this.r = r;
    this.W = [];
    for (let i = 0; i < WISPS; i++) {
      const a0 = i / WISPS * Math.PI * 2;
      this.W.push({ p: [Math.cos(a0) * .8, Math.sin(a0) * .5, (r() - .5) * .6], h: a0 + 1.6, spin: i % 2 ? 1 : -1, tr: new Float32Array(this.n * 6), head: 0, count: 0, kick: 0, side: 1, sp: 0 });
    }
    this.pal = 0; this.palT = 0; this.palV = 0; this.yaw = 0; this.pitch = .25; this.flare = 0; this.since = 9; this.turn = 0;
    this.buf = new Float32Array((WISPS * (this.n * 2 + 2)) * 6 * 8);
  },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30);
    const live = 1 - a.sil, r = this.r;
    const bands = [a.sub * .45 + a.kick * .6, a.mid * 1.2, a.high * 1.4, a.mid * .6 + a.cent * .6, a.sub * .5 + a.high * .6];
    this.since += dt;
    if (a.slam > .3 && this.since > 1.5) { this.since = 0; this.palT++; }
    this.palV += (this.palT - this.palV) * Math.min(1, dt * 1.5);
    if (a.hit > .2) { this.turn = (this.turn + 1) % WISPS; this.flare = Math.max(this.flare, a.hit); }
    this.flare *= Math.exp(-dt * 4);
    // Each light is a pen held by one part of the band, and its path is that part played out:
    //  0 drum pen: runs straight, and every kick throws it into a sharp corner (a zig-zag per beat)
    //  1 bass pen: always turning; loud bass opens the loop wide, soft bass winds it into a tight curl
    //  2 melody pen: steers by pitch, rising notes curve it one way and falling notes the other
    //  3 hi-hat pen: squiggles, a little kink on every bright transient
    // How fast each pen moves is how loud its part is, so quiet bars bunch the beads together.
    const dc = a.cent - (this.cAvg ?? a.cent); this.cAvg = (this.cAvg ?? a.cent) + dc * Math.min(1, dt * 1.2);
    const hiOn = a.high - (this.hPrev ?? 0) > .08; this.hPrev = a.high;
    for (let i = 0; i < WISPS; i++) {
      const w = this.W[i], b = bands[i];
      let turn = 0, mark = 0;
      if (i === 0) { if (a.hit > .2) { w.side = -w.side; w.h += w.side * (1.7 + .9 * a.hit); w.kick = 1; mark = 1; } }
      else if (i === 1) turn = w.spin * (4.2 - 3.2 * Math.min(1, a.sub * 1.3));
      else if (i === 2) { turn = dc * 60 + w.spin * .5; if (a.slam > .3) { w.h += Math.PI * .8; w.kick = 1; mark = 1; } }
      else { turn = Math.sin(t * 23) * 9 * a.high; if (hiOn) { w.h += (r() - .5) * 2.4; mark = .5; } }
      if (a.hit > .2 && i !== 0 && a.slam > .3) { w.kick = 1; mark = 1; }
      // keep the drawing on the page: the further a pen strays, the harder it turns home
      const R = Math.hypot(w.p[0] * .36, w.p[1] * .7);
      if (R > 1.0) { const home = Math.atan2(-w.p[1], -w.p[0]); let dd = home - w.h; dd = Math.atan2(Math.sin(dd), Math.cos(dd)); turn += dd * (R - 1.0) * 10; }
      w.h += turn * dt;
      const tgt = (.35 + 3.2 * Math.min(1.3, b)) * (.15 + .85 * live);
      w.sp += (tgt - w.sp) * Math.min(1, dt * 6);
      const spd = w.sp * (1 + 1.6 * w.kick);
      w.kick *= Math.exp(-dt * 4);
      w.p[0] += Math.cos(w.h) * spd * dt; w.p[1] += Math.sin(w.h) * spd * dt;
      w.p[2] = .5 * Math.sin(t * (.21 + .07 * i) + i * 2);
      const o = w.head * 6;
      w.tr[o] = w.p[0]; w.tr[o + 1] = w.p[1]; w.tr[o + 2] = w.p[2]; w.tr[o + 3] = Math.min(1.5, b + w.kick * .6); w.tr[o + 4] = t; w.tr[o + 5] = mark;
      w.head = (w.head + 1) % this.n; w.count = Math.min(this.n, w.count + 1);
    }
    // camera: a slow orbit that leans in with the bass
    this.yaw = .35 * Math.sin(t * .05);
    this.pitch = .1 * Math.sin(t * .07);
    const dist = 3.6 - .25 * a.sub * live, cy = Math.cos(this.yaw), sy = Math.sin(this.yaw), cp = Math.cos(this.pitch), sp = Math.sin(this.pitch);
    const asp = E.W / E.H, foc = 1.7;
    const P0 = PAL[Math.floor(this.palV) % PAL.length], P1 = PAL[(Math.floor(this.palV) + 1) % PAL.length], pm = this.palV % 1;
    const B = this.buf;
    let q = 0;
    const quad = (x, y, sx, sy2, c0, c1, c2, kind) => {
      const cs = [[-1, -1], [1, -1], [1, 1], [-1, -1], [1, 1], [-1, 1]];
      for (const [u, v] of cs) { B[q++] = x + u * sx; B[q++] = y + v * sy2; B[q++] = u; B[q++] = v; B[q++] = c0; B[q++] = c1; B[q++] = c2; B[q++] = kind; }
    };
    const seg = (x0, y0, x1, y1, nx, ny, c0, c1, c2) => {
      const P = [[x0 - nx, y0 - ny, 0, -1], [x1 - nx, y1 - ny, 0, -1], [x1 + nx, y1 + ny, 0, 1], [x0 - nx, y0 - ny, 0, -1], [x1 + nx, y1 + ny, 0, 1], [x0 + nx, y0 + ny, 0, 1]];
      for (const v of P) { B[q++] = v[0]; B[q++] = v[1]; B[q++] = v[2]; B[q++] = v[3]; B[q++] = c0; B[q++] = c1; B[q++] = c2; B[q++] = 1; }
    };
    const proj = (x, y, z) => {
      const X = x * cy - z * sy, Z0 = x * sy + z * cy, Y = y * cp - Z0 * sp, Z = y * sp + Z0 * cp, d = dist - Z;
      return [X * foc / d / asp, Y * foc / d, d];
    };
    for (let i = 0; i < WISPS; i++) {
      const w = this.W[i], c = P0[i].map((v, j) => v + (P1[i][j] - v) * pm);
      this.pv = null;
      for (let k = w.count - 1; k >= 0; k--) {
        const idx = (w.head - 1 - k + this.n * 2) % this.n, o = idx * 6, age = k / this.n;
        const [x, y, d] = proj(w.tr[o], w.tr[o + 1], w.tr[o + 2]);
        if (d < .25) continue;
        const fade = Math.pow(1 - age, .8) * (.35 + .65 * live), e = w.tr[o + 3];
        // shift the colour a little along the thread so older loops read as older
        const hs = .75 + .25 * Math.cos(age * 4 + i);
        const prev = this.pv; this.pv = [x, y, d];
        if (d < 1.7) {
          // too close to the lens: an out-of-focus disc
          const s = Math.min(.12, (.04 + .03 * e) * (1.7 - d) * 2.2 / d);
          if (k % 4 === 0) quad(x, y, s / asp, s, c[0] * fade * .9, c[1] * fade * .7 * hs, c[2] * fade * .7, 2);
          continue;
        }
        // a corner the music made: a small star stays on the thread where it happened
        if (w.tr[o + 5] > 0 && age < .6) { const s = .05 * w.tr[o + 5] * (1 - age / .6) * foc / d; quad(x, y, s / asp, s, c[0] * .8, c[1] * .8, c[2] * .8, 3); }
        if (k % 4 === 0) { const s = (.012 + .03 * e) * foc / d * (1 + .35 * w.kick * (1 - age)); quad(x, y, s / asp, s, c[0] * fade * 1.3, c[1] * fade * 1.3 * hs, c[2] * fade * 1.3, 0); }
        // the fine thread that strings the beads together
        if (prev && k < w.count - 1 && prev[2] >= 1.7) { const wd = .0016 * foc / d, dx = (x - prev[0]) * asp, dy = y - prev[1], l = Math.hypot(dx, dy) || 1, nx = -dy / l * wd / asp, ny = dx / l * wd; seg(prev[0], prev[1], x, y, nx, ny, c[0] * fade * .8, c[1] * fade * .8, c[2] * fade * .8); }
      }
      const [hx, hy, hd] = proj(w.p[0], w.p[1], w.p[2]);
      if (hd > .3) { const s = (.05 + .05 * bands[i] + .35 * w.kick + .25 * this.flare * (i === 0 ? 1 : .3)) * foc / hd * (.4 + .6 * live); quad(hx, hy, s / asp, s, c[0] + .3, c[1] + .3, c[2] + .3, 3); }
    }
    const orb = [.55 * Math.cos(this.yaw * .5 + 1), -.12 + .1 * Math.sin(t * .07)];
    E.pass("bg", "scn", {}, { uOrb: .5 + .7 * a.sub * live, uOrbP: orb, uTw: .4 + .6 * a.high });
    E.draw("spr", "scn", this.buf.subarray(0, q), {}, {}, "add");
    E.pass("post", null, { tScn: "scn" }, { uBloom: .9, uCA: E.tier.post > 1 ? .004 : 0, uThresh: .6 });
  },
};

export default viz;

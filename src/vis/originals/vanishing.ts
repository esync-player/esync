// VANISHING ACT: dancers who exist only while they move. Any single frame is pure confetti.
// Engine: structure from motion. The screen is a grid of sequins with random colours.
// Several sheets of the same random sequins slide in whole-cell steps, and the dancers'
// bodies (a posed skeleton) only choose WHICH sheet a cell shows. Every frame has the same
// statistics everywhere, so no outline is there to find. When the music stops, the sheets
// stop, and the dancers are gone.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FS = `uniform vec4 uJ[60];uniform vec4 uO[8];uniform float uCell,uTw,uHue;
float cap(vec2 p,vec2 a,vec2 b,float r,out float x){vec2 d=b-a,q=p-a;float h=clamp(dot(q,d)/max(dot(d,d),1e-5),0.,1.);
 vec2 e=q-d*h;x=dot(e,normalize(vec2(d.y,-d.x)+1e-5))/r;return length(e)-r;}
vec3 pal(float t){t=fract(t)*6.;float f=fract(t);int i=int(t);
 vec3 c[7];c[0]=vec3(1.,.04,.38);c[1]=vec3(1.,.42,.02);c[2]=vec3(1.,.86,.12);c[3]=vec3(.02,.86,.56);c[4]=vec3(.02,.56,1.);c[5]=vec3(.55,.12,.98);c[6]=c[0];return mix(c[i],c[i+1],f);}
void main(){vec2 cell=floor(gl_FragCoord.xy/uCell),f=fract(gl_FragCoord.xy/uCell)-.5;
 vec2 p=((cell+.5)*uCell-uRes*.5)/uRes.y;
 int sheet=0;                                    // background sheet
 for(int i=0;i<60;i+=2){vec4 a=uJ[i],b=uJ[i+1];if(a.z<=0.)continue;float x;
  if(cap(p,a.xy,b.xy,a.z,x)<0.){int part=int(b.z);sheet=part;}}   // later limbs lie on top
 vec2 id=cell-uO[sheet].xy+float(sheet)*vec2(311.,173.);
 float h=hash(id),h2=hash(id+77.),h3=hash(id+191.);
 // colour drifts with place on the screen (never with the figure), so stills are a rainbow
 vec3 c=pal(p.x*.32+p.y*.22+uHue+(h-.5)*.42);
 c=h2<.24?c*.13:h2>.90?mix(c,vec3(1),.75):c;
 // sequin: domed, each tilted its own way, with a cut edge
 vec2 tl=vec2(h3,hash(id+31.))-.5;float r=length(f);
 float sp=exp(-dot(f-tl*.5,f-tl*.5)*26.);float tw=step(.975,hash(cell+floor(uTime*8.)*3.7))*uTw;
 c=c*(.92+.4*sp)+sp*.14*step(.3,h2)+tw*sp*.6;
 c*=mix(.10,1.,smoothstep(.50,.40,r));
 O=vec4(c,1);}`;
// poses: hip x,y; lean; then angles (from straight down, + = screen right) for
// upper arm L, forearm L, upper arm R, forearm R, thigh L, shin L, thigh R, shin R
const D = Math.PI / 180;
const POSES = [
  [0, 0, 0, -60, -150, 60, 150, -18, 4, 18, -4], [.05, -.03, 10, -125, -165, 45, -30, -34, 14, 22, -22],
  [-.05, -.03, -10, -45, 30, 125, 165, -22, 22, 34, -14], [0, -.08, 0, -95, -178, 95, 178, -52, 16, 52, -16],
  [.04, .01, 14, -150, -110, 100, 60, -8, -4, 62, -28], [-.04, .01, -14, -100, -60, 150, 110, -62, 28, 8, 4],
  [0, -.05, 6, -30, -120, 160, 200, -40, 30, 40, 6], [0, -.02, -6, -160, -200, 30, 120, -40, -6, 40, -30],
];
const JUMP = [0, .09, 0, -150, -165, 150, 165, -48, -16, 48, 16];
const viz: OriginalViz = {
  title: 'Vanishing Act',
  setup(E) { E.program('v', FS); this.cell = Math.max(4, Math.round(E.H / 120)); this.off = Array.from({ length: 8 }, () => [0, 0]); this.acc = new Float32Array(8);
    this.d = [0, 1, 2].map(i => ({ p: POSES[0].slice(), v: new Array(11).fill(0), i })); this.jump = 0; this.T = 0; this.go = 0; this.hue = 0; },
  frame(E, a, t, dt) {
    const live = a.sil > .25 ? 0 : 1, asp = E.W / E.H; this.T += dt * live; this.hue += dt * live * .03;
    this.go += (live * (.72 + .28 * Math.min(1, a.mid + a.kick)) - this.go) * Math.min(1, dt * 14); if (!live && this.go < .12) this.go = 0;
    if (a.slam > .25) this.jump = 1; this.jump = Math.max(0, this.jump - dt * 1.9 * live);
    // sheet steps (whole cells): 0 ground, 1 torso, 2/3 arms, 4/5 legs, 6 head
    const dir = [[-1, 0], [1, 0], [0, 1], [0, 1], [0, -1], [0, -1], [1, 1]], spd = [26, 32, 34, 34, 32, 32, 30];
    for (let k = 0; k < 7; k++) { this.acc[k] += dt * spd[k] * this.go; while (this.acc[k] >= 1) { this.acc[k]--; this.off[k][0] += dir[k][0]; this.off[k][1] += dir[k][1]; } }
    const J = new Float32Array(240); let n = 0;
    const wide = asp > 1.2; const spots = wide ? [[-.58, .74], [.58, .74], [0, 1]] : [[0, .9]];
    spots.forEach(([ox, sc], di) => {
      const d = this.d[di]; let P = POSES[(Math.floor(a.beats) * 3 + di * 3 + (di ? Math.floor(a.beats / 2) : 0)) % POSES.length];
      if (this.jump > .35) P = JUMP;
      if (live) for (let i = 0; i < 11; i++) { d.v[i] += ((P[i] - d.p[i]) * 190 - d.v[i] * 19) * dt; d.p[i] += d.v[i] * dt; }
      const q = d.p, S = sc * .5, bob = -.035 * a.kick * live;
      const sway = Math.sin(this.T * 5 + di) * .02;
      const hip = [ox + (q[0] + sway) * S * 1.4, -.04 * sc + (q[1] + bob) * S * 1.6 - (1 - sc) * .1];
      const at = (o, ang, l) => [o[0] + Math.sin(ang * D) * l * S, o[1] - Math.cos(ang * D) * l * S];
      const ln = q[2] * D, up = [Math.sin(ln), Math.cos(ln)], sd = [up[1], -up[0]];
      const mv = (o, u, s) => [o[0] + up[0] * u * S + sd[0] * s * S, o[1] + up[1] * u * S + sd[1] * s * S];
      const chest = mv(hip, .40, 0), neck = mv(hip, .56, 0), head = mv(hip, .72, 0);
      const seg = (A, B, r, part) => { J.set([A[0], A[1], r * S, 0, B[0], B[1], part, 0], n * 8); n++; };
      const hl = mv(hip, 0, -.10), hr = mv(hip, 0, .10), sl = mv(chest, .06, -.17), sr = mv(chest, .06, .17);
      const kl = at(hl, q[7], .42), kr = at(hr, q[9], .42), el = at(sl, q[3], .30), er = at(sr, q[5], .30);
      seg(hl, kl, .098, 4); seg(kl, at(kl, q[8], .42), .074, 4); seg(hr, kr, .098, 5); seg(kr, at(kr, q[10], .42), .074, 5);
      seg(hip, chest, .165, 1); seg(head, head, .125, 6);
      seg(sl, el, .068, 2); seg(el, at(el, q[4], .30), .058, 2); seg(sr, er, .068, 3); seg(er, at(er, q[6], .30), .058, 3);   // arms over the body
    });
    E.pass('v', null, {}, { uJ: J, uO: this.off.flatMap(o => [o[0], o[1], 0, 0]), uCell: this.cell, uTw: a.high * live, uHue: this.hue });
  },
};

export default viz;

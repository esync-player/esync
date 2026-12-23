// MOIRÉ SILK: three sheets of impossibly fine silk threads, one red, one green, one blue,
// lie over each other. Each sheet is gently warped, so where the threads drift in and
// out of step huge rainbow fringes appear, ripple and race across the screen. The
// fringes are pure interference: tiny motions of the threads become giant motions of
// colour, which is why a slight sway looks like a tidal wave.
// Engine: analytic grating phases (no textures), each warped by its own flow field;
// the fringe is the phase difference between sheets, shown in full spectrum colour.
// Music: bass bends the sheets (fringes swell), kicks send a ripple through one sheet
// (a shock of colour bands spreading out), mids twist the sheets against each other,
// highs make the threads shimmer.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FS = `uniform vec4 uRip[4];uniform float uTwist,uDen,uBend,uShim;uniform vec2 uC1,uC2,uC3;uniform float uArms;
float warp(vec2 p,float s,float t){return noise(p*.8+s+t*.07)*1.3+noise(p*2.3-s+t*.13)*.45;}
float ripple(vec2 p,float s){float r=0.;for(int i=0;i<4;i++){if(uRip[i].z<=0.)continue;float d=length(p-uRip[i].xy);
  r+=uRip[i].z*sin(d*14.-uRip[i].w*12.)*exp(-pow((d-uRip[i].w)*2.2,2.))*(mod(float(i)+s,3.)<1.?1.:.35);}return r;}
vec3 spec(float x){return .5+.5*cos(TAU*(x+vec3(0.,.33,.67)));}
void main(){vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y*2.;float t=uTime,D=uDen;
 // three sheets: two of concentric rings around drifting centres, one spiral
 float a=length(p-uC1)*D+uBend*warp(p,0.,t)*5.+ripple(p,0.);
 float b=length(p-uC2)*D*1.01+uBend*warp(p,3.,t)*5.+ripple(p,1.);
 vec2 d3=p-uC3;float c=length(d3)*D*.995+atan(d3.y,d3.x)*uArms+uBend*warp(p,7.,t)*5.+ripple(p,2.);
 float fw=fwidth(a)+fwidth(b)+1e-4,aa=smoothstep(4.,1.5,fw);
 float la=.5+.5*cos(a)*aa,lb=.5+.5*cos(b)*aa,lc=.5+.5*cos(c)*aa;
 // giant fringes from the phase differences (hyperbolas and spiral arms)
 float f1=(a-b)/TAU,f2=(b-c)/TAU;f1*=.4;f2*=.4;
 vec3 fr=spec(f1*.08+f2*.05+t*.04);
 float env=.5+.5*cos(a-b),env2=.5+.5*cos(b-c);
 vec3 col=fr*(.15+1.1*env*env2)*(.55+.45*la*lb);
 col+=spec(f2*.1+.5)*pow(env2,3.)*.35;
 col+=vec3(la*lb,lb*lc,lc*la)*.1*(1.+2.*uShim);
 col+=vec3(1.,.96,.92)*pow(env*env2,8.)*.7;
 O=vec4(col*(1.-.6*uSil),1);}`;
const viz: OriginalViz = {
  title: 'Moiré Silk',
  setup(E) {
    E.program('silk', FS); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.rip = []; this.seed = 5; this.tw = .05; this.bend = .3;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    if (a.hit > .25) this.rip.push({ x: (rnd() - .5) * 3, y: (rnd() - .5) * 1.6, k: 3 + 6 * a.hit, r: 0 });
    this.rip.forEach(r => { r.r += dt * 1.1; r.k *= Math.exp(-dt * 1.2); });
    this.rip = this.rip.filter(r => r.k > .1).slice(-4);
    const R = []; for (let i = 0; i < 4; i++) { const r = this.rip[i]; R.push(...(r ? [r.x, r.y, r.k, r.r] : [0, 0, 0, 0])); }
    this.tw += (.03 + .12 * a.mid) * dt * (Math.floor(a.beats / 8) % 2 ? 1 : -1);
    this.bend += ((.25 + .9 * a.sub) - this.bend) * Math.min(1, dt * 4);
    const c = k => [Math.sin(t * .13 * k + k) * (.9 + .5 * a.sub), Math.cos(t * .11 * k + 2 * k) * .6];
    E.pass('silk', 'scn', {}, { uRip: R, uTwist: this.tw, uDen: 140, uArms: [3, 5, -4, 7][Math.floor(a.beats / 8) % 4], uBend: this.bend, uShim: a.high, uC1: c(1), uC2: c(1.7).map(v => -v), uC3: c(2.3) });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .5, uCA: 0, uThresh: .95 });
  },
};

export default viz;

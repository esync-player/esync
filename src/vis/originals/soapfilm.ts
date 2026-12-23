// SOAP FILM: the whole screen is a soap film seen up close. Its colours are real thin-film
// interference: light reflected from the front and back of a film a few hundred
// nanometres thick interferes, and each thickness picks its own colour.
// Engine: a thickness field advected by swirling flow (curl noise + vortices that the
// kicks stir in), gravity drains the film so it thins to black at the top and bands at
// the bottom, the bass makes it breathe. The hardest hits POP the film: a hole races out
// from a point with a thick rim, then the film flows back in.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FILM = `uniform sampler2D tF;uniform vec4 uVort[6];uniform vec4 uPop;uniform float uInit;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;float asp=uRes.x/uRes.y;vec2 p=uv*vec2(asp,1);
 // flow: curl noise + vortices
 float e=.02,t=uTime*.15;
 vec2 q=p*1.6;
 vec2 v=vec2(noise(q+vec2(0,e)+t)-noise(q-vec2(0,e)+t),-(noise(q+vec2(e,0)+t)-noise(q-vec2(e,0)+t)))/(2.*e)*(.6+1.6*uMid);
 for(int i=0;i<6;i++){vec2 d=p-uVort[i].xy*vec2(asp,1);float r2=dot(d,d)+.002;v+=vec2(-d.y,d.x)*uVort[i].z*exp(-r2/(uVort[i].w*uVort[i].w))/sqrt(r2)*.25;}
 v.y-=.15;                                                    // gravity drains downward
 vec4 s=texture(tF,uv-v*px*uDt*60.*1.2);
 float h=s.x;
 // drainage: the top thins, the bottom thickens; slight smoothing
 float tgt=.12+.75*(1.-uv.y);
 h+=(tgt-h)*.003;
 h=mix(h,(texture(tF,uv+vec2(px.x,0)).x+texture(tF,uv-vec2(px.x,0)).x+texture(tF,uv+vec2(0,px.y)).x+texture(tF,uv-vec2(0,px.y)).x)*.25,.05);
 // pop: a hole expanding from a point, thick rim pushed ahead of it
 if(uPop.z>0.){float d=length(p-uPop.xy*vec2(asp,1));
  if(d<uPop.z){h=.6;s.y=0.;}else h+=.5*exp(-pow((d-uPop.z)/.02,2.));}
 // the film grows back in from the hole's edge (thick and colourful where it is new)
 float pr=s.y;
 if(pr<1.){float m=0.;for(int i=0;i<6;i++){float a=float(i)*1.047+uTime;m=max(m,texture(tF,uv+vec2(cos(a),sin(a))*px*3.).y);}
  float g=step(.35,hash(gl_FragCoord.xy+fract(uTime)*91.));pr=max(pr,m*g);if(pr>.5&&s.y<.5)h=.5+.35*noise(p*6.+uTime);}
 if(uInit>0.){h=tgt+.15*noise(p*4.);pr=1.;}
 O=vec4(clamp(h,0.,1.),pr,0,1);}`;
const SHOW = `uniform sampler2D tF;uniform vec2 uFRes;uniform float uBreath;
// thin-film reflectance at one wavelength for thickness d (nm), film index 1.33
float tf(float d,float lam){return .5-.5*cos(12.566*1.33*d/lam+3.1416);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,px=1./uFRes;
 vec2 fs=texture(tF,uv).xy;float h=fs.x,pr=smoothstep(.3,.7,fs.y);
 float d=h*620.*uBreath;
 // sum a few wavelengths per channel so colours are rich but not banded
 vec3 c=vec3(tf(d,650.)+tf(d,610.),tf(d,550.)+tf(d,515.),tf(d,470.)+tf(d,430.))*.5;
 c*=smoothstep(0.,25.,d);                                     // black film (very thin) reflects nothing
 // lighting: film surface wobble catches a softbox
 vec2 g=vec2(texture(tF,uv+vec2(px.x,0)).x-texture(tF,uv-vec2(px.x,0)).x,texture(tF,uv+vec2(0,px.y)).x-texture(tF,uv-vec2(0,px.y)).x);
 vec3 n=normalize(vec3(-g*40.,1.));
 float spec=pow(max(dot(reflect(vec3(0,0,-1),n),normalize(vec3(.4,.5,1.))),0.),60.);
 c=c*c*1.6+spec*.8*vec3(1.,.97,.95)*step(.01,h);
 c*=pr;
 c+=vec3(1.,.9,.85)*smoothstep(.0,.5,fs.y)*smoothstep(1.,.5,fs.y)*1.2;   // bright rim of the regrowing film
 O=vec4(c*(1.-.4*uSil),1);}`;
const viz: OriginalViz = {
  title: 'Soap Film',
  setup(E) {
    const w = Math.round(E.W * .6 * Math.min(1, E.tier.scale + .1)), h = Math.round(w * E.H / E.W);
    this.fr = [w, h]; E.buffer('f', w, h);
    E.program('film', FILM); E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.v = []; this.seed = 21; this.pop = null; this.first = true; this.breath = 1;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    // kicks stir a new vortex (alternating spin); they decay over a couple of seconds
    if (a.hit > .25) this.v.push({ x: rnd(), y: rnd(), s: (rnd() < .5 ? -1 : 1) * (1.5 + 3 * a.hit), r: .12 + .15 * a.hit });
    this.v.forEach(v => v.s *= Math.exp(-dt * .8)); this.v = this.v.filter(v => Math.abs(v.s) > .05).slice(-6);
    const V = []; for (let i = 0; i < 6; i++) { const v = this.v[i]; V.push(v ? v.x : 0, v ? v.y : 0, v ? v.s : 0, v ? v.r : 1); }
    // the hardest hits pop the film
    if ((a.slam || 0) > .5 || (a.slam === undefined && a.hit > .95)) this.pop = { x: .2 + .6 * rnd(), y: .2 + .6 * rnd(), r: 0 };
    let P = [0, 0, 0, 0];
    if (this.pop) { this.pop.r += dt * 1.6; P = [this.pop.x, this.pop.y, this.pop.r, 0]; if (this.pop.r > .45) this.pop = null; }
    this.breath += ((.75 + .45 * a.sub) - this.breath) * Math.min(1, dt * 3);
    E.pass('film', 'f', { tF: 'f' }, { uVort: V, uPop: P, uInit: this.first ? 1 : 0 }); this.first = false;
    E.pass('show', 'scn', { tF: 'f' }, { uFRes: this.fr, uBreath: this.breath });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .5, uCA: 0, uThresh: 1.1 });
  },
};

export default viz;

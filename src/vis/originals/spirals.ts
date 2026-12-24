// CHEMICAL SPIRALS: the Belousov-Zhabotinsky reaction, a chemical soup that oscillates and
// sends waves of colour across a dish. Broken wave fronts curl up into rotating spirals
// that never stop; two spirals that meet annihilate along a seam.
// Engine: the Barkley model of an excitable medium (an activator u and a slow inhibitor v,
// diffusion of u, several sub-steps a frame). Colour comes from where each point is in
// its cycle (the angle of (u, v)), so every wave is a full rainbow band.
// Music: kicks excite a new circular wave where they land, and the hardest ones slice a
// wave in two, which births a pair of new spirals. The bass lowers the excitability
// threshold (waves run faster and denser), highs add flicker to the fronts, silence
// lets the dish go quiet and dark.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const STEP = `uniform sampler2D tS;uniform float uA,uB,uEps,uH,uK,uInit;uniform vec4 uExc[3];uniform vec4 uCut;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;vec2 s=texture(tS,uv).xy;
 if(uInit>0.){vec2 p=gl_FragCoord.xy/uRes.y;
  // a few broken fronts to start spirals
  s=vec2(0);for(int i=0;i<5;i++){vec2 c=vec2(hash1(float(i)*3.1)*uRes.x/uRes.y,hash1(float(i)*7.7));vec2 d=p-c;
   if(abs(d.y)<.02&&d.x>0.&&d.x<.25)s.x=1.;if(abs(d.y+.02)<.02&&d.x>0.&&d.x<.25)s.y=.6;}}
 vec2 l=texture(tS,uv+vec2(px.x,0)).xy+texture(tS,uv-vec2(px.x,0)).xy+texture(tS,uv+vec2(0,px.y)).xy+texture(tS,uv-vec2(0,px.y)).xy-4.*s;
 float u=s.x,v=s.y;
 float uth=(v+uB)/uA;
 u+=uH*(u*(1.-u)*(u-uth)/uEps+l.x*uK);
 v+=uH*(u-v);
 for(int i=0;i<3;i++){if(uExc[i].z<=0.)continue;if(length((gl_FragCoord.xy-uExc[i].xy*uRes)/uRes.y)<uExc[i].z)u=1.;}
 // a cut: erase a strip on one side of a line, so the wave breaks and curls into spirals
 if(uCut.z>0.){vec2 d=gl_FragCoord.xy/uRes.y-uCut.xy*vec2(uRes.x/uRes.y,1);vec2 n=vec2(cos(uCut.w),sin(uCut.w));
  if(abs(dot(d,vec2(-n.y,n.x)))<uCut.z&&dot(d,n)>0.){u=0.;v=0.;}}
 O=vec4(clamp(u,0.,1.),clamp(v,0.,1.),0,1);}`;
const SHOW = `uniform sampler2D tS;uniform float uHue;
vec3 spec(float x){return .5+.5*cos(TAU*(x+vec3(0.,.33,.67)));}
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec2 s=texture(tS,uv).xy;
 float ph=atan(s.y-.25,s.x-.35)/TAU;
 float act=max(s.x,s.y*1.2);
 vec3 c=pow(spec(ph+uHue),vec3(1.8))*1.3*smoothstep(.02,.4,act)*smoothstep(.0,.25,s.x+s.y*.3);
 c+=vec3(1.,.95,.85)*smoothstep(.85,1.,s.x)*(1.-s.y)*.35*(1.+uHigh*hash(gl_FragCoord.xy+uTime));
 c+=spec(ph+uHue+.5)*.06;
 O=vec4(c*(1.-.7*uSil),1);}`;
const viz: OriginalViz = {
  title: 'Chemical Spirals', fixedRate: 60, // simulation steps per frame were tuned at 60 frames a second
  setup(E) {
    const s = E.tier.name === 'mobile' ? .3 : .45;
    E.buffer('s', E.W * s, E.H * s);
    E.program('step', STEP); E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.first = true; this.seed = 3; this.ex = []; this.hue = 0;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    if (a.hit > .25) this.ex.push([rnd(), rnd(), .01 + .02 * a.hit, 1]);
    const X = []; for (let i = 0; i < 3; i++) X.push(...(this.ex[i] || [0, 0, 0, 0]));
    this.ex = this.ex.slice(3);
    let C = [0, 0, 0, 0];
    if (a.hit > .7 || a.slam > .3) C = [rnd(), rnd(), .03, rnd() * 6.28];
    this.hue += dt * (.02 + .08 * a.cent);
    const n = Math.round((E.tier.name === 'mobile' ? 4 : 8) * (1 - .6 * a.sil));
    for (let i = 0; i < n; i++) {
      E.pass('step', 's', { tS: 's' }, { uA: .75, uB: .09 - .04 * a.sub, uEps: .025, uH: .045, uK: 1.0, uInit: this.first ? 1 : 0, uExc: i ? new Array(12).fill(0) : X, uCut: i ? [0, 0, 0, 0] : C });
      this.first = false;
    }
    E.pass('show', 'scn', { tS: 's' }, { uHue: this.hue });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .7, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .8 });
  },
};

export default viz;

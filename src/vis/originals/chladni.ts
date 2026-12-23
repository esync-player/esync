// CHLADNI SAND: sand on a vibrating black plate gathers on the nodal lines (where the plate
// doesn't move). Engine: the plate's standing wave is a sum of eigenmodes
//   f = cos(n pi x) cos(m pi y) - cos(m pi x) cos(n pi y)
// The music picks the mode (brighter music = higher n, m) and morphs between modes. The
// sand density field is shaken by the plate's amplitude (grains hop at random), then
// drifts down the gradient of |f| toward the nodes. Kicks throw the sand up so it has to
// find the next pattern. Rendered as lit grains on anodised black metal.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const SAND = `uniform sampler2D tS;uniform vec4 uMode;uniform float uMix,uShake,uInit;
float F(vec2 p,vec2 nm){float a=PI;return cos(nm.x*a*p.x)*cos(nm.y*a*p.y)-cos(nm.y*a*p.x)*cos(nm.x*a*p.y);}
float G(vec2 p){return abs(mix(F(p,uMode.xy),F(p,uMode.zw),uMix));}
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;float asp=uRes.x/uRes.y;
 vec2 p=(uv-.5)*vec2(asp,1)*2.;                       // plate coords, short side -1..1
 float e=.01;
 vec2 g=vec2(G(p+vec2(e,0))-G(p-vec2(e,0)),G(p+vec2(0,e))-G(p-vec2(0,e)))/(2.*e);
 float amp=G(p);
 // grains move away from where the plate shakes (down the gradient of |f|), and hop at random
 vec2 hop=(vec2(hash(gl_FragCoord.xy+fract(uTime*7.1)*100.),hash(gl_FragCoord.yx+fract(uTime*3.3)*100.))-.5);
 vec2 v=g*.25*(.4+uShake)+hop*(1.2+22.*uShake*amp+3.*uShake);
 // gather: take sand from upstream (concentrates on nodes because flow converges there)
 float s=texture(tS,uv+v*px).x;
 float s2=texture(tS,uv+v*px*.5+hop.yx*px*2.).x;
 s=mix(s,s2,.5);
 // conservation helper: sand slowly settles toward a nodal pattern so it never vanishes
 float node=exp(-amp*amp*60.)*(.75+.5*noise(p*30.));
 s=mix(s,node,.05+.06*(1.-uShake));
 if(uInit>0.)s=.35+.3*hash(gl_FragCoord.xy);
 O=vec4(s,0,0,1);}`;
const RENDER = `uniform sampler2D tS;uniform vec2 uSRes;
void main(){vec2 uv=gl_FragCoord.xy/uRes,px=1./uSRes;float asp=uRes.x/uRes.y;
 float s=texture(tS,uv).x;
 // grain: each screen pixel is a grain or not, by density
 float gr=hash(floor(gl_FragCoord.xy*.75));
 float grain=smoothstep(gr-.08,gr+.08,s*1.25);
 // sand height for lighting
 float sx=texture(tS,uv+vec2(px.x,0)).x-texture(tS,uv-vec2(px.x,0)).x,sy=texture(tS,uv+vec2(0,px.y)).x-texture(tS,uv-vec2(0,px.y)).x;
 vec3 n=normalize(vec3(-sx*3.,-sy*3.,1.));
 vec3 L=normalize(vec3(-.5,.6,.65));
 float dif=max(dot(n,L),0.);
 vec2 p=(uv-.5)*vec2(asp,1);
 // plate: anodised black with a brushed sheen and a crimson edge light that hits on kicks
 float brush=noise(vec2(p.x*400.,p.y*3.))*.5+.5;
 vec3 plate=vec3(.012,.012,.015)+vec3(.03)*brush*smoothstep(.9,0.,length(p-vec2(.2,.15)));
 plate+=vec3(.7,.02,.1)*smoothstep(.85,1.25,length(p/vec2(asp*.5,.5)))*(.01+.2*uKick);
 vec3 sand=mix(vec3(.75,.74,.72),vec3(1.,.97,.92),hash(gl_FragCoord.xy*1.3))*(.35+.85*dif);
 sand=mix(sand,sand*vec3(1.,.55,.55),smoothstep(.8,1.2,s)*uKick);
 vec3 c=mix(plate,sand*1.3,grain*smoothstep(.12,.3,s));
 c+=vec3(1.,.95,.9)*grain*pow(dif,12.)*.6*s;
 O=vec4(c,1);}`;
const MODES = [[1, 2], [1, 3], [2, 3], [1, 4], [3, 4], [2, 5], [1, 5], [3, 5], [4, 5], [2, 7], [3, 7], [5, 6], [4, 7], [5, 8]];
const viz: OriginalViz = {
  title: 'Chladni Sand',
  setup(E) {
    const w = Math.round(E.W * Math.min(1, E.tier.scale + .1)), h = Math.round(w * E.H / E.W);
    this.sr = [w, h]; E.buffer('s', w, h);
    E.program('sand', SAND); E.program('ren', RENDER); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.a = MODES[1]; this.b = MODES[1]; this.mix = 1; this.first = true; this.lastBar = -1; this.shake = 0;
  },
  frame(E, a, t, dt) {
    // every bar (or a big hit) the plate retunes: brighter music climbs to busier modes
    const bar = Math.floor(a.beats / 4);
    if ((bar !== this.lastBar || a.hit > .9) && this.mix >= 1) {
      this.lastBar = bar; this.a = this.b;
      const i = Math.min(MODES.length - 1, Math.max(0, Math.round(a.cent * 9 + a.high * 4 + (bar % 3) - 1)));
      this.b = MODES[i] === this.a ? MODES[(i + 1) % MODES.length] : MODES[i]; this.mix = 0;
    }
    this.mix = Math.min(1, this.mix + dt * 1.2);
    // shaking: kicks throw sand, the sub keeps it buzzing
    this.shake += ((a.hit > .3 ? 1 : 0) * a.hit * 1.4 - this.shake) * Math.min(1, dt * (a.hit > .3 ? 30 : 5));
    const sh = Math.min(1, this.shake + a.sub * .15) * (1 - a.sil);
    for (let i = 0; i < 2; i++) E.pass('sand', 's', { tS: 's' }, { uMode: [...this.a, ...this.b], uMix: this.mix * this.mix * (3 - 2 * this.mix), uShake: sh, uInit: this.first ? 1 : 0 });
    this.first = false;
    E.pass('ren', 'scn', { tS: 's' }, { uSRes: this.sr });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .6, uCA: 0, uThresh: .9 });
  },
};

export default viz;

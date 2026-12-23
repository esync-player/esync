// TIME SMEAR: a slit-scan. A liquid-chrome ribbon sculpture turns in the dark, and every
// row of the screen shows it at a slightly different moment, so motion becomes shape.
// Engine: the sculpture is ray-marched (a twisted band, an SDF) into a small frame; the
// last 30 frames live in an atlas (a ring buffer in one texture). The final image samples
// each pixel from the past by a delay map: the spectrum sets how far each row lags (loud
// bands lag more), kicks send a delay wave down the screen.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const N = 30, CX = 6, CY = 5;
const SCULPT = `
// two long twisting ribbons of liquid chrome crossing the frame
float rib(vec3 p,float ph){
 p.y-=.28*sin(p.x*1.3+uTime*.9+ph)*(.6+.6*uSub);
 p.z-=.2*sin(p.x*.8-uTime*.6+ph*2.);
 p.yz*=rot(p.x*1.4+uTime*.8+ph+uMid*1.5);
 vec2 d=abs(p.yz)-vec2(.012,.22+.07*uKick);
 return min(max(d.x,d.y),0.)+length(max(d,0.))-.01;}
float map(vec3 p){return min(rib(p-vec3(0,.22,0),0.),rib(p+vec3(0,.22,0),2.6));}
vec3 nrm(vec3 p){vec2 e=vec2(.002,0);return normalize(vec3(map(p+e.xyy)-map(p-e.xyy),map(p+e.yxy)-map(p-e.yxy),map(p+e.yyx)-map(p-e.yyx)));}
vec3 env(vec3 r){
 vec3 c=vec3(.01)+vec3(.02,.02,.025)*max(r.y,0.);
 c+=vec3(1.,.97,.93)*smoothstep(.12,0.,abs(r.x-.45))*smoothstep(.8,.1,abs(r.y-.2))*3.;
 c+=vec3(.9,.92,1.)*smoothstep(.12,0.,abs(r.x+.5))*1.2;
 c+=vec3(1.)*smoothstep(.04,0.,abs(r.y-.75))*1.5;
 c+=vec3(.9,.03,.15)*pow(max(dot(r,normalize(vec3(-1,-.2,.3))),0.),6.)*(1.+3.*uKick);
 return c;}
void main(){vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;
 vec3 ro=vec3(0,0,-1.55),rd=normalize(vec3(p,1.25));
 float t=0.;for(int i=0;i<90;i++){float d=map(ro+rd*t);if(d<.001||t>5.)break;t+=d*.7;}
 vec3 col=mix(vec3(.012,.01,.014),vec3(.09,.01,.03),smoothstep(.9,0.,length(p-vec2(.3,-.1))))*(1.+uKick);
 if(t<5.){vec3 q=ro+rd*t,n=nrm(q),r=reflect(rd,n);float fr=.6+.4*pow(1.-max(dot(n,-rd),0.),3.);col=env(r)*fr*vec3(.95,.96,1.);}
 O=vec4(col,1);}`;
const WRITE = `uniform sampler2D tA,tC;uniform float uSlot;
void main(){vec2 cell=uRes/vec2(${CX}.,${CY}.);vec2 id=floor(gl_FragCoord.xy/cell);
 float s=id.y*${CX}.+id.x;
 if(abs(s-uSlot)<.5)O=texture(tC,(gl_FragCoord.xy-id*cell)/cell);
 else O=texelFetch(tA,ivec2(gl_FragCoord.xy),0);}`;
const READ = `uniform sampler2D tA,tSpec;uniform float uSlot,uWave;
vec3 at(vec2 uv,float slot){slot=mod(slot,${N}.);vec2 id=vec2(mod(slot,${CX}.),floor(slot/${CX}.));
 vec2 cell=vec2(1./${CX}.,1./${CY}.);return texture(tA,(id+clamp(uv,.002,.998))*cell).rgb;}
void main(){vec2 uv=gl_FragCoord.xy/uRes;
 // delay map (in frames): rows lag by their spectrum band; a kick wave rolls down
 float band=texture(tSpec,vec2(.05+.85*uv.y,.5)).x;
 float dly=band*24.+4.*(.5+.5*sin(uv.y*9.-uTime*1.3))+10.*step(.001,uWave)*exp(-pow((uv.y-(1.-uWave))*5.,2.));
 dly+=3.*sin(uv.x*4.+uTime*.7)*uMid;
 dly=clamp(dly,0.,${N - 2}.);
 float f=floor(dly),fr=dly-f;
 vec3 c=mix(at(uv,uSlot-f),at(uv,uSlot-f-1.),fr);
 O=vec4(c,1);}`;
const viz: OriginalViz = {
  title: 'Time Smear',
  setup(E) {
    const s = E.tier.name === 'mobile' ? .4 : .5, w = Math.round(E.W * s), h = Math.round(E.H * s);
    E.buffer('cur', w, h); E.buffer('atl', w * CX, h * CY); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    E.program('sculpt', SCULPT); E.program('write', WRITE); E.program('read', READ); E.program('post', POST_FS);
    this.slot = 0; this.wave = 2;
  },
  frame(E, a, t, dt) {
    this.slot = (this.slot + 1) % N;
    if (a.hit > .3) this.wave = 0; this.wave = Math.min(2, this.wave + dt * 1.2);
    E.pass('sculpt', 'cur', {});
    E.pass('write', 'atl', { tA: 'atl', tC: 'cur' }, { uSlot: this.slot });
    E.pass('read', 'scn', { tA: 'atl', tSpec: E.audioTex }, { uSlot: this.slot, uWave: this.wave < 1.2 ? this.wave : 0 });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: 1.1, uCA: E.tier.post > 1 ? .01 : 0, uThresh: .7 });
  },
};

export default viz;

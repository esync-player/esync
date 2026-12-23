// FERROFLUID ALTAR: a pool of black magnetic liquid metal.
// Engine: 2D stable-fluids Navier-Stokes (semi-Lagrangian advection, divergence, Jacobi
// pressure solve, projection) + an advected lattice-coordinate field + a damped spring
// heightfield for Rosensweig spikes, rendered by raymarching the heightfield with a
// mercury / thin-film material in a studio light box.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const W4 = `vec2 world(vec2 uv){return (uv-.5)*4.;}`;
const ADVECT = W4 + `
uniform sampler2D tVel;uniform vec4 uMag[3];uniform float uShock;
void main(){
 vec2 px=1./uRes,uv=gl_FragCoord.xy*px,w=world(uv);
 vec2 v=texture(tVel,uv).xy;
 vec4 s=texture(tVel,uv-v*px*uDt*60.);
 float damp=mix(.955,.993,uMid)*mix(1.,.94,uSil);
 vec2 nv=s.xy*damp;
 float e=.06;vec2 q=w*.8+vec2(uTime*.06,-uTime*.045);
 vec2 curl=vec2(noise(q+vec2(0,e))-noise(q-vec2(0,e)),-(noise(q+vec2(e,0))-noise(q-vec2(e,0))))/(2.*e);
 nv+=curl*uMid*.32*(1.-uSil);
 for(int i=0;i<3;i++){vec2 d=w-uMag[i].xy;float r=length(d)+1e-3;
  nv+=d/r*uShock*uMag[i].z*exp(-r*r*1.6)*1.1;
  nv-=d/r*uMag[i].z*.05*exp(-r*r*1.4);}
 float dye=clamp(s.z*.997+uHigh*.015*noise(w*5.+uTime*.7),0.,1.);
 O=vec4(nv,dye,1);}`;
const DIV = `uniform sampler2D tVel;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;
 float L=texture(tVel,uv-vec2(px.x,0)).x,R=texture(tVel,uv+vec2(px.x,0)).x,B=texture(tVel,uv-vec2(0,px.y)).y,T=texture(tVel,uv+vec2(0,px.y)).y;
 O=vec4(.5*(R-L+T-B),0,0,1);}`;
const JACOBI = `uniform sampler2D tPrs,tDiv;uniform float uKeep;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;
 float p=texture(tPrs,uv-vec2(px.x,0)).x+texture(tPrs,uv+vec2(px.x,0)).x+texture(tPrs,uv-vec2(0,px.y)).x+texture(tPrs,uv+vec2(0,px.y)).x;
 O=vec4((p-texture(tDiv,uv).x)*.25*uKeep,0,0,1);}`;
const PROJECT = `uniform sampler2D tVel,tPrs;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;vec4 v=texture(tVel,uv);
 float L=texture(tPrs,uv-vec2(px.x,0)).x,R=texture(tPrs,uv+vec2(px.x,0)).x,B=texture(tPrs,uv-vec2(0,px.y)).x,T=texture(tPrs,uv+vec2(0,px.y)).x;
 v.xy-=.5*vec2(R-L,T-B);O=v;}`;
const COORD = W4 + `uniform sampler2D tCrd,tVel;uniform float uInit;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px,w=world(uv);
 vec2 c=texture(tCrd,uv-texture(tVel,uv).xy*px*uDt*60.).xy;
 if(uInit>0.)c=w;
 c=mix(c,w,.04+uSil*.04);
 O=vec4(c,0,1);}`;
const SPIKE = W4 + `uniform sampler2D tSpk,tCrd;uniform vec4 uMag[3];
float hexd(vec2 p){vec2 r=vec2(1,1.732),h=r*.5;vec2 a=mod(p,r)-h,b=mod(p-h,r)-h;return length(dot(a,a)<dot(b,b)?a:b);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,w=world(uv);
 vec2 c=texture(tCrd,uv).xy;
 float field=0.;
 for(int i=0;i<3;i++){vec2 d=w-uMag[i].xy;field+=uMag[i].z*exp(-dot(d,d)*.9);}
 field=min(field,1.2)*(1.-uSil);
 float d=hexd(c*7.)/.55;
 float cone=pow(clamp(1.-d*1.45,0.,1.),2.);
 float ex=max(field-.18,0.);
 float target=cone*ex*(.75+.35*uSub)+ex*.1;
 vec2 s=texture(tSpk,uv).xy;
 float k=170.,damp=10.;
 float dt=min(uDt,1./30.);
 s.y+=((target-s.x)*k-s.y*damp)*dt;s.x+=s.y*dt;
 O=vec4(s,field,1);}`;
const RENDER = W4 + `uniform sampler2D tSpk,tPrs,tVel;uniform float uSteps,uSim;uniform vec3 uCamOff;
float H(vec2 xz){vec2 uv=xz/4.+.5;
 float edge=smoothstep(0.,.08,min(min(uv.x,1.-uv.x),min(uv.y,1.-uv.y)));
 return (texture(tSpk,uv).x*.75+clamp(texture(tPrs,uv).x*.008,-.05,.05))*edge;}
vec3 lightTemp(){return mix(vec3(1.,.7,.45),vec3(.75,.85,1.),uCent);}
vec3 env(vec3 r){
 float top=smoothstep(-.05,.5,r.y);
 vec3 c=vec3(.004)+vec3(.012,.006,.014)*top;
 vec2 sb=r.xz/max(r.y,.08);
 c+=lightTemp()*smoothstep(.35,0.,max(abs(sb.x+.1)-.4,abs(sb.y-2.2)-1.))*top*.5;
 c+=lightTemp()*smoothstep(.04,0.,max(abs(sb.x+.15)-.45,abs(sb.y-.35)-.12))*top*2.5;
 c+=vec3(1,.96,.92)*smoothstep(.05,0.,abs(sb.x-1.25))*smoothstep(1.6,.2,abs(sb.y))*top*3.;
 c+=vec3(1,.96,.92)*smoothstep(.05,0.,abs(sb.x+1.4))*smoothstep(1.6,.2,abs(sb.y))*top*1.6;
 c+=vec3(.85,.02,.16)*pow(max(dot(r,normalize(vec3(-.5,.12,1))),0.),24.)*(.9+3.*uKick);
 c+=vec3(.25,.45,1)*pow(max(dot(r,normalize(vec3(.7,.08,-.7))),0.),16.)*(.3+2.*uHigh);
 return c*(1.-.45*uSil);}
void main(){
 vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;
 bool tall=uRes.x<uRes.y;
 vec3 ro=(tall?vec3(0,1.1,-1.9):vec3(0,1.15,-2.1))+uCamOff,ta=tall?vec3(0,0,-.1):vec3(0,0,-.1);
 vec3 fw=normalize(ta-ro),rt=normalize(cross(vec3(0,1,0),fw)),up=cross(fw,rt);
 float foc=tall?1.05:1.55;
 vec3 rd=normalize(fw*foc+rt*p.x+up*p.y);
 vec3 col=vec3(0);
 if(rd.y<-.01){
  float t0=max((ro.y-.75)/-rd.y,0.),t1=ro.y/-rd.y,t=t0,dt=(t1-t0)/uSteps,tp=t;
  bool hit=false;
  for(float i=0.;i<96.;i++){if(i>=uSteps)break;vec3 q=ro+rd*t;if(q.y<H(q.xz)){hit=true;break;}tp=t;t+=dt;}
  if(hit){float a=tp,b=t;for(int i=0;i<5;i++){float m=(a+b)*.5;vec3 q=ro+rd*m;if(q.y<H(q.xz))b=m;else a=m;}t=b;}
  else t=t1;
  vec3 q=ro+rd*t;
  float e=4./uSim;
  vec3 n=normalize(vec3(H(q.xz-vec2(e,0))-H(q.xz+vec2(e,0)),2.*e,H(q.xz-vec2(0,e))-H(q.xz+vec2(0,e))));
  vec2 g=vec2(noise(q.xz*38.+uTime*1.3)-noise(q.xz*38.+vec2(3.1,0)-uTime),noise(q.xz*38.+vec2(0,7.)+uTime)-noise(q.xz*38.+vec2(5.,1.)));
  n=normalize(n+vec3(g.x,0,g.y)*.06*uHigh);
  vec3 r=reflect(rd,n);
  float nv=max(dot(n,-rd),0.);
  float fr=.12+.88*pow(1.-nv,5.);
  float dye=texture(tVel,q.xz/4.+.5).z;
  float th=dye*1.6+uCent*1.2+nv*.6+q.y*1.5;
  vec3 film=.5+.5*cos(TAU*(th+vec3(0,.33,.67)));
  vec3 tint=mix(vec3(.95),film,.3+.25*uHigh)*mix(tall?.12:.35,1.,smoothstep(.02,.15,q.y));
  col=env(r)*fr*tint*1.6;
  float hl=pow(max(dot(r,normalize(vec3(.1,.55,-1.))),0.),30.)*1.4+pow(max(dot(r,normalize(vec3(.25,1.,.35))),0.),48.)+.6*pow(max(dot(r,normalize(vec3(-.8,.5,.2))),0.),48.);
  col+=lightTemp()*hl*smoothstep(.03,.2,q.y)*(1.6+1.5*uHigh)*(1.-.5*uSil);
  col+=vec3(.85,.02,.16)*pow(clamp(q.y/.6,0.,1.),3.)*uKick*.5;
  col=mix(col,vec3(0),smoothstep(3.,6.5,t));
 }
 O=vec4(col,1);}`;

const viz: OriginalViz = {
  title: 'Ferrofluid Altar',
  setup(E) {
    const T = E.tier, s = Math.round(320 * Math.max(T.sim, .55));
    this.sim = s; this.jac = Math.max(6, Math.round(30 * T.iter)); this.steps = Math.round(80 * T.steps);
    for (const n of ['vel', 'div', 'prs', 'crd', 'spk']) E.buffer(n, s, s);
    E.buffer('scn', E.W * T.scale, E.H * T.scale);
    E.program('adv', ADVECT); E.program('div', DIV); E.program('jac', JACOBI); E.program('proj', PROJECT);
    E.program('crd', COORD); E.program('spk', SPIKE); E.program('ren', RENDER); E.program('post', POST_FS);
    this.mag = [0, 0, 0]; this.first = true; this.cam = [0, 0, 0]; this.camV = [0, 0, 0];
  },
  frame(E, a, t, dt) {
    // three magnets drift under the pool; each kick energises the next one (with inertia)
    const pos = [[-.7 + .3 * Math.sin(t * .23), -.5 + .25 * Math.cos(t * .17)], [.7 + .3 * Math.cos(t * .19), -.3 + .25 * Math.sin(t * .21)], [.1 * Math.sin(t * .3), .3 + .3 * Math.sin(t * .15)]];
    this.pos = pos; // for the keyboard show (keys/shows.ts)
    const which = a.beats % 3;
    for (let i = 0; i < 3; i++) {
      const target = Math.max(a.sub * .45, i === which ? a.kick * 1.4 : 0);
      this.mag[i] += (target - this.mag[i]) * Math.min(1, dt * (target > this.mag[i] ? 22 : 4));
    }
    const U = []; for (let i = 0; i < 3; i++) U.push(pos[i][0], pos[i][1], this.mag[i], 0);
    // camera inertia: a kick nudges the camera down toward the pool, a spring returns it
    this.camV[1] -= a.hit * .9; for (let k = 0; k < 3; k++) { this.camV[k] += (-this.cam[k] * 40 - this.camV[k] * 7) * dt; this.cam[k] += this.camV[k] * dt; }
    const cam = [this.cam[0] + .12 * Math.sin(t * .11), this.cam[1], this.cam[2] + .1 * Math.sin(t * .07)];
    E.pass('adv', 'vel', { tVel: 'vel' }, { uMag: U, uShock: a.hit });
    E.pass('div', 'div', { tVel: 'vel' });
    for (let i = 0; i < this.jac; i++) E.pass('jac', 'prs', { tPrs: 'prs', tDiv: 'div' }, { uKeep: i === 0 ? .9 : 1 });
    E.pass('proj', 'vel', { tVel: 'vel', tPrs: 'prs' });
    E.pass('crd', 'crd', { tCrd: 'crd', tVel: 'vel' }, { uInit: this.first ? 1 : 0 }); this.first = false;
    E.pass('spk', 'spk', { tSpk: 'spk', tCrd: 'crd' }, { uMag: U });
    E.pass('ren', 'scn', { tSpk: 'spk', tPrs: 'prs', tVel: 'vel' }, { uSteps: this.steps, uSim: this.sim, uCamOff: cam });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: 1.4, uCA: E.tier.post > 1 ? .012 : 0, uThresh: .7 });
  },
};

export default viz;

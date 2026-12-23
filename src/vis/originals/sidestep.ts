// SIDE STEP: a palace that exists in four dimensions, seen through a moving 3D slice.
// Engine: exact grid traversal (DDA) in 4D. Beams are whole in 4D; the slice tilts and slides
// along the fourth axis, so solid architecture grows, splits and melts away without moving.
// Mirror surfaces, two bounces. Silence brings the slice home to an ordinary square building.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FS = `
uniform vec4 uO,uB0,uB1,uB2;uniform float uPulse,uPA,uSS,uHue,uBnc;
const float M=5.;
bool solid(vec4 c){vec4 z=step(mod(c+.5,M),vec4(1.));return z.x+z.y+z.z+z.w>1.5;}
bool trace4(vec4 o,vec4 d,bool skip,out float t,out float ax,out vec4 cell){
 vec4 c=floor(o),s=sign(d),inv=1./max(abs(d),vec4(1e-5));
 vec4 side=(s*(c-o)+s*.5+.5)*inv;t=0.;ax=0.;
 for(int i=0;i<96;i++){
  float m=min(min(side.x,side.y),min(side.z,side.w));t=m;
  vec4 k=side.x==m?vec4(1,0,0,0):side.y==m?vec4(0,1,0,0):side.z==m?vec4(0,0,1,0):vec4(0,0,0,1);
  ax=dot(k,vec4(0,1,2,3));c+=s*k;side+=inv*k;
  bool so=solid(c);
  if(skip){if(!so)skip=false;}else if(so){cell=c;return true;}
  if(t>70.)break;}
 cell=c;return false;}
vec3 ir(float h){return .5+.5*cos(TAU*(h+uHue+vec3(0,.33,.62)));}
vec3 bg(vec3 rd){return mix(vec3(.5,.05,.32),vec3(.04,.16,.55),smoothstep(-.6,.7,rd.y+.3*rd.x))*(.55+.7*uKick)+vec3(1.,.5,.18)*pow(max(rd.z,0.),14.)*(.7+uSub);}
vec3 shoot(vec2 px){
 vec2 p=(px-.5*uRes)/min(uRes.x,uRes.y);vec3 rd=normalize(vec3(p,.72));
 vec4 o=uO;vec3 w=vec3(1),col=vec3(0);float T=0.;bool sk=solid(floor(o));
 for(int b=0;b<3;b++){
  if(float(b)>uBnc)break;
  vec4 d=uB0*rd.x+uB1*rd.y+uB2*rd.z;float t,ax;vec4 cell;
  bool h=trace4(o,d,sk,t,ax,cell);sk=false;T+=h?t:0.;float fog=exp(-(h?t:70.)*.035);
  if(!h){col+=w*bg(rd);break;}
  vec4 k=ax<.5?vec4(1,0,0,0):ax<1.5?vec4(0,1,0,0):ax<2.5?vec4(0,0,1,0):vec4(0,0,0,1);
  vec4 hp=o+d*t;vec4 n4=-sign(d)*k;vec3 n=normalize(vec3(dot(uB0,n4),dot(uB1,n4),dot(uB2,n4)));
  vec4 vis=sqrt(uB0*uB0+uB1*uB1+uB2*uB2),f=(.5-abs(fract(hp)-.5))/max(vis,vec4(.02))+k*9.;float e=min(min(f.x,f.y),min(f.z,f.w)); // seam width as seen in the slice
  float fr=pow(1.-max(dot(n,-rd),0.),3.);
  // each of the four directions has its own paint; the 4th is molten gold
  vec3 base=ax<.5?vec3(1.,.08,.35):ax<1.5?vec3(.0,.62,.75):ax<2.5?vec3(.28,.1,.85):vec3(1.,.58,.06);
  base=mix(base,ir(dot(vec4(cell.xyz,hp.w),vec4(.05,.07,.06,.11))+fr*.6),.4);
  float lit=.22+.78*max(dot(n,normalize(vec3(.4,.75,-.5))),0.);
  vec3 c=base*lit*.95;
  float seam=smoothstep(.045,.02,e);
  float run=exp(-pow((hp.x-uPulse)*.35,2.))*uPA;       // light running down the palace on each kick
  c=mix(c,c*.35,seam);
  c+=ir(hp.x*.03+ax*.2)*(seam*(1.5*run+.55*uHigh)+run*.4);
  float ins=smoothstep(.17,.15,e)*smoothstep(.10,.12,e);c+=base*ins*(.05+.7*uMid);
  c+=vec3(1.)*pow(max(dot(reflect(rd,n),normalize(vec3(.4,.75,-.5))),0.),50.)*1.2;
  float rf=mix(.28,.95,fr);
  col+=w*mix(bg(rd),c*(1.-rf*.55),fog);
  w*=rf*fog*mix(vec3(1),base,.35);
  rd=reflect(rd,n);o=hp+(uB0*n.x+uB1*n.y+uB2*n.z)*.004;
 }
 return col;}
uniform sampler2D tBase;uniform float uPass;
void main(){vec2 x=gl_FragCoord.xy;
 if(uPass<.5){vec3 c=shoot(x);O=vec4(pow(max(c,0.),vec3(1.9))*1.7,1);return;}
 ivec2 i=ivec2(x);vec3 b=texelFetch(tBase,i,0).rgb,m=b,M=b;
 for(int k=0;k<4;k++){vec3 q=texelFetch(tBase,clamp(i+ivec2(k==0?1:k==1?-1:0,k==2?1:k==3?-1:0),ivec2(0),ivec2(uRes)-1),0).rgb;m=min(m,q);M=max(M,q);}
 vec3 e=(M-m)/(M+.12);
 if(max(e.r,max(e.g,e.b))>.16){vec3 c=shoot(x+vec2(.33,.17));b+=pow(max(c,0.),vec3(1.9))*1.7;c=shoot(x+vec2(-.2,-.35));b+=pow(max(c,0.),vec3(1.9))*1.7;b/=3.;}
 O=vec4(b,1);}`;
const dot = (a, b) => a.reduce((s, x, i) => s + x * b[i], 0);
const ortho = vs => { const o = []; for (let v of vs) { for (const u of o) { const d = dot(u, v); v = v.map((x, i) => x - d * u[i]); } const l = Math.hypot(...v); o.push(v.map(x => x / l)); } return o; };
const viz: OriginalViz = { title: 'Side Step', sub: 'A building in four dimensions. Every hit steps sideways through the one you can’t see.',
  setup(E) { E.buffer('raw', E.W * E.tier.scale, E.H * E.tier.scale); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale); E.program('s', FS); E.program('post', POST_FS);
    this.x = 0; this.v = 1; this.w = 0; this.wv = 0; this.wt = 0; this.a = 0; this.av = 0; this.at = 0; this.b = 0; this.pulse = 99; this.pa = 0; this.sg = 1; this.hue = 0; this.roll = 0; this.g = 0; },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // the springs below assume steps no longer than this
    if (a.hit > .25) { this.sg *= -1; this.wt = this.sg * (.5 + 1.1 * a.hit); this.pulse = this.x + 1; this.pa = .4 + a.hit; }
    if (a.slam > .5) this.at = this.sg * .95;
    this.g += ((1 - a.sil) * Math.min(1, t / 7 + a.sub * .3) - this.g) * Math.min(1, dt * 1.6);
    const cl = v => Math.max(-1.5, Math.min(1.5, v));
    this.wv += ((this.wt * (1 - a.sil) - this.w) * 26 - this.wv * 6.5) * dt; this.w += this.wv * dt;
    this.at += (.5 * Math.sin(t * .37) - this.at) * Math.min(1, dt * .5);
    this.av += ((this.at * this.g - this.a) * 16 - this.av * 5) * dt; this.a += this.av * dt;
    this.b += (.55 * Math.sin(t * .29 + 1) * this.g - this.b) * Math.min(1, dt * 2);
    this.v += ((1.2 + 3.2 * a.sub + 2.5 * a.kick) * (1 - .75 * a.sil) - this.v) * Math.min(1, dt * 3); this.x += this.v * dt;
    this.pulse += dt * 22; this.pa *= Math.exp(-dt * 1.6); this.hue += dt * (.02 + .05 * a.cent);
    this.roll += dt * (.05 + .25 * a.mid) * (1 - a.sil);
    const c = Math.cos, s = Math.sin, A = this.a, B = this.b, yaw = .3 * s(t * .21), pit = .22 * s(t * .27);
    // slice basis in 4D: right leans into w by A, up leans into w by B, forward leans a little too
    const F = [c(yaw), s(yaw), pit, .35 * A], R0 = [-s(yaw), c(yaw) * c(A), 0, s(A)], U0 = [-pit, 0, c(B), -s(B)];
    let [f, r, u] = ortho([F, R0, U0]); const q = this.roll * .6;
    const R = r.map((x, i) => x * c(q) + u[i] * s(q)), U = u.map((x, i) => x * c(q) - r[i] * s(q));
    const uni = { uO: [this.x, 3 + .5 * s(t * .4), 3 + .5 * c(t * .33), 2.6 + cl(this.w)], uB0: R, uB1: U, uB2: f, uPulse: this.pulse, uPA: this.pa, uHue: this.hue, uBnc: E.tier.post > 1 ? 2 : 1 };
    E.pass('s', 'raw', {}, { ...uni, uPass: 0 });
    // the second pass adds two rays where neighbours differ (edge smoothing); phones skip it
    const fine = E.tier.name !== 'mobile';
    if (fine) E.pass('s', 'scn', { tBase: 'raw' }, { ...uni, uPass: 1 });
    E.pass('post', null, { tScn: fine ? 'scn' : 'raw' }, { uBloom: .4, uCA: E.tier.post > 1 ? .003 : 0, uThresh: .8 });
  } };

export default viz;

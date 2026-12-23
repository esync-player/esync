// EVERY WAY IS DOWN, maze room version: a pastel labyrinth of walled stairs, arcades and doorways
// in three gravities, with figures marching up every flight in single file.
// Engine: one signed distance field built from three cyclic copies of a walled infinite staircase,
// an arcade and a hollow doorway tower, so the maze is endless and exactly repeating.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FS = `
uniform vec3 uCam,uFw,uUp;uniform float uWalk,uHop,uGlow,uFront,uPal,uPass;uniform sampler2D tBase;
const float L=6.,S=.375,W=.74;
float bx(vec3 p,vec3 b){vec3 q=abs(p)-b;return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.);}
float bx2(vec2 p,vec2 b){vec2 q=abs(p)-b;return length(max(q,0.))+min(max(q.x,q.y),0.);}
float cap(vec3 p,vec3 a,vec3 b,float r){vec3 u=p-a,v=b-a;return length(u-v*clamp(dot(u,v)/dot(v,v),0.,1.))-r;}
// where a stair point sits relative to its nearest marcher: x forward, y up, z sideways
vec3 man(vec3 f,out float n){
 float sh=0.;if(f.z<0.){f.xy=f.yx;sh=1.5;}f.z=abs(f.z)-.36;
 float a=(f.x+f.y)*.5-(uWalk+sh)*S;n=round(a/(3.*S));
 vec2 q=f.xy-(uWalk+sh+3.*n)*S-vec2(-.25,.75)*S;return vec3(q.x,q.y-uHop,f.z);}
float body(vec3 v,float n){
 float sw=.15*cos(PI*(uWalk+n));
 float d=min(cap(v,vec3(0,.34,.065),vec3(sw,.05,.065),.055),cap(v,vec3(0,.34,-.065),vec3(-sw,.05,-.065),.055));
 float t=clamp((v.y-.36)/.24,0.,1.);d=min(d,length(v-vec3(0,.36+.24*t,0))-mix(.135,.105,t));
 d=min(d,min(cap(v,vec3(0,.6,.13),vec3(-sw,.36,.17),.04),cap(v,vec3(0,.6,-.13),vec3(sw,.36,-.17),.04)));
 return min(d,length(v-vec3(0,.79,0))-.12);}
// x: steps, y: side walls, z: marchers
vec3 fam(vec3 p){
 p.z-=L*round(p.z/L);p.x-=L*round((p.x-p.y)/L);
 float k=floor((p.x+p.y)/(2.*S)+.5);
 float d=bx(vec3(p.xy-k*S,p.z),vec3(.75*S,.75*S,W));
 float w=bx2(vec2((p.x-p.y)*.70711,abs(p.z)-W-.05),vec2(.66,.055));
 float m=min(d,w);if(m>1.6)return vec3(d,w,m-1.);
 float n;vec3 v=man(p,n);return vec3(d,w,min(body(v,n),abs(p.z)+.15));} // never step past the middle: the other file marches there
float arch(vec2 p,float r,float h){return p.y>0.?length(p)-r:max(abs(p.x)-r,-p.y-h);}
float arcade(vec3 p){ // a wall of arches running along x
 p.yz-=L*round(p.yz/L);float b=bx2(p.yz,vec2(.62,.17));if(b>.5)return b;
 float mid=abs(p.x-L*floor(p.x/L)-L*.5);b=max(b,0.8-mid); // broken off at mid-span, which is where the camera slips through
 p.x-=1.5*round(p.x/1.5);return max(b,-arch(p.xy-vec2(0,.02),.5,.42));}
float hub(vec3 p){
 p-=L*round(p/L);float b=bx(p,vec3(1.07));if(b>.6)return b;
 float d=max(b-.015,-bx(p,vec3(.92)));
 vec3 q=abs(p-p.yzx);
 d=max(d,-min(max(q.x-1.3,abs(p.z)-.9),min(max(q.y-1.3,abs(p.x)-.9),max(q.z-1.3,abs(p.y)-.9))));
 float r=max(bx(p,vec3(1.13)),-min(bx2(p.xy,vec2(1.)),min(bx2(p.yz,vec2(1.)),bx2(p.zx,vec2(1.)))));// raised trim on the corners
 return min(d,max(r,-min(max(q.x-1.3,abs(p.z)-.9),min(max(q.y-1.3,abs(p.x)-.9),max(q.z-1.3,abs(p.y)-.9)))));}
float map(vec3 p){vec3 a=fam(p),b=fam(p.yzx),c=fam(p.zxy);a=min(a,min(b,c));
 return min(min(a.x,min(a.y,a.z)),min(hub(p),min(arcade(p),min(arcade(p.yzx),arcade(p.zxy)))));}
vec3 paint(float k){k=mod(k,6.);return k<.5?vec3(1.,.38,.55):k<1.5?vec3(.28,.78,.62):k<2.5?vec3(1.,.76,.22):k<3.5?vec3(1.,.55,.62):k<4.5?vec3(.25,.6,.92):vec3(.98,.46,.36);}
vec3 sky(vec3 rd){float h=dot(rd,uUp)*.5+.5;return mix(vec3(1.,.62,.68),mix(vec3(1.,.86,.66),vec3(.6,.86,.9),smoothstep(.45,1.,h)),smoothstep(.05,.55,h));}
vec3 trace(vec2 px){
 vec2 p=(px-.5*uRes)/min(uRes.y,uRes.x);
 vec3 rt=normalize(cross(uUp,uFw)),up=cross(uFw,rt),rd=normalize(uFw*.9+rt*p.x+up*p.y);
 float t=.05;for(int i=0;i<120;i++){float d=map(uCam+rd*t);if(d<.0009*t||t>44.)break;t+=d*.95;}
 vec3 sk=sky(rd);if(t>44.)return sk;
 vec3 q=uCam+rd*t;vec2 e=vec2(.001*max(t,1.),0);
 vec3 n=normalize(vec3(map(q+e.xyy),map(q+e.yxy),map(q+e.yyx))-map(q));
 vec3 a=fam(q),b=fam(q.yzx),c=fam(q.zxy);
 float A=min(a.x,min(a.y,a.z)),B=min(b.x,min(b.y,b.z)),C=min(c.x,min(c.y,c.z)),st=min(A,min(B,C));
 float hb=hub(q),ar=min(arcade(q),min(arcade(q.yzx),arcade(q.zxy)));
 vec3 an=abs(n);vec3 alb,em=vec3(0);
 if(st<hb&&st<ar){
  vec3 f=A<=st+1e-5?q:B<=st+1e-5?q.yzx:q.zxy,fn=A<=st+1e-5?n:B<=st+1e-5?n.yzx:n.zxy,s=A<=st+1e-5?a:B<=st+1e-5?b:c;float fi=A<=st+1e-5?0.:B<=st+1e-5?1.:2.;
  float zi=round(f.z/L);f.z-=L*zi;float ni=round((f.x-f.y)/L);f.x-=L*ni;
  float k=floor((f.x+f.y)/(2.*S)+.5),id=fi*2.+zi*3.+ni+uPal;vec3 col=paint(id),co=paint(id+1.);
  float wave=uGlow*exp(-pow(mod(k-uFront+8.,16.)-8.,2.)*.1);
  if(s.z<=st+1e-5){float mi;vec3 v=man(f,mi);
   alb=v.y<.09?vec3(.06,.06,.1):vec3(.05,.2,.72);
   if(abs(v.y-.36)<.022)alb=vec3(.95,.8,.25);
   if(v.y>.67&&v.x>.045)alb=vec3(.97,.95,.9)*(abs(v.y-.79)<.013&&abs(v.z)<.07?.1:1.); // blank white face, one slot
  }else if(s.y<=st+1e-5){alb=co;float ed=.66-abs((f.x-f.y)*.70711);alb=mix(mix(co,vec3(1.,.95,.86),.45),alb,smoothstep(.05,.07,ed));}
  else{alb=abs(fn.y)>abs(fn.x)?mix(col,vec3(1.,.93,.86),.42):col*.93;alb=mix(alb,vec3(1.,.97,.85),wave*.7);em=mix(vec3(1.,.8,.5),col,.3)*wave*.55;}
 }else if(hb<ar){vec3 ci=round(q/L),z=abs(q-L*ci);float id=ci.x+2.*ci.y+3.*ci.z+uPal+3.,ax=an.x>an.y&&an.x>an.z?0.:an.y>an.z?1.:2.;
  float mx=max(z.x,max(z.y,z.z));
  if(mx<1.055){alb=paint(id+3.);em=alb*(.12+.75*uKick)*(1.-uSil);}           // rooms light up on the kick
  else{alb=paint(id+(ax==1.?1.:0.));if(mx>1.1)alb=mix(alb,vec3(1.,.95,.86),.55);else{
   // tiles on the walls
   vec2 g=ax<.5?q.yz:ax<1.5?q.zx:q.xy;g=abs(fract(g*4.)-.5);alb*=1.-.13*smoothstep(.45,.49,max(g.x,g.y))*exp(-t*.12);}}
 }else{float w=arcade(q)<=ar+1e-5?0.:arcade(q.yzx)<=ar+1e-5?1.:2.;vec3 f=w<.5?q:w<1.5?q.yzx:q.zxy;vec2 ii=round(f.yz/L);
  alb=paint(w*2.+ii.x+ii.y+uPal+1.);f.yz-=L*ii;alb=mix(alb,vec3(1.,.95,.88),step(.55,abs(f.y))*.5);}
 vec3 sun=normalize(vec3(.42,.78,-.5));float nl=dot(n,sun),sh=0.;
 if(nl>0.){sh=1.;float s=.03;for(int i=0;i<32;i++){float h=map(q+n*.012+sun*s);sh=min(sh,9.*h/s);s+=clamp(h,.035,.9);if(sh<.02||s>10.)break;}sh=clamp(sh,0.,1.);sh*=sh*(3.-2.*sh);}
 float ao=clamp(.22+.78*(map(q+n*.12)/.12*.4+map(q+n*.4)/.4*.6),0.,1.);
 vec3 lin=alb*alb;
 vec3 col=lin*(vec3(1.5,1.3,1.08)*max(nl,0.)*sh*1.45+mix(vec3(.62,.36,.45),vec3(.62,.74,.92),dot(n,uUp)*.5+.5)*ao*.66);
 col+=lin*lin*ao*.35+em*em*2.2;                                             // paint bouncing its own colour
 return mix(sk*sk*.95,col,exp(-pow(t*.04,2.)));}
void main(){vec2 x=gl_FragCoord.xy;
 if(uPass<.5){O=vec4(trace(x)*1.12,1);return;}
 ivec2 i=ivec2(x);vec3 b=texelFetch(tBase,i,0).rgb,m=b,M=b;
 for(int k=0;k<4;k++){vec3 q=texelFetch(tBase,clamp(i+ivec2(k==0?1:k==1?-1:0,k==2?1:k==3?-1:0),ivec2(0),ivec2(uRes)-1),0).rgb;m=min(m,q);M=max(M,q);}
 vec3 e=(M-m)/(M+.12);
 if(max(e.r,max(e.g,e.b))>.16){b+=trace(x+vec2(.33,.17))*1.12;b+=trace(x+vec2(-.2,-.35))*1.12;b/=3.;}
 O=vec4(b,1);}`;
const nrm = v => { const l = Math.hypot(...v); return v.map(x => x / l); };
const viz: OriginalViz = { title: 'Every Way Is Down', sub: 'A pastel maze in three gravities. They march to the beat, and big hits turn the world.',
  setup(E) { const s = E.tier.scale; E.buffer('raw', E.W * s, E.H * s); E.buffer('scn', E.W * s, E.H * s); E.program('s', FS); E.program('post', POST_FS);
    this.x = 1; this.v = 0; this.roll = 0; this.rv = 0; this.rt = 0; this.w = 0; this.wt = 0; this.front = 0; this.glow = 0; this.last = -9; },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // keep a stall from flinging the springs
    if (a.hit > .2) { this.wt += 1; this.glow = Math.max(this.glow, .4 + a.hit * .7); }
    if ((a.slam > .5 || a.hit > .6) && t - this.last > .8) { this.rt += Math.PI / 2; this.last = t; }
    if (a.hit <= .2) this.wt += dt * 1.1 * (1 - a.sil); // keep marching between hits, stand still in silence
    this.w += (this.wt - this.w) * Math.min(1, dt * 9);
    this.front += dt * (10 + 14 * a.mid); this.glow *= Math.exp(-dt * 1.9);
    this.rv += ((this.rt - this.roll) * 38 - this.rv * 8.5) * dt; this.roll += this.rv * dt;
    this.v += ((.9 + 2 * a.sub + 1.2 * a.kick) * (1 - .75 * a.sil) - this.v) * Math.min(1, dt * 3); this.x += this.v * dt;
    const x = this.x, cam = [x + 1.5, x - 1.5, .15 * Math.sin(t * .4)];
    const fw = nrm([1 + .28 * Math.sin(t * .23), 1 - .28 * Math.sin(t * .23), -.5 + .38 * Math.sin(t * .31)]);
    let u = nrm([-1, 1, 0]), d = u[0] * fw[0] + u[1] * fw[1] + u[2] * fw[2]; u = nrm(u.map((q, i) => q - d * fw[i]));
    const r = [u[1] * fw[2] - u[2] * fw[1], u[2] * fw[0] - u[0] * fw[2], u[0] * fw[1] - u[1] * fw[0]];
    const an = this.roll + .1 * Math.sin(t * .5), up = u.map((q, i) => q * Math.cos(an) + r[i] * Math.sin(an));
    const uni = { uCam: cam, uFw: fw, uUp: up, uWalk: this.w, uHop: .07 * Math.abs(Math.sin(Math.PI * this.w)), uGlow: this.glow, uFront: this.front, uPal: 0 };
    E.pass('s', 'raw', {}, { ...uni, uPass: 0 });
    if (E.tier.post > 1) E.pass('s', 'scn', { tBase: 'raw' }, { ...uni, uPass: 1 });
    E.pass('post', null, { tScn: E.tier.post > 1 ? 'scn' : 'raw' }, { uBloom: .25, uCA: 0, uThresh: 1. });
  } };

export default viz;

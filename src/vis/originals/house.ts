// HOUSE INSIDE A HOUSE: a room with a house floating in it, and inside that house is the same room.
// Engine: exact analytic ray tracing with scale portals. A ray that crosses an open front is
// re-mapped (scale + twist) into the next room, so the nesting is truly endless both ways.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FS = `
uniform vec3 uCam,uX,uY,uZ;uniform vec2 uH;uniform float uS,uTw,uCz,uLev,uSS,uHopA,uPat;uniform vec4 uLit[3];
// house outline: 5 planes (floor, 2 walls, 2 roof slopes) plus back (z=1) and open front (z=-1)
const float RS=.55; // roof slope
vec3 themeW(float k){k=mod(k,6.);return k<.5?vec3(.95,.12,.3):k<1.5?vec3(.0,.5,.55):k<2.5?vec3(1.,.6,.08):k<3.5?vec3(.32,.12,.62):k<4.5?vec3(.1,.55,.28):vec3(.98,.36,.2);}
vec3 themeP(float k){k=mod(k,6.);return k<.5?vec3(1.,.68,.55):k<1.5?vec3(.75,.95,.62):k<2.5?vec3(.9,.16,.25):k<3.5?vec3(1.,.5,.72):k<4.5?vec3(.98,.86,.35):vec3(.12,.2,.5);}
vec3 themeF(float k){k=mod(k,6.);return k<.5?vec3(.1,.12,.35):k<1.5?vec3(.95,.45,.3):k<2.5?vec3(.05,.38,.5):k<3.5?vec3(.98,.75,.25):k<4.5?vec3(.55,.08,.32):vec3(.05,.5,.48);}
float lamp(float k){float d=clamp(k-uLev+2.,0.,11.);int i=int(d);return uLit[i/4][i%4];}
float inside(vec3 p,float g){vec2 h=uH+g;return max(max(abs(p.x)-h.x,-p.y-h.y),p.y-(h.y+(h.x-abs(p.x))*RS));}
// interior hit from inside a convex pentagonal prism
float room(vec3 o,vec3 d,out float id){
 float t=1e9;id=-1.;float s;vec2 n=normalize(vec2(RS,1.));float rh=(uH.y+uH.x*RS)*n.y;
 if(d.x>0.){s=(uH.x-o.x)/d.x;if(s<t){t=s;id=1.;}}else{s=(-uH.x-o.x)/d.x;if(s<t){t=s;id=2.;}}
 if(d.y<0.){s=(-uH.y-o.y)/d.y;if(s<t){t=s;id=0.;}}
 float a=dot(d.xy,n);if(a>0.){s=(rh-dot(o.xy,n))/a;if(s<t){t=s;id=3.;}}
 a=dot(d.xy,n*vec2(-1,1));if(a>0.){s=(rh-dot(o.xy,n*vec2(-1,1)))/a;if(s<t){t=s;id=4.;}}
 if(d.z>0.){s=(1.-o.z)/d.z;if(s<t){t=s;id=5.;}}else{s=(-1.-o.z)/d.z;if(s<t){t=s;id=6.;}}
 return t;}
// outside hit on the same prism grown by g; returns entry t, or -1
const float G=.07;
float shell(vec3 o,vec3 d,out float id,out vec3 nn){
 float a=-1e9,b=1e9;id=0.;nn=vec3(0);vec2 h=uH+G;vec2 n=normalize(vec2(RS,1.));
 for(int i=0;i<7;i++){
  vec3 N=i==0?vec3(1,0,0):i==1?vec3(-1,0,0):i==2?vec3(0,-1,0):i==3?vec3(n,0):i==4?vec3(-n.x,n.y,0):i==5?vec3(0,0,1):vec3(0,0,-1);
  float D=i<2?h.x:i==2?h.y:i<5?(h.y+h.x*RS)*n.y:1.;
  float dn=dot(d,N),q=(D-dot(o,N))/(abs(dn)<1e-6?1e-6:dn);
  if(dn<0.){if(q>a){a=q;id=float(i);nn=N;}}else b=min(b,q);}
 return a<b&&a>0.?a:-1.;}
float box(vec3 o,vec3 d,vec3 c,vec3 h,out vec3 n){vec3 m=1./d,k=abs(m)*h,q=-m*(o-c),a=q-k,b=q+k;
 float s=max(max(a.x,a.y),a.z),e=min(min(b.x,b.y),b.z);if(s>e||s<0.){return -1.;}
 n=-sign(d)*step(a.yzx,a.xyz)*step(a.zxy,a.xyz);return s;}
float furn(vec3 o,vec3 d,float k,out vec3 n,out vec3 al){
 float best=1e9;vec3 m;float f=-uH.y;vec3 W=themeP(k+1.),V=themeW(k+3.),D=themeF(k+2.);
 float h1=uHopA*lamp(k)*.16,h2=uHopA*lamp(k+1.)*.12;
 float X=uH.x;
 vec3 c,h,a;
 for(int i=0;i<17;i++){
  if(i==0){c=vec3(-X+.2,f+.1+h1,.25);h=vec3(.17,.07,.42);a=V;}             // sofa
  else if(i==1){c=vec3(-X+.07,f+.24+h1,.25);h=vec3(.05,.2,.42);a=V;}
  else if(i==2){c=vec3(-X+.2,f+.17+h1,.7);h=vec3(.17,.14,.05);a=V*.85;}
  else if(i==3){c=vec3(-X+.2,f+.17+h1,-.2);h=vec3(.17,.14,.05);a=V*.85;}
  else if(i==4){c=vec3(-X+.22,f+.24+h1*1.8,.42);h=vec3(.05,.07,.1);a=W;}    // cushions
  else if(i==5){c=vec3(-X+.22,f+.24+h1*2.2,.05);h=vec3(.05,.07,.1);a=D;}
  else if(i==6){c=vec3(X-.24,f+.32+h2,.1);h=vec3(.2,.018,.28);a=vec3(.95,.8,.6);} // table
  else if(i==7){c=vec3(X-.4,f+.15+h2,-.14);h=vec3(.02,.15,.02);a=vec3(.8,.6,.4);}
  else if(i==8){c=vec3(X-.4,f+.15+h2,.34);h=vec3(.02,.15,.02);a=vec3(.8,.6,.4);}
  else if(i==9){c=vec3(X-.24,f+.4+h2*2.,.02);h=vec3(.05,.06,.05);a=V;}      // things on it
  else if(i==10){c=vec3(X-.2,f+.36+h2*2.4,.24);h=vec3(.1,.02,.07);a=W;}
  else if(i==11){c=vec3(-X+.14,f+.5,-.62);h=vec3(.09,.5,.2);a=D;}           // bookcase
  else if(i==12){c=vec3(X-.13,f+.35,.78);h=vec3(.1,.35,.14);a=V;}           // cupboard
  else if(i==13){c=vec3(X-.42,f+.09+h1,-.5);h=vec3(.12,.09,.12);a=W;}       // stool
  else if(i==14){c=vec3(-X*.5,-.05+uH.y*.55,.985);h=vec3(.2,.15,.012);a=vec3(1.,.85,.4);}  // frames
  else if(i==15){c=vec3(X*.5,-.05+uH.y*.55,.985);h=vec3(.14,.19,.012);a=vec3(1.,.85,.4);}
  else {c=vec3(X*.5,f+.004,-.35);h=vec3(.45,.004,.4);a=W;}
  float t=box(o,d,c,h,m);if(t>0.&&t<best){best=t;n=m;al=a;
   vec3 q=o+d*t-c;
   if(i==11&&abs(m.x)>.5){vec2 g=vec2(q.z*26.,q.y*6.);float r=hash(floor(g)+k);if(abs(fract(g.y)-.5)<.42&&abs(q.z)<.18)al=mix(themeW(floor(r*6.)),themeP(floor(r*17.)),.4)*step(fract(g.y),.45+.45*fract(r*7.));}
   if((i==14||i==15)&&max(abs(q.x)-h.x,abs(q.y)-h.y)<-.025)al=q.y<.06*sin(q.x*22.+k)?themeF(k+4.):themeP(k+3.);
   if(i==16){float r=max(abs(q.x)/.45,abs(q.z)/.4);al=mix(themeW(k+2.),themeP(k+4.),step(.5,fract(r*4.-uPat*.5)));}
  }}
 return best<1e8?best:-1.;}
vec3 paper(vec2 u,float k){ // six wallpapers
 vec3 a=themeW(k),b=themeP(k);float m=mod(k,6.),v=0.;float sw=uPat;
 if(m<.5){vec2 g=u*5.;g.x+=.5*mod(floor(g.y),2.);vec2 f=fract(g)-vec2(.5,0.);float r=length(f);v=step(.5,fract(r*3.-sw))*step(r,1.);}
 else if(m<1.5)v=step(.5,fract(u.x*6.+.35*sin(u.y*7.+sw*3.)));
 else if(m<2.5){vec2 f=fract(u*5.+vec2(0,sw*.3))-.5;v=step(length(f),.32)-step(length(f),.15);}
 else if(m<3.5){vec2 f=fract(u*4.5)-.5;f*=rot(sw);v=step(abs(f.x)+abs(f.y),.38)-step(abs(f.x)+abs(f.y),.18);}
 else if(m<4.5){vec2 g=u*5.;v=step(.5,fract(g.y+abs(fract(g.x)-.5)-sw*.5));}
 else {vec2 f=fract(u*4.)-.5;v=step(.0,f.x*f.y*sin(sw*.0+1.));vec2 q=abs(f);v=mix(v,1.-v,step(length(q-.25),.14));}
 return mix(a,b,v*.8);}
vec3 trace(vec2 px){
 vec2 p=(px-.5*uRes)/min(uRes.x,uRes.y);
 vec3 d=normalize(uX*p.x+uY*p.y+uZ*.82),o=uCam;float k=uLev,T=0.,sc=1.;
 for(int i=0;i<14;i++){
  float id,sid;vec3 n=vec3(0),fn,fa;float t=room(o,d,id);
  // nested house, in its own coordinates
  vec3 io=(o-vec3(0,0,uCz))/uS,ii=d;io.xy*=rot(uTw);ii.xy*=rot(uTw);
  vec3 sn;float ts=shell(io,ii,sid,sn)*uS;
  float tf=furn(o,d,k,fn,fa);
  float L=lamp(k);vec3 lc=mix(vec3(1.,.86,.66),vec3(1.),.4)*(.42+1.15*L);
  if(ts>0.&&ts<t&&(tf<0.||ts<tf)){
   vec3 q=io+ii*(ts/uS);
   if(sid>5.5&&inside(q,0.)<0.){o=q+ii*1e-4;d=ii;k+=1.;T+=ts*sc;sc*=uS;continue;} // in through the front
   vec3 w;
   if(sid>5.5)w=vec3(1.,.95,.86)*(.75+1.2*L);                                   // lit rim of the front
   else if(sid>2.5&&sid<4.5){vec2 g=vec2(q.z*7.,(abs(q.x))*6.);g.x+=.5*mod(floor(g.y),2.);float r=length(fract(g)-vec2(.5,0.));w=themeF(k+2.)*(.65+.5*step(r,.55));}
   else if(sid<2.5){float cl=step(.12,fract(q.y*9.));w=themeP(k+2.)*(.7+.3*cl);vec2 g=vec2(fract(q.z*1.5+.5)-.5,q.y);if(sid<1.5&&abs(g.x)<.22&&abs(g.y)<.3)w=(abs(abs(g.x)-.11)<.1&&abs(abs(g.y)-.15)<.135)?vec3(1.6,1.1,.5)*(.5+lamp(k+1.)):vec3(1);}
   else w=themeP(k+2.);
   sn.xy=sn.xy*rot(-uTw);
   float df=.55+.45*dot(sn,normalize(vec3(-.3,.8,-.5)));return w*df*lc;}
  if(tf>0.&&tf<t){
   vec3 q=o+d*tf;float df=.5+.5*dot(fn,normalize(vec3(-sign(q.x)*.5,.8,-.35)));return fa*df*lc*1.1;}
  vec3 q=o+d*t;
  if(id>5.5){ // out through the open front, into the bigger room that holds this house
   vec3 e=o+d*(t+1e-4);e.xy*=rot(-uTw);d.xy*=rot(-uTw);o=e*uS+vec3(0,0,uCz);k-=1.;sc/=uS;T+=t*sc;continue;}
  vec3 c;float ao=1.;
  float df=.8;
  if(id<.5){vec2 g=q.xz*3.5;float m=mod(k,2.);float v=m<.5?mod(floor(g.x)+floor(g.y),2.):step(.5,fract((g.x+abs(fract(g.y)-.5)*1.)*.75));
   c=mix(themeF(k),vec3(1.,.95,.86),v*.85);df=1.;
   vec2 s=abs(q.xz*1.-vec2(0,uCz))-vec2(uH.x,1.)*uS;ao=.45+.55*smoothstep(-.25,.25,max(s.x,s.y));
   ao*=.6+.4*smoothstep(0.,.25,uH.x-abs(q.x));}
  else if(id<2.5){c=paper(q.zy,k);df=id<1.5?.72:.9;
   vec2 g=vec2(q.z-.05,q.y-.12);bool wn=abs(g.x)<.27&&abs(g.y)<.3; // window onto a coloured sky
   if(wn){bool fr=abs(g.x)>.235||abs(g.y)>.265||abs(g.x)<.014||abs(g.y)<.014;c=fr?vec3(1.):mix(themeP(k+1.),themeW(k+3.),smoothstep(-.25,.3,g.y))*1.5;}
   if(q.y<-uH.y+.09)c=vec3(1.,.96,.9);
   ao=.6+.4*smoothstep(0.,.3,q.y+uH.y);}
  else if(id<4.5){c=mix(themeP(k),vec3(1.,.95,.86),.35);float b=fract(q.z*2.5);c*=b<.12?.55:1.;c+=themeW(k)*.25*step(.5,fract(q.z*2.5*.5+.0));df=.8;}
  else{c=paper(q.xy,k);if(q.y<-uH.y+.09)c=vec3(1.,.96,.9);df=.95;ao=.6+.4*smoothstep(0.,.3,q.y+uH.y);}
  return c*df*ao*lc;}
 return themeW(k)*.6;}
uniform sampler2D tBase;uniform float uPass;
void main(){vec2 x=gl_FragCoord.xy;
 if(uPass<.5){vec3 c=trace(x);O=vec4(pow(max(c,0.),vec3(1.9))*1.35,1);return;}
 ivec2 i=ivec2(x);vec3 b=texelFetch(tBase,i,0).rgb,m=b,M=b;
 for(int k=0;k<4;k++){vec3 q=texelFetch(tBase,clamp(i+ivec2(k==0?1:k==1?-1:0,k==2?1:k==3?-1:0),ivec2(0),ivec2(uRes)-1),0).rgb;m=min(m,q);M=max(M,q);}
 vec3 e=(M-m)/(M+.12);
 if(max(e.r,max(e.g,e.b))>.16){vec3 c=trace(x+vec2(.33,.17));b+=pow(max(c,0.),vec3(1.9))*1.35;c=trace(x+vec2(-.2,-.35));b+=pow(max(c,0.),vec3(1.9))*1.35;b/=3.;}
 O=vec4(b,1);}`;
const viz: OriginalViz = { fixedRate: 30, title: 'House Inside a House', sub: 'Fly in through the front and you are back where you started, forever.',
  setup(E) { E.buffer('raw', E.W * E.tier.scale, E.H * E.tier.scale); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale); E.program('s', FS); E.program('post', POST_FS);
    const as = E.W / E.H; this.H = as > 1 ? [1.0 + .28 * (as - 1), .62] : [.72, .95];
    this.z = 0; this.v = .2; this.tw = 0; this.tv = 0; this.tt = 0; this.hist = new Float32Array(90); this.pat = 0; this.hop = 0; this.dir = 1; },
  frame(E, a, t, dt) {
    if (a.slam > .5) { this.dir *= -1; this.tt = this.dir * .62; } else if (a.hit > .28) this.tt += this.dir * .12 * a.hit;
    this.tt *= Math.exp(-dt * (a.sil > .4 ? 2.5 : .45));
    this.tv += ((this.tt - this.tw) * 34 - this.tv * 6) * dt; this.tw += this.tv * dt;
    this.v += ((.22 + .55 * a.sub + 1.1 * a.kick) * (1 - .7 * a.sil) - this.v) * Math.min(1, dt * 5); this.z += this.v * dt;
    this.hist.copyWithin(1, 0); this.hist[0] = Math.max(a.kick, a.sub * .45 * (1 - a.sil)); this.pat += dt * (.15 + 1.3 * a.mid) + a.hit * .12;
     const at = x => { x = Math.max(0, Math.min(88, x)); const i = Math.floor(x); return this.hist[i] + (this.hist[i + 1] - this.hist[i]) * (x - i); };
    const S = .46, cz = .3, F = cz / (1 - S), lv = Math.floor(this.z), f = this.z - lv, m = Math.pow(S, f), an = -this.tw * f;
    const lit = []; for (let i = 0; i < 12; i++) lit.push(at((i - 2 - f) * 4) + .12); // light runs inward, room by room
    const D = (F + 1) * 1.0, sw = [.17 * Math.sin(t * .6), .1 * Math.sin(t * .47 + 1)];
    // f=1 must equal f=0 one room deeper: spiral toward the fixed point, rolling with the twist
    const c = Math.cos(an), s = Math.sin(an), R = (x, y, z) => [c * x - s * y, s * x + c * y, z];
    const cam = R(sw[0] * D * m, sw[1] * D * m, 0); cam[2] = F - D * m;
    const yw = -.15 * Math.sin(t * .6) + .1 * Math.sin(t * .31), pt = -.08 * Math.sin(t * .47 + 1);
    const ro = .1 * Math.sin(t * .35), cr = Math.cos(ro), sr = Math.sin(ro);
    const X0 = [cr, sr, -yw], Y0 = [-sr, cr, -pt], Z0 = [yw, pt, 1];
    const uni = { uCam: cam, uX: R(...X0), uY: R(...Y0), uZ: R(...Z0), uH: this.H, uS: S, uTw: this.tw, uCz: cz, uLev: lv, uHopA: 1, uPat: this.pat, uLit: lit };
    E.pass('s', 'raw', {}, { ...uni, uPass: 0 });
    // the second pass adds two rays where neighbours differ (edge smoothing); phones skip it
    const fine = E.tier.name !== 'mobile';
    if (fine) E.pass('s', 'scn', { tBase: 'raw' }, { ...uni, uPass: 1 });
    E.pass('post', null, { tScn: fine ? 'scn' : 'raw' }, { uBloom: .3, uCA: 0, uThresh: 1. });
  } };

export default viz;

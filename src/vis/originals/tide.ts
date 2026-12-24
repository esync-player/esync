// Neon Tide: a pastel Miami night. Waves roll in slowly and every one that washes up the beach dyes the
// sand a new colour. The shore is a top-down simulation (what is wet, foamy and dyed) seen in perspective.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
const COMMON = `uniform vec4 uW[7];uniform vec4 uWc[7];                // waves: x, height, seed, foam / colour, glow
const float ZL=3.0445;                                           // log(21)
vec2 toUV(vec2 q){return vec2((q.x+9.)/15.,log(1.+max(q.y,0.)/1.5)/ZL);}
vec2 fromUV(vec2 u){return vec2(u.x*15.-9.,(exp(u.y*ZL)-1.)*1.5);}
float lobes(float z,float s){return (noise(vec2(z*.33+s*7.,s))-.5)*2.6+(noise(vec2(z*.95-s*3.,s+4.))-.5)*1.1+(noise(vec2(z*2.9,s+9.))-.5)*.34;}
float front(int i,float z){float x=uW[i].x;return x+lobes(z,uW[i].z)*mix(.35,1.,smoothstep(-4.,.3,x));}
`;
// rgb = dye in the sand, a = wetness
const DYE = COMMON + `uniform sampler2D tDye;void main(){vec2 u=gl_FragCoord.xy/uRes,q=fromUV(u);vec4 o=texture(tDye,u);
 if(o.r+o.g+o.b<.01){float b=q.x+lobes(q.y,3.)*.9;vec3 a=vec3(1.,.50,.62);a=mix(a,vec3(.42,.86,.86),smoothstep(-.1,.1,b-.4));a=mix(a,vec3(1.,.72,.46),smoothstep(-.1,.1,b-1.5+.4*lobes(q.y,8.)));a=mix(a,vec3(.74,.58,1.),smoothstep(-.1,.1,b-2.9));a=mix(a,vec3(1.,.60,.70),smoothstep(-.3,.3,b-4.6));o=vec4(a,0.);}
 float w=0.;vec3 nd=o.rgb;float nc=0.;for(int i=0;i<7;i++){if(uW[i].x<-5.)continue;float c=smoothstep(.10,-.12,q.x-front(i,q.y));w=max(w,c);if(c>.02){nd=mix(nd,uWc[i].rgb,c);nc=max(nc,c);}}
 o.rgb=mix(o.rgb,nd,nc*.30);
 o.a=max(w,o.a*(1.-uDt*.16));O=o;}`;
// r = foam left on the sand, g = water depth, b = edge light
const SWASH = COMMON + `uniform sampler2D tSw;void main(){vec2 u=gl_FragCoord.xy/uRes,q=fromUV(u);vec4 o=texture(tSw,u+vec2(uDt*.012,0.));
 float f=0.,d=0.,g=0.;for(int i=0;i<7;i++){if(uW[i].x<-5.)continue;float e=q.x-front(i,q.y);d=max(d,smoothstep(.0,-1.6,e));f=max(f,smoothstep(.07,-.02,e)*smoothstep(-.9,-.02,e)*uW[i].w);g=max(g,exp(-e*e*(e>0.?90.:9.))*uWc[i].a);}
 o.r=max(f,o.r*(1.-uDt*(.95+1.5*(1.-d))));o.g=mix(o.g,d,.35);o.b=max(g,o.b*(1.-uDt*3.5));O=o;}`;
const SCENE = COMMON + `uniform sampler2D tDye,tSw;uniform vec3 uCam;uniform vec2 uLook;uniform float uAmp,uSea,uFl;uniform vec3 uS0,uS1,uS2,uN0,uN1;
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<5;i++){s+=a*noise(p);p=rot(.6)*p*2.03+3.1;a*=.5;}return s;}
float sandH(vec2 q){return .050*(q.x+1.4)+.10*smoothstep(1.5,6.,q.x)*noise(q*.45);}
float seaH(vec2 q){float h=0.;for(int i=0;i<4;i++){float k=float(i);vec2 d=vec2(cos(k*1.1-.4),sin(k*1.1-.4));h+=(exp(sin(dot(q,d)*(1.1+k*.95)-uSea*(1.1+.4*k)+k*2.)-1.)-.42)*(.10/(1.+k*.75));}
 h*=uAmp*smoothstep(.8,-6.,q.x);
 for(int i=0;i<7;i++){float e=q.x-front(i,q.y);h+=uW[i].y*(e>0.?exp(-e*e*16.):exp(-e*e*1.5));}return h;}
float hgt(vec2 q){return max(sandH(q),seaH(q)+.012);}
vec3 sky(vec3 rd){float y=max(rd.y,0.);vec3 c=mix(uS0,uS1,smoothstep(0.,.20,y));c=mix(c,uS2,smoothstep(.12,.62,y));
 vec2 q=vec2(rd.x/(y+.20),1./(y+.20));float b=fbm(q*vec2(.9,1.5)+vec2(uTime*.02,0.)),b2=fbm(q*vec2(.9,1.5)+vec2(uTime*.02+.16,.12));float cl=smoothstep(.46,.78,b);
 c=mix(c,mix(uS0*1.25,uS2*.75,clamp(.5+(b2-b)*5.,0.,1.)),cl*.75*smoothstep(.02,.12,y));
 vec3 sd=normalize(vec3(-.62,.045,1.));float m=dot(rd,sd);c+=vec3(1.3,.75,.42)*smoothstep(.99795,.9983,m)*1.3*smoothstep(-.002,.004,rd.y)+uS0*pow(max(m,0.),26.)*.55;
 vec2 st=vec2(atan(rd.x,rd.z),rd.y)*130.;vec2 si=floor(st);c+=step(.985,hash(si))*smoothstep(.35,.0,length(fract(st)-.5))*.7*smoothstep(.35,.8,y);
 return c;}
// a row of deco hotels: one facade plane, a building per cell, neon along every edge
vec3 hotels(vec3 ro,vec3 rd,out float a){a=0.;if(rd.x<.02)return vec3(0);float t=(13.-ro.x)/rd.x;vec3 q=ro+rd*t;if(q.z<-4.||q.z>150.)return vec3(0);
 float cw=6.4,id=floor(q.z/cw),fx=(q.z/cw-id-.5)*cw;float r=hash1(id+3.),r2=hash1(id*1.7+9.);float H=5.2+3.4*r,w=2.85;float y=q.y-.5;
 float fin=abs(fx)<.42?H+1.5+r2:(abs(fx)<1.5?H+.55:H);float in_=step(abs(fx),w)*step(y,fin)*step(0.,y);a=in_;if(in_<.5)return vec3(0);
 vec3 past=.5+.5*cos(TAU*(vec3(0.,.33,.6)+r*1.7+vec3(.0,.1,.1)));past=mix(vec3(.9,.62,.72),past,.45);
 float e=min(min(w-abs(fx),fin-y),9.);vec3 nc=r2<.5?uN0:uN1;float row=fract(y/1.15),fl=floor(y/1.15);
 vec3 c=past*(uS1*.30+uS0*.10)*(.7+.05*y)+past*uFl*.10;
 float wx=abs(fract(abs(fx)/.92)-.5),lit=step(.52,hash(vec2(id*7.+floor(abs(fx)/.92)*sign(fx),fl)));float win=step(wx,.30)*step(.28,row)*step(row,.78)*step(.6,abs(fx))*step(y,H-.3);
 c=mix(c,mix(vec3(.05,.05,.12),vec3(1.2,.72,.36)*(.6+.5*hash(vec2(fl,id))),lit),win);
 float aa=.02+t*.0014;float tube=0.;float ry=min(abs(row-.92)*1.15,9.);tube+=smoothstep(.035+aa,.0,ry)*step(.62,abs(fx))*step(y,H);tube+=smoothstep(.05+aa,.0,abs(e-.05))*1.2;
 float vs=abs(abs(fx)-.42);tube+=smoothstep(.05+aa,.0,vs)*step(y,fin)*step(1.6,y)*1.3;
 float on=(.45+1.3*uKick*step(.5,fract(id*.5+uBeats*.5))+.7*uMid)*(1.-.75*uSil);
 c+=nc*(tube*1.5+.16*exp(-ry*4.)+.22*exp(-vs*3.))*on;
 if(y<1.2)c+=vec3(1.,.5,.25)*.35*(1.-y/1.2)*(.6+.6*uSub);
 float fog=1.-exp(-t*.010);return mix(c,uS0*.8,fog);}
vec3 env(vec3 ro,vec3 rd){float a;vec3 c=sky(rd);vec3 h=hotels(ro,rd,a);return mix(c,h,a);}
float box(vec3 p,vec3 b){vec3 q=abs(p)-b;return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.);}
float mt;float hut(vec3 p){p-=vec3(3.5,0.,15.5);p.xz=rot(.55)*p.xz;                    // the lifeguard tower
 vec3 q=p-vec3(0,2.15,0);float d=max(box(q,vec3(.78,.62,.70)),-box(q-vec3(-.55,.08,0),vec3(.5,.34,.42)));mt=1.;
 float f=box(p-vec3(-.15,1.45,0),vec3(1.15,.05,.92));if(f<d){d=f;mt=2.;}
 float rf=max(abs(q.z)*.42+abs(q.y-.92)*1.,abs(q.x)-1.12);rf=max(rf-.12-.30*0.,-(q.y-.60))*.9;rf=box(q-vec3(0,.72,0),vec3(1.12,.07,1.0));if(rf<d){d=rf;mt=3.;}
 vec2 l=vec2(abs(p.x+.1)-.85,abs(p.z)-.72);float lg=max(length(l)-.055,abs(p.y-.7)-.75);if(lg<d){d=lg;mt=4.;}
 float rl=max(min(length(vec2(p.y-1.95,abs(p.z)-.88))-.025,length(vec2(p.x+1.25,p.y-1.95))-.025),box(p-vec3(-.15,1.7,0),vec3(1.14,.5,.92)));if(rl<d){d=rl;mt=4.;}
 return d;}
void main(){vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;vec3 rd=normalize(vec3(p,1.3));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 ro=uCam;
 vec3 col=env(ro,rd);float tm=200.;
 if(rd.y<.0){float t=max(.2,(ro.y-.95)/-rd.y),lt=t;bool hit=false;for(int i=0;i<60;i++){vec3 q=ro+rd*t;float h=q.y-hgt(q.xz);if(h<.0){hit=true;break;}lt=t;t+=max(h*.55,.012*t);if(t>90.)break;}
  if(hit){float lo=lt,hi=t;for(int k=0;k<6;k++){float m=.5*(lo+hi);vec3 z=ro+rd*m;if(z.y<hgt(z.xz))hi=m;else lo=m;}t=hi;}else t=min(t,ro.y/-rd.y);
  vec3 q=ro+rd*t;float a;vec3 hc=hotels(ro,rd,a);if(!(a>.5&&(13.-ro.x)/rd.x<t)){tm=t;
  float e=.006+.003*t;vec2 uv=toUV(q.xz);vec4 dy=texture(tDye,uv),sw=texture(tSw,uv);float inb=smoothstep(28.,16.,q.z);if(inb<1.){dy=mix(vec4(.80,.60,.80,.5),dy,inb);}
  float sh=sandH(q.xz),wh=seaH(q.xz)+.012;float water=smoothstep(-.004,.014,wh-sh);
  // sand: wind ripples, grain, footprints; the dye is what the last wave left behind
  vec2 g=q.xz;float rp=sin(g.x*9.+g.y*3.5+4.*noise(g*1.1))*.5+.5;float bump=fbm(g*3.)+.18*rp*smoothstep(1.,3.,g.x);
  vec3 ns=normalize(vec3(-(fbm((g+vec2(.03,0))*3.)-fbm(g*3.))*3.2-.05,1.,-(fbm((g+vec2(0,.03))*3.)-fbm(g*3.))*3.2));
  float gr=.86+.28*hash(floor(g*210./(1.+t*.25)));
  vec3 amb=mix(uS1,uS0,.45)*.22+vec3(.33,.32,.36);vec3 sand=pow(dy.rgb,vec3(1.45))*1.22*(amb*(.62+.65*max(dot(ns,normalize(vec3(-.6,.45,.6))),0.))*1.35+.06)*gr*(.82+.35*bump);
  sand*=mix(1.,.82,dy.a);float neon=exp(-max(12.-g.x,0.)*.16);sand+=dy.rgb*(uN0*.5+uN1*.5)*neon*(.10+.55*uKick)*(1.-.7*uSil);
  sand+=dy.rgb*sw.b*.8;                                                                                                           // glow of the edge soaking into the sand
  sand+=vec3(1.,.9,.95)*step(.9965,hash(floor(g*90.)))*(.25+1.1*uHigh)*smoothstep(9.,2.,t);
  vec3 n=normalize(vec3(hgt(q.xz)-hgt(q.xz+vec2(e,0)),e,hgt(q.xz)-hgt(q.xz+vec2(0,e))));
  vec2 mr=vec2(noise(g*vec2(9.,5.)+uTime*.9)-.5,noise(g*vec2(7.,8.)-uTime*.8+5.)-.5);
  vec3 nw=normalize(n+vec3(mr.x,0,mr.y)*.10/(1.+t*.05));
  float fr=.03+.97*pow(1.-max(dot(nw,-rd),0.),5.);vec3 rf=reflect(rd,nw);rf.y=abs(rf.y);vec3 refl=env(q,rf);
  float dep=clamp((wh-sh)*3.2,0.,1.);vec3 body=mix(sand*.95,mix(vec3(.02,.20,.27),uS1*.22,.35)+vec3(.02,.12,.12)*uMid,smoothstep(.0,.55,dep));
  float cr=0.,lit=0.;vec3 lc=vec3(0);for(int i=0;i<7;i++){float ed=q.x-front(i,q.z);float k=uW[i].y*(ed>0.?exp(-ed*ed*16.):exp(-ed*ed*2.4));cr+=k;lc+=uWc[i].rgb*uWc[i].a*(k*2.6+.28*exp(-abs(ed)*(ed>0.?16.:2.6)));}
  body+=vec3(.05,.55,.55)*cr*.55+lc*.9;
  vec3 wc=mix(body,refl,clamp(fr*1.05+.05,0.,1.));
  // foam: lace dragged back down the sand
  vec2 fq=g+vec2(-uSea*.05,0.);float w1=noise(fq*3.1+3.*fbm(fq*1.6)),w2=noise(fq*8.3+2.4*fbm(fq*4.));float lace=pow(1.-abs(w1*2.-1.),3.)*.75+pow(1.-abs(w2*2.-1.),3.)*.65+.25*noise(fq*34.);
  float brk=0.;for(int i=0;i<7;i++){float ed=q.x-front(i,q.z);brk=max(brk,uW[i].w*smoothstep(.16,.0,ed)*smoothstep(-1.5,-.05,ed)*smoothstep(.10,.34,uW[i].y));}
  float fo=clamp(max(sw.r*1.25,brk*1.3)*(lace*1.25+.40*smoothstep(.80,1.,sw.r))-.13,0.,1.);
  // wet sand is a mirror for the neon
  vec3 nm=normalize(ns*vec3(.35,1.,.35)+vec3(mr.x,0,mr.y)*.03);float fs=.05+.95*pow(1.-max(dot(nm,-rd),0.),5.);vec3 r2=reflect(rd,nm);r2.y=abs(r2.y);
  vec3 dry=mix(sand,env(q,r2),clamp(fs*1.15+.03,0.,.70)*smoothstep(.25,.95,dy.a));
  col=mix(dry,wc,water);col=mix(col,(uS0*.55+uS1*.35+vec3(.20,.19,.27))*(.75+.35*lace)+lc*.8,fo*.92);
  col=mix(col,uS0*.85,1.-exp(-t*t*.00022));}
 }
 // tower
 {vec3 c=vec3(3.5,1.6,15.5);float b=dot(c-ro,rd);if(length(ro+rd*b-c)<2.1){float s=max(b-2.2,.1);bool h=false;for(int i=0;i<60;i++){float d=hut(ro+rd*s);if(d<.002*s){h=true;break;}s+=d*.9;if(s>b+2.2)break;}
  if(h&&s<tm){vec3 q=ro+rd*s;float m=mt,e=.004;vec3 n=normalize(vec3(hut(q+vec3(e,0,0))-hut(q-vec3(e,0,0)),hut(q+vec3(0,e,0))-hut(q-vec3(0,e,0)),hut(q+vec3(0,0,e))-hut(q-vec3(0,0,e))));
   vec3 a=vec3(.35);vec3 l=q-vec3(3.5,0,15.5);l.xz=rot(.55)*l.xz;if(m==1.)a=mix(vec3(.95,.45,.62),vec3(.98,.88,.80),step(.5,fract(l.y*2.4)));if(m==2.)a=vec3(.25,.72,.74);if(m==3.)a=mix(vec3(.98,.80,.45),vec3(.95,.45,.62),step(.5,fract(l.x*2.)));if(m==4.)a=vec3(.85,.80,.82);
   float up=.5+.5*n.y;vec3 ld=uS0*max(dot(n,normalize(vec3(-.6,.25,.4))),0.)*1.2+mix(uS1,uS2,up)*.42+(uN0+uN1)*.18*max(n.x,0.)*(.4+uKick)+.05;col=a*ld;
   if(m==1.&&abs(l.z)<.42&&l.x<.0&&l.x>-.70&&l.y>1.8&&l.y<2.6)col+=vec3(1.1,.6,.3)*.5*(.6+.8*uMid);
   if(m==3.&&abs(l.y-2.87)<.03)col+=uN1*(.5+1.6*uKick);tm=s;}}}
 O=vec4(col,1);}`;
const viz: OriginalViz = {
  title: 'Neon Tide', sub: 'A Miami night: every slow wave that washes ashore dyes the sand a new pastel',
  setup(E) {
    const s = E.tier.scale; E.buffer('scn', E.W * s, E.H * s); E.buffer('dye', 1024 * E.tier.sim, 768 * E.tier.sim); E.buffer('sw', 1024 * E.tier.sim, 768 * E.tier.sim);
    E.program('dye', DYE); E.program('swash', SWASH); E.program('scene', SCENE); E.program('post', POST_FS); this.st = new Strokes(E, 26000); this.sd = 77;
    this.pal = [[.40, .92, .90], [1.0, .74, .50], [.72, .54, 1.0], [1.0, .48, .62], [.62, .96, .66], [.46, .70, 1.0], [1.0, .48, .84]]; this.pi = 0; this.sea = 0; this.amp = .6; this.fl = 0; this.sway = 0; this.gust = 0; this.next = 0; this.bob = 0; this.mood = 0; this.S = null;
    this.W = []; [-1.2, -4.4, -8.2, -12.5].forEach((x, i) => { this.wave(x, .8); if (!i) { this.W[0].v = 1.5; } });
    this.P = [[8.6, 6.5, 6.2], [9.4, 11, 7.0], [8.2, 16, 6.0], [9.8, 21, 7.2], [8.8, 28, 6.4], [9.6, 36, 7], [8.8, 46, 6.6], [9.4, 58, 7]].map(q => ({ x: q[0], z: q[1], h: q[2], ln: (this.r() - .6) * .9, sd: this.r() * 9, f: Array.from({ length: 13 }, (_, i) => ({ a: i / 13 * 6.283 + this.r() * .4, l: 1.9 + .8 * this.r(), u: .55 + .75 * this.r() })) }));
    this.D = Array.from({ length: 24 }, (_, i) => ({ x: 3.4 + ((i * 7) % 24) / 24 * 5.6 + .3 * this.r(), z: 7 + i / 24 * 9 + .5 * this.r(), h: 1.55 + .3 * this.r(), m: i % 4, o: this.r(), c: this.r() < .5, sk: this.r(), dr: i % 2 })).sort((a, b) => b.z - a.z);
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  wave(x, k) { this.W.push({ x, v: 0, k, h: 0, foam: 0, g: .2, c: this.pal[this.pi++ % this.pal.length], s: this.r() * 20, sw: false }); },
  frame(E, a, t, dt) {
    const live = 1 - a.sil, asp = E.W / E.H, L = (p, q, k) => p + (q - p) * k;
    this.sea += dt * (.7 + .9 * a.sub) * (.4 + .6 * live); this.amp += ((.45 + 1.1 * a.sub + .5 * a.mid) * (.4 + .6 * live) - this.amp) * dt * 2; this.gust += ((.25 + a.sub * .6 + a.mid * .5) * live - this.gust) * dt * 1.6; this.sway += dt * (1.0 + 1.6 * a.mid + a.sub); this.fl = Math.max(this.fl * Math.exp(-dt * 5), a.hit);
    if (a.slam > .4) { this.mood++; }
    // waves: swell rolls in, then a swash runs up on its own momentum. Kicks nudge it, big hits throw it up the beach.
    for (const w of this.W) {
      if (!w.sw) { const sp = (1.05 + 1.1 * a.sub + 1.6 * a.kick * .5) * (.45 + .55 * live) + (a.slam > .4 ? 14 * a.slam : 0); w.x += sp * dt; const sh = Math.min(1, Math.max(0, (w.x + 13) / 9)); w.h = L(w.h, (.10 + .42 * sh * w.k) * (.8 + .5 * a.sub), dt * 3); w.foam = Math.min(1, Math.max(0, (w.x + 7) / 3.5)); if (w.x > -1.9) { w.sw = true; w.v = 2.0 + 1.5 * w.k; } }
      else { w.age = (w.age || 0) + dt; const old = w.age > 3.4; w.v += (old ? -1.5 : -.62) * dt + (old ? 0 : (a.hit > .2 ? .30 * a.hit : 0) + (a.slam > .4 ? 1.5 * a.slam : 0)); w.v = Math.min(3.8, Math.max(w.v * Math.exp(-dt * .42), -1.25)); w.x += w.v * dt * (.75 + .25 * live); if (w.x > 3.2) w.v -= dt * 9; w.h *= Math.exp(-dt * 2.0); w.foam = L(w.foam, w.v > 0 ? 1 : .25, dt * 3); }
      w.g = Math.max(w.g * Math.exp(-dt * 3.2), (.16 + .9 * a.kick + a.hit) * live + .10);
    }
    this.W = this.W.filter(w => !(w.sw && w.v < 0 && w.x < -2.3)); const back = Math.min(...this.W.map(w => w.x), 0); if (this.W.length < 7 && back > -11.5) this.wave(-15.5, .7 + .5 * this.r());
    const U = new Float32Array(28), C = new Float32Array(28); for (let i = 0; i < 7; i++) { const w = this.W[i]; U.set(w ? [w.x, w.h, w.s, w.foam] : [-99, 0, 0, 0], i * 4); C.set(w ? [...w.c, w.g] : [0, 0, 0, 0], i * 4); }
    // sky mood: peach dusk, teal and violet, hot pink
    const M = [[[.80, .27, .20], [.34, .075, .25], [.030, .022, .115]], [[.62, .15, .36], [.13, .085, .34], [.012, .045, .125]], [[.20, .42, .48], [.26, .09, .36], [.045, .018, .13]], [[.80, .15, .24], [.30, .045, .30], [.028, .014, .11]]][this.mood % 4], N = [[[1.6, .22, .75], [.12, 1.2, 1.35]], [[.25, 1.1, 1.5], [1.5, .55, .20]], [[1.5, .28, 1.2], [1.4, .95, .25]], [[.2, 1.4, .95], [1.6, .2, .9]]][this.mood % 4];
    if (!this.S) this.S = [...M, ...N].map(v => [...v]); [...M, ...N].forEach((v, i) => v.forEach((x, j) => this.S[i][j] = L(this.S[i][j], x, Math.min(1, dt * 1.8))));
    const S = this.S, cam = [.7 + .12 * Math.sin(t * .17), 2.05 + .05 * Math.sin(t * .4), 0], look = [asp > 1 ? -.14 + .025 * Math.sin(t * .13) : .02, -.085 + .01 * Math.sin(t * .3)], wu = { uW: U, uWc: C };
    E.pass('dye', 'dye', { tDye: 'dye' }, wu); E.pass('swash', 'sw', { tSw: 'sw' }, wu);
    E.pass('scene', 'scn', { tDye: 'dye', tSw: 'sw' }, { ...wu, uCam: cam, uLook: look, uAmp: this.amp, uSea: this.sea, uFl: this.fl, uS0: S[0], uS1: S[1], uS2: S[2], uN0: S[3], uN1: S[4] });
    const cy = Math.cos(look[0]), sy = Math.sin(look[0]), cp = Math.cos(look[1]), sp = Math.sin(look[1]);
    const proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; const X = cy * x - sy * z, Z1 = sy * x + cy * z, Y = cp * y - sp * Z1, Z = Math.max(.3, sp * y + cp * Z1); return { x: (X / Z * 1.3 + asp) * .5, y: (Y / Z * 1.3 + 1) * .5, s: .65 / Z }; };
    const mix3 = (p, q, k) => p.map((v, i) => L(v, q[i], k)), gnd = (x) => .05 * (x + 1.4) + .04;
    const T3 = (pts, w, c, al = 1, k = 1) => { const o = pts.map((q, i) => { const P = proj(q[0], q[1], q[2]); return { x: P.x, y: P.y, w: Math.max(.0006, (Array.isArray(w) ? w[i] : w) * P.s), c, k, a: al }; }); this.st.line(o); };
    // palms
    const ky = this.fl; for (const p of [...this.P].reverse()) {
      const fog = 1 - Math.exp(-p.z * .008), dk = mix3([.012, .008, .026], S[0].map(v => v * .5), fog), rim = mix3(mix3(S[3], S[4], p.sd % 1).map(v => v * (.10 + .75 * a.kick * live) + .012), S[0].map(v => v * .5), fog), lean = p.ln + .26 * Math.sin(this.sway * .55 + p.sd) * this.gust, g0 = gnd(p.x) + .2, tr = [], tw = [];
      for (let i = 0; i <= 12; i++) { const u = i / 12; tr.push([p.x + lean * u * u * 1.3 + p.ln * .5 * Math.sin(u * 2.2), g0 + p.h * u, p.z]); tw.push(.15 - .075 * u + (u < .08 ? .08 : 0) + .012 * (i % 2)); }
      T3(tr, tw, rim); T3(tr.map(q => [q[0] + .05, q[1], q[2]]), tw.map(w => w * .74), dk); const top = tr[12];
      for (let j = 0; j < p.f.length; j++) { const f = p.f[j], sw = Math.sin(this.sway + p.sd + j * 1.3) * .24 * this.gust + ky * .10 * Math.sin(j * 2.1), R = []; const ca = Math.cos(f.a + sw * .5), sa = Math.sin(f.a + sw * .5); for (let i = 0; i <= 12; i++) { const u = i / 12; R.push([top[0] + ca * f.l * u + .35 * this.gust * u * u, top[1] + f.u * Math.sin(u * 2.2) * 1.0 - u * u * (1.5 + .5 * sw) - .2 * u, top[2] + sa * f.l * u]); }
        const col = mix3(dk, rim, .25 + .5 * (.5 + .5 * ca) * (1 - j % 2 * .5)); T3(R, .022, col); if (p.z < 40) for (let i = 1; i < 12; i++) for (const s of [-1, 1]) for (let h = 0; h < (p.z < 20 ? 3 : 1); h++) { const q0 = R[i], q1 = R[i + 1], k = h / 3, q = [L(q0[0], q1[0], k), L(q0[1], q1[1], k), L(q0[2], q1[2], k)], ll = .46 * Math.sin((i + k) / 12.5 * 2.7 + .35); T3([q, [q[0] + ca * ll * .45 - sa * s * ll * .55, q[1] - ll * (.55 + .2 * sw), q[2] + sa * ll * .45 + ca * s * ll * .55]], [.042, .006], h ? dk : col); } }
    }
    this.party(E, a, t, dt, { T3, S, live, proj, mix3 });
    this.st.flush('scn', 'over', 0);
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .62, uCA: E.tier.post > 1 ? .003 : 0, uThresh: .8 });
  },
  /** string lights, and people dancing on the beat */
  party(E, a, t, dt, { T3, S, live, proj, mix3 }) {
    const ph = a.beats * Math.PI + a.phase * Math.PI, bs = live > .5 ? 1 : .18; this.en = (this.en || 0) + ((.45 + .8 * a.sub + .4 * a.mid) * bs - (this.en || 0)) * dt * 3; const en = this.en;
    for (const d of this.D) {
      const b = Math.abs(Math.sin(ph + d.o * .5)), h = d.h, dip = .10 * (1 - b) * en, jump = d.m === 1 ? .16 * b * en * (.5 + a.sub) : 0, sw = Math.sin(ph + d.o * 3) * .10 * en, g = .05 * (d.x + 1.4) + .06 + jump, X = d.x + sw * .5, Z = d.z, j = (x, y) => [X + x * h, g + y * h, Z];
      const hip = j(sw * .5, .50 - dip * .8), chest = j(sw * .9, .78 - dip), neck = j(sw, .84 - dip), head = j(sw * 1.1, .925 - dip), up = d.m < 2 || a.hit > .3, w = Math.sin(ph * 1 + d.o * 6);
      const hand = s => up ? j(s * (.20 + .05 * w * s) + sw, 1.02 + .10 * b * en + .05 * w * s - dip) : j(s * (.24 + .06 * w), .66 + .12 * w * s - dip), elb = s => up ? j(s * .23 + sw, .88 - dip) : j(s * .19 + sw, .66 - dip), kn = s => j(s * .075 + sw * .7, .26 + dip * .05), ft = s => j(s * .09, 0);
      const fog = 1 - Math.exp(-Z * .006), lc = mix3(d.c ? S[3] : S[4], S[0], .45), sk = mix3([.012, .008, .024], [.035, .016, .022], d.sk), rim = mix3(lc.map(v => v * (.35 + 1.1 * a.kick * live) + .02), S[0], fog), dk = mix3(sk, S[0].map(v => v * .5), fog * .8), cl = mix3(dk, lc, .10);
      for (const [o, c, ww] of [[-.018, rim, 1.18], [.004, dk, 1]]) { const m = q => [q[0] + o, q[1] - o * .4, q[2]]; for (const s of [-1, 1]) { T3([hip, kn(s), ft(s)].map(m), [.075 * ww, .055 * ww, .035 * ww], c); T3([j(s * .085 + sw * .9, .80 - dip), elb(s), hand(s)].map(m), [.042 * ww, .034 * ww, .024 * ww], c); } T3((d.dr ? [j(sw * .35 + .02 * w, .34), hip, chest, neck] : [hip, chest, neck]).map(m), d.dr ? [.20 * ww, .10 * ww, .115 * ww, .04 * ww] : [.10 * ww, .145 * ww, .05 * ww], o > 0 ? cl : c); if (d.dr) T3([j(sw * 1.1, .97 - dip), j(sw * 1.5 - .05, .80 - dip)].map(m), [.07 * ww, .045 * ww], c); T3([j(sw * 1.1, .87 - dip), head, j(sw * 1.1, .985 - dip)].map(m), [.05 * ww, .082 * ww, .05 * ww], c); }
    }
    this.st.flush('scn', 'over', 0);
    const P = [[3.6, 6.4], [3.9, 12.8], [8.6, 7.6], [8.8, 13.5], [4.4, 20]], hp = 3.5; for (const p of P) T3([[p[0], .1, p[1]], [p[0], hp, p[1]]], .035, [.05, .03, .06]);
    this.st.flush('scn', 'over', 0); let bi = 0;
    for (const [i, k] of [[0, 1], [1, 2], [1, 3], [1, 4], [0, 2], [3, 4]]) { const A = P[i], B = P[k], n = 16, pt = u => [A[0] + (B[0] - A[0]) * u, hp - (.75 + .12 * Math.sin(this.sway * .7 + i)) * 4 * u * (1 - u) * .8, A[1] + (B[1] - A[1]) * u]; T3(Array.from({ length: n + 1 }, (_, q) => pt(q / n)), .008, [.05, .03, .06], 1);
      for (let q = 1; q < n; q++) { const c = [S[3], [1.5, .85, .4], S[4]][bi % 3], on = (.30 + (bi % 2 === a.beats % 2 ? 1.7 : .3) * a.kick + .3 * a.high) * (live * .85 + .15), u = pt(q / n); bi++; T3([[u[0], u[1] + .02, u[2]], [u[0], u[1] - .10, u[2]]], .042, c, 0, on * 1.6); T3([[u[0], u[1] + .30, u[2]], [u[0], u[1] - .38, u[2]]], .30, c, 0, on * .05); } }
  },
};

export default viz;

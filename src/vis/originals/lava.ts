// BLUE FIRE: a river of lava whose crust is a pack of rigid drifting slabs, burning with the
// electric blue sulphur flames of Kawah Ijen.
// Engine: Lagrangian slab dynamics (JS: drift, repulsion, shock wave, heave) -> Voronoi slab
// map in ground space (GPU) -> raymarched heightfield -> screen-space combustion feedback.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
const N = 300;
const HW = `float hw(float z){return 3.6+z*.95;}
vec2 toUv(vec2 w){return vec2(w.x/hw(w.y)*.5+.5,w.y/13.);}
vec2 toW(vec2 uv){float z=uv.y*13.;return vec2((uv.x*2.-1.)*hw(z),z);}`;
const MAP = HW + `uniform highp sampler2D tSeed;uniform vec4 uFis;uniform float uFlow2;
void main(){vec2 w=toW(gl_FragCoord.xy/uRes);
 w+=.10*(vec2(noise(w*3.1),noise(w*3.1+37.))-.5)+.05*(vec2(noise(w*9.),noise(w*9.+17.))-.5);
 float a=1e9,b=1e9;int ia=0,ib=0;
 int st=int(texelFetch(tSeed,ivec2(clamp(int((w.y+1.)*8.),0,127),2),0).x);
 for(int i=st;i<${N};i++){vec2 d=texelFetch(tSeed,ivec2(i,0),0).xy-w;if(d.y>1.9)break;float q=dot(d,d);
  if(q<a){b=a;ib=ia;a=q;ia=i;}else if(q<b){b=q;ib=i;}}
 vec4 A=texelFetch(tSeed,ivec2(ia,0),0),B=texelFetch(tSeed,ivec2(ib,0),0),A2=texelFetch(tSeed,ivec2(ia,1),0),B2=texelFetch(tSeed,ivec2(ib,1),0);
 float d=dot(.5*(A.xy+B.xy)-w,normalize(B.xy-A.xy));
 d-=.5*(A2.z+B2.z);d+=(noise(w*26.)-.5)*.035;
 float fx=w.x-uFis.x-(w.y-5.)*uFis.y-.55*sin(w.y*1.3+uFis.x)-.22*sin(w.y*3.7);              // the fissure: a crack that runs the length of the river
 d=min(d,abs(fx)-uFis.z*(.55+.45*noise(vec2(w.y*2.3,uFis.x))));                      // the gap opens with strain
 float slab=smoothstep(0.,.11,d);
 float chip=smoothstep(.60,.74,noise(w*8.5+vec2(0,uFlow2)))*smoothstep(.02,-.05,d);               // clinker floating on the melt
 float h=slab*(.16+A.z+dot(A2.xy,w-A.xy))+chip*.05;
 O=vec4(h,d+chip*.055,float(ia),A.w);}`;
const SCENE = HW + `uniform highp sampler2D tMap,tSeed;uniform vec3 uCam;uniform sampler2D tFire;uniform float uPitch,uFlow,uErupt,uYaw,uFisW;uniform vec4 uEpi,uJ0,uJ1,uJ2;
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<4;i++){s+=a*noise(p);p=rot(.6)*p*2.07+3.1;a*=.5;}return s;}
float H(vec2 w){return texture(tMap,toUv(w)).x;}
vec3 hot(float t){return vec3(.95,.085,.012)*smoothstep(0.,.55,t)+vec3(.75,.42,.02)*smoothstep(.5,1.,t)+vec3(.6,.7,.3)*smoothstep(1.05,1.6,t);}
float ropes(vec2 q,float id){q=rot(id*2.4)*q;q+=.22*vec2(fbm(q*2.5+id),fbm(q*2.5+id+9.));float r=sin(q.x*30.+q.y*q.y*9.);return .5+.5*r;}
void main(){
 vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;
 vec3 rd=normalize(vec3(p.x,p.y,1.55));rd.yz=rot(uPitch)*rd.yz;rd.xz=rot(uYaw)*rd.xz;vec3 ro=uCam;
 vec3 col=vec3(0);float src=0.;
 float t0=(.62-ro.y)/rd.y,t1=(0.-ro.y)/rd.y;
 float zf=ro.z+rd.z*t1;
 if(rd.y<-.01&&zf<12.6){
  float n=uTier>.5?14.:26.,dt=(t1-t0)/n,t=t0;vec3 q;
  for(float i=0.;i<26.;i++){if(i>=n)break;q=ro+rd*t;if(q.y<H(q.xz))break;t+=dt;}
  float lo=t-dt,hi=t;for(int i=0;i<5;i++){float m=.5*(lo+hi);q=ro+rd*m;if(q.y<H(q.xz))hi=m;else lo=m;}
  q=ro+rd*hi;vec2 w=q.xz;
  vec4 m=texture(tMap,toUv(w));
  ivec2 ip=ivec2(toUv(w)*vec2(textureSize(tMap,0)));vec4 mn=texelFetch(tMap,ip,0);
  int id=int(mn.z+.5);vec4 S=texelFetch(tSeed,ivec2(id,0),0);vec2 loc=w-S.xy;float fid=texelFetch(tSeed,ivec2(id,1),0).w;
  float dist=hi,e=.012+.004*dist;
  float rp=ropes(loc,fid),rpx=ropes(loc+vec2(e,0),fid),rpz=ropes(loc+vec2(0,e),fid);
  float grit=fbm(loc*22.+fid),fine=noise(loc*95.+fid*3.),crk=1.-smoothstep(.0,.05,abs(fbm(loc*7.+fid*9.)-.5));
  float lod=exp(-dist*.13);
  vec3 nr=normalize(vec3(H(w-vec2(.04,0))-H(w+vec2(.04,0))-((rpx-rp)*.05/e*.08+(fbm((loc+vec2(.02,0))*22.+fid)-grit)*.10+(fine-.5)*.012)*lod*1.25,.08,H(w-vec2(0,.04))-H(w+vec2(0,.04))-((rpz-rp)*.05/e*.08+(fbm((loc+vec2(0,.02))*22.+fid)-grit)*.10)*lod*1.25));
  float slab=smoothstep(.0,.09,m.y);
  // molten rock between the slabs: slow bright convection
  vec2 fl=vec2(w.x,w.y+uFlow);
  float conv=fbm(fl*2.2+fbm(fl*3.+uTime*.15)*1.6);
  float heat=clamp(conv*1.15-.02+uKick*.20-uSil*.25,0.,1.5);
  float sk=fbm(fl*vec2(6.,4.)+conv*3.);heat*=mix(1.,.45,smoothstep(.48,.66,sk)*(1.-.6*uKick));                    // dark skin folding on the melt
 vec3 molten=hot(heat)*(.85+uKick*.5)+hot(1.2)*smoothstep(.05,.0,abs(sk-.47))*.25;
  // crust: cooling skin, lit by the cracks around it and by blue fire overhead
  float age=S.w,young=exp(-age*.35);
  float skin=grit*.6+rp*.4;
  vec3 crust=vec3(.012,.011,.017)*(.25+1.9*skin*skin)*(1.-.75*crk*lod);
  crust+=vec3(.030,.034,.050)*smoothstep(.55,.8,grit)*fine*lod;                                                    // ash and glassy flecks
  float near=exp(-max(m.y,0.)*7.5);
  float glowIn=near*(.25+.6*uKick+.25*uSub);
  crust+=vec3(.7,.08,.012)*glowIn*(.35+.65*skin);
  crust+=hot(young*(.35+.75*grit))*young*.8*(1.-uSil*.7);
  crust+=hot(.75+.3*grit)*exp(-abs(m.y-.02)*60.)*(.4+.7*uKick)*(1.-uSil*.6);                                  // white hot rims
  vec4 J[3];J[0]=uJ0;J[1]=uJ1;J[2]=uJ2;
  for(int i=0;i<3;i++){vec3 l=vec3(J[i].x,.9,J[i].y)-vec3(q.x,q.y,q.z);float dd=dot(l,l);vec3 ln=l/sqrt(dd);          // fountains light the ground
   crust+=vec3(1.3,.42,.07)*J[i].z*(max(dot(nr,ln),0.)*(.10+.5*skin)+.7*pow(max(dot(reflect(rd,nr),ln),0.),24.))/(.35+dd*.55);}
  vec2 suv=gl_FragCoord.xy/uRes;float fg=0.;for(int i=0;i<8;i++){float a=float(i)*2.4,rr=.02+.013*float(i);fg+=texture(tFire,suv+vec2(cos(a)*.6,abs(sin(a))+.15)*rr).b*.55;}   // and so do the flames
  crust+=vec3(.02,.16,.75)*fg*.125*(.10+.9*skin*skin+.8*pow(max(nr.z*-1.,0.),2.));
  float veins=smoothstep(.045,.0,abs(fbm(loc*3.2+fid*3.)-.47))*(.25+uHigh*1.1+uKick*.5)*(1.-uSil);
  crust+=hot(.3+.35*grit)*veins*.32;
  vec3 bl=normalize(vec3(-.5,.55,.65));
  float spec=pow(max(dot(reflect(rd,nr),bl),0.),18.);
  crust+=vec3(.05,.18,1.)*(max(dot(nr,bl),0.)*.16+spec*.9)*(.5+uMid*.8+uKick*.6)*(.4+.6*skin);
  col=mix(molten,crust,slab);
  // the shock front runs through the slabs as a white hot ring of split rock
  float r=length(w-uEpi.xy);float ring=exp(-pow((r-uEpi.z)*2.2,2.))*uEpi.w;
  col+=hot(.7+.5*grit)*ring*(near*1.1+veins*.6);
  float fog=1.-exp(-dist*dist*.0085);
  col=mix(col,vec3(.060,.008,.035)*(1.+uKick*.9),fog*.8);
  float crack=1.-slab;
  float pool=max(smoothstep(.55,.72,noise(w*.95+vec2(uTime*.07,uFlow*.8))),step(.06,uFisW)*smoothstep(.02,-.1,m.y));
  src=(crack*.9+near*.2)*pool*smoothstep(.45,.8,noise(vec2(w.x*7.,w.y*7.-uTime*3.)))*(1.-fog*.55);
 }else{
  // the caldera wall and a sky of lit smoke
  float az=rd.x/rd.z-.16,y=rd.y+.198;
  float flank=.30*exp(-abs(az)*3.4)-.012+.030*(fbm(vec2(az*9.+3.,2.))-.5)+.012*(noise(vec2(az*60.,4.))-.5);
  float ridge=max(min(flank,.232+.010*noise(vec2(az*50.,1.))),.035+.055*fbm(vec2(az*4.+7.,1.)));
  vec2 sq=vec2(p.x*1.6+uTime*.05,y*4.-uTime*.13);
  float sm=fbm(sq+fbm(vec2(p.x*2.2,y*3.-uTime*.09))*1.5);
  col=mix(vec3(.42,.03,.05),vec3(.045,.012,.13),smoothstep(0.,.42,y))*(.10+2.6*sm*sm*sm*sm)*(1.+1.1*uKick);
  // the ash column: boiling, lit from below, leaning in the wind
  float ph=max(y-.20,0.),wd=.045+ph*(.62+.5*uErupt),cx=az-.35*ph*ph*3.;
  float bl=fbm(vec2(cx*13./(1.+ph*3.),ph*11.-uTime*(.5+1.6*uErupt)));float bl2=fbm(vec2(cx*30./(1.+ph*3.)+5.,ph*26.-uTime*(.9+2.6*uErupt)));
  float colm=smoothstep(wd*1.25,wd*.55,abs(cx)+(bl-.5)*wd*1.9)*smoothstep(.195,.225,y);
  float shade=clamp((bl-.32)*2.2+(bl2-.5)*.9-cx/wd*.35,0.,1.3);
  vec3 ash=vec3(.030,.016,.045)+vec3(.30,.05,.07)*shade*shade+vec3(1.1,.20,.03)*exp(-ph*(13.-6.*uErupt))*(.08+shade*shade)*(.45+1.3*uErupt)+vec3(.35,.45,1.3)*uEpi.w*uErupt*.35*shade;
  col=mix(col,ash,colm);
  if(y<ridge){
   float up=clamp(y/.232,0.,1.);vec2 g=vec2(az*(1.6-1.1*up)*9.,y*20.);
   float rocks=fbm(g*1.7);col=vec3(.030,.013,.034)*(.35+1.6*rocks)+vec3(.40,.045,.03)*exp(-y*22.)*(.35+uKick*.7);
   if(flank>.036){float br=0.;for(int i=0;i<4;i++){float k=float(i),x0=(k-1.5)*.012,sl=(k-1.6)*.40;float x=az-x0-sl*(.232-y)-.045*(noise(vec2(y*30.,k*7.))-.5)-.014*(noise(vec2(y*95.,k*3.))-.5);   // streams down the flank
     float wdt=.0022+.0035*(1.-up)*hash1(k+2.);float len=smoothstep(.02+.05*hash1(k+5.),.09,y);br+=exp(-pow(x/wdt,2.))*len*(.6+.4*sin(y*90.+uTime*3.+k*2.));}
    col+=hot(.55+.5*uErupt)*br*(.8+1.4*uErupt)+vec3(.5,.05,.01)*br;
    col+=vec3(1.4,.35,.05)*exp(-pow((y-.232)*38.,2.)-pow(az*17.,2.))*(.6+2.*uErupt);}
  }
 }
 O=vec4(col,src);}`;
// one tongue of burning sulphur: a teardrop torn apart by noise that rises through it
const FLAME_VS = `in vec2 aP;in vec4 aQ;out vec4 vQ;uniform float uAsp;void main(){vQ=aQ;gl_Position=vec4(aP.x/uAsp*2.-1.,aP.y*2.-1.,0,1);}`;
const FLAME_FS = `in vec4 vQ;out vec4 O;uniform float uT,uK;
float h(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h(i),h(i+vec2(1,0)),f.x),mix(h(i+vec2(0,1)),h(i+1.),f.x),f.y);}
void main(){float u=vQ.x*1.25,v=vQ.y,s=vQ.z*37.,k=vQ.w;
 float t=uT*(1.7+fract(vQ.z*7.)*.8);
 float a=n(vec2(s,v*1.9-t*1.5))-.5,b=n(vec2(u*1.6+s,v*4.2-t*2.6))-.5,c=n(vec2(u*4.6+s*2.,v*8.5-t*4.1))-.5;
 float x=u+a*1.5*v+b*.95*smoothstep(.05,.6,v)+c*.34*smoothstep(.0,.4,v);
 float w=.98*sqrt(v+.012)*pow(max(1.-v,0.),1.05)+.015;
 float d=1.-abs(x)/w;d-=max(0.,c+.16)*1.9*v+max(0.,b+.1)*1.2*v*v;
 float body=smoothstep(.0,.22,d);
 float heat=clamp(d,0.,1.)*(1.08-.75*v)*(.75+.7*k)+b*.22;
 vec3 col=mix(vec3(.16,.0,.62),vec3(.012,.10,1.25),smoothstep(.03,.30,heat));
 col=mix(col,vec3(.05,.55,1.7),smoothstep(.34,.70,heat));col=mix(col,vec3(.75,1.25,1.7),smoothstep(.82,1.3,heat));
 float al=body*mix(.50,.93,smoothstep(.1,.7,heat))*smoothstep(1.,.75,v)*smoothstep(.0,.05,v)*min(1.,k*3.);
 O=vec4(col*al*(1.+.35*uK),al);}`;
const MIX = `uniform sampler2D tScn,tFire;
void main(){vec2 uv=gl_FragCoord.xy/uRes;
 float hz=texture(tFire,uv-vec2(0,.05)).a+texture(tFire,uv-vec2(0,.11)).a*.6;                   // hot air over the flames
 vec2 h=vec2(noise(vec2(uv.x*46.,uv.y*26.-uTime*7.)),noise(vec2(uv.x*46.+9.,uv.y*26.-uTime*7.)))-.5;
 vec3 c=texture(tScn,uv+h*.0060*min(hz,1.)).rgb;vec4 f=texture(tFire,uv);
 O=vec4(c*(1.-f.a)+f.rgb,1);}`;
const viz: OriginalViz = {
  title: 'Blue Fire', fixedRate: 30, blurb: 'Hits buckle the crust, big ones split the river open and set off the volcano behind it',
  setup(E) {
    const gl = E.gl, s = E.tier.scale;
    E.buffer('map', 900 * E.tier.sim ** .5, 800 * E.tier.sim ** .5); E.buffer('scn', E.W * s, E.H * s); E.buffer('fire', E.W * s, E.H * s); E.buffer('fin', E.W * s, E.H * s);
    E.program('map', MAP); E.program('scene', SCENE); E.program('clear', 'void main(){O=vec4(0);}'); E.geoProgram('flame', FLAME_VS, FLAME_FS); this.F = []; this.fd = new Float32Array(400 * 6 * 6); E.program('mix', MIX); E.program('post', POST_FS);
    this.st = new Strokes(E, 9000);
    this.sd = 5; this.P = []; this.S = [];
    for (let i = 0; i < N; i++) { const A = this.r() * 140, z = (-3.6 + Math.sqrt(12.96 + 1.9 * A)) / .95 - .8; this.P.push(this.slab(z, 6 + 20 * this.r())); this.P[i].id = i; }
    for (let k = 0; k < 30; k++) this.relax(.25);
    this.seedT = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, this.seedT);
    for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.NEAREST);
    for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
    this.dat = new Float32Array(N * 12); this.epi = [0, 5, 99, 0]; this.flow = 0; this.jet = []; this.draft = 0; this.roll = 0; this.shake = 0; this.fis = [0, 0, 0, 0]; this.fisT = 0; this.erupt = 0; this.J = [0, 1, 2].map(() => [0, 5, 0, 0]); this.ji = 0; this.dolly = 0; this.yaw = 0; this.embers = [];
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  slab(z, age) { const w = 3.6 + z * .95 + .6; return { x: (this.r() * 2 - 1) * w, z, vx: 0, vz: 0, y: 0, vy: 0, tx: 0, tz: 0, vtx: 0, vtz: 0, gap: 0, age, bx: (this.r() - .5) * .10, bz: (this.r() - .5) * .10, ph: this.r() * 6.28 }; },
  relax(k) { const P = this.P; for (let i = 0; i < N; i++) for (let j = i + 1; j < N; j++) { const dx = P[i].x - P[j].x, dz = P[i].z - P[j].z, q = dx * dx + dz * dz; if (q < .72 && q > 1e-6) { const l = Math.sqrt(q), f = (.85 - l) / l * k * .5; P[i].x += dx * f; P[i].z += dz * f; P[j].x -= dx * f; P[j].z -= dz * f; } } },
  frame(E, a, t, dt) {
    const gl = E.gl, r = () => this.r(), asp = E.W / E.H, live = 1 - a.sil;
    const sp = (.10 + .75 * a.sub + .5 * a.mid) * (.12 + .88 * live); this.flow += sp * dt;
    if (a.hit > .2) {
      this.epi = [(r() * 2 - 1) * 2.6 * Math.min(asp, 1.8) / 1.2, 3.2 + r() * 3.6, 0, .35 + a.hit * .9]; this.shake = Math.max(this.shake, a.hit * .5 + a.slam);
      this.draft = Math.min(1.6, this.draft + a.hit * .9);
      for (const P of [this.epi]) { const L = this.J[this.ji++ % 3]; L[0] = P[0]; L[1] = P[1]; L[2] = .5 + 1.6 * a.hit; }
      if (a.hit > .55) this.erupt = Math.max(this.erupt, a.hit * .7 + a.slam * .5);
      if (a.slam > .4) { this.fis = [(r() - .5) * 2.4, (r() - .5) * .35, 0, 0]; this.fisT = .20 + .16 * a.slam; }
      const nj = a.slam > .4 ? 4 : a.hit > .55 ? 2 : 1;
      for (let i = 0; i < nj; i++) this.jet.push({ x: i ? (r() * 2 - 1) * 5 : this.epi[0], z: i ? 3 + r() * 6 : this.epi[1], t: .22 + .35 * a.hit, p: a.hit * (.75 + .4 * r()) + a.slam * .5 });
    }
    this.draft *= Math.exp(-dt * 2.2); this.erupt *= Math.exp(-dt * .75); this.fisT *= Math.exp(-dt * .8); this.fis[2] += ((this.fisT > .03 ? this.fisT : -.05) - this.fis[2]) * Math.min(1, dt * (this.fisT > this.fis[2] ? 11 : 3)); for (const L of this.J) L[2] *= Math.exp(-dt * 3.2); this.shake *= Math.exp(-dt * 6); this.epi[2] += dt * 6.5; this.epi[3] *= Math.exp(-dt * 1.7);
    const e = this.epi;
    for (const p of this.P) {
      const w = 3.6 + p.z * .95, c = 1 - .75 * Math.min(1, Math.abs(p.x) / w) ** 2;
      const dx = p.x - e[0], dz = p.z - e[1], l = Math.hypot(dx, dz) + .01, front = Math.exp(-(((l - e[2]) * 1.5) ** 2)) * e[3];
      p.vx += (dx / l * front * 9 - p.vx * 3) * dt; p.vz += (dz / l * front * 9 - (p.vz + sp * c) * 3) * dt;
      p.x += p.vx * dt; p.z += p.vz * dt; p.age += dt;
      p.vy += (front * 62 - p.y * 85 - p.vy * 7) * dt; p.y += p.vy * dt;                     // the slab is thrown up and settles
      p.vtx += (-dx / l * front * 95 - p.tx * 60 - p.vtx * 5) * dt; p.vtz += (-dz / l * front * 95 - p.tz * 60 - p.vtz * 5) * dt; p.tx += p.vtx * dt; p.tz += p.vtz * dt;
      p.gap += ((.028 + .05 * a.sub * c + front * .5) * (.25 + .75 * live) - p.gap) * Math.min(1, dt * (front > .1 ? 14 : 2.2));
      if (p.z < -.8) { Object.assign(p, this.slab(12.6 + r() * .6, 0)); }
    }
    this.relax(.12);
    this.P.sort((p, q) => p.z - q.z);
    const D = this.dat; for (let k = 0, i = 0; k < 128; k++) { const lo = k / 8 - 1 - 1.9; while (i < N - 1 && this.P[i].z < lo) i++; D[N * 8 + k * 4] = i; }
    for (let i = 0; i < N; i++) { const p = this.P[i], o = i * 4, q = N * 4 + o, sw = .035 * Math.sin(t * 1.3 + p.ph) * a.sub; D[o] = p.x; D[o + 1] = p.z; D[o + 2] = Math.max(-.12, Math.min(.42, p.y + sw)); D[o + 3] = p.age; D[q] = Math.max(-.5, Math.min(.5, p.tx + p.bx)); D[q + 1] = Math.max(-.5, Math.min(.5, p.tz + p.bz)); D[q + 2] = p.gap; D[q + 3] = p.id; }
    gl.bindTexture(gl.TEXTURE_2D, this.seedT); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 4); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, N, 3, 0, gl.RGBA, gl.FLOAT, D);
    this.dolly += (.55 * a.sub + .35 * a.mid - this.dolly) * dt * 1.4; this.yaw = .10 * Math.sin(t * .19);
    const yaw = this.yaw, cam = [Math.sin(t * .17) * .7 + (r() - .5) * .05 * this.shake, 2.35 + .22 * Math.sin(t * .23) + (r() - .5) * .09 * this.shake, -1.7 + this.dolly], pitch = -.385 + .012 * Math.sin(t * .3);
    E.pass('map', 'map', { tSeed: this.seedT }, { uFis: this.fis, uFlow2: this.flow * 4 });
    E.pass('scene', 'scn', { tMap: 'map', tSeed: this.seedT, tFire: 'fire' }, { uCam: cam, uPitch: pitch, uYaw: yaw, uFlow: this.flow, uEpi: e, uErupt: this.erupt, uFisW: this.fis[2], uJ0: this.J[0], uJ1: this.J[1], uJ2: this.J[2] });
    // lava fountains: ballistic clots drawn as motion streaks, cooling as they fall
    for (const j of this.jet) { const n = Math.round(750 * j.p * dt); if ((j.t -= dt) > 0) for (let i = 0; i < n; i++) { const an = r() * 6.28, sprd = (.25 + r() * .9) * j.p; this.S.push({ x: j.x, y: .1, z: j.z, vx: Math.cos(an) * sprd * 1.5, vz: Math.sin(an) * sprd * 1.5, vy: (3.6 + r() * 4.2) * (.6 + .6 * j.p), T: 1.1 + .3 * r(), s: .012 + .035 * r() ** 3 }); } }
    this.jet = this.jet.filter(j => j.t > 0);
    const cs = Math.cos(pitch), sn = Math.sin(pitch), cw = Math.cos(yaw), sw2 = Math.sin(yaw);
    const proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; { const X = cw * x - sw2 * z; z = sw2 * x + cw * z; x = X; } const yy = cs * y - sn * z, zz = sn * y + cs * z; return zz < .2 ? null : [(x / zz * 1.55 + asp) * .5, (yy / zz * 1.55 + 1) * .5, 1 / zz]; };
    // same rotation as the shader (rot is applied to rd, a view-to-world matrix)
    const hotc = T => T > .9 ? [1.7, .62, .08] : T > .55 ? [1.5, .26, .02] : [.8, .07, .01];
    for (const q of this.S) { const x0 = q.x, y0 = q.y, z0 = q.z; q.vy -= 9 * dt; q.x += q.vx * dt; q.y += q.vy * dt; q.z += q.vz * dt; q.T -= dt * .62;
      const A = proj(x0 - q.vx * dt * .4, y0 - q.vy * dt * .4, z0), B = proj(q.x, q.y, q.z); if (!A || !B) continue; const dl = Math.hypot(B[0] - A[0], B[1] - A[1]), mn = q.s * B[2] * 2.4; if (dl < mn) { A[0] = B[0]; A[1] = B[1] + mn; } const c = hotc(q.T), k = Math.max(.15, q.T); this.st.line([{ x: A[0], y: A[1], w: q.s * A[2] * .45, c, k: k * .3, a: 0 }, { x: B[0], y: B[1], w: q.s * B[2] * .65, c, k: k * 1.0, a: 0 }]); }
    this.S = this.S.filter(q => q.y > 0 && q.T > 0);
    // the summit: fire fountain thrown from the crater, in time with the big hits
    { const az = .16, D = 60, top = proj(cam[0] + Math.sin(yaw * 0) + az * D, cam[1] + (.232 - .198) * D * 1.02, cam[2] + D); if (top && this.erupt > .08) { const n = Math.round(260 * this.erupt * dt * 3); for (let i = 0; i < n; i++) if (this.embers.length < 420) this.embers.push({ x: (r() - .5) * .012, y: 0, vx: (r() - .5) * .16 * (1 + this.erupt), vy: (.12 + .30 * r()) * (.5 + this.erupt), T: 1.2, s: .0012 + .0022 * r() }); }
      for (const q of this.embers) { const ox = q.x, oy = q.y; q.vy -= .30 * dt; q.x += q.vx * dt; q.y += q.vy * dt; q.T -= dt * .7; if (!top) continue; const c = hotc(q.T); this.st.line([{ x: top[0] + ox - q.vx * dt * .6, y: top[1] + oy - q.vy * dt * .6, w: q.s, c, k: q.T * .6, a: 0 }, { x: top[0] + q.x, y: top[1] + q.y, w: q.s, c, k: q.T, a: 0 }]); }
      this.embers = this.embers.filter(q => q.T > 0 && q.y > -.10); }
    this.st.flush('scn', 'add', .5);
    // flames: each is rooted in the crack between two slabs and rides with them
    const want = Math.round((48 + 130 * a.mid + 100 * a.sub + 90 * Math.min(1, this.draft)) * live * (E.tier.name === 'mobile' ? .5 : 1)), P = this.P;
    for (let g = 0; g < 18 && this.F.length < want; g++) { const A = P[Math.floor(r() * N * .86)]; let B = null, bd = 9; for (const q of P) { const d = (q.x - A.x) ** 2 + (q.z - A.z) ** 2; if (q !== A && d < bd && r() < .6) { bd = d; B = q; } }
      if (B && A.z > -.2 && Math.abs(A.x) < 3.6 + A.z * .95) { const m = .5 + .9 * r() ** 2, nT = 1 + Math.floor(r() * 3); for (let i = 0; i < nT; i++) this.F.push({ A, B, ox: (r() - .5) * .34, oz: (r() - .5) * .16, m: m * (i ? .7 : 1), t: 0, L: .7 + 1.5 * r(), sd: r(), k: 0 }); } }
    const fo = Math.max(0, this.fis[2]);
    if (fo > .05) for (let i = 0; i < 3; i++) if (this.F.length < (E.tier.name === 'mobile' ? 190 : 380)) { const z = .1 + 10.5 * r(); this.F.push({ z, ox: (r() - .5) * fo * 1.4, oz: 0, m: 1.0 + 1.5 * r(), t: 0, L: .5 + .7 * r(), sd: r(), k: 0, fis: 1 }); }
    const vis = []; for (const f of this.F) { f.t += dt; const e = Math.min(1, f.t * 5) * Math.min(1, Math.max(0, f.L - f.t) * 2.6); let x, z, k;
      if (f.fis) { z = f.z; x = this.fis[0] + (z - 5) * this.fis[1] + .55 * Math.sin(z * 1.3 + this.fis[0]) + .22 * Math.sin(z * 3.7) + f.ox; k = e * Math.min(1, fo * 7); }
      else { x = (f.A.x + f.B.x) / 2 + f.ox; z = (f.A.z + f.B.z) / 2 + f.oz; const l = Math.hypot(x - this.epi[0], z - this.epi[1]), fr = Math.exp(-(((l - this.epi[2]) * .9) ** 2)) * this.epi[3]; k = e * (.30 + .45 * a.mid + .35 * a.sub + .40 * Math.min(1.2, this.draft) + .5 * fr) * live; }
      const q = proj(x, -.02, z); if (q && k > .03) vis.push([q, f, k]); }
    this.F = this.F.filter(f => f.t < f.L && (f.fis || f.A.z > -.7));
    vis.sort((m, n) => m[0][2] - n[0][2]); let nv = 0; const fd = this.fd;
    for (const [q, f, k] of vis.slice(-400)) { const H = f.m * k * 1.75 * q[2] * .775, W = H * .27 + .05 * q[2], sw = Math.sin(t * 1.1 + f.sd * 9) * H * .10; const V = (x, y, u, v) => { const o = nv++ * 6; fd[o] = x; fd[o + 1] = y; fd[o + 2] = u; fd[o + 3] = v; fd[o + 4] = f.sd; fd[o + 5] = Math.min(1.2, k); };
      const x0 = q[0], y0 = q[1]; V(x0 - W, y0, -1, 0); V(x0 + W, y0, 1, 0); V(x0 - W + sw, y0 + H, -1, 1); V(x0 - W + sw, y0 + H, -1, 1); V(x0 + W, y0, 1, 0); V(x0 + W + sw, y0 + H, 1, 1); }
    E.pass('clear', 'fire'); E.drawGeo('flame', 'fire', fd.subarray(0, nv * 6), nv, [['aP', 2], ['aQ', 4]], 'over', { uAsp: asp, uT: t, uK: a.kick });
    E.pass('mix', 'fin', { tScn: 'scn', tFire: 'fire' });
    E.pass('post', null, { tScn: 'fin' }, { uBloom: .5, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .8 });
  },
};

export default viz;

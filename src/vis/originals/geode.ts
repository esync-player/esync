// GEODE: inside a closed geode. A wide lens sits in the hollow heart of the stone and every
// direction is crystal: amethyst points growing in from the wall on all sides. The music is
// the light: three floating lamps drift through the hollow (bass, mids, highs) and light the
// points as they pass, every crystal glows through its body when its own slice of the
// spectrum sounds, kicks send a ring of light rippling across the walls from a random spot,
// and the biggest hits turn the stone to a new mineral.
// Engine: one ray-marched pass (signed distance field). The crystals are found per pixel from
// a grid on the faces of a cube wrapped around the cavity, so each lookup is a few crystals.
// Shading: three moving point lamps, soft ambient occlusion, gloss, light through the
// crystals. Then the shared lens (depth of field from alpha) and finish.
// The state lives on `this` (one object per running copy, made with Object.create), which
// TypeScript can't follow, so this file is not type-checked; the engine and the audio
// analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { DOWN, BLUR, SOFT, COMB } from "./lens";

const SCENE = `uniform vec3 uCam,uFw,uUp,uPd;uniform float uPulse,uFlash,uSteps,uRSteps,uPush;uniform vec4 uSp[8];uniform vec3 uA,uB,uC;uniform vec3 uLp[3],uLc[3];
const float RI=1.42;
// the cavity wall: a lumpy sphere
float rin(vec3 d){return RI+.07*sin(d.x*5.+d.y*3.)*sin(d.z*4.-d.y*2.)+.04*sin(d.x*11.+d.z*9.);}
float hexd(vec2 q,float r){q=abs(q);return max(q.x*.866+q.y*.5,q.y)-r;}
// one amethyst point from grid cell g on cube face f: a six-sided prism with a pyramid tip,
// rooted in the wall and pointing into the bowl
float crystal1(vec3 p,vec2 g,vec3 f,float N,out float h01,out float id){
 vec2 j=vec2(hash(g+f.xy*7.+f.z*3.),hash(g+f.yz*5.+9.))-.5;vec2 cu=((g+.5+j*.6)/N)*2.-1.;vec3 c;
 if(f.x!=0.)c=normalize(vec3(f.x,cu));else if(f.y!=0.)c=normalize(vec3(cu.x,f.y,cu.y));else c=normalize(vec3(cu,f.z));
 vec2 k=g+f.xy*17.+f.z*31.;id=hash(k);
 vec3 ax=normalize(-c+.45*(vec3(hash(k+1.),hash(k+2.),hash(k+3.))-.5));
 // on the beat every point slides a touch inward, toward the lens
 vec3 b=c*rin(c)*1.02+ax*uPush*(.035+.03*hash(k+7.));
 float hz=hash(k+4.);float L=.1+.42*hz*hz+.08*hash(k+5.),w=.026+.022*hash(k+6.)+.03*hz*hz;
 vec3 q=p-b;float h=dot(q,ax);vec3 u=normalize(cross(ax,vec3(.3,.8,.5))),v=cross(ax,u);vec2 r=vec2(dot(q,u),dot(q,v));
 r=mat2(cos(id*6.),-sin(id*6.),sin(id*6.),cos(id*6.))*r;
 float tip=w*1.9,rad=w*clamp((L-h)/tip,0.,1.);h01=clamp(h/L,0.,1.);
 return max(max(hexd(r,rad),-h),h-L);}
// the crystals near this point: the 3x3 grid cells around it on its cube face (tilted points
// reach into the next cell), and near a cube edge the cells on the face across the edge too
void face(vec3 d,int k,out vec2 uv,out vec3 f){vec3 a=abs(d);
 if(k==0){uv=d.yz/a.x;f=vec3(sign(d.x),0,0);}else if(k==1){uv=d.xz/a.y;f=vec3(0,sign(d.y),0);}else{uv=d.xy/a.z;f=vec3(0,0,sign(d.z));}}
float crystal(vec3 p,out float h01,out float id){vec3 d=normalize(p),a=abs(d);const float N=22.;
 int k1=a.x>a.y&&a.x>a.z?0:a.y>a.z?1:2;
 int k2=k1==0?(a.y>a.z?1:2):k1==1?(a.x>a.z?0:2):(a.x>a.y?0:1);
 float a1=k1==0?a.x:k1==1?a.y:a.z,a2=k2==0?a.x:k2==1?a.y:a.z;
 float best=1e3;h01=0.;id=0.;
 for(int j=0;j<2;j++){if(j==1&&a2<a1*.8)break;
  vec2 uv;vec3 f;face(d,j==0?k1:k2,uv,f);
  vec2 g=floor((uv*.5+.5)*N);
  for(int i=0;i<9;i++){vec2 gg=g+vec2(i%3-1,i/3-1);if(gg.x<0.||gg.y<0.||gg.x>=N||gg.y>=N)continue;
   float hh,ii;float c=crystal1(p,gg,f,N,hh,ii);if(c<best){best=c;h01=hh;id=ii;}}}
 return best;}
// the whole hollow: m 2 cavity wall, 3 crystal
float map(vec3 p,out float m,out float h01,out float id){float l=length(p);vec3 d=p/max(l,1e-4);
 float wall=(rin(d)-l)*.9;m=2.;h01=0.;id=0.;
 float ch,ci;float c=crystal(p,ch,ci);if(c<wall){m=3.;h01=ch;id=ci;return c;}
 return wall;}
float mapd(vec3 p){float m,h,i;return map(p,m,h,i);}
vec3 nrm(vec3 p){vec2 e=vec2(.0015,-.0015);return normalize(e.xyy*mapd(p+e.xyy)+e.yyx*mapd(p+e.yyx)+e.yxy*mapd(p+e.yxy)+e.xxx*mapd(p+e.xxx));}
float ao(vec3 p,vec3 n){float o=0.,s=1.;for(int i=1;i<5;i++){float h=.03*float(i)*float(i);o+=(h-mapd(p+n*h))*s;s*=.6;}return clamp(1.-o*2.2,0.,1.);}
float band(float i){int k=int(i);vec4 v=uSp[k/4];int j=k-(k/4)*4;return j==0?v.x:j==1?v.y:j==2?v.z:v.w;}
// crystal body colour: deep at the root, clearer toward the tip
vec3 body(float id,float h01){vec3 deep=pow(uA,vec3(1.5))*1.3;vec3 a=mix(deep*(.6+.6*hash(vec2(id,1.))),mix(uA,vec3(.95,.93,1.),.35),pow(h01,1.6));return mix(a,vec3(.86,.85,.9),.06*hash(vec2(id,3.)));}
// light from the lamps on a surface: soft diffuse, plus mirror glints (a hot core and a sheen)
void lamps(vec3 q,vec3 n,vec3 R,out vec3 dif,out vec3 spc){dif=vec3(0);spc=vec3(0);
 for(int i=0;i<3;i++){vec3 v=uLp[i]-q;float k=length(v);v/=k;float at=1./(1.+k*k*4.);
  dif+=uLc[i]*max(dot(n,v),0.)*at;float rv=max(dot(R,v),0.);spc+=uLc[i]*(pow(rv,500.)*20.+pow(rv,90.)*2.5+pow(rv,14.)*.15)*at;}}
float ripple(vec3 q){float ang=acos(clamp(dot(normalize(q),uPd),-1.,1.))/3.1416;return exp(-pow(ang-uPulse,2.)*120.)*step(0.,uPulse)*(1.-uPulse*.7);}
float glowOf(float id,float w){return band(floor(id*31.))*1.2+w*1.5+uFlash*.5*id;}
void main(){vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;
 vec3 ro=uCam,fw=uFw,rt=normalize(cross(fw,uUp)),up=cross(rt,fw),rd=normalize(fw*.72+rt*p.x+up*p.y);
 float t=.02,m=0.,h01=0.,id=0.;
 for(int i=0;i<160;i++){if(float(i)>=uSteps)break;vec3 q=ro+rd*t;float d=map(q,m,h01,id);if(d<.0006*t+.0002)break;t+=d*.6;if(t>4.)break;}
 vec3 col=vec3(0);
 vec3 q=ro+rd*t,n=nrm(q);float o=ao(q,n);vec3 R=reflect(rd,n);float nv=max(dot(n,-rd),0.),fr=pow(1.-nv,5.);
 vec3 dif,spc;lamps(q,n,R,dif,spc);float wave=ripple(q);
 if(m<2.5){ // the wall between the points: a dark crust of tiny crystals that glitters
  vec3 dd=normalize(q);float g=pow(hash(floor(dd.xy*400.+dd.z*277.)),50.);vec3 a=uA*.3;
  col=a*(dif+.04)*o+g*spc*.3+uA*wave*.4;}
 else{
  // the mirror: follow the reflected ray to the crystals across the hollow and light what it finds
  vec3 rc=uA*.03;
  {float t2=.01,m2,h2,i2;vec3 q2=q+n*.003;bool h=false;
   for(int i=0;i<64;i++){if(float(i)>=uRSteps)break;float d=map(q2+R*t2,m2,h2,i2);if(d<.0008+.002*t2){h=true;break;}t2+=d*.75;if(t2>3.)break;}
   if(h){vec3 p2=q2+R*t2,n2=nrm(p2),d2,s2;lamps(p2,n2,reflect(R,n2),d2,s2);
    if(m2>2.5){vec3 a2=body(i2,h2);rc=a2*d2*.5+a2*a2*(.05+glowOf(i2,ripple(p2)))*1.4+s2*.8;}
    else rc=uA*.3*d2+uA*ripple(p2)*.4;
    rc*=exp(-t2*.6);}}
  vec3 a=body(id,h01);
  float glow=glowOf(id,wave);
  float edge=1.-nv,inner=.55+.45*noise(q.xy*14.+q.z*9.+id*20.);
  vec3 thru=a*a*(.05+glow)*(.35+.65*(1.-h01))*(.35+1.3*edge*edge)*inner*1.6;
  // polished faces: a strong mirror (more at grazing angles) over the coloured body
  float F=.12+.88*fr;
  col=(a*(dif*.2+.01)+thru)*(1.-F*.4)*o+rc*F*1.6+spc*(.4+.6*o);}
 col*=1.-.25*dot(p,p);
 O=vec4(col,min(1.,.25/t));}`;

// minerals, swapped on the biggest hits: crystal, cavity rim band, outer band
const MIN = [
  [[.42, .12, .62], [.35, .22, .55], [.25, .32, .55]], // amethyst
  [[.75, .42, .08], [.6, .35, .15], [.45, .3, .2]], // citrine
  [[.12, .38, .7], [.2, .35, .6], [.3, .32, .45]], // celestine blue
  [[.65, .18, .3], [.5, .2, .3], [.35, .25, .3]], // rose
  [[.15, .5, .32], [.2, .4, .3], [.3, .32, .28]], // green fluorite
];

const viz: OriginalViz = {
  title: "Geode",
  sub: "Inside a closed geode, crystal in every direction: lamps drift with the music, every point glows with its own pitch",
  setup(E) {
    // Every pixel marches two rays (view + mirror), so cap the pixel count: on a 4K screen a
    // full-size frame could keep the GPU busy long enough for the system to reset it.
    const cap = E.tier.name === "mobile" ? 5.5e5 : 1.3e6;
    const s0 = E.tier.scale * (E.tier.name === "mobile" ? .8 : .85);
    const s = Math.min(s0, Math.sqrt(cap / (E.W * E.H)));
    this.mob = E.tier.name === "mobile";
    E.buffer("scn", E.W * s, E.H * s);
    E.buffer("half", E.W * s / 2, E.H * s / 2);
    E.buffer("blur", E.W * s / 2, E.H * s / 2);
    E.buffer("soft", E.W * s / 2, E.H * s / 2);
    E.buffer("lens", E.W * s, E.H * s);
    E.program("scene", SCENE);
    E.program("down", DOWN);
    E.program("blur", BLUR);
    E.program("soft", SOFT);
    E.program("comb", COMB);
    E.program("post", POST_FS);
    this.orb = 0; this.pulse = -1; this.flash = 0; this.since = 9; this.mi = 0; this.mv = 0;
    this.sp = new Float32Array(32); this.ang = 0; this.push = 0; this.np = [0, 0, 0]; this.nv = [0, 0, 0]; this.ap = [0, 0]; this.av = [0, 0]; this.kickNudge = false; this.lv = [0, 0, 0]; this.pd = [0, 0, 1];
    this.col = MIN[0].map(c => [...c]);
  },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 20);
    const live = 1 - a.sil;
    // each crystal listens to one of 32 spectrum slices; quick to light, slow to fade
    for (let i = 0; i < 32; i++) { const v = Math.max(a.spec[i * 2] || 0, a.spec[i * 2 + 1] || 0) * live, k = v > this.sp[i] ? 18 : 3; this.sp[i] += (v * v - this.sp[i]) * Math.min(1, dt * k); }
    if (a.hit > .2 && (this.pulse < 0 || this.pulse > .5)) { this.pulse = 0; this.kickNudge = true; const z = Math.random() * 2 - 1, ph = Math.random() * 6.283, r = Math.sqrt(1 - z * z); this.pd = [r * Math.cos(ph), r * Math.sin(ph), z]; }
    if (this.pulse >= 0) { this.pulse += dt * .9; if (this.pulse > 1.1) this.pulse = -1; }
    this.since += dt;
    if (a.slam > .3 && this.since > 2) { this.since = 0; this.mi = (this.mi + 1) % MIN.length; this.flash = 1; }
    this.flash *= Math.exp(-dt * 3);
    const M = MIN[this.mi];
    this.col.forEach((c, i) => c.forEach((v, j) => { c[j] += (M[i][j] - v) * Math.min(1, dt * 1.5); }));
    // the lens hovers around one spot, facing one part of the wall. Each beat knocks it a little
    // in a new direction (position and aim), and a soft spring eases it back.
    this.ang += dt * (.05 + .03 * a.mid * live);
    // the beat push: quick to rise, eases back
    const pk = a.kick * live, pr = pk > this.push ? 25 : 4; this.push += (pk - this.push) * Math.min(1, dt * pr);
    if (this.kickNudge) {
      this.kickNudge = false;
      const k = .25 + .35 * Math.min(1, a.hit), r = () => Math.random() * 2 - 1;
      for (let i = 0; i < 3; i++) this.nv[i] += r() * k;
      this.av[0] += r() * k * .5; this.av[1] += r() * k * .5;
    }
    const st = Math.min(dt, 1 / 30);
    for (let i = 0; i < 3; i++) { this.nv[i] += (-14 * this.np[i] - 5 * this.nv[i]) * st; this.np[i] += this.nv[i] * st; }
    for (let i = 0; i < 2; i++) { this.av[i] += (-14 * this.ap[i] - 5 * this.av[i]) * st; this.ap[i] += this.av[i] * st; }
    const g = this.ang, yaw = .12 * Math.sin(g * .7) + this.ap[0], pit = .08 * Math.sin(g * .53 + 1) + this.ap[1];
    const fw = [Math.sin(yaw) * Math.cos(pit), Math.sin(pit), Math.cos(yaw) * Math.cos(pit)];
    const up = [.05 * Math.sin(g * .31), 1, 0];
    const cam = [.06 * Math.cos(g) + this.np[0], .06 * Math.sin(g) + this.np[1], -.05 + .03 * Math.sin(g * .7) + this.np[2]];
    // three lamps drifting through the hollow: bass (warm), mids (mineral colour), highs (cool)
    const lev = [a.sub + .8 * a.kick, a.mid + .5 * a.hit, a.high];
    this.race = (this.race || 0) + dt * (.15 + 2.2 * a.kick * live + .6 * a.mid * live);
    for (let i = 0; i < 3; i++) { const v = .45 + 3.4 * lev[i] * live, k = v > this.lv[i] ? 12 : 2.5; this.lv[i] += (v - this.lv[i]) * Math.min(1, dt * k); }
    const Lp: number[] = [], Lc: number[] = [], C = this.col[0];
    const tint = [[1, .82, .7], [C[0] * 1.4 + .35, C[1] * 1.4 + .35, C[2] * 1.4 + .35], [.75, .85, 1]];
    for (let i = 0; i < 3; i++) {
      const u = this.race * (1 + .3 * i) * (i === 1 ? -1 : 1) + i * 2.1, r = .55 + .1 * Math.sin(t * .2 + i);
      Lp.push(r * Math.sin(u) * Math.cos(u * .7 + i), r * Math.sin(u * .7 + i), r * Math.cos(u) * Math.cos(u * .7 + i));
      tint[i].forEach(c => Lc.push(c * this.lv[i]));
    }
    // kicks start a ring of light from a random spot on the wall
    const U = new Float32Array(32); U.set(this.sp);
    const H = E.bufs.scn.h, fd = .75 + .3 * Math.sin(t * .23) + .1 * Math.sin(t * .61);
    E.pass("scene", "scn", {}, { uCam: cam, uFw: fw, uUp: up, uPd: this.pd, uPulse: this.pulse, uPush: this.push, uFlash: this.flash, uSteps: this.mob ? 60 : 120, uRSteps: this.mob ? 16 : 40, uSp: U, uA: this.col[0], uB: this.col[1], uC: this.col[2], uLp: Lp, uLc: Lc });
    const K = H * .03, fz = .5 / fd;
    E.pass("down", "half", { tA: "scn" });
    E.pass("blur", "blur", { tH: "half" }, { uFz: fz, uK: K / 2, uR: H * .022, uN: this.mob ? 24 : 48 });
    E.pass("soft", "soft", { tB: "blur" });
    E.pass("comb", "lens", { tA: "scn", tB: "soft" }, { uFz: fz, uK: K });
    E.pass("post", null, { tScn: "lens" }, { uBloom: 0, uCA: 0, uThresh: 9 });
  },
};

export default viz;

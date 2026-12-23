// LIGHTHOUSE: the last light on the coast in a hurricane. Its beam sweeps on the beat while
// waves taller than the tower break over the rock.
// Engine: raymarched ocean (sharpened directional swell + a travelling rogue wave) and SDF
// buildings, an analytic volumetric beam, and noise-torn spray sheets drawn as geometry.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
const HEAD = `uniform vec4 uRg;uniform vec3 uAmp;uniform float uSea;
float wave(vec2 p,int n){                                          // stacked swells: crests pinched sharp, each one dragging the next
 float h=0.,w=1.,s=0.,f=.62;vec2 q=p;float a=.35;
 for(int i=0;i<10;i++){if(i>=n)break;vec2 d=vec2(sin(a),-cos(a));float x=dot(q,d)*f+uSea*(1.05+.16*float(i))*sqrt(f)*1.25;float c=exp(sin(x)-1.);h+=c*w;s+=w;q-=d*c*cos(x)*w*.30/f*.6;w*=.60;f*=1.62;a+=1.35+float(i)*.27;}
 return h/s*2.-.95;}
float rogue(vec2 p){float s=dot(p,normalize(vec2(-.28,1.)))-uRg.x;s+=.35*sin(p.x*.8+uRg.y);float k=s>0.?exp(-s*s*.42):exp(-s*s*2.6);return uRg.z*k*exp(-pow((p.x-1.2)*.17,2.));}
float sea(vec2 p,int n){return wave(p,n)*uAmp.x+rogue(p);}`;
const SCENE = HEAD + `uniform vec3 uCam,uLamp,uBeam,uBC,uBoat;uniform vec2 uLook,uTilt;uniform float uRoll,uFlashA;uniform vec3 uFC;uniform vec2 uFP;
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<5;i++){s+=a*noise(p);p=rot(.63)*p*2.04+3.7;a*=.5;}return s;}
float n3(vec3 x){vec3 i=floor(x),f=fract(x);f=f*f*(3.-2.*f);float a=mix(noise(i.xy+i.z*vec2(37.,17.)+f.xy),noise(i.xy+(i.z+1.)*vec2(37.,17.)+f.xy),f.z);return a;}
float mat;
float box(vec3 p,vec3 b){vec3 d=abs(p)-b;return length(max(d,0.))+min(max(d.x,max(d.y,d.z)),0.);}
float cyl(vec3 p,float r,float h){vec2 d=vec2(length(p.xz)-r,abs(p.y)-h);return length(max(d,0.))+min(max(d.x,d.y),0.);}
float land(vec3 p){vec3 q=p-vec3(uLamp.x,0.,uLamp.z);
 float r=length(q.xz*vec2(.80,1.));float hh=.62-.55*smoothstep(.55,1.75,r);float rk=(q.y-hh)*.62+(n3(p*2.3)-.5)*.62+(n3(p*6.1)-.5)*.20+(n3(p*15.)-.5)*.06;rk=max(rk,r-2.1);
 float d=rk;mat=1.;
 float y=q.y-.55;float R=.27-.040*y;float tw=max(length(q.xz)-R,abs(y-1.25)-1.32)*.92;if(tw<d){d=tw;mat=2.;}
 float g=cyl(q-vec3(0,uLamp.y-.21,0),.335,.028);g=min(g,cyl(q-vec3(0,uLamp.y+.23,0),.21,.03));float cone=max(length(q.xz)-max(0.,.23-(q.y-uLamp.y-.25)*.95),abs(q.y-uLamp.y-.36)-.12)*.7;g=min(g,cone);
 float an=atan(q.z,q.x);float rail=max(abs(length(q.xz)-.325)-.006,abs(q.y-uLamp.y+.10)-.09);rail=max(rail,min(abs(fract(an*2.55)-.5)*.35-.02,abs(q.y-uLamp.y+.02)-.008));g=min(g,rail);if(g<d){d=g;mat=3.;}
 float gl=cyl(q-vec3(0,uLamp.y,0),.115,.20);if(gl<d){d=gl;mat=4.;}
 vec3 c=q-vec3(-.78,.66,-.10);float h1=box(c,vec3(.34,.17,.21));float rf=max(abs(c.z)*.72+(c.y-.36)*.70,abs(c.x)-.38);rf=max(rf,-(c.y-.15));if(h1<d){d=h1;mat=5.;}if(rf<d){d=rf;mat=6.;}
 return d;}
float boat(vec3 p){vec3 q=p-uBoat;q.xy=rot(uTilt.x)*q.xy;q.yz=rot(uTilt.y)*q.yz;q.xz=rot(-.5)*q.xz;
 float w=.17*sqrt(max(0.,1.-pow(abs(q.x)/.62,2.6)));float hull=max(abs(q.z)-w*(.65+.8*clamp(q.y+.12,0.,.3)),max(q.y-.10-.16*q.x*q.x,-q.y-.13))*.7;
 float d=hull;mat=7.;float cb=box(q-vec3(-.16,.21,0.),vec3(.13,.12,.095));if(cb<d){d=cb;mat=8.;}
 float m=min(cyl(q-vec3(.10,.42,0.),.010,.36),length(q-vec3(.10,.80,0.))-.026);if(m<d){d=m;mat=9.;}return d;}
// the lamp: how much beam light reaches a point (two opposite beams)
float spot(vec3 q){vec3 v=q-uLamp;float l=length(v);float c=dot(v/l,uBeam);c=max(c,-c*.85);return smoothstep(.935,.998,c)*2.4/(.35+.11*l);}
float inBeam(vec3 ro,vec3 rd,float tm,vec3 bd){vec3 w=ro-uLamp;float b=dot(rd,bd),d=dot(rd,w),e=dot(bd,w),den=max(1.-b*b,.012);
 float t=(b*e-d)/den,s=(e-b*d)/den;s=max(s,0.);t=clamp(dot(uLamp+bd*s-ro,rd),0.,tm);s=max(dot(ro+rd*t-uLamp,bd),0.);
 float ds=length(ro+rd*t-uLamp-bd*s),wd=.035+.060*s;float g=exp(-ds*ds/(wd*wd));return g*min(wd/sqrt(den),2.)/(wd*wd*5.+.16)*.30*exp(-s*.055)*(.40+1.2*n3((ro+rd*t)*vec3(1.1,1.8,1.1)+vec3(uTime*1.6,0.,-uTime*.9)));}
vec3 sky(vec3 rd){float y=max(rd.y,0.);vec2 q=rd.xz/(y+.16);
 float a=fbm(q*.62+vec2(uTime*.10,-uTime*.05)),b=fbm(q*1.35+a*2.6-vec2(uTime*.16,0.));
 vec3 c=mix(vec3(.004,.014,.034),vec3(.026,.085,.115),smoothstep(.25,.75,b));c=mix(c,vec3(.085,.022,.125),smoothstep(.45,.80,a)*.75);
 c+=vec3(.16,.26,.24)*pow(max(b-.38,0.),2.)*2.4*exp(-y*2.);
 c+=vec3(.36,.16,.06)*exp(-y*13.)*(.35+.6*smoothstep(-.9,.7,-rd.x))*(.7+.6*b);                                 // the last ember of sunset under the cloud
 vec2 f=vec2(atan(rd.x,rd.z),rd.y)-uFP;c+=uFC*uFlashA*(exp(-dot(f,f)*5.)*(.25+2.2*b*b)+.10*b);
 return c;}
void main(){
 vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;p=rot(uRoll)*p;
 vec3 rd=normalize(vec3(p,1.3));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 ro=uCam;
 float tm=40.,m=0.;
 // sea
 float t=.05;bool hit=false;float n=uTier>.5?46.:84.,mx=uAmp.x*1.15+uRg.z+.1;
 if(rd.y<0.||ro.y<mx||uRg.z>.05){for(float i=0.;i<84.;i++){if(i>=n||t>40.)break;vec3 q=ro+rd*t;if(q.y>mx&&rd.y>0.)break;float h=q.y-sea(q.xz,5);if(h<.004*t){hit=true;float lo=max(t-.10*t-.05,.0),hi=t;for(int k=0;k<7;k++){float md=.5*(lo+hi);vec3 z=ro+rd*md;if(z.y<sea(z.xz,5))hi=md;else lo=md;}t=hi;break;}t+=max(h*.50,.010*t);}}
 if(!hit&&rd.y<-.004){t=min(-ro.y/rd.y,60.);hit=true;}
 if(hit){tm=t;m=10.;}
 // rock, tower, cottage; then the boat
 vec3 bc=vec3(uLamp.x,1.8,uLamp.z);float bb=dot(bc-ro,rd);if(length(ro+rd*bb-bc)<3.0){float s=max(bb-3.,.1);for(int i=0;i<64;i++){float d=land(ro+rd*s);if(d<.0016*s){if(s<tm){tm=s;m=mat;}break;}s+=d*.85;if(s>tm||s>bb+3.)break;}}
 bb=dot(uBoat-ro,rd);if(length(ro+rd*bb-uBoat)<1.1){float s=max(bb-1.1,.1);for(int i=0;i<40;i++){float d=boat(ro+rd*s);if(d<.0016*s){if(s<tm){tm=s;m=mat;}break;}s+=d*.8;if(s>tm||s>bb+1.2)break;}}
 vec3 col;vec3 q=ro+rd*tm;vec3 fl=uFC*uFlashA;
 if(m==0.)col=sky(rd);
 else if(m==10.){
  float e=.006+.0035*tm;int nn=uTier>.5?7:10;float h=sea(q.xz,nn);vec3 nr=normalize(vec3(h-sea(q.xz+vec2(e,0),nn),e,h-sea(q.xz+vec2(0,e),nn)));
  float fr=.03+.97*pow(1.-max(dot(nr,-rd),0.),5.);vec3 rf=reflect(rd,nr);rf.y=abs(rf.y);
  float sp=spot(q);float crest=smoothstep(.10,.85,(h-rogue(q.xz)*.45)/max(uAmp.x,.1));
  vec3 body=vec3(.002,.022,.032)+vec3(.0,.14,.13)*crest*crest*(.45+.8*uMid)+vec3(.02,.30,.24)*smoothstep(.25,1.5,rogue(q.xz))*.42;
  body+=uBC*vec3(.10,.55,.45)*sp*crest*.55;                                                     // light through the thin of the wave
  col=mix(body,sky(rf),fr*.9);
  col+=uBC*sp*(pow(max(dot(rf,normalize(uLamp-q)),0.),14.)*1.6+.05);
  col+=fl*(.05+.5*pow(max(dot(rf,normalize(vec3(sin(uFP.x),uFP.y+.1,cos(uFP.x)))),0.),10.));
  // foam: torn lace on the crests, streaks blown down the backs, a boiling skirt round the rock
  vec2 fq=q.xz+vec2(uTime*.10,-uSea*.22);float lace=1.-abs(noise(fq*3.4+fbm(fq*2.)*2.)*2.-1.);lace=pow(lace,2.2)*.75+pow(1.-abs(noise(fq*9.5+3.*fbm(fq*4.))*2.-1.),3.)*.7;
  float rs=length((q.xz-uLamp.xz)*vec2(.8,1.));float skirt=smoothstep(2.9,1.5,rs);
  float fo=smoothstep(.45,1.05,crest+.35*lace-.22)+skirt*(.35+.6*uKick)+smoothstep(.6,1.7,rogue(q.xz))*.75+smoothstep(.52,.75,noise(q.xz*vec2(3.,.7)+uTime*.3))*.18*uSub;
  float near=smoothstep(9.,2.5,tm),rgw=smoothstep(.25,1.2,rogue(q.xz));                          // up close foam breaks into streaked froth and bubbles
  vec2 bq=vec2(q.x*1.9+.35*fbm(fq*3.),(q.y*1.1+q.z*.7)*.55-uTime*.35);
  float str=fbm(bq*vec2(6.5,2.2)+fbm(fq*5.)*1.4),bub=noise(fq*31.)*.5+noise(fq*67.+7.)*.5;
  float fr2=1.-abs(noise(bq*vec2(15.,5.)+str*3.)*2.-1.);
  float froth=smoothstep(.34,.92,str*.95+fr2*.30+(bub-.5)*.55);
  fo=clamp(fo*lace*1.35,0.,1.);fo=mix(fo,clamp(fo*(.30+1.25*froth)-.12*(1.-froth)+rgw*froth*.18,0.,1.),near);
  vec3 fc=(vec3(.10,.15,.19)*(.6+.6*nr.y)+uBC*sp*.80+fl*.45+vec3(.05,.08,.08)*rgw)*mix(1.,.45+.95*froth*(.6+.8*bub),near);col=mix(col,fc,fo*.92);
 }else{
  float e=.004;vec3 nr;
  if(m<7.)nr=normalize(vec3(land(q+vec3(e,0,0))-land(q-vec3(e,0,0)),land(q+vec3(0,e,0))-land(q-vec3(0,e,0)),land(q+vec3(0,0,e))-land(q-vec3(0,0,e))));
  else nr=normalize(vec3(boat(q+vec3(e,0,0))-boat(q-vec3(e,0,0)),boat(q+vec3(0,e,0))-boat(q-vec3(0,e,0)),boat(q+vec3(0,0,e))-boat(q-vec3(0,0,e))));
  vec3 a=vec3(.05),em=vec3(0);vec3 lq=q-vec3(uLamp.x,0.,uLamp.z);
  if(m==1.){float w=noise(q.xz*8.+q.y*13.);a=mix(vec3(.030,.034,.040),vec3(.085,.075,.070),w)*(.4+.9*fbm(q.xy*6.));a=mix(a,vec3(.30,.36,.40),smoothstep(.52,.8,noise(q.xz*3.+vec2(0,uTime*.4)))*smoothstep(1.0,.1,q.y)*.6);}
  if(m==2.){float b=step(.5,fract(lq.y*1.12+.12));a=mix(vec3(.62,.60,.56),vec3(.52,.030,.035),b);a*=.75+.25*noise(vec2(atan(lq.z,lq.x)*9.,lq.y*2.));
   float an=atan(lq.x,-lq.z)+.35;float wy=fract(lq.y*.95+.3)-.5;if(abs(an)<.16&&abs(wy)<.10){a=vec3(.01);em=vec3(1.7,.85,.25)*(.7+.3*uMid);}}
  if(m==3.)a=vec3(.035,.035,.04);
  if(m==4.){em=uBC*(1.6+1.6*uKick)*(1.-.6*uSil);}
  if(m==5.){a=vec3(.50,.48,.44);vec3 c=lq-vec3(-.78,.66,-.10);if(nr.z<-.5&&abs(abs(c.x)-.17)<.055&&abs(c.y-.02)<.060){em=vec3(1.9,.95,.28);a=vec3(0);}}
  if(m==6.)a=vec3(.13,.05,.045);
  if(m==7.){a=mix(vec3(.40,.05,.03),vec3(.55,.52,.46),step(.0,q.y-uBoat.y-.05));}
  if(m==8.){a=vec3(.5,.48,.44);if(abs(q.y-uBoat.y-.235)<.045)em=vec3(1.9,1.0,.3);}
  if(m==9.){a=vec3(.05);if(q.y>uBoat.y+.72)em=vec3(2.2,.25,.12)*(.6+uKick);}
  float wet=pow(max(dot(reflect(rd,nr),normalize(vec3(-.4,.5,-.3))),0.),12.);
  float hem=.5+.5*nr.y;col=a*(vec3(.10,.15,.21)*(.35+hem)+vec3(.22,.09,.04)*max(nr.x*-.6+nr.z*.6,0.));col+=vec3(.05,.08,.11)*wet;
  col+=a*(uBC*spot(q)*.9+uBC*.10/(.3+dot(q-uLamp,q-uLamp)))+a*fl*(.35+.5*max(dot(nr,normalize(vec3(sin(uFP.x),.5,-.3))),0.));
  col+=em;
 }
 float fog=1.-exp(-tm*tm*.0022);if(m>0.)col=mix(col,sky(normalize(vec3(rd.x,.015,rd.z)))*.9,fog);
 // the beam, and rain that only shows where light finds it
 float B=inBeam(ro,rd,tm,uBeam)+.85*inBeam(ro,rd,tm,-uBeam);B*=1.-.8*uSil;
 col+=uBC*B;
 vec3 lv=normalize(uLamp-ro);float ld=max(dot(rd,lv),0.);bool vis=tm>length(uLamp-ro)-.35;
 float face=pow(max(max(dot(uBeam,-lv),-dot(uBeam,-lv)),0.),26.);
 if(vis)col+=uBC*(pow(ld,900.)*1.6+pow(ld,90.)*.16+(pow(ld,140.)*1.4+pow(ld,9.)*.20)*face)*(1.-.6*uSil);
 float ln=0.;vec2 uv=gl_FragCoord.xy/uRes.y;for(int i=0;i<3;i++){float k=float(i),sc=1.+k*.75;vec2 z=vec2(uv.x+uv.y*(.45+.25*uKick),uv.y)*sc;float id=floor(z.x*150.);float v=fract(z.y*1.2+uTime*(3.2+k*.6)+hash1(id+k*19.)*9.);ln+=smoothstep(.90,1.,v)*step(.62,hash1(id*1.7+k*31.))*smoothstep(.5,.0,abs(fract(z.x*150.)-.5))/sc;}
 col+=ln*(vec3(.035,.05,.065)+uBC*B*1.6+fl*.18+uBC*face*pow(ld,6.)*.5)*(1.-.75*uSil);
 O=vec4(col,1);}`;
const SPRAY_VS = `in vec2 aP;in vec4 aQ;in vec3 aC;out vec4 vQ;out vec3 vC;uniform float uAsp;void main(){vQ=aQ;vC=aC;gl_Position=vec4(aP.x/uAsp*2.-1.,aP.y*2.-1.,0,1);}`;
const SPRAY_FS = `in vec4 vQ;in vec3 vC;out vec4 O;uniform float uT;
float h(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h(i),h(i+vec2(1,0)),f.x),mix(h(i+vec2(0,1)),h(i+1.),f.x),f.y);}
void main(){vec2 u=vQ.xy;float s=vQ.z*53.,a=vQ.w;float r=length(u);                                            // torn sheet of water: fine beads thrown out along rays
 float an=atan(u.y,u.x);float ray=n(vec2(an*7.+s,r*2.-uT*.8+s))*.6+n(vec2(an*19.+s,r*4.-uT*1.4))*.4;
 float bead=n(u*15.+s)*.45+n(u*34.-s)*.55;float d=1.-r*(.85+.75*(1.-ray));
 float k=smoothstep(.0,.65,d)*smoothstep(.50,.98,bead*.80+ray*.55+d*.20);O=vec4(vC*(.55+.75*bead)*k*a,k*a*.75);}`;
const viz: OriginalViz = {
  title: 'Last Light', fixedRate: 30, blurb: 'A lighthouse in a hurricane: the beam sweeps on the beat, big hits send waves over the tower',
  setup(E) {
    const s = E.tier.scale; E.buffer('scn', E.W * s, E.H * s); E.buffer('fin', E.W * s, E.H * s); E.program('scene', SCENE); E.program('post', POST_FS);
    E.geoProgram('spray', SPRAY_VS, SPRAY_FS); this.st = new Strokes(E, 16000); this.sd = 12;
    this.sea = 0; this.amp = .3; this.ang = 2.2; this.av = .5; this.rg = [99, 0, 0]; this.rgT = 9; this.S = []; this.D = []; this.B = []; this.fA = 0; this.fP = [0, .3]; this.fC = [1, 1, 1]; this.ci = 0; this.bc = [1.5, .95, .40]; this.shake = 0; this.pend = []; this.vb = new Float32Array(500 * 6 * 9); this.by = 0; this.bt = [0, 0]; this.camY = 1.3;
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  /** same swell as the shader, for the boat, the spray line and the camera */
  sea2(x, z, n = 4) { let h = 0, w = 1, s = 0, f = .62, a = .35, qx = x, qz = z; for (let i = 0; i < n; i++) { const dx = Math.sin(a), dz = -Math.cos(a), X = (qx * dx + qz * dz) * f + this.sea * (1.05 + .16 * i) * Math.sqrt(f) * 1.25, c = Math.exp(Math.sin(X) - 1); h += c * w; s += w; const k = c * Math.cos(X) * w * .30 / f * .6; qx -= dx * k; qz -= dz * k; w *= .60; f *= 1.62; a += 1.35 + i * .27; } return (h / s * 2 - .95) * this.amp + this.rogue(x, z); },
  rogue(x, z) { const l = Math.hypot(.28, 1); let s = (x * -.28 + z) / l - this.rg[0]; s += .35 * Math.sin(x * .8 + this.rg[1]); return this.rg[2] * (s > 0 ? Math.exp(-s * s * .42) : Math.exp(-s * s * 2.6)) * Math.exp(-(((x - 1.2) * .17) ** 2)); },
  /** a wave breaking on the rock: sheets of spray plus beads */
  burst(p, side) { const r = () => this.r(), n = Math.round(16 + 34 * p), f1 = r() * 9; for (let i = 0; i < n; i++) { const u = r() * 2 - 1, vy = (1.0 + 4.6 * r()) * (.45 + .85 * p) * (.45 + .75 * Math.abs(Math.sin(u * 3.1 + f1))) * (1.15 - .5 * u * u); this.S.push({ x: this.lamp[0] + u * 1.5 + side * .4, y: .1, z: this.lamp[2] - 1.0 + r() * .7 - .25 * Math.abs(u), vx: u * 1.5 * p + .7 * r(), vy, vz: (r() - .7) * .8, R: .09 + .17 * r() * p, g: .35 + .5 * p, t: 0, L: .9 + 1.0 * r() * (.6 + p), sd: r() }); }
    for (let i = 0; i < n * 14; i++) { const u = r() * 2 - 1, lob = .45 + .75 * Math.abs(Math.sin(u * 3.1 + f1)); this.D.push({ x: this.lamp[0] + u * 1.4 + (r() - .5) * .3, y: .1 + 1.2 * r() * p * lob, z: this.lamp[2] - 1.1 + r() * .7, vx: u * 2.2 * p + .7 * r(), vy: (.6 + 6.4 * r() ** .8) * (.45 + .8 * p) * lob, vz: (r() - .75) * 1.6, s: .004 + .010 * r() ** 3, t: 0 }); } },
  frame(E, a, t, dt) {
    const r = () => this.r(), live = 1 - a.sil, asp = E.W / E.H, wide = asp > 1; this.lamp = [wide ? 1.45 : .15, 3.42, 5.4];
    this.sea += dt * (.75 + 1.15 * a.sub + .6 * a.mid) * (.5 + .5 * live); const A = (.24 + .42 * a.sub + .22 * a.mid + .16 * a.kick) * (.4 + .6 * live); this.amp += (A - this.amp) * dt * (A > this.amp ? 2.6 : .8);
    // the lamp turns with the music: every hit flings it on, then it glides
    if (a.hit > .2) { this.av += 1.5 + 4.6 * a.hit; this.pend.push({ d: .02, p: .30 + .55 * a.hit });
      if (a.hit > .4) { this.fA = Math.max(this.fA, .5 + a.hit); this.fP = [(r() - .62) * 1.3, .22 + .25 * r()]; this.fC = [[.75, .55, 1.6], [.45, .95, 1.6], [1.4, .55, 1.2]][Math.floor(r() * 3)]; this.bolt(E, a); }
      if (a.slam > .4) { this.ci++; this.shake = 1; this.rg = [8.6, r() * 6, 0]; this.rgT = 0; this.pend.push({ d: .50, p: 1.25 }, { d: .66, p: 1.5 }, { d: .85, p: 1.0 }); this.fA = 2; } }
    this.av += (.55 + .5 * a.mid - this.av) * dt * 2.6; this.ang += this.av * dt * (.35 + .65 * live);
    const C = [[1.55, .95, .38], [1.5, .22, .62], [.25, 1.25, 1.35], [1.5, .45, .12]][this.ci % 4]; for (let i = 0; i < 3; i++) this.bc[i] += (C[i] - this.bc[i]) * Math.min(1, dt * 3);
    this.rgT += dt; this.rg[0] = 9.4 - this.rgT * 5.2; this.rg[2] = this.rgT < 2.6 ? 1.9 * Math.min(1, this.rgT * 2.6) * Math.min(1, Math.max(0, 2.6 - this.rgT) * 1.3) : 0;
    this.fA *= Math.exp(-dt * 5.5); this.shake *= Math.exp(-dt * 4);
    for (const q of this.pend) { q.d -= dt; if (q.d <= 0) this.burst(q.p, r() - .5); } this.pend = this.pend.filter(q => q.d > 0);
    const h0 = Math.max(this.sea2(0, .3), this.sea2(0, 1.0) - .1); this.camY += (Math.max(1.02 + h0 * .75, h0 + .55) - this.camY) * Math.min(1, dt * 5);
    const cam = [.15 * Math.sin(t * .2), this.camY, 0], look = [.10 + .03 * Math.sin(t * .23) + (r() - .5) * .02 * this.shake, .115 + .02 * Math.sin(t * .4) + (r() - .5) * .02 * this.shake], roll = .045 * Math.sin(this.sea * .8) * (.5 + a.sub);
    const bx = wide ? -1.35 : -.55, bz = 4.3 + .3 * Math.sin(t * .2), by = Math.max(this.sea2(bx, bz), .5 * (this.sea2(bx - .45, bz) + this.sea2(bx + .45, bz))); this.by += (by + .11 - this.by) * Math.min(1, dt * 26); const tx = Math.atan2(this.sea2(bx + .3, bz) - this.sea2(bx - .3, bz), .6), tz = Math.atan2(this.sea2(bx, bz + .3) - this.sea2(bx, bz - .3), .6); this.bt[0] += (tx * .9 - this.bt[0]) * dt * 7; this.bt[1] += (-tz * .7 - this.bt[1]) * dt * 7;
    const dn = -.035, beam = [Math.sin(this.ang) * Math.cos(dn), Math.sin(dn), Math.cos(this.ang) * Math.cos(dn)], bk = 1 + .9 * a.kick, bc = this.bc.map(v => v * bk);
    E.pass('scene', 'scn', {}, { uRg: [this.rg[0], this.rg[1], this.rg[2], 0], uAmp: [this.amp, 0, 0], uSea: this.sea, uCam: cam, uLamp: this.lamp, uBeam: beam, uBC: bc, uBoat: [bx, this.by, bz], uTilt: [this.bt[0], this.bt[1]], uLook: look, uRoll: roll, uFlashA: this.fA * (.6 + .6 * r()), uFC: this.fC, uFP: this.fP });
    // geometry shares the shader's camera
    const cy = Math.cos(look[0]), sy = Math.sin(look[0]), cp = Math.cos(look[1]), sp = Math.sin(look[1]), cr = Math.cos(roll), sr = Math.sin(roll);
    const proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; const X = cy * x - sy * z, Z1 = sy * x + cy * z, Y = cp * y - sp * Z1, Z = sp * y + cp * Z1; if (Z < .4) return null; const px = X / Z * 1.3, py = Y / Z * 1.3; return [(cr * px - sr * py + asp) * .5, (sr * px + cr * py + 1) * .5, .65 / Z]; };
    const light = (x, y, z) => { const vx = x - this.lamp[0], vy = y - this.lamp[1], vz = z - this.lamp[2], l = Math.hypot(vx, vy, vz) + .01, c = Math.abs((vx * beam[0] + vy * beam[1] + vz * beam[2]) / l), k = Math.max(0, Math.min(1, (c - .90) / .098)) ** 2 * 1.5 / (.4 + .12 * l) + .20 / (.5 + l * l * .5), f = this.fA * .30; return [.045 + bc[0] * k + this.fC[0] * f, .072 + bc[1] * k + this.fC[1] * f, .095 + bc[2] * k + this.fC[2] * f]; };
    for (const b of this.B) { b.t += dt; const x = b.t / b.L; if (x >= 1) continue; const f = (1 - x) ** 1.5 * (.6 + .6 * r()) * b.k; for (const P of b.P) if (P.length > 1) { this.st.line(P.map(q => ({ ...q, w: q.w * 6, c: b.c, k: f * .22, a: 0 }))); this.st.line(P.map(q => ({ ...q, c: b.c.map(v => v * .5 + .9), k: f * 1.2, a: 0 }))); } } this.B = this.B.filter(b => b.t < b.L); this.st.flush('scn', 'add', .4);
    let n = 0; const vb = this.vb; this.S.sort((p, q) => q.z - p.z);
    for (const q of this.S) { q.t += dt; q.vy -= 4.6 * dt; q.vx += (1.5 - q.vx) * dt * .9; q.x += q.vx * dt; q.y += q.vy * dt; q.z += q.vz * dt; q.R += q.g * dt * .55; const P = proj(q.x, q.y, q.z), x = q.t / q.L; if (!P || x >= 1 || n > 490 * 6) continue; const R = q.R * P[2] * 1.5, al = Math.min(1, q.t * 9) * (1 - x) ** 1.2 * .62, c = light(q.x, q.y, q.z), st = 1 + Math.min(.8, Math.abs(q.vy) * .16);
      const V = (u, v) => vb.set([P[0] + u * R, P[1] + v * R * st, u, v, q.sd, al, c[0], c[1], c[2]], n++ * 9); V(-1, -1); V(1, -1); V(-1, 1); V(-1, 1); V(1, -1); V(1, 1); }
    this.S = this.S.filter(q => q.t < q.L && q.y > -.6);
    E.drawGeo('spray', 'scn', vb.subarray(0, n * 9), n, [['aP', 2], ['aQ', 4], ['aC', 3]], 'over', { uAsp: asp, uT: t });
    for (const q of this.D) { q.t += dt; q.vy -= 6.5 * dt; q.vx += (1.6 - q.vx) * dt * .7; q.x += q.vx * dt; q.y += q.vy * dt; q.z += q.vz * dt; const P = proj(q.x, q.y, q.z), P2 = proj(q.x - q.vx * dt * .8, q.y - q.vy * dt * .8, q.z - q.vz * dt * .8); if (!P || !P2) continue; const c = light(q.x, q.y, q.z), w = Math.max(.0008, q.s * P[2]); this.st.line([{ x: P2[0], y: P2[1], w, c, k: .5, a: .3 }, { x: P[0], y: P[1], w, c, k: 1.4, a: .6 }]); }
    this.D = this.D.filter(q => q.y > -.3 && q.t < 3).slice(-2600); this.st.flush('scn', 'over', 0);
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .55, uCA: E.tier.post > 1 ? .005 : 0, uThresh: .75 });
  },
  bolt(E, a) { const r = () => this.r(), asp = E.W / E.H, P = []; const tree = (x, y, an, len, w, dep) => { const n = Math.max(5, Math.round(len / .018)), L = [{ x, y, w: w * .2 }]; let d = 0; for (let i = 1; i <= n; i++) { d = d * .8 + (r() - .5) * .55; const g = an + d + (r() - .5) * 1.1, s = len / n * (.6 + .8 * r()); x += Math.cos(g) * s; y += Math.sin(g) * s; if (y < .47) break; L.push({ x, y, w: w * (1 - .7 * i / n) }); if (dep && r() < .18) tree(x, y, an + (r() < .5 ? -1 : 1) * (.4 + .7 * r()), len * (.25 + .3 * r()), w * .5, dep - 1); } P.push(L); };
    const n = a.slam > .4 ? 3 : 1; for (let i = 0; i < n; i++) tree(asp * (.05 + .42 * r()), 1.0, -Math.PI / 2 + (r() - .5) * .5, .62, .0022 + .0014 * a.hit, 2); this.B.push({ P, t: 0, L: .35 + .3 * a.hit, k: .6 + .5 * a.hit, c: this.fC }); },
};

export default viz;

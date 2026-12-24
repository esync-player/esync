// BLACKLIGHT LANES, second version: the music plays the carpet. Every shape in the print belongs to
// one slice of the spectrum and lights up and grows taller when that slice sounds; kicks roll real
// hills through the floor, recolour it, and shake shapes loose into the air.
// BLACKLIGHT LANES: the neon carpet of every bowling alley, arcade and movie theatre, under UV.
// The pile is really there: the ray walks through the yarn, so kicks can press waves into it.
// A swirled ball chases ten pins that hop away on the beat, until a big hit lets it catch them.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { KIT3D } from "./kit3d";
const COM = `uniform vec3 uCam,uAt;uniform vec4 uBall;uniform mat3 uBR;uniform vec4 uPin[10];uniform vec4 uPq[10];uniform vec4 uWave[4];uniform float uRoll,uFov,uGlow,uTrip,uSpd,uDim;uniform vec4 uTrail[10];uniform float uE[12];uniform float uSwell,uSwP,uHue,uCount;uniform sampler2D tMap;
#define PH .26
float sg(vec2 p,vec2 a,vec2 b){p-=a;b-=a;return length(p-b*clamp(dot(p,b)/dot(b,b),0.,1.));}
vec3 ink(float k){k=mod(k,6.);return k<1.?vec3(1.,.04,.42):k<2.?vec3(.02,.95,1.):k<3.?vec3(.28,1.,.05):k<4.?vec3(1.,.42,.02):k<5.?vec3(.62,.12,1.):vec3(1.,.90,.05);}
float shape(vec2 q,float k,out float c2){float d;c2=0.;
 if(k<1.){d=abs(q.y-.10*sin(q.x*19.))-.046;d=max(d,abs(q.x)-.38);}                                   // squiggle
 else if(k<2.){float r=length(q);d=max(abs(mod(r-.09*atan(q.y,q.x)/TAU,.09)-.045)-.017,r-.30);}      // spiral
 else if(k<3.){float r=length(q);d=r-.17;vec2 e=vec2(q.x,q.y*3.2+q.x*.9);float ring=abs(length(e)-.36)-.038;if(ring<d||d>0.){if(!(d<0.&&q.y>0.)){c2=step(ring,d);d=min(d,ring);}}} // ringed planet
 else if(k<4.){float a=atan(q.x,q.y),r=length(q);float s=abs(fract(a/TAU*5.)-.5)*2.;d=r-mix(.13,.33,pow(s,1.4));}                     // star
 else if(k<5.){float t=max(abs(q.x)*.866+q.y*.5,-q.y);d=abs(t-.17)-.030;}                                     // triangle
 else if(k<6.){d=abs(abs(fract(q.x*3.1)-.5)*.42-.105-q.y)-.034;d=max(d,abs(q.x)-.36);}                        // zigzag
 else if(k<7.){d=min(min(sg(q,vec2(.10,.34),vec2(-.13,.02)),sg(q,vec2(-.13,.02),vec2(.12,.02))),sg(q,vec2(.12,.02),vec2(-.10,-.34)))-.040;} // bolt
 else{d=min(abs(length(q)-.24)-.032,length(q)-.10);c2=step(length(q),.15);}                                    // target
 return d;}
// one layer of the print. rgb: colour, w: distance, lv: how loud this shape's slice is
vec4 motif(vec2 p,float sc,float seed,float dens,float turn,out float lv){vec2 g=p/sc,id=floor(g);lv=0.;float h=hash(id+seed),h2=hash(id*1.7+seed+9.),h3=hash(id*2.3+seed+31.);if(h>dens)return vec4(0,0,0,9.);
 lv=uE[int(hash(id*3.1+seed)*11.99)];vec2 q=fract(g)-.5-(vec2(h2,h3)-.5)*.16;q=rot(h3*TAU+uTrip*(h2-.5)*3.)*q/(.80+.30*lv);float c2;float d=shape(q,floor(h2*8.),c2);
 return vec4(ink(floor(h*97.)+c2*2.+turn),d*sc);}
// how many colour changes have already swept over this spot
float turns(vec2 p){float n=uCount;for(int i=0;i<4;i++)if(uWave[i].w>0.)n-=step(uWave[i].z*1.35,length(p-uWave[i].xy));return n;}
// rgb: light, a: pile height. drawn once a frame into a map laid out in perspective
vec4 print(vec2 p){float la,lb,tn=turns(p);vec4 a=motif(p,1.55,3.,.92,tn,la),b=motif(p+vec2(.75,.4),.52,11.,.5,tn,lb);float ma=smoothstep(.014,-.006,a.w),mb=smoothstep(.008,-.005,b.w);
 bool useA=a.w<.014;float m=useA?ma:mb,l=useA?la:lb;vec3 col=useA?a.rgb:b.rgb;float amt=.30+1.75*l*l+.35*l;
 vec4 r=vec4(col*m*amt,m*(.10+.62*l));float cf=hash(floor(p*21.));if(m<.05&&cf>.978)r=vec4(ink(floor(hash(floor(p*21.)+5.)*6.)+tn)*(.35+1.6*uE[int(cf*4000.)%12]),.1);return r;}
vec2 toMap(vec2 p){float z=p.y-uCam.z+.6;return vec2((p.x-uCam.x)/(9.+2.5*max(z,0.))+.5,log(1.+max(z,0.)/2.)/log(1.+44./2.));}
vec2 fromMap(vec2 m){float z=2.*(exp(m.y*log(23.))-1.);return vec2((m.x-.5)*(9.+2.5*z)+uCam.x,z+uCam.z-.6);}
vec4 look(vec2 p){return textureLod(tMap,toMap(p),0.);}
// the floor itself: bass swell plus a hill rolling out from every kick. JS has the same formula
float hill(vec2 p){float y=uSwell*(.20*sin(p.x*.8+uSwP)+.16*sin(p.y*.9-uSwP*1.3)+.10*sin((p.x+p.y)*1.7+uSwP*2.));
 for(int i=0;i<4;i++){vec4 w=uWave[i];if(w.w<=0.)continue;float x=length(p-w.xy)-w.z;y+=.46*w.w*exp(-x*x*1.7)*cos(x*1.6);}return y;}
// how high the pile stands at p, and which way it is combed
float pile(vec2 p,out vec2 comb){float h=.36;comb=vec2(.10*sin(p.y*1.3),.12*cos(p.x*1.1));
 for(int i=0;i<4;i++){vec4 w=uWave[i];if(w.w<=0.)continue;vec2 d=p-w.xy;float l=length(d)+1e-4,x=l-w.z;comb+=d/l*exp(-x*x*3.)*w.w*1.1*smoothstep(.2,1.1,l);}
 for(int i=0;i<10;i++){vec2 d=p-uTrail[i].xy;float e=exp(-dot(d,d)*5.)*uTrail[i].z;h-=.24*e;comb-=vec2(0.,.5)*e;}
 return max(h,.06);}
vec3 room(vec3 d){ // black room: UV tubes overhead, a mirror ball's dots, neon along the walls
 vec3 c=vec3(.003,.001,.010)+vec3(.045,.004,.11)*exp(-abs(d.y-.02)*9.);
 float x=abs(d.x)/max(d.y,.02);float z=d.z/max(d.y,.02);if(d.y>.02){c+=vec3(.42,.12,1.)*3.2*smoothstep(.10,.03,abs(x-1.1))*step(fract(z*.22+uRoll*.08),.72)*smoothstep(.05,.2,d.y);
  vec2 q=vec2(d.x,d.z)/d.y*2.6+vec2(uTime*.25,uRoll*.3);vec2 f=fract(q)-.5;c+=ink(floor(hash(floor(q))*6.))*smoothstep(.12,.05,length(f))*step(.62,hash(floor(q)+3.))*.9*smoothstep(.12,.5,d.y);}
 float az=atan(d.x,d.z);for(int i=0;i<8;i++){float f=float(i),s=mod(f,2.)*2.-1.;float bx=(f-3.5)*.20;float sl=s*(.35+.65*sin(uSwP*.7+f*1.3));float e=abs(az-bx-(d.y-.02)*sl*2.2)*(1./sqrt(1.+sl*sl*4.8));float on=uE[i+2];c+=ink(f+uCount)*(exp(-e*170.)*2.6+exp(-e*22.)*.22)*on*on*smoothstep(.0,.05,d.y);} // laser fans, one per slice
 float y=d.y*9.;c+=vec3(1.,.03,.4)*(.6+1.8*uE[3])*exp(-pow((d.y-.115-.02*sin(az*9.)-.05*uE[3]*sin(az*17.+uSwP*3.))*95.,2.));c+=vec3(.0,.8,1.)*(.6+1.6*uE[7])*exp(-pow((d.y-.155-.02*sin(az*9.+1.6)-.05*uE[7]*sin(az*23.-uSwP*4.))*95.,2.));return c;}
float prof(float y){ // outline of a pin, height 1
 y=clamp(y,0.,1.);float r=.115+.055*smoothstep(0.,.14,y);r=mix(r,.172,smoothstep(.10,.30,y));r=mix(r,.062,smoothstep(.34,.70,y));r=mix(r,.086,smoothstep(.70,.86,y));return r*sqrt(clamp((1.-y)*9.5,0.,1.))*(y>.93?1.:1.);}
vec3 qr(vec3 v,vec4 q){return v+2.*cross(cross(v,q.xyz)+q.w*v,q.xyz);} // inverse rotation
float pin(vec3 p,int i,out vec3 l){l=qr(p-uPin[i].xyz,uPq[i])+vec3(0,.5,0);float r=length(l.xz);return max((r-prof(l.y))*.72,max(-l.y,l.y-1.));}
float isph(vec3 ro,vec3 rd,vec3 c,float r){vec3 o=ro-c;float b=dot(o,rd),k=dot(o,o)-r*r,h=b*b-k;return h<0.?-1.:-b-sqrt(h);}
// nearest solid (ball 1, pins 2..). returns t
float solids(vec3 ro,vec3 rd,float tm,out int id,out vec3 n,out vec3 loc){id=0;float t=tm;float b=isph(ro,rd,uBall.xyz,uBall.w);if(b>0.&&b<t){t=b;id=1;n=normalize(ro+rd*b-uBall.xyz);loc=uBR*n;}
 for(int i=0;i<10;i++){float s=isph(ro,rd,uPin[i].xyz,.56);if(s<0.&&length(ro-uPin[i].xyz)>.56||s>t)continue;float x=max(s,0.);vec3 l;float d=1.;for(int k=0;k<30;k++){d=pin(ro+rd*x,i,l);if(d<.0015||x>s+1.2)break;x+=d;}
  if(d<.004&&x<t){t=x;id=2+i;vec3 p=ro+rd*x,z;vec2 e=vec2(.0025,-.0025);n=normalize(e.xyy*pin(p+e.xyy,i,z)+e.yyx*pin(p+e.yyx,i,z)+e.yxy*pin(p+e.yxy,i,z)+e.xxx*pin(p+e.xxx,i,z));loc=l;}}
 return t;}
float occ(vec2 p){float o=1.;vec2 d=p-uBall.xz;o*=1.-.85*exp(-dot(d,d)/(uBall.w*uBall.w)*1.6)*smoothstep(1.4,.3,uBall.y);for(int i=0;i<10;i++){d=p-uPin[i].xz;o*=1.-.65*exp(-dot(d,d)*26.)*smoothstep(1.4,.4,uPin[i].y);}return o;}
vec3 spill(vec3 p){vec2 d=p.xz-uBall.xz;return ink(uCount)*exp(-dot(d,d)*.9)*(.25+1.3*uGlow);}
`;
const SCN = COM + `
vec3 fibre(vec3 ro,vec3 rd,float cheap,out float th){ // find the hill, then walk down through the yarn
 th=-1.;float top=1.25;float t=ro.y>top?(rd.y<0.?(top-ro.y)/rd.y:-1.):0.;if(t<0.)return vec3(-1.);float gy=0.,d=1.;float N=cheap>.5?14.:44.;bool ok=false;float pt=t;
 for(float i=0.;i<44.;i++){if(i>=N||t>42.)break;vec3 p=ro+rd*t;gy=hill(p.xz)*smoothstep(42.,20.,t);d=p.y-gy-PH;if(d<.004+.0012*t){ok=true;break;}if(p.y>top&&rd.y>0.)break;pt=t;t+=max(d*(cheap>.5?.9:.62),.012+.008*t);}
 if(!ok){if(rd.y>-.004)return vec3(-1.);t=(PH-ro.y)/rd.y;if(t<0.||t>60.)return vec3(-1.);if(t<20.)t=pt;gy=0.;}
 vec3 p=ro+rd*t;vec2 e=vec2(.05,0.);float fl=smoothstep(42.,20.,t);gy=hill(p.xz)*fl;vec2 gr=vec2(hill(p.xz+e.xy)-hill(p.xz-e.xy),hill(p.xz+e.yx)-hill(p.xz-e.yx))/.1*fl;
 vec2 cb;float h=pile(p.xz,cb);float yarn=50.,foot=t/uRes.y*1.4,far=smoothstep(.35,1.1,foot*yarn);vec4 m=look(p.xz);float dep=.75,hh=1.;vec2 q=p.xz;th=t;
 if(cheap<.5&&far<.99){float dn=max(-(rd.y-dot(rd.xz,gr)),.16);float st=min(PH/28./dn,.034);vec3 a=p;bool hit=false;float bg=h;
  for(int i=0;i<44;i++){float y=(a.y-gy-dot(a.xz-p.xz,gr))/PH;if(y<0.)break;vec2 f=a.xz-cb*(y*y)*.16;vec2 id=floor(f*yarn);vec2 c=(id+.5)/yarn;float tall=(h+look(c).a)*(.72+.40*hash(id));
   if(y<tall){vec2 o=vec2(hash(id+3.),hash(id+17.));float r=length(fract(f*yarn)-.5-(o-.5)*.35);if(r<.52*(1.-.45*pow(y/tall,3.))){q=c;dep=y/tall;hh=tall;hit=true;th=t+length(a-p);break;}}a+=rd*st;}
  if(!hit){dep=.08;q=a.xz;}m=mix(look(q),m,far);dep=mix(dep,.8,far);}
 float br=mix(.10,1.,dep*dep);vec3 col=vec3(.0026,.0015,.009)*(1.+.8*noise(q*40.))*(1.+2.*dep)*br;col+=m.rgb*br*(1.05+.35*uGlow)*uDim;
 col+=vec3(.03,.005,.08)*pow(1.-clamp(-rd.y+dot(rd.xz,gr),0.,1.),4.)*dep;
 float w=0.;for(int i=0;i<4;i++){float x=length(q-uWave[i].xy)-uWave[i].z*1.35;w+=min(uWave[i].w,1.)*exp(-x*x*14.);}col+=(m.rgb*.9+vec3(.10,.03,.22))*w*dep; // a glowing front where the colours change
 col*=mix(1.,occ(q),smoothstep(.0,1.,1.));col+=spill(vec3(q.x,0.,q.y))*br*(m.rgb*.5+.03);
 return mix(col,vec3(.010,.002,.030),1.-exp(-max(t-12.,0.)*.05));}
vec3 ballSkin(vec3 l,vec3 n,out float ho){ // marbled resin with three finger holes
 vec3 q=l*1.7;for(int i=0;i<4;i++){q+=.55*sin(q.yzx*1.9+vec3(0.,1.7,3.1)+float(i));}float a=.5+.5*sin(q.x*2.+q.y),b=.5+.5*sin(q.z*2.6-q.y*1.4);
 vec3 c=mix(vec3(.05,.02,.30),vec3(1.,.02,.50),smoothstep(.35,.8,a));c=mix(c,vec3(.0,.85,1.),smoothstep(.62,.95,b));c+=vec3(1.,.8,.3)*pow(a*b,8.);
 ho=min(min(length(l-normalize(vec3(.16,.95,.22))),length(l-normalize(vec3(-.16,.95,.22)))),length(l-normalize(vec3(0.,.95,-.20))))-.085;c*=smoothstep(-.005,.012,ho);return c;}
vec3 pinSkin(vec3 l,vec3 n){vec3 c=vec3(.62,.70,1.)*1.0;float y=l.y;float s=smoothstep(.006,.0,abs(y-.705)-.014)+smoothstep(.006,.0,abs(y-.755)-.014);c=mix(c,vec3(1.,.02,.28)*1.3,s);return c;} // white glows under UV
vec3 shadeS(int id,vec3 p,vec3 n,vec3 l,vec3 rd,vec3 refl){float f=.05+.95*pow(1.-max(dot(n,-rd),0.),5.);float ho=1.;vec3 c;float dn=.5+.5*n.y;
 if(id==1){c=ballSkin(l,n,ho);c*=.22+.60*dn+.25*pow(max(dot(n,normalize(vec3(-.4,.7,-.6))),0.),2.);c+=ballSkin(l*1.0,n,ho)*uGlow*1.1;return c+refl*(f+.10)*smoothstep(-.005,.01,ho);}
 c=pinSkin(l,n)*(.40+.62*dn+.0);c+=vec3(1.,.1,.5)*.16*max(n.x,0.)+vec3(.0,.6,1.)*.18*max(-n.x,0.);return c*(1.+uGlow*.5)+refl*(f*.8+.04);}
uniform vec4 uFl[14];uniform vec4 uFr[14];uniform vec4 uFk[14];
vec3 trace(vec2 s){vec3 w=normalize(uAt-uCam),u=normalize(cross(w,vec3(.06*sin(uTrip*.8),1,0))),v=cross(u,w);vec3 rd=normalize(s.x*u+s.y*v+uFov*w);
 float tc;vec3 c=fibre(uCam,rd,0.,tc);float tm=tc>0.?tc:60.;if(c.x<0.)c=room(rd);
 int id;vec3 n,l;float t=solids(uCam,rd,tm,id,n,l);
 if(id>0){vec3 p=uCam+rd*t,r=reflect(rd,n);float z;vec3 rc=fibre(p+n*.01,r,1.,z);if(rc.x<0.)rc=room(r);int i2;vec3 n2,l2;
  if(id==1){float t2=solids(p+n*.01,r,z>0.?z:40.,i2,n2,l2);if(i2>1)rc=pinSkin(l2,n2)*(.45+.55*n2.y);}else{float b=isph(p,r,uBall.xyz,uBall.w);if(b>0.)rc=vec3(.35,.03,.35);}
  c=shadeS(id,p,n,l,rd,rc);tm=t;}
 for(int i=0;i<14;i++){vec4 F=uFl[i];if(F.w<=.01)continue;vec3 o=F.xyz-uCam;float al=dot(o,rd);if(al<.1||length(o-rd*al)>F.w*1.2)continue;vec3 X=uFr[i].xyz,Y=normalize(cross(vec3(.3,.9,-.2),X)),Z=cross(X,Y);float dn=dot(rd,Z);if(abs(dn)<.02)continue;float ft=dot(o,Z)/dn;if(ft<.1||ft>tm)continue;
  vec3 h=uCam+rd*ft-F.xyz;vec2 q=vec2(dot(h,X),dot(h,Y))/F.w;float c2;float d=shape(q,uFk[i].x,c2);vec3 k=ink(uFk[i].y+c2*2.);float fd=uFk[i].z*smoothstep(1.1,2.3,ft);c=mix(c,k*1.7*(.6+.4*abs(dn)),smoothstep(.012,-.012,d)*fd);c+=k*exp(-max(d,0.)*15.)*.32*fd*smoothstep(.6,.35,length(q));} // shapes shaken loose from the carpet
 return c;}
void main(){vec2 s=(2.*gl_FragCoord.xy-uRes)/uRes.y;O=vec4(trace(s),1.);}`;
const MAP = COM + `void main(){vec2 p=fromMap(gl_FragCoord.xy/uRes);float f=smoothstep(.10,.32,uSpd);vec4 a=vec4(0);if(uSpd<.06)a=print(p);else{for(int i=0;i<7;i++)a+=print(p+vec2(0.,(float(i)-3.)/7.*uSpd*mix(1.,2.8,f)));a/=7.;}O=a;}`; // carpet print, smeared while it rushes by
const FIN = `uniform sampler2D tScn,tBl;uniform float uCA;
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5;vec2 k=d*dot(d,d)*uCA;vec3 c=vec3(texture(tScn,uv-k).r,texture(tScn,uv).g,texture(tScn,uv+k).b);c+=texture(tBl,uv).rgb*.75;
 c*=1.-.8*dot(d,d);c=1.-exp(-c*1.5);c=mix(vec3(dot(c,vec3(.3,.59,.11))),c,1.2);O=vec4(pow(clamp(c,0.,1.),vec3(1./2.2)),1);}`;
const mobW = E => E.tier.name === 'mobile' ? 768 : 1536;
const qm = (a, b) => [a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1], a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0], a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3], a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2]];
const nq = q => { const l = Math.hypot(...q); return q.map(v => v / l); };
const viz: OriginalViz = {
  title: 'Blacklight Lanes', keeps: [],
  setup(E) {
    const ss = E.tier.name === 'mobile' ? .7 : 1.25; E.buffer('scn', E.W * ss, E.H * ss); E.buffer('map', mobW(E), mobW(E)); E.program('map', MAP); E.program('scn', SCN); E.program('fin', FIN); KIT3D.bloomInit(E);
    let s = 5; this.r = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.ball = { x: 0, z: 0, vz: 2.4, q: [0, 0, 0, 1], y: .5, vy: 0, side: 0 }; this.waves = []; this.trail = []; this.since = 0; this.n = 0; this.mode = 'run'; this.mt = 0; this.cam = [0, 1.2, -3]; this.fov = 1.9; this.e = new Array(12).fill(0); this.pk = new Array(12).fill(.2); this.swell = 0; this.swp = 0; this.count = 0; this.fl = []; this.punch = 0; this.trip = 0; this.glow = 0; this.kindN = 0; this.at = [0, .4, 4]; this.phase = 0; this.rack(5.2);
  },
  rack(d) { // ten pins in their triangle, dropped in from above
    this.pins = []; let i = 0; for (let r = 0; r < 4; r++) for (let c = 0; c <= r; c++) { this.pins.push({ x: (c - r / 2) * .72, z: this.ball.z + d + r * .54, ox: (c - r / 2) * .72, oz: r * .54, y: .5 + 3 + r * .3 + c * .12, vx: 0, vy: 0, vz: 0, q: [0, 0, 0, 1], w: [0, 0, 0], up: true, wob: 0, wv: 0, i: i++ }); }
    this.rz = this.ball.z + d;
  },
  hill(x, z) { let y = this.swell * (.20 * Math.sin(x * .8 + this.swp) + .16 * Math.sin(z * .9 - this.swp * 1.3) + .10 * Math.sin((x + z) * 1.7 + this.swp * 2)); for (const w of this.waves) { const d = Math.hypot(x - w[0], z - w[1]) - w[2]; y += .46 * w[3] * Math.exp(-d * d * 1.7) * Math.cos(d * 1.6); } return y; },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // keep a stall from flinging the motion
    const r = this.r, B = this.ball, live = 1 - a.sil, hit = a.hit > .12, slam = a.slam > .5; this.since += dt; this.mt += dt; const beat = hit || (this.since > .9 && live > .5 && a.mid > .15);
    for (let i = 0; i < 12; i++) { let v = 0; for (let j = 0; j < 5; j++) v += a.spec[2 + i * 5 + j] / 5; this.pk[i] = Math.max(v, this.pk[i] * (1 - .12 * dt), .08); v = Math.max(0, v / this.pk[i] - .5) / .5 * live; this.e[i] += (v - this.e[i]) * (1 - Math.exp(-dt * (v > this.e[i] ? 15 : 4.5))); }
    this.swell += ((.25 + 1.1 * a.sub) * live - this.swell) * (1 - Math.exp(-dt * 5)); this.swp += dt * (.7 + 2.2 * a.mid) * (.25 + .75 * live); this.trip += dt * (.15 + .9 * a.mid) * live; this.glow += ((a.kick * .9 + .2 * a.sub) * live - this.glow) * (1 - Math.exp(-dt * 14)); this.punch *= Math.exp(-dt * 4.5);
    if (beat) {
      this.count++; this.punch = 1; const m = slam ? 9 : 3 + Math.round(2 * a.hit); for (let i = 0; i < m; i++) { const an = r() * 6.28, d = .7 + 2.4 * r(), up = 3.4 + 2.6 * r() + 1.5 * a.slam; this.fl.push({ x: B.x + Math.cos(an) * d * 1.3, z: B.z + .8 + Math.sin(an) * d, y: .1, vx: Math.cos(an) * (.6 + 1.2 * r()), vy: up, vz: B.vz * .8 + 1.2 * r(), s: 0, S: .55 + .55 * r(), k: this.kindN++ % 8, c: Math.floor(r() * 6), a: r() * 6, b: r() * 6, w: (r() - .5) * 9, u: (r() - .5) * 6, t: 0 }); } this.fl = this.fl.slice(-14);
      this.since = 0; this.n++; const p = Math.max(.35, a.hit);
      this.waves.push([B.x, B.z, .1, .45 + .45 * p + .55 * a.slam]); if (this.waves.length > 4) this.waves.shift(); B.side = (this.n % 2 ? 1 : -1) * (.45 + .5 * r());
      if (this.mode === 'run') { if ((slam && this.mt > 1.2) || this.n > 7) { this.mode = 'lunge'; this.mt = 0; this.n = 0; } else for (const q of this.pins) if (q.up) { q.vy = 2.1 + 1.0 * p + .5 * r(); q.wv += (r() - .5) * 9; } }
      else if (slam && this.mode === 'after') this.waves.forEach(w => w[3] += .3);
    }
    // the pins keep their distance, the ball weaves after them
    const cruise = (1.5 + 2.4 * a.mid + 1.2 * a.kick) * live + .10; let vz = cruise;
    if (this.mode === 'lunge') { vz = cruise + 10; B.side *= .8; if (this.mt > .75) { this.mode = 'after'; this.mt = 0; } }
    if (this.mode === 'after') { vz = 3.0 * live + .1; if (this.mt > 1.7) { this.mode = 'run'; this.mt = 0; this.n = 0; this.rack(5.6); } }
    B.vz += (vz - B.vz) * (1 - Math.exp(-dt * (this.mode === 'lunge' ? 9 : 3.5))); const ox = B.x; B.x += (B.side * live - B.x) * (1 - Math.exp(-dt * 1.6)); B.z += B.vz * dt;
    B.vy -= 14 * dt; B.y += B.vy * dt; const gb = this.hill(B.x, B.z) + .5; if (B.y < gb) { B.y = gb; B.vy = 0; } if (hit && this.mode === 'run') B.vy += 1.9 * a.hit;
    const dx = B.x - ox, dz = B.vz * dt, an = Math.hypot(dx, dz) / .5; if (an > 1e-5) { const l = Math.hypot(dx, dz), s = Math.sin(an / 2); B.q = nq(qm([dz / l * s, 0, -dx / l * s, Math.cos(an / 2)], B.q)); }
    if (this.mode === 'run') this.rz += Math.max(0, (B.z + 4.2 + .8 * Math.sin(t * .9) - this.rz)) * (1 - Math.exp(-dt * 5));
    for (const p of this.pins) {
      if (p.up) {
        p.vy -= 13 * dt; p.y += p.vy * dt; const gp = this.hill(p.x, p.z) + .5; if (p.y < gp) { p.y = gp; p.vy = p.vy < -3 ? -p.vy * .25 : 0; if (this.mode === 'run') p.wv += .4 * (r() - .5); }
        p.z += (this.rz + p.oz - p.z) * (p.y > gp + .02 ? 1 - Math.exp(-dt * 9) : 0) * (this.mode === 'run' ? 1 : 0); p.x += (p.ox - p.x) * .1;
        p.wv += (-90 * p.wob - 5 * p.wv + Math.sin(t * 2 + p.i) * 3 * a.sil) * dt; p.wob += p.wv * dt; const h = p.wob * .5; p.q = [Math.sin(p.i * 2.4) * Math.sin(h), 0, Math.cos(p.i * 2.4) * Math.sin(h), Math.cos(h)];
        const ex = p.x - B.x, ez = p.z - B.z, L = Math.hypot(ex, ez); if (L < .72 && p.y < gp + .9) { p.up = false; const k = 3 + 5 * r(), nx = ex / L, nz = ez / L; p.vx = nx * k + (r() - .5) * 3; p.vz = B.vz * .55 + nz * k * .6; p.vy = 3.2 + 4.2 * r(); p.w = [(r() - .2) * 15, (r() - .5) * 8, (r() - .5) * 18]; this.boom = .6; for (const o of this.pins) if (o.up && o !== p && Math.hypot(o.x - p.x, o.z - p.z) < .85 && r() < .75) { o.up = false; o.vx = (o.x - B.x) * 5 + (r() - .5) * 3; o.vz = B.vz * .45 + 3 * r(); o.vy = 2.5 + 4 * r(); o.w = [(r() - .2) * 15, (r() - .5) * 8, (r() - .5) * 18]; } }
      } else {
        p.vy -= 11 * dt; p.x += p.vx * dt; p.y += p.vy * dt; p.z += p.vz * dt; const gf = this.hill(p.x, p.z) + .22; if (p.y < gf) { p.y = gf; p.vy *= -.35; p.vx *= .75; p.vz *= .75; p.w = p.w.map(v => v * .7); }
        const l = Math.hypot(...p.w); if (l > .01) { const s = Math.sin(l * dt / 2) / l; p.q = nq(qm([p.w[0] * s, p.w[1] * s, p.w[2] * s, Math.cos(l * dt / 2)], p.q)); }
      }
    }
    for (const f of this.fl) { f.t += dt; f.vy -= 7.5 * dt; f.x += f.vx * dt; f.y += f.vy * dt; f.z += f.vz * dt; f.a += f.w * dt; f.b += f.u * dt; f.s = f.S * Math.min(1, f.t * 6); } this.fl = this.fl.filter(f => f.y > this.hill(f.x, f.z) - .3 && f.z > this.cam[2]);
    for (const w of this.waves) { w[2] += dt * 5.2; w[3] *= Math.exp(-dt * 1.7); }
    if (!this.trail.length || Math.hypot(B.x - this.trail[0][0], B.z - this.trail[0][1]) > .42) { this.trail.unshift([B.x, B.z, 1]); if (this.trail.length > 10) this.trail.pop(); } for (const k of this.trail) k[2] *= Math.exp(-dt * .9);
    this.boom = (this.boom || 0) * Math.exp(-dt * 3); this.phase += dt * (.25 + .5 * a.mid * live);
    const lg = this.mode === 'lunge' ? 1 : 0, sw = Math.sin(this.phase * .8), af = this.mode === 'after' ? 1 : 0;
    const ce = [B.x * .45 + 1.25 * sw, .98 + .40 * (1 + Math.sin(this.phase * .53)) + .35 * af + .55 * Math.max(0, this.hill(this.cam[0], this.cam[2])), B.z - 2.75 - .5 * lg], k = 1 - Math.exp(-dt * (lg ? 5 : 3.2)); this.cam[0] += (ce[0] - this.cam[0]) * k; this.cam[1] += (ce[1] - this.cam[1]) * k; this.cam[2] += (ce[2] - this.cam[2]) * (1 - Math.exp(-dt * 7)) + B.vz * dt * .75; if (this.cam[2] > B.z - 1.7) this.cam[2] = B.z - 1.7;
    const ta = [B.x * .5, .38, B.z + 2.3]; for (let i = 0; i < 3; i++) this.at[i] += (ta[i] - this.at[i]) * (i === 2 ? 1 - Math.exp(-dt * 9) : k); this.fov += ((lg ? 1.35 : 1.75) - .22 * this.punch - this.fov) * (1 - Math.exp(-dt * 5));
    const [x, y, z, w] = B.q, m = [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w), 2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w), 2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)];
    const fr = [], fk = [], fl = []; for (const f of this.fl) { fl.push([f.x, f.y, f.z, f.s]); fr.push([Math.cos(f.a) * Math.cos(f.b), Math.sin(f.a), Math.cos(f.a) * Math.sin(f.b), 0]); fk.push([f.k, f.c, Math.min(1, f.t * 8), 0]); }
    // keep numbers small however long the song is
    const Z = Math.floor(B.z / 40.3) * 0, sh = this.boom * .05, pad = (l, n) => { const o = l.flat(); while (o.length < n * 4) o.push(0); return o; };
    const gl = E.gl, P = E.progs.scn; gl.useProgram(P.p); gl.uniformMatrix3fv(P.loc.uBR.l, false, m);
    const U = { uCam: [this.cam[0] + sh * Math.sin(t * 77), this.cam[1] + sh * Math.cos(t * 91), this.cam[2] - Z], uAt: this.at, uBall: [B.x, B.y, B.z, .5], uPin: pad(this.pins.map(p => [p.x, p.y, p.z, 0]), 10), uPq: pad(this.pins.map(p => p.q), 10), uWave: pad(this.waves, 4), uTrail: pad(this.trail.map(k => [...k, 0]), 10), uRoll: B.z, uSpd: B.vz * dt, uFov: this.fov, uGlow: this.glow, uTrip: this.trip, uE: this.e, uSwell: this.swell, uSwP: this.swp, uCount: this.count, uFl: pad(fl, 14), uFr: pad(fr, 14), uFk: pad(fk, 14), uDim: 1 - .15 * Math.min(1, Math.max(0, B.vz * dt - .12) * 5) }; U.uCam[1] = Math.max(U.uCam[1], this.hill(U.uCam[0], U.uCam[2]) + .62);
    E.pass('map', 'map', {}, U); E.pass('scn', 'scn', { tMap: 'map' }, U);
    KIT3D.bloom(E, 'scn', .55, 1.4); E.pass('fin', null, { tScn: 'scn', tBl: 'bl' }, { uCA: .012 + .05 * this.boom + .03 * this.punch });
  },
};

export default viz;

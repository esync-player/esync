// SUPERCELL: a rotating thunderstorm over a flooded plain that mirrors it.
// Engine: volumetric cloud raymarch (Beer-Lambert, low sun, interior flash lights) with
// temporal accumulation, CPU-grown lightning trees drawn as geometry, planar reflection.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
const NOISE_T = `void main(){vec2 p=floor(gl_FragCoord.xy);
 // r = noise slice z, g = slice z+1 (the 37,17 offset trick), tiled 256
 O=vec4(hash(p),hash(mod(p+vec2(37.,17.),256.)),0,1);}`;
const VOL = `uniform sampler2D tNz,tOld;uniform vec3 uCam;uniform vec2 uLook;uniform float uSpin,uOpen,uFrame,uPal;uniform vec4 uT0,uT1,uT2;uniform vec2 uW,uSurge;
uniform vec4 uL0,uL1,uL2;uniform vec3 uC0,uC1,uC2;
float n3(vec3 x){vec3 i=floor(x),f=fract(x);f=f*f*(3.-2.*f);vec2 uv=i.xy+vec2(37.,17.)*i.z+f.xy;vec2 rg=textureLod(tNz,(uv+.5)/256.,0.).rg;return mix(rg.x,rg.y,f.z);}
float raw;                                                   // signed estimate of the distance to cloud, drives the step size
// one tornado. a: foot x,z, width, reach; w: whip strength, whip age; the top stays under the wall cloud
float funnel(vec3 p,vec4 a,vec2 w){
 float h=p.y,k=clamp(h/2.35,0.,1.);if(h>2.6||a.w<.02)return -9.;
 vec2 c=a.xy*pow(1.-k,.8);
 c+=vec2(sin(h*2.7-uTime*2.3+a.x),cos(h*2.2-uTime*1.9))*.13*(1.-k)*(1.+uMid);
 float wh=h-(2.4-w.y*3.4);c.x+=w.x*.55*sin(h*4.5+w.y*7.)*exp(-wh*wh*1.6)*(1.-k*.6);          // each hit cracks down it like a whip
 float R=a.z*(.42+1.0*k*k)+.50*pow(k,5.);
 vec2 q=p.xz-c;float r=length(q);if(r>R+.8)return -(r-R);
 float an=atan(q.y,q.x);
 float skin=n3(vec3(cos(an+uSpin*4.-h*3.)*2.2,h*2.6+uSpin*1.2,sin(an+uSpin*4.-h*3.)*2.2)+a.x*7.)-.5;
 float d=(R-r)*3.6+skin*min(.85,a.z*2.6);
 return min(d,(h-(1.-a.w)*2.2)*5.);}
float dens(vec3 p,bool fine){
 float r=length(p.xz),h=p.y-1.30;
 float R=mix(.85,2.35,smoothstep(.75,1.8,h));R+=.32*sin(h*3.6)*smoothstep(1.2,1.8,h);R+=smoothstep(2.7,4.4,h)*5.8;
 R+=uSurge.x*exp(-pow((h-uSurge.y)*1.7,2.));                                                     // a hit punches a bulge up the updraft
 float sh=1.35/(.55+r*.42),ph=uSpin/9.,f0=fract(ph),f1=fract(ph+.5),wt=abs(f0*2.-1.);        // two shear phases cross-faded, so it never winds up
 vec3 qa=p,qb=p;qa.xz=rot((f0-.5)*9.*sh+uSpin*.10+h*.75)*p.xz;qb.xz=rot((f1-.5)*9.*sh+uSpin*.10+h*.75)*p.xz;
 float str=mix(n3(vec3(qa.x*1.1,h*5.6+r*.9,qa.z*1.1)),n3(vec3(qb.x*1.1,h*5.6+r*.9,qb.z*1.1)+31.),wt);
 vec3 q=wt<.5?qa:qb+31.;
 float d=(R-r)*.85+(str-.5)*2.3;
 d=min(d,(h-.88-.16*sin(atan(p.z,p.x)*3.+uSpin*1.2)*smoothstep(1.6,.5,r)-.25*smoothstep(.9,2.6,r))*3.);d=min(d,(5.4-h)*1.4);
 // mammatus: pouches hanging from the anvil
 if(h>2.6&&r>1.8){vec2 g=p.xz*1.55+vec2(uSpin*.12,0);vec2 c=fract(g)-.5+(vec2(hash(floor(g)),hash(floor(g)+5.))-.5)*.35;d+=.42*exp(-dot(c,c)*9.)*smoothstep(4.2,3.1,h)*smoothstep(1.8,3.,r);}
 float deck=n3(vec3(p.xz*.32+vec2(uTime*.12,0.),3.))*1.6-.35-abs(h-3.9)*1.5-uOpen*1.2;d=max(d,deck);
 d=max(d,max(funnel(p,uT0,uW),max(funnel(p,uT1,uW.yx*0.),funnel(p,uT2,uW.yx*0.))));
 // torn water and wreckage round the foot
 vec2 ft=p.xz-uT0.xy;float db=(.42+.5*uT0.z)*smoothstep(.55,1.,uT0.w)-length(vec3(ft.x,p.y*1.7,ft.y));if(db>-.5)db+=(n3(vec3(rot(uSpin*3.)*ft*4.5,p.y*5.-uTime*3.))-.5)*.9;d=max(d,db*1.5);
 raw=d;
 if(d<-.5)return 0.;
 d+=(n3(q*2.7+vec3(0,-uTime*.2,0))-.5)*.6*smoothstep(-.4,.6,h-.2);
 if(fine)d+=(n3(q*6.3-vec3(0,uTime*.5,0))-.5)*.62+(n3(q*14.)-.5)*.34;
 return clamp(d*1.35,0.,1.);}
void main(){
 vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;
 vec3 rd=normalize(vec3(p,1.25));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 ro=uCam;
 if(rd.y<-.015){O=vec4(0,0,0,1);return;}
 vec3 sun=normalize(vec3(-.85,.10,.30));
 // clear slot along the horizon: gold to rose to teal
 float az=dot(normalize(rd.xz),normalize(sun.xz));
 // three evenings the storm moves through on the big hits: gold and rose, green hail light, violet and ember
 float y1=smoothstep(.0,.17,rd.y),y2=smoothstep(.12,.48,rd.y);
 vec3 s0=mix(mix(vec3(1.35,.42,.04),vec3(.72,.05,.16),y1),vec3(.03,.10,.24),y2);
 vec3 s1=mix(mix(vec3(1.20,.72,.10),vec3(.05,.42,.30),y1),vec3(.01,.10,.16),y2);
 vec3 s2=mix(mix(vec3(1.40,.24,.06),vec3(.38,.05,.55),y1),vec3(.03,.02,.20),y2);
 vec3 sky=uPal<1.?mix(s0,s1,uPal):uPal<2.?mix(s1,s2,uPal-1.):mix(s2,s0,uPal-2.);
 sky*=(.40+.80*pow(.5+.5*az,1.5))*mix(.72,.85,uOpen);
 float bands=n3(vec3(rd.x/(rd.y+.09)*.8+uTime*.04,1./(rd.y+.09)*.9,7.));sky*=.72+.56*bands;
 float jit=fract(hash(gl_FragCoord.xy)+uFrame*.618);
 float T=1.;vec3 C=vec3(0);float n=uTier>.5?44.:92.;
 float t=2.0,t1=13.;if(rd.y>.001)t1=min(t1,6.8/rd.y);t+=jit*.12;
 vec3 key=uPal<1.?mix(vec3(1.25,.34,.05),vec3(.95,.62,.12),uPal):uPal<2.?mix(vec3(.95,.62,.12),vec3(1.25,.20,.16),uPal-1.):mix(vec3(1.25,.20,.16),vec3(1.25,.34,.05),uPal-2.);
 for(float i=0.;i<92.;i++){if(i>=n||T<.02||t>t1)break;vec3 q=ro+rd*t;
  float d=dens(q,true),g0=raw;float dt=clamp(-g0*.42,.055+.009*t,.55);
  if(d>.004){
   dt=.065+.010*t;
   float sh=dens(q+sun*.40,false)+.6*dens(q+vec3(0,.35,0),false);float lit=exp(-sh*2.3);
   float up=smoothstep(1.2,5.4,q.y),low=smoothstep(2.5,1.8,q.y);
   vec3 c=key*lit*(.60+.40*az)*mix(1.35,.55,up)*(1.-.86*low);
   c+=mix(vec3(.004,.085,.070),vec3(.026,.012,.10),up)*(.25+.75*(1.-d))*(.8+.8*uMid);
   c+=low*(vec3(.012,.018,.030)+key*.30*pow(1.-d,3.));                                      // the funnel is a dark shape with a burning rim
   vec3 a;float g;
   a=q-uL0.xyz;g=uL0.w/(.08+dot(a,a)*1.7);c+=uC0*g*(.25+.75*(1.-d));
   a=q-uL1.xyz;g=uL1.w/(.08+dot(a,a)*1.7);c+=uC1*g*(.25+.75*(1.-d));
   a=q-uL2.xyz;g=uL2.w/(.08+dot(a,a)*1.7);c+=uC2*g*(.25+.75*(1.-d));
   float al=1.-exp(-d*dt*8.5);C+=T*al*c;T*=1.-al;}
  t+=dt;}
 vec3 col=C+sky*T;
 // rain curtains hanging from the base
 float rx=atan(rd.x,rd.z);float rain=smoothstep(.36,.0,rd.y)*smoothstep(.15,.6,n3(vec3(rx*5.+uTime*.25,1.,4.)))*(.35+.65*n3(vec3(rx*90.,rd.y*7.+uTime*9.,2.)));
 rain*=smoothstep(.20,.45,abs(rx-uLook.x+.0))*(.25+.75*uMid)*(1.-uOpen);
 col=mix(col,vec3(.16,.13,.24)+uC0*uL0.w*.25,rain*.6);
 vec2 uv=gl_FragCoord.xy/uRes;vec4 o=texture(tOld,uv);
 O=vec4(mix(o.rgb,col,.6),T);}`;
const COMP = `uniform sampler2D tVol,tBolt;uniform float uHorY,uFlash,uOpen,uRush,uYaw,uSpin,uGust;uniform vec3 uTint,uFoot;
float box(vec2 p,vec2 b){vec2 d=abs(p)-b;return max(d.x,d.y);}
// the far shore: trees, a farm with its lights on, a wind pump, a run of power poles. x in screen heights
float shore(vec2 p,out float lamp){lamp=0.;
 float gu=uGust*sin(p.x*40.+uTime*9.)*.0016;
 float d=p.y-(.003+(.004+.013*noise(vec2(p.x*150.+gu*900.*p.y*60.,1.))+.010*noise(vec2(p.x*48.,8.)))*smoothstep(.38,.6,noise(vec2(p.x*5.,4.))));
 vec2 q=p-vec2(.40,0.);d=min(d,box(q-vec2(0,.011),vec2(.020,.011)));d=min(d,max(abs(q.x)*.62+q.y-.037,.020-q.y));             // barn
 d=min(d,box(q-vec2(.033,.019),vec2(.0055,.019)));d=min(d,length(q-vec2(.033,.038))-.0055);                                      // silo
 lamp+=step(box(q-vec2(-.008,.011),vec2(.0022,.0028)),0.)+step(box(q-vec2(.006,.011),vec2(.0022,.0028)),0.);
 q=p-vec2(1.42,0.);d=min(d,box(q-vec2(0,.026),vec2(.0011+.004*max(0.,.05-q.y)/.05,.026)));vec2 w=q-vec2(0,.054);float wa=atan(w.y,w.x)-uSpin*2.2,wr=length(w); // wind pump
 d=min(d,max(wr-.0135,abs(sin(wa*4.))*wr-.0024));
 q=vec2(mod(p.x+.02,.21)-.105,p.y);d=min(d,box(q-vec2(0,.021),vec2(.0009,.021)));d=min(d,box(q-vec2(0,.037),vec2(.0075,.0008)));                   // poles, sagging wires
 float sg=.0385-.010*(1.-pow(abs(q.x)/.105,2.));float sag=.0365-.0095*(1.-pow((abs(q.x)-.105)/.105,2.));d=min(d,abs(p.y-sag-gu)-.00045);
 return d;}
void main(){vec2 uv=gl_FragCoord.xy/uRes;float asp=uRes.x/uRes.y;
 vec3 c;
 if(uv.y>uHorY){c=texture(tVol,uv).rgb+texture(tBolt,uv).rgb;}
 else{
  float dpt=uHorY-uv.y,z=.13/(dpt+.004);
  vec2 g=vec2((uv.x-.5)*asp*z*3.,z*2.6);
  float am=(.35+1.*uKick+.35*uHigh)*(1.-.75*uOpen);
  float w1=noise(g*vec2(1.7,3.)+vec2(0,uTime*1.4+uRush))-.5,w2=noise(g*vec2(6.,9.)-vec2(uTime*.8,-uTime*2.2-uRush*2.))-.5,w3=noise(g*vec2(21.,26.)+uTime*3.)-.5;
  float w=(w1+.6*w2+.35*w3)*am;
  vec2 r=vec2(uv.x+w*.030*(.3+dpt*3.),uHorY+dpt*1.32+w*.11*(.12+dpt*3.2));
  r.y=max(r.y,uHorY+.004);if(r.y>.99)r.y=1.98-r.y;
  vec3 a=vec3(0);for(int i=0;i<4;i++){vec2 q=r+vec2(0,float(i)*.012*dpt*4.);a+=texture(tVol,q).rgb+texture(tBolt,q).rgb;}
  float fr=mix(.80,.42,smoothstep(0.,.32,dpt));
  c=a*.25*fr*vec3(.82,.92,1.08)+uTint*uFlash*max(w2+.5*w3,0.)*.35;
  c+=vec3(1.1,.4,.1)*smoothstep(.36,.6,w2+w1*.4)*.35*(1.-dpt*2.5);
 }
 vec2 sp=vec2(uv.x*asp-uYaw,uv.y-uHorY);float lamp,px=1./uRes.y;
 // spray thrown up where the funnel meets the water
 vec2 fd=vec2(uv.x*asp-uFoot.x,uv.y-uHorY+.012);float fr2=length(fd*vec2(1.,4.5))/(.05+.10*uFoot.z);
 if(uFoot.y>.55){float sprayN=noise(vec2(atan(fd.y*4.5,fd.x)*3.-uSpin*5.,fr2*4.-uTime*7.));c+=(vec3(.30,.36,.42)+uTint*uFlash*.6)*smoothstep(1.5,.2,fr2)*sprayN*sprayN*(uFoot.y-.55)*2.4;}
 float sd=shore(vec2(sp.x,abs(sp.y)),lamp);float sil=smoothstep(px*.7,-px*.7,sd);
 if(sp.y<0.){sil*=smoothstep(-.09,.0,sp.y)*.75;}
 c=mix(c,c*.05,sil);c+=vec3(2.2,1.1,.25)*lamp*(sp.y>0.?1.:.35)*(1.-.8*step(.8,fract(uTime*5.3))*uKick);
 // rain blown past the lens
 float ln=0.;for(int i=0;i<3;i++){float k=float(i),sc=1.+k*.8;vec2 q=vec2(uv.x*asp+uv.y*(.10+.42*uGust),uv.y)*sc;float id=floor(q.x*170.);float v=fract(q.y*1.1+uTime*(2.6+k*.5)+hash1(id+k*17.)*9.);ln+=smoothstep(.93,1.,v)*step(.80,hash1(id*1.7+k*31.))*smoothstep(.5,.0,abs(fract(q.x*170.)-.5))/sc;}
 c+=(vec3(.10,.13,.17)+uTint*uFlash*.55+c*.30)*ln*(.08+.45*uMid+.35*uSub)*(1.-uOpen);
 O=vec4(c,1);}`;
const viz: OriginalViz = {
  title: 'Supercell', fixedRate: 30, blurb: 'The tornado dances to the music: bass swells it, hits whip it across the plain, big hits split it',
  setup(E) {
    const gl = E.gl; E.buffer('nz', 256, 256, false); E.program('nzp', NOISE_T); E.pass0 = 0;
    E.U = {}; E.pass('nzp', 'nz'); gl.bindTexture(gl.TEXTURE_2D, E.bufs.nz.read.t); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
    E.buffer('vol', E.W * .62 * E.tier.scale, E.H * .62 * E.tier.scale); E.buffer('bolt', E.W, E.H); E.buffer('fin', E.W, E.H);
    E.program('vol', VOL); E.program('clear', 'void main(){O=vec4(0);}'); E.program('comp', COMP); E.program('post', POST_FS);
    this.st = new Strokes(E, 14000); this.sd = 77; this.spin = 0; this.open = 0; this.T = { x: -.6, z: -.6, vx: 0, vz: 0, tx: -.6, tz: -.6, w: .12, reach: .25, side: 1 }; this.sat = 0; this.satA = 0; this.whip = 0; this.whipT = 9; this.surge = 0; this.surgeY = 9; this.palT = 0; this.palV = 0; this.yaw = 0; this.dolly = 0; this.shake = 0; this.gust = 0; this.junk = []; this.rush = 0; this.B = []; this.L = [0, 1, 2].map(() => ({ p: [0, 2, 0], i: 0, c: [1, 1, 1] })); this.li = 0; this.fr = 0;
    this.pal = [[.55, .35, 1.6], [.25, .9, 1.7], [1.6, .35, 1.1], [.45, 1.5, 1.0], [1.7, .9, .35]];
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  /** Lightning tree in screen space: a jagged leader with forks that fork. */
  tree(x, y, ang, len, w, depth, out, birth = 0) {
    const r = () => this.r(), n = Math.max(5, Math.round(len / .017)); let pts = [{ x, y, w, b: birth }], a = ang, drift = 0;
    for (let i = 1; i <= n; i++) { drift = drift * .8 + (r() - .5) * .55; a = ang + drift + (r() - .5) * 1.15; const s = len / n * (.6 + .8 * r()); x += Math.cos(a) * s; y += Math.sin(a) * s; const f = 1 - i / n * .75; pts.push({ x, y, w: w * f, b: birth + i / n * .5 });
      if (depth > 0 && r() < (depth > 1 ? .20 : .11)) this.tree(x, y, ang + (r() < .5 ? -1 : 1) * (.35 + r() * .75), len * (.22 + .33 * r()), w * .5 * f, depth - 1, out, birth + i / n * .5); }
    out.push(pts);
  },
  strike(E, a, power) {
    const r = () => this.r(), asp = E.W / E.H, c = this.pal[Math.floor(r() * this.pal.length)], L = this.L[this.li++ % 3];
    const sx = asp * (.12 + .76 * r()), hor = this.hor, paths = [];
    this.tree(sx, .66 + .12 * r(), -Math.PI / 2 + (r() - .5) * .3, .74 - hor + .06, .0036 + .0035 * power, 2, paths);
    this.B.push({ paths, c, t: 0, life: .32 + .3 * power, k: .55 + power, clip: hor });
    L.p = [(sx / asp - .5) * 5.2, 2.6 + r() * 1.5, -1.2 + r() * 1.2]; L.i = .5 + 1.0 * power; L.c = c;
    if (a.slam > .4) { const c2 = this.pal[Math.floor(r() * this.pal.length)], crawl = []; let ox = 0, oy = 0; const cx0 = r();   // anvil crawlers web the whole sky
      for (let i = 0; i < 10; i++) { if (i % 3 === 0) { ox = asp * (((cx0 + i * .23) % 1) * .8 + .1); oy = .66 + .26 * r(); } const dir = (i % 2 ? 0 : Math.PI) + (r() - .5) * 1.1; this.tree(ox, oy, dir, .55 + .75 * r(), .0034, 2, crawl); }
      this.B.push({ paths: crawl, c: c2, t: 0, life: .95, k: 1.1, clip: .42 }); const M = this.L[this.li++ % 3]; M.p = [(ox / asp - .5) * 5, 4.5, -1.5]; M.i = 1.8; M.c = c2;
      for (let i = 0; i < 2; i++) { const more = []; this.tree(asp * (.1 + .8 * r()), .70, -Math.PI / 2 + (r() - .5) * .4, .74 - hor, .004, 2, more); this.B.push({ paths: more, c, t: -.05 - .08 * i, life: .5, k: 1.2, clip: hor }); } }
  },
  frame(E, a, t, dt) {
    const r = () => this.r(), live = 1 - a.sil, asp = E.W / E.H; this.fr++;
    this.spin += dt * (.10 + 1.25 * a.sub + .5 * a.mid + .8 * a.kick) * (.2 + .8 * live); this.rush += dt * (a.sub * 2 + a.kick * 3);
    this.open += ((a.sil > .6 ? 1 : 0) - this.open) * dt * (a.sil > .6 ? .8 : 5);
    const T = this.T, big = a.slam > .4;
    if (a.hit > .2) {                                             // every hit throws the foot of the tornado to the other side
      T.side = -T.side; T.tx = T.side * (.55 + 1.75 * a.hit * (.75 + .4 * r())); T.tz = -1.1 + 1.5 * r() - .5 * a.slam; T.vx += T.side * (1.2 + 3.2 * a.hit);
      this.whip = T.side * (.5 + a.hit + .5 * a.slam); this.whipT = 0; this.surge = .35 + .75 * a.hit; this.surgeY = .8; this.gust = Math.min(1, this.gust + a.hit * .8);
      if (big) { this.sat = 1; this.palT = (this.palT + 1); this.shake = 1; }
    }
    T.vx += ((T.tx + .35 * a.mid * Math.sin(t * 3.1) - T.x) * 13 - T.vx * 4.2) * dt; T.vz += ((T.tz - T.z) * 9 - T.vz * 4) * dt; T.x += T.vx * dt; T.z += T.vz * dt;
    const wT = (.17 + .66 * a.sub ** 1.4 + .20 * a.kick) * (.4 + .6 * live), rT = live > .5 ? Math.min(1, .62 + .75 * a.sub + .5 * a.mid + .4 * a.kick) : 0;
    T.w += (wT - T.w) * Math.min(1, dt * (wT > T.w ? 9 : 2.4)); T.reach += (rT - T.reach) * Math.min(1, dt * (rT > T.reach ? 5 : 1.4));
    this.whipT += dt; this.whip *= Math.exp(-dt * 1.6); this.surgeY += dt * 3.4; this.surge *= Math.exp(-dt * 1.1); this.sat *= Math.exp(-dt * .42); this.satA += dt * (1.6 + 2.4 * a.sub); this.gust *= Math.exp(-dt * 1.1); this.shake *= Math.exp(-dt * 5);
    this.palV += (this.palT - this.palV) * Math.min(1, dt * 1.6);
    // the camera chases the funnel, pushes in on the bass and rocks on the slams
    this.yaw += (Math.atan2(T.x, 6.2) * .16 - this.yaw) * Math.min(1, dt * 1.8); this.dolly += (.9 * a.sub + .5 * a.mid * live - this.dolly) * dt * 1.2;
    const jx = (r() - .5) * .022 * this.shake, jy = (r() - .5) * .022 * this.shake;
    const look = [this.yaw + .03 * Math.sin(t * .23) + jx, .345 + .02 * Math.sin(t * .31) + jy], cam = [Math.sin(t * .15) * .5, .22, -5.7 + this.dolly];
    this.hor = .5 - .5 * 1.25 * Math.tan(look[1]); const hor = this.hor;
    const cy = Math.cos(look[0]), sy = Math.sin(look[0]), cp = Math.cos(look[1]), sp = Math.sin(look[1]);
    const proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; const X = cy * x - sy * z, Z1 = sy * x + cy * z, Y = cp * y - sp * Z1, Z = sp * y + cp * Z1; return Z < .3 ? null : [(X / Z * 1.25 + asp) * .5, (Y / Z * 1.25 + 1) * .5, 1 / Z]; };
    if (a.hit > .2) this.strike(E, a, a.hit);
    if (r() < a.high * .10 + a.mid * .05) { const L = this.L[this.li++ % 3]; if (L.i < .4) { L.p = [(r() - .5) * 6, 3 + r() * 2.2, -1.5 + r()]; L.i = .25 + .5 * a.high; L.c = this.pal[Math.floor(r() * 5)]; } }
    let flash = 0, tint = [1, 1, 1]; for (const L of this.L) { L.i *= Math.exp(-dt * 5.5); if (L.i > flash) { flash = L.i; tint = L.c; } }
    const sat = Math.min(1, Math.max(0, (this.sat - .28) * 2.6)) * live;
    const u = {}; this.L.forEach((L, i) => { u['uL' + i] = [...L.p, L.i * (.75 + .5 * r())]; u['uC' + i] = L.c; });
    E.pass('vol', 'vol', { tNz: 'nz', tOld: 'vol' }, { uCam: cam, uLook: look, uSpin: this.spin, uPal: this.palV % 3, uT0: [T.x, T.z, T.w, T.reach], uT1: [T.x + Math.cos(this.satA) * 1.15, T.z + Math.sin(this.satA) * .8, .25 + .16 * a.sub, sat], uT2: [T.x + Math.cos(this.satA + 2.6) * 1.75, T.z + Math.sin(this.satA + 2.6) * 1.1, .20 + .14 * a.sub, sat * .96], uW: [this.whip, this.whipT], uSurge: [this.surge * live, this.surgeY], uOpen: this.open, uFrame: this.fr % 64, ...u });
    E.pass('clear', 'bolt');
    for (const b of this.B) { b.t += dt; if (b.t < 0) continue; const x = b.t / b.life, fl = (x < .12 ? 1 : Math.max(0, 1 - x) ** 1.5 * (.55 + .6 * r())) * b.k; const reach = b.t * (b.clip > .4 ? 3.6 : 16) + .12;
      for (const P of b.paths) { const v = []; const n0 = P[0].b === 0 ? 4 : 0; for (const q of P) { if (q.b > reach || q.y < b.clip) break; v.push(q); } if (v.length < 2) continue; const thin = P[0].w;
        this.st.line(v.filter((q, i) => i % 5 === 0 || i === v.length - 1).map(q => ({ x: q.x, y: q.y, w: q.w * 6, c: b.c, k: fl * .32 * Math.min(1, thin / .003), a: 0 })).map((q, i, L) => (i === 0 || i === L.length - 1 ? { ...q, w: q.w * .15, k: 0 } : q)));
        this.st.line(v.map(q => ({ x: q.x, y: q.y, w: Math.max(q.w, .0014), c: [b.c[0] * .5 + 1.3, b.c[1] * .5 + 1.3, b.c[2] * .5 + 1.3], k: fl * 1.5 * Math.min(1, thin / .002), a: 0 })).map((q, i) => (i < n0 ? { ...q, w: q.w * (i + .4) / n0, k: q.k * i / n0 } : q))); } }
    this.B = this.B.filter(b => b.t < b.life);
    this.st.flush('bolt', 'add', .35);
    const foot = proj(T.x, 0, T.z) || [asp / 2, hor, .15];
    E.pass('comp', 'fin', { tVol: 'vol', tBolt: 'bolt' }, { uHorY: hor, uFlash: flash, uTint: tint, uOpen: this.open, uRush: this.rush, uYaw: -look[0] * .625, uSpin: this.spin, uGust: this.gust, uFoot: [foot[0], T.reach, T.w] });
    // wreckage caught in the wind: planks and branches circling the funnel, thrown wide by the hits
    if (T.reach > .7) for (let i = 0; i < 1 + 9 * a.hit; i++) if (this.junk.length < 170) this.junk.push({ a: r() * 6.28, h: .05, R: .25 + .3 * r(), vh: .25 + .7 * r(), sp: 3.5 + 3.5 * r(), s: .003 + .010 * r() ** 2, t: 0, tw: r() * 6.28, L: 1.5 + 2 * r() });
    for (const q of this.junk) { q.t += dt; q.a += q.sp * dt * (.5 + a.sub); q.h += q.vh * dt; q.R += dt * (.12 + 1.1 * a.kick * r()); q.tw += dt * 9; const k = Math.max(0, 1 - q.h / 2.35), cx = T.x * k ** .8, cz = T.z * k ** .8, RR = q.R + T.w * (.4 + .5 * (1 - k));
      const x = cx + Math.cos(q.a) * RR, z = cz + Math.sin(q.a) * RR, P0 = proj(x, q.h, z); if (!P0) continue; const len = q.s * (.4 + Math.abs(Math.cos(q.tw))) * P0[2] * 3.2, an = q.tw * .7, fade = Math.min(1, (q.L - q.t) * 3, q.t * 6), fl = flash * .04;
      const c = [.02 + tint[0] * fl, .017 + tint[1] * fl, .022 + tint[2] * fl]; if (fade > 0) this.st.line([{ x: P0[0] - Math.cos(an) * len, y: P0[1] - Math.sin(an) * len, w: q.s * P0[2] * .9, c, k: fade, a: fade }, { x: P0[0] + Math.cos(an) * len, y: P0[1] + Math.sin(an) * len, w: q.s * P0[2] * .9, c, k: fade, a: fade }]); }
    this.junk = this.junk.filter(q => q.t < q.L && q.h < 2.4); this.st.flush('fin', 'over', 0);
    E.pass('post', null, { tScn: 'fin' }, { uBloom: .55, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .8 });
  },
};

export default viz;

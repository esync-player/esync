// RAINBOW SPRINGS: a crowd of plastic coil toys tumbling end over end down a staircase that
// never ends. Every coil is one continuous helix bent in the vertex shader: loops leave the
// old stack, travel over an arch and settle on the next step in reverse order, like the toy.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { KIT3D } from "./kit3d";
const COILS = 46, H = 1.2, D = 2.55;
const BEND = `layout(location=0) in vec2 aU;      // x: loop number along the wire, y: corner of its profile
uniform mat4 uVP;uniform vec4 uS;uniform vec4 uM;uniform vec4 uW; // uS: step pos xyz, lane; uM: phase, run, drop, arch; uW: parity, flip, wobble, squash
const float N=${COILS}.,E=.034;
vec3 path(float r,out vec3 tn){ // centre of loop r, and the way the wire stack points there
 float rr=uW.x>.5?N-r:r;float w=1.15,q=clamp(uM.x*(1.+w)-w*rr/N,0.,1.);q=q*q*(3.-2.*q);
 float hA=(N-rr)*E*uW.w,hB=rr*E*uW.w;float a=PI*q,sn=sin(a);
 vec3 p=vec3(uM.y*(1.-cos(a))*.5,mix(hA,hB-uM.z,q)+uM.w*sn,0.);
 float lean=uW.z*(hA*(1.-q)+hB*q);p.x+=lean*.55;p.z+=lean*.8+uW.z*.9*sn;
 tn=normalize(vec3(uM.y*.5*sn*PI+.0001,hB-uM.z-hA+uM.w*PI*cos(a)*1.,0.));
 float k=smoothstep(0.,.12,q)*smoothstep(1.,.88,q);vec3 st=vec3(0.,q<.5?1.:-1.,0.);tn=normalize(mix(st,tn,k)+vec3(1e-5,0,0));
 return p;}
vec3 wire(float r,out vec3 rad,out vec3 tn){vec3 c=path(r,tn);vec3 X=vec3(tn.y,-tn.x,0.)*uW.y;float th=TAU*r;rad=cos(th)*X+sin(th)*vec3(0,0,1);return c+rad;}
vec3 bent(out vec3 n){vec3 rad,tn;vec3 p=wire(aU.x,rad,tn);float a=aU.y;vec2 k=vec2(cos(a),sin(a));
 n=normalize(rad*k.x*.8+tn*k.y);return uS.xyz+p+rad*k.x*.060+tn*k.y*.0155;}
`;
const VSPR = BEND + `out vec3 vP,vN;out float vR;void main(){vec3 n;vec3 p=bent(n);vP=p;vN=n;vR=aU.x/N;gl_Position=uVP*vec4(p,1.);}`;
const VSH = BEND + `void main(){vec3 n;gl_Position=uVP*vec4(bent(n),1.);}`;
const LIT = `uniform mat4 uLP;uniform highp sampler2D tSh;uniform vec3 uCam;
const vec3 SUN=normalize(vec3(.42,.80,.42));
float shade(vec3 p,float b){vec4 q=uLP*vec4(p,1.);vec3 s=q.xyz*.5+.5;if(s.x<0.||s.x>1.||s.y<0.||s.y>1.)return 1.;float r=hash(gl_FragCoord.xy)*TAU,l=0.;
 for(int i=0;i<12;i++){float a=r+float(i)*2.4;vec2 o=vec2(cos(a),sin(a))*sqrt((float(i)+.5)/12.)*.0026;l+=step(s.z-b,texture(tSh,s.xy+o).r);}return l/12.;}
vec3 sky(vec3 d){float h=d.y;vec3 c=mix(vec3(1.,.30,.45),vec3(.20,.08,.62),smoothstep(-.1,.7,h));c=mix(c,vec3(1.,.72,.25),exp(-abs(h+.02)*7.)*.7);
 c+=vec3(1.,.95,.9)*(smoothstep(.93,.97,dot(d,normalize(vec3(.55,.6,.55))))*3.+smoothstep(.95,.98,dot(d,normalize(vec3(.4,.35,-.85))))*2.);return c;}
vec3 fog(vec3 c,vec3 p){float l=length(p-uCam);return mix(c,vec3(.13,.02,.26),1.-exp(-max(l-9.,0.)*.055));}
`;
const FSPR = LIT + `in vec3 vP,vN;in float vR;uniform float uPal,uGlow;
vec3 hsv(float h,float s,float v){vec3 k=clamp(abs(fract(h+vec3(0.,.667,.333))*6.-3.)-1.,0.,1.);return v*mix(vec3(1.),k*k*(3.-2.*k),s);}
void main(){vec3 n=normalize(vN),v=normalize(uCam-vP),r=reflect(-v,n);float f=pow(1.-max(dot(n,v),0.),4.);
 vec3 c;float metal=0.;
 if(uPal<.5)c=hsv(vR*.86+.0,.96,1.);
 else if(uPal<1.5)c=mix(vec3(1.,.05,.45),vec3(.02,.75,1.),smoothstep(.3,.7,vR));
 else if(uPal<2.5){c=vec3(.86,.88,.95);metal=1.;}
 else if(uPal<3.5)c=mix(vec3(.25,1.,.12),vec3(1.,.9,.05),.5+.5*sin(vR*18.));
 else if(uPal<4.5)c=hsv(.75+vR*.45,.75,1.);
 else c=mix(vec3(1.,.35,.02),vec3(.45,.05,1.),.5+.5*cos(vR*TAU));
 float sh=shade(vP,.0022),d=max(dot(n,SUN),0.);
 vec3 o=c*(.30+.95*d*sh+.22*max(n.y,0.)+.42*pow(max(dot(-v,SUN),0.),2.)+.25*max(-dot(n,SUN),0.)); // light leaks through the plastic
 o=mix(o,sky(r)*c*.9,metal*.75);
 o+=sky(r)*(.05+.55*f)*(1.-metal)+vec3(1.)*pow(max(dot(r,SUN),0.),60.)*1.6*sh;
 o+=c*uGlow*.55;O=vec4(fog(o,vP),1.);}`;
const VST = `layout(location=0) in vec4 aQ;uniform mat4 uVP;uniform float uK0;out vec3 vP;flat out float vK;flat out float vF;out vec2 vT;
void main(){float k=uK0+aQ.x;float D=${D},H=${H};vec3 p;float z=aQ.z*26.;
 if(aQ.w<.5)p=vec3((k-.5+aQ.y)*D,-k*H,z);else p=vec3((k+.5)*D,-(k+aQ.y)*H,z);
 vP=p;vK=k;vF=aQ.w;vT=vec2(z,aQ.w<.5?(aQ.y-.5)*D:(1.-aQ.y)*H);gl_Position=uVP*vec4(p,1.);}`;
const FST = LIT + `in vec3 vP;flat in float vK;flat in float vF;in vec2 vT;uniform vec4 uLand[12];uniform float uPulse;
vec3 pal(float i){i=mod(i,6.);return i<1.?vec3(.02,.55,.60):i<2.?vec3(.95,.12,.42):i<3.?vec3(.98,.62,.04):i<4.?vec3(.34,.10,.78):i<5.?vec3(.05,.35,.92):vec3(.95,.30,.10);}
float seg(vec2 p,vec2 a,vec2 b){p-=a;b-=a;return length(p-b*clamp(dot(p,b)/dot(b,b),0.,1.));}
void main(){vec3 base=pal(vK*1.+floor(vK/6.)),alt=pal(vK+2.+floor(vK/6.)),n=vF<.5?vec3(0,1,0):vec3(1,0,0),v=normalize(uCam-vP);
 float aa=fwidth(vT.x)+fwidth(vT.y);vec3 c=base;float gloss=.0;
 if(vF>.5){ // risers carry the loud 1990s print
  float cw=1.15;float id=floor(vT.x/cw+.37*vK);vec2 q=vec2((fract(vT.x/cw+.37*vK)-.5)*cw,vT.y-${(H / 2).toFixed(2)});float h=hash(vec2(id,vK));q=rot(h*6.)*(q-vec2(0.,(hash(vec2(vK,id))-.5)*.3));float k=floor(fract(h*7.3)*5.),d;
  if(k<1.)d=abs(q.y-.10*sin(q.x*17.))-.045+step(.40,abs(q.x));
  else if(k<2.)d=abs(max(abs(q.x)*.87+q.y*.5,-q.y)-.17)-.035;
  else if(k<3.)d=abs(length(q)-.19)-.045;
  else if(k<4.){float y=mod(q.y+.05,.13)-.065;d=max(abs(y)-.028,abs(q.x)-.26);d=max(d,abs(q.y)-.26);}
  else d=abs(abs(fract(q.x*2.6)-.5)*.42-.10-q.y)-.045+step(.42,abs(q.x));
  c=mix(c,h<.5?alt:vec3(1.,.93,.80),smoothstep(aa,-aa,d));
  c*=.52+.48*smoothstep(0.,.9,vT.y);
 }else{float e=vT.y;gloss=1.;c*=.86+.14*smoothstep(-1.2,.6,e);c=mix(c,vec3(1.,.95,.85),smoothstep(aa,-aa,abs(e-1.17)-.05)*.85);
  c*=.62+.38*smoothstep(-1.28,-.7,e);}
 c*=c*.55+.32;float sh=shade(vP,.0012),d=max(dot(n,SUN),0.);vec3 o=c*(.27+1.05*d*sh);
 float gl=0.;for(int i=0;i<12;i++){vec4 L=uLand[i];if(L.w<=0.)continue;vec2 q=vP.xz-L.xy;if(abs(vK-L.z)<.5){float l=length(q)-1.-(1.-L.w)*2.6;gl+=L.w*(exp(-l*l*9.)*1.3+.25);}}
 o+=(c*.8+.12)*gl;
 vec3 r=reflect(-v,n);float f=pow(1.-max(dot(n,v),0.),5.);o+=sky(r)*gloss*(.03+.30*f);
 o*=1.+.10*uPulse;O=vec4(fog(o,vP),1.);}`;
const FIN = `uniform sampler2D tScn,tBl;
vec3 aces(vec3 x){return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5,a;vec3 c=texture(tScn,uv).rgb;c+=texture(tBl,uv).rgb*.55;c*=1.-.55*dot(d,d);c=aces(c*.92);float l=dot(c,vec3(.3,.59,.11));c=mix(vec3(l),c,1.2);O=vec4(pow(max(c,0.),vec3(1./2.2)),1);}`;
const viz: OriginalViz = {
  title: 'Rainbow Springs', keeps: [],
  setup(E) {
    const K = KIT3D, seg = E.tier.name === 'mobile' ? 26 : 44, sides = 5, n = COILS * seg, v = [], ix = [];
    for (let i = 0; i <= n; i++) for (let s = 0; s < sides; s++) v.push(i / seg, s / sides * 6.28318 + .785);
    for (let i = 0; i < n; i++) for (let s = 0; s < sides; s++) { const a = i * sides + s, b = i * sides + (s + 1) % sides; ix.push(a, b, a + sides, b, b + sides, a + sides); }
    E.program('spr', FSPR, VSPR); E.program('sprsh', 'void main(){O=vec4(1);}', VSH); E.program('st', FST, VST); E.program('fin', FIN); K.bloomInit(E);
    this.wire = K.mesh(E, 'spr', [['aU', 2]], new Float32Array(v), new Uint32Array(ix));
    const q = []; for (let k = 0; k < 34; k++) for (const f of [0, 1]) for (const [y, z] of [[0, -1], [1, -1], [1, 1], [0, -1], [1, 1], [0, 1]]) q.push(k, y, z, f);
    this.stairs = K.mesh(E, 'st', [['aQ', 4]], new Float32Array(q));
    const ss = E.tier.name === 'mobile' ? 1 : 2; this.scene = K.scene(E, E.W * ss, E.H * ss, 4); E.buffer('scn', E.W * ss, E.H * ss); this.sh = K.shadow(E, E.tier.name === 'mobile' ? 1024 : 2048);
    let s = 11; this.r = () => (s = (s * 16807) % 2147483647) / 2147483647;
    // lane, head start, colours; the first one is the star
    const L = [[0, 0, 0], [-2.9, -1, 1], [3.0, -1, 3], [-5.6, 0, 4], [5.9, -2, 2], [.4, -4, 5], [-3.4, -5, 0], [3.8, -5, 4], [-7.6, -3, 3], [7.4, -5, 1], [-.4, -8, 2], [-6.6, -8, 5], [4.9, -9, 0]];
    this.sp = L.map(([z, k, pal], i) => ({ z, k, pal, par: 0, flip: 1, ph: 1, n: 0, wait: -1, wob: 0, wv: 0, sq: 1, sv: 0, i, arch: 0, glow: 0 }));
    this.cam = 0; this.camZ = 0; this.since = 0; this.land = []; this.sw = 0; this.hits = 0; this.dolly = 0; this.pull = 0;
  },
  go(s, n) { // start one tumble from where it stands
    if (s.n && s.ph < 1) this.settle(s);
    s.n = n; s.ph = 0; s.arch = 1.25 + .75 * n + .2 * this.r();
  },
  settle(s) { s.k += s.n; s.n = 0; s.ph = 0; s.par ^= 1; s.flip *= -1; s.wv += (this.r() - .5) * 3; s.sv -= 5; s.glow = 1; this.land.push([s.k * D, s.z, s.k, 1]); if (this.land.length > 12) this.land.shift(); },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // keep a stall from flinging the motion
    const K = KIT3D, live = 1 - a.sil; this.since += dt;
    let n = 0; if (a.hit > .12) n = a.slam > .5 ? 3 : 1; else if (this.since > 1.1 && live > .5 && a.mid > .2) n = 1; // no drums: keep strolling
    if (n) { this.since = 0; this.hits++; for (const s of this.sp) s.wait = n > 1 ? .0 : (s.i % 4) * .035 + .02 * this.r(); this.next = n; if (n > 1) this.pull = 1; }
    this.pull *= Math.exp(-dt * 1.1);
    for (const s of this.sp) {
      if (s.wait >= 0) { s.wait -= dt; if (s.wait < 0) this.go(s, this.next); }
      if (s.n) { s.ph += dt / (.40 + .13 * s.n); if (s.ph >= 1) this.settle(s); }
      s.wv += (-60 * s.wob - 4.5 * s.wv + (s.n ? 0 : Math.sin(t * 2.2 + s.i) * .9 * a.sil + (this.r() - .5) * 26 * a.high * live)) * dt; s.wob += s.wv * dt;
      s.sv += (-160 * (s.sq - 1 - .22 * a.sub * live) - 9 * s.sv) * dt; s.sq = Math.max(.6, s.sq + s.sv * dt); s.glow *= Math.exp(-dt * 4);
    }
    for (const l of this.land) l[3] *= Math.exp(-dt * 2.6);
    const h = this.sp[0], lead = h.k + h.n * Math.min(1, h.ph); this.cam += (lead - this.cam) * (1 - Math.exp(-dt * 3.2));
    this.sw += dt * (.10 + .35 * a.mid * live);
   
    const c = this.cam, X = c * D, Y = -c * H, p = this.pull, z0 = 2.6 * Math.sin(this.sw * .9), port = E.H > E.W ? 1.5 : 1;
    const eye = [X + (8.2 + 2.2 * p) * port, Y + 1.7 + .9 * Math.sin(this.sw * .6) + 1.1 * p, z0 + 1.1], at = [X - 1.2, Y + 1.15 + .4 * p, z0 * .22];
    const VP = K.mul(K.persp(.80 + .10 * p, E.W / E.H, .3, 90), K.look(eye, at, [0, 1, .05 * Math.sin(this.sw * .7)]));
    const f = [X - 5, Y + 3, 0], sun = [.42, .8, .42], LP = K.mul(K.ortho(17, 17, 1, 60), K.look(f.map((v, i) => v + sun[i] * 30), f));
    const U = s => ({ uS: [s.k * D, -s.k * H, s.z, 0], uM: [s.n ? Math.min(1, s.ph) : 0, s.n * D, s.n * H, s.arch], uW: [s.par, s.flip, s.wob, s.sq] });
    K.begin(E, this.sh); for (const s of this.sp) K.draw(E, 'sprsh', this.wire, {}, { ...U(s), uVP: LP });
    K.begin(E, this.scene, [.13, .02, .26]); const com = { uVP: VP, uLP: LP, uCam: eye }, ld = []; for (let i = 0; i < 12; i++) ld.push(...(this.land[i] || [0, 0, 0, 0]));
    for (const s of this.sp) K.draw(E, 'spr', this.wire, { tSh: this.sh.t }, { ...com, ...U(s), uPal: s.pal, uGlow: s.glow * .5 });
    K.draw(E, 'st', this.stairs, { tSh: this.sh.t }, { ...com, uK0: Math.floor(c) - 28, uLand: ld, uPulse: a.kick });
    K.end(E, this.scene, 'scn'); K.bloom(E, 'scn', .95); E.pass('fin', null, { tScn: 'scn', tBl: 'bl' });
  },
};

export default viz;

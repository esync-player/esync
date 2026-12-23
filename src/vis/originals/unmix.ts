// THE MIX THAT UNMIXES: ten thousand straight threads, folded into each other by every kick.
// The song never has to pause: after a phrase of folding (22 kicks or 20 s) the kicks change
// sides and each one undoes a few folds, newest first, until the threads are straight again.
// Then the cloth turns to a new direction and new colours and the next phrase folds it afresh.
// Engine: no simulation and no buffers. The picture is a chain of up to 26 reversible twists
// and shears; each pixel is walked backwards through all of them to find which thread it came
// from. Thread size follows the local stretch (an endless octave ladder), so however hard the
// cloth is folded there are always fine threads to follow. Lit like silk, by thread direction.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const NF = 26;
// how many folds are newer than fold i
const L0 = (me, i) => me.f.length - 1 - i;
const REN = `uniform vec4 uF[26];uniform float uK[26];uniform float uN,uDrift,uHue,uGlow,uHome;
vec3 pal(float h){h=fract(h)*7.;float i=floor(h),f=h-i;f=f*f*(3.-2.*f);
 vec3 c[8];c[0]=vec3(.010,.015,.09);c[1]=vec3(.0,.20,.75);c[2]=vec3(.0,.75,.80);c[3]=vec3(.95,.92,.70);c[4]=vec3(1.,.36,.03);c[5]=vec3(.85,.01,.22);c[6]=vec3(.22,.0,.30);c[7]=c[0];
 int k=int(i);return mix(c[k],c[k+1],f);}
// one octave of threads: x = across, y = along. returns strand height and a per-thread random
vec2 thr(vec2 q,float n){float s=q.x*n,i=floor(s),f=s-i;float r=hash(vec2(i,n));
 float along=noise(vec2(q.y*7.+r*50.,i*.37));
 return vec2((1.-pow(abs(f*2.-1.),2.2))*(.45+.55*along),r);}
void main(){
 vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;float e=1./uRes.y;
 // carry the pixel's two neighbours' offsets along as a Jacobian: exact, no derivative blocks
 vec2 jx=vec2(1,0),jy=vec2(0,1);
 for(int i=0;i<26;i++){if(float(i)>=uN)break;
  vec4 F=uF[i];
  if(uK[i]<.5){                          // twist
   vec2 d=p-F.xy;float r2=F.z*F.z,g=F.w*exp(-dot(d,d)/r2);float c=cos(g),s=sin(g);
   vec2 dr=vec2(c*d.x-s*d.y,s*d.x+c*d.y),pe=vec2(-dr.y,dr.x);vec2 dg=-2.*g*d/r2;
   jx=vec2(c*jx.x-s*jx.y,s*jx.x+c*jx.y)+pe*dot(dg,jx);
   jy=vec2(c*jy.x-s*jy.y,s*jy.x+c*jy.y)+pe*dot(dg,jy);
   p=F.xy+dr;
  }else{                                  // shear wave
   vec2 n=vec2(cos(F.x),sin(F.x)),t=vec2(-n.y,n.x);float ph=dot(p,n)*F.z+F.y;
   float k=F.w*F.z*cos(ph);
   jx+=t*k*dot(n,jx);jy+=t*k*dot(n,jy);p+=t*F.w*sin(ph);
  }}
 // home position: threads run along x, stacked in y
 mat2 Rh=rot(uHome);p=Rh*p;jx=Rh*jx;jy=Rh*jy;p.x+=uDrift;
 vec2 gy=vec2(jx.y,jy.y);float g=length(gy)+1e-4;    // how densely threads are packed here
 vec2 T=vec2(-gy.y,gy.x)/g;                            // thread direction on screen
 float lod=log2(uRes.y/(g*5.));float l0=floor(lod),lf=smoothstep(.15,.85,lod-l0);
 vec2 q=vec2(p.y,p.x);
 vec2 a=thr(q,exp2(l0)),b=thr(q,exp2(l0+1.));
 vec2 th=mix(a,b,lf);
 vec2 lock=thr(q,exp2(l0-3.));                         // thicker locks the threads gather into
 float st=clamp(log2(g+1.)*.28,0.,1.);                 // stretch, 0 calm .. 1 torn thin
 // colour lives on the thread's home, so folding never blends it, only interleaves it
 float h=uHue+p.y*1.15+.22*sin(p.y*9.+p.x*.6)+.05*(th.y-.5);
 vec3 base=pal(h),tip=pal(h+.07);
 vec3 L=normalize(vec3(.6*cos(uTime*.23),.8,.55));
 if(dot(T,L.xy)<0.)T=-T;
 vec3 T3=normalize(vec3(T,.22+.5*(th.x-.5)+.35*(lock.x-.5)));vec3 H=normalize(L+vec3(0,0,1));
 float tl=dot(T3,L),t2=dot(T3,H);
 float dif=sqrt(max(1.-tl*tl,0.)),sp=pow(sqrt(max(1.-t2*t2,0.)),60.);
 float body=th.x*(.55+.45*lock.x);
 vec3 c=mix(base*.10,mix(base,tip,th.y)*1.35,body)*(.12+1.05*dif);
 c+=(tip*.8+.18)*sp*body*(.45+.9*uHigh);
 // a freshly made fold is hot along its most stretched threads
 c+=pal(h+.32)*st*st*body*(.12+1.1*uGlow);
 c*=1.-.35*uSil*(1.-body);
 O=vec4(c,1);}`;
const viz: OriginalViz = {
  title: 'The Mix That Unmixes', sub: 'The beat folds the threads, then the same beat unfolds them. No break needed',
  setup(E) { E.program('ren', REN); E.program('post', POST_FS); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale); this.mode = 'fold'; this.made = 0; this.clock = 0; this.und = 0; this.per = 3; this.idle = 0; this.cycle = 0; this.rest = 0; this.home = 0; this.homeT = 0; this.hv = 0; this.hueT = 0; this.hueS = 0; this.q = 0; this.f = []; this.n = 0; this.drift = 0; this.hue = .1; this.glow = 0; },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // the springs only ran at 30 fps or faster; keep a stall from flinging them
    const asp = E.W / E.H;
    this.clock += dt * (1 - a.sil);
    if (this.mode === 'fold' && (this.made >= 22 || (this.made >= 6 && this.clock > 20))) { this.mode = 'undo'; this.clock = 0; this.und = 0; this.per = Math.ceil(this.f.length / 7); }
    // slow or beatless music still unwinds: after 1.2 s without a kick the undoing carries on by itself
    this.idle = a.hit > .2 ? 0 : this.idle + dt;
    if (this.mode === 'undo' && (a.hit > .2 || this.idle > 1.2)) { if (this.idle > 1.2) this.idle = .7; this.und += this.per; this.glow = Math.max(this.glow, a.hit * .8); }
    if (this.mode === 'fold' && a.hit > .2 && this.rest-- <= 0) {
      const g = ++this.n, th = g * 2.39996, s = g % 2 ? 1 : -1, C = this.cycle % 3; this.made++;
      // each phrase folds in its own handwriting: mixed, then broad waves, then tight whorls
      if (C === 1 ? g % 3 : g % 3 === 0) this.f.push({ k: 1, x: g * 1.1, y: g * 1.7, r: (C === 1 ? 2.4 : 3.2) + 2.2 * ((g * .618) % 1), A: s * (.10 + .14 * a.hit) * (C === 1 ? 1.25 : 1), w: 0, v: 0 });
      else this.f.push({ k: 0, x: Math.cos(th) * asp * .36, y: Math.sin(th) * .32, r: (C === 2 ? .17 : .24) + .24 * ((g * .382) % 1), A: s * (1.6 + 2.4 * a.hit) * (C === 2 ? 1.3 : 1), w: 0, v: 0 });
      this.glow = Math.max(this.glow, a.hit);
    }
    this.glow *= Math.exp(-dt * 3.2);
    const L = this.f.length, quiet = a.sil > .5;
    this.q = quiet ? this.q + dt : 0;
    for (let i = 0; i < L; i++) { const o = this.f[i], back = L0(this, i);
      const undo = o.gone || (this.mode === 'undo' && back < this.und) || (quiet && this.q > back * .085); if (undo) o.gone = 1;
      const tgt = undo ? 0 : o.A * (1 + .22 * Math.sin(t * .9 + i * 1.7) + .25 * a.mid), K = undo ? 60 : 46;
      // critically damped spring: a fold swings in and out with weight, never snaps
      o.v += ((tgt - o.w) * K - o.v * 2 * Math.sqrt(K) * .92) * dt; o.w += o.v * dt; }
    if (this.f.length && this.f.every(o => o.gone && Math.abs(o.w) < .012 && Math.abs(o.v) < .05)) {
      this.f = []; this.mode = 'fold'; this.made = 0; this.clock = 0; this.cycle++; this.rest = 2; this.homeT += [1.05, -.62, 1.31, .83][this.cycle % 4]; this.hueT += .19; }
    this.hv += ((this.homeT - this.home) * 5 - this.hv * 4.2) * dt; this.home += this.hv * dt; this.hueS += (this.hueT - this.hueS) * dt * 1.2;
    this.drift += dt * (.02 + .10 * a.mid + .16 * a.kick); this.hue += dt * (.010 + .03 * a.mid);
    const F = new Float32Array(NF * 4), K = new Float32Array(NF), n = this.f.length;
    for (let i = 0; i < n; i++) { const o = this.f[n - 1 - i]; F.set([o.x, o.y, o.r, -o.w], i * 4); K[i] = o.k; }
    const gl = E.gl, P = E.progs.ren; gl.useProgram(P.p); gl.uniform4fv(P.loc.uF.l, F); gl.uniform1fv(P.loc.uK.l, K);
    E.pass('ren', 'scn', {}, { uN: n, uDrift: this.drift, uHue: this.hue + this.hueS, uHome: this.home, uGlow: this.glow });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .45, uCA: .0012, uThresh: .8 });
  },
};

export default viz;

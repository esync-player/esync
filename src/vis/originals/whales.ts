// Cloud Whales: a pod of whales made of cloud swims through the sunset. They are real volumes of vapour,
// lit by a low sun and by the lightning they carry. Bass drives the tails, big hits make one breach.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
const SCENE = `uniform sampler2D tNz,tOld;uniform vec3 uCam;uniform vec2 uLook;uniform float uFrame,uZ,uDeck,uGl;uniform vec4 uA[4];uniform vec4 uB[4];uniform vec4 uM[4];uniform vec4 uL[4];uniform vec3 uLc[4];uniform vec3 uS0,uS1,uS2,uSun;
float n3(vec3 x){vec3 i=floor(x),f=fract(x);f=f*f*(3.-2.*f);vec2 uv=i.xy+vec2(37.,17.)*i.z+f.xy;vec2 rg=textureLod(tNz,(uv+.5)/256.,0.).rg;return mix(rg.x,rg.y,f.z);}
float smin(float a,float b,float k){float h=clamp(.5+.5*(b-a)/k,0.,1.);return mix(b,a,h)-k*h*(1.-h);}
float ell(vec3 p,vec3 r){float k=length(p/r);return (k-1.)*min(r.x,min(r.y,r.z))*min(1.,.55+.45*k);}
// one whale, nose at +x, built along a spine that bends with its swim stroke. returns distance, detail
float whale(vec3 p,vec4 A,vec4 B,vec4 M,out float belly,out vec3 lp){
 p-=A.xyz;float cy=cos(B.y),sy=sin(B.y);p.xz=vec2(cy*p.x+sy*p.z,-sy*p.x+cy*p.z);float cp=cos(B.z),sp=sin(B.z);p.xy=vec2(cp*p.x+sp*p.y,-sp*p.x+cp*p.y);{float cr=cos(M.x),sr=sin(M.x);p.yz=vec2(cr*p.y+sr*p.z,-sr*p.y+cr*p.z);}p/=A.w*vec3(1.+M.z,1.-M.z*.7,1.-M.z*.7);p.z-=M.y*(p.x*p.x*.11-.09);     // roll, squash and stretch, sideways curl
 float u=p.x;float tl=max(-u-.1,0.);p.y-=sin(B.x+u*1.15)*(.045+.070*tl*tl)*B.w-.05*sin(B.x+.6)*B.w;lp=p;
 // girth along the body: blunt head, full chest, long tapering tail stock
 float g=u>.35?.47*sqrt(max(0.,1.-pow((u-.35)/1.45,2.4))):.47*pow(max(0.,1.-pow((.35-u)/2.75,1.55)),1.05)+.035;
 float hh=u>1.0?1.-.16*(u-1.):1.;float rr=length(vec2(p.y*(p.y<0.?1.08:1.18)*hh,p.z*.96));float d=(rr-g)*.72;if(u>1.8)d=max(d,u-1.8);if(u<-2.35)d=max(d,-2.35-u);
 belly=smoothstep(.05,-.28,p.y)*smoothstep(-1.1,-.2,u);
 // fluke
 vec3 q=p-vec3(-2.42,0.,0.);float az=abs(q.z);q.y-=az*.16*sin(B.x-3.4)*B.w;float sw=q.x+az*.46-.16*smoothstep(.0,.2,.2-az);float fl=max(max(abs(q.y)-.075*(1.-az*.7),az-1.15),max(sw-.26*(1.-az*.5),-sw-.32*(1.-az*.75)));d=smin(d,fl*.8,.16);
 // long flippers, sweeping
 q=p-vec3(.62,-.20,0.);az=(abs(q.z)-.30)*(1.+2.8*M.w);float fs=sin(B.x*.5+.5)*.35*B.w;q.y+=max(az,0.)*(.42+fs);sw=q.x+max(az,0.)*.62;fl=max(max(abs(q.y)-.055-.05*M.w,(az-1.25)/(1.+2.8*M.w)),abs(sw)-.20*(1.-.55*clamp(az/1.25,0.,1.)));d=smin(d,fl*mix(.70,.50,M.w),.14);
 // back fin
 q=p-vec3(-.95,.34,0.);fl=max(max(abs(q.z)-.035,-q.y-.30),max(q.y-.20,abs(q.x+q.y*.55)-.24*(1.-clamp(q.y*3.2,0.,1.))));d=smin(d,fl*.7,.10);
 return d*A.w;}
float bl;vec3 lq;float wd;int wi;
float dens(vec3 p,bool fine){
 float d=1e3;wd=1e3;for(int i=0;i<4;i++){if(uA[i].w<=0.)continue;vec3 c=p-uA[i].xyz;float bound=length(c)-uA[i].w*3.7;if(bound>.6){d=min(d,bound+.2);continue;}float b;vec3 l;float w=whale(p,uA[i],uB[i],uM[i],b,l);if(w<d){d=w;bl=b;lq=l;wi=i;wd=w;}}
 float S=wd<1e2?uA[wi].w:1.;vec3 q=p-vec3(uZ,0.,0.);
 // the sea of cloud beneath, and loose cumulus
 float dk=p.y-uDeck-(n3(q*.16+2.)-.45)*3.2-(n3(q*.42)-.5)*1.1;
 float best=min(d,dk*.6);if(best>.9)return -best;
 float n=(n3(q*1.5+vec3(0,-uTime*.12,0))-.5)*.52+(n3(q*3.4+3.)-.5)*.30;if(fine)n+=(n3(q*7.9)-.5)*.16+(n3(q*16.)-.5)*.08;
 float a=(-d+n*.42*S)*4.2/S,b=(-dk*.6+n*1.2)*1.7;                                        // whales keep crisp edges, the deck stays soft
 return clamp(max(a,b),-best,1.);}
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<5;i++){s+=a*noise(p);p=rot(.6)*p*2.03+3.1;a*=.5;}return s;}
vec3 sd(){return normalize(vec3(.62,.13,1.));}
vec3 sky(vec3 rd){float y=max(rd.y+.03,0.);vec3 c=mix(uS0,uS1,smoothstep(0.,.26,y));c=mix(c,uS2,smoothstep(.16,.75,y));float m=max(dot(rd,sd()),0.);c+=uSun*(pow(m,9.)*.20+pow(m,60.)*.45+smoothstep(.9988,.9991,m)*2.2);
 vec2 q=vec2(rd.x,1.)/(y+.22);float a=fbm(q*vec2(1.1,2.6)+vec2(-uZ*.01,0.));c=mix(c,uS0*1.1+uSun*.12,smoothstep(.50,.85,a)*.45*smoothstep(.02,.2,y));
 vec2 st=vec2(atan(rd.x,rd.z),rd.y)*140.;vec2 si=floor(st);c+=step(.985,hash(si))*smoothstep(.36,.0,length(fract(st)-.5))*.8*smoothstep(.30,.8,y);return c;}
void main(){vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;vec3 rd=normalize(vec3(p,1.35));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 ro=uCam;
 vec3 S=sky(rd),C=vec3(0);float T=1.;vec3 L=sd();float jt=fract(hash(gl_FragCoord.xy)+uFrame*.618),t=1.5+jt*.3,ld=0.;bool in_=false;float n=uTier>.5?50.:84.;
 for(float i=0.;i<110.;i++){if(i>=n||T<.02||t>46.)break;vec3 q=ro+rd*t;if(q.y<uDeck-2.6||(q.y>9.&&rd.y>0.))break;float d=dens(q,t<22.);float dt;
  if(d>.003){
   if(!in_&&ld>0.){float lo=t-ld,hi=t;for(int k=0;k<4;k++){float m=.5*(lo+hi);if(dens(ro+rd*m,t<22.)>.003)hi=m;else lo=m;}t=hi+.02*jt;q=ro+rd*t;d=max(dens(q,t<22.),.004);}
   in_=true;float w=wd,b=bl;vec3 l=lq;int id=wi;bool wh=w<.30;dt=(.040+.010*t)*(.7+.6*jt);
   float sh=max(dens(q+L*.28,true),0.)+max(dens(q+L*.75,false),0.)*.8+max(dens(q+L*1.6,false),0.)*.5;float lit=exp(-sh*2.3);float up=1.-max(dens(q+vec3(0,.32,0),true),0.)*.75;
   vec3 c=uSun*lit*.92+mix(uS1*.75+uS0*.12,uS2*1.5+uS1*.45,up)*(.14+.62*up*up)*.85;c+=uS0*.10*(1.-up);
   if(wh){float gv=smoothstep(.55,.95,abs(sin(l.z*26.)))*b*smoothstep(1.75,1.2,l.x);c*=1.-.55*gv;c=mix(c,c*vec3(1.12,1.04,1.08)+uS0*.05,b);                    // throat grooves
    vec2 ey=vec2(l.x-1.12,l.y+.06);float e=length(ey*vec2(.85,1.25));c*=1.-.92*smoothstep(.060,.035,e)*step(.15,abs(l.z));c+=vec3(1.,.95,.85)*.8*smoothstep(.016,.008,length(ey-vec2(.018,.018)))*step(.15,abs(l.z));
    float mo=abs(l.y+.16-.09*(l.x-1.2)*(l.x-1.2)+.05*(l.x-1.));c*=1.-.45*smoothstep(.022,.004,mo)*smoothstep(.82,.95,l.x);
    vec4 Lx=uL[id];float cr=length(vec3(l.x-Lx.x,l.y-Lx.y,l.z)*vec3(.75,1.,1.));c+=uLc[id]*Lx.w*(.62/(.10+cr*cr*1.5))*(.35+.65*smoothstep(.0,-.25,w/uA[id].w)+.35*n3(l*9.+uTime));}
   else{for(int k=0;k<4;k++){if(uA[k].w<=0.)continue;vec3 a=q-uA[k].xyz;c+=uLc[k]*uL[k].w*.55/(1.+dot(a,a)*.30);}}
   c*=.80;c=mix(c,sky(normalize(vec3(rd.x,max(rd.y,.0)+.02,rd.z)))*.92,1.-exp(-t*t*.0008));float al=1.-exp(-d*dt*(wh?17.:6.));C+=T*al*c;T*=1.-al;}
  else{in_=false;dt=clamp(-d*.72,.07+.012*t,2.2)*(.8+.4*jt);}
  ld=dt;t+=dt;}
 C+=T*S;C+=uSun*pow(max(dot(rd,L),0.),5.)*.05;C=max(C,0.);O=vec4(mix(texture(tOld,gl_FragCoord.xy/uRes).rgb,C,.86),1);}`;
const NZ = `void main(){vec2 p=floor(gl_FragCoord.xy);O=vec4(hash(p),hash(mod(p+vec2(37.,17.),256.)),0,1);}`;
const viz: OriginalViz = {
  title: 'Cloud Whales', sub: 'Whales made of cloud: they bounce to the beat, take turns rolling, looping and spinning, and leap on the big hits',
  setup(E) {
    const s = E.tier.scale; E.buffer('scn', E.W * s, E.H * s); E.buffer('fin', E.W * s * .62, E.H * s * .62); E.program('nz', NZ); E.program('scene', SCENE); E.program('post', POST_FS); E.program('copy', `uniform sampler2D tS;void main(){O=texture(tS,gl_FragCoord.xy/uRes);}`); E.buffer('nz', 256, 256, false);
    const gl = E.gl; for (const b of ['a', 'b']) { gl.bindTexture(gl.TEXTURE_2D, E.bufs.nz[b].t); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT); } E.pass('nz', 'nz');
    this.st = new Strokes(E, 9000); this.sd = 91; this.fr = 0; this.z = 0; this.mood = 0; this.K = null; this.D = []; this.B = []; this.bi = 0; this.en = .3;
    //            home position      size  heading
    this.W = [{ h: [-.5, 1.05, 10], s: 2.45, y: .42, p: 0 }, { h: [8.2, 4.6, 19], s: 1.9, y: .20, p: 1.7 }, { h: [-9.2, 3.6, 17], s: 1.6, y: .15, p: 3.1 }, { h: [3.7, -.55, 7.4], s: .82, y: .45, p: 4.4 }].map(w => ({ ...w, ph: w.p, dy: 0, vy: 0, pit: 0, br: -1, l: 0, lx: 0, ly: 0, c: [1, 1, 1], roll: 0, by: 0, bv: 0, mv: null, q: [], sq: 0, sv: 0, bd: 0, tk: 0 })); this.turn = 0; this.pk = 0; this.pb = -1; this.set = 0;
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  frame(E, a, t, dt) {
    const r = () => this.r(), live = 1 - a.sil, asp = E.W / E.H, L = (p, q, k) => p + (q - p) * k; this.fr++;
    this.en += ((.35 + .9 * a.sub + .3 * a.mid) * (.35 + .65 * live) - this.en) * dt * 3; this.z -= dt * (.8 + 1.5 * a.mid + 1.2 * a.sub) * (.4 + .6 * live);
    const PC = [[[.25, 1.0, 1.9], [1.7, .40, 1.2]], [[1.9, .55, .30], [.95, .45, 1.9]], [[.25, 1.6, 1.2], [1.8, 1.0, .30]], [[1.6, .30, .60], [.35, .8, 1.9]]][this.mood % 4];
    // the pod is a band: each whale answers different sounds, and they take turns showing off
    const kick = a.kick > this.pk + .22, beat = Math.floor(a.beats) !== this.pb; this.pk = a.kick; this.pb = Math.floor(a.beats); const W = this.W, spark = (q, k) => { q.l = Math.max(q.l, k); q.c = PC[Math.floor(r() * 2)]; q.lx = -1.2 + 2.2 * r(); q.ly = (r() - .5) * .3; };
    const go = (q, k, d = 0) => { if (q.mv || q.br >= 0 || q.q.length) return false; q.q.push([k, d]); return true; };
    if (a.slam > .4) { this.mood++; for (const q of W) { q.l = 1.7; q.c = PC[Math.floor(r() * 2)]; q.lx = -.4 + r(); q.ly = 0; q.bv += 2; }
      const set = [['breach', 'loop', 'breach', 'loop'], ['spin', 'breach', 'loop', 'breach'], ['breach', 'roll', 'breach', 'spin'], ['loop', 'loop', 'loop', 'loop']][this.set++ % 4]; set.forEach((k, i) => go(W[i], k, [0, .22, .44, .10][i])); }
    else if (a.hit > .15) { for (let n = 0; n < (a.hit > .55 ? 2 : 1); n++) for (let i = 0; i < 4; i++) { const q = W[[3, 0, 2, 1][this.turn++ % 4]], k = a.hit > .55 ? ['loop', 'spin', 'roll'][Math.floor(r() * 3)] : ['roll', 'flick', 'roll', 'loop'][Math.floor(r() * (q === W[3] ? 4 : 3))]; if (go(q, k)) { spark(q, .5 + a.hit); break; } } if (a.hit > .55) this.spout(W[0], 26); }
    if (kick) W.forEach((q, i) => { q.bv += [2.0, 2.6, 2.6, 2.2][i] * (.4 + .8 * a.kick) * live; q.sv += 1.6 * live; q.tk = 1; });
    if (beat && live > .5) { const q = W[this.pb % 4]; q.bv += 1.5 + 1.8 * a.sub; q.sv += 1.2; q.tk = Math.max(q.tk, .7); q.l = Math.max(q.l, .28 + .3 * a.mid); if (q.l < .7) q.c = PC[this.pb % 2]; if (this.pb % 8 === 5) go(W[3], r() < .5 ? 'loop' : 'roll'); }
    const KS = [[[.72, .24, .11], [.26, .065, .20], [.020, .028, .125], [1.45, .62, .24]], [[.62, .16, .27], [.13, .065, .27], [.012, .030, .115], [1.35, .48, .46]], [[.22, .40, .46], [.17, .10, .34], [.014, .015, .10], [1.25, .78, .42]], [[.75, .13, .10], [.24, .030, .17], [.022, .010, .080], [1.55, .45, .18]]][this.mood % 4];
    if (!this.K) this.K = KS.map(v => [...v]); KS.forEach((v, i) => v.forEach((x, j) => this.K[i][j] = L(this.K[i][j], x, dt * 1.4)));
    const A = new Float32Array(16), B = new Float32Array(16), Lx = new Float32Array(16), Lc = new Float32Array(12), M = new Float32Array(16), beatS = Math.sin((a.beats + a.phase) * Math.PI), deck = -2.75;
    this.W.forEach((w, i) => {
      // springy bounce and stretch on the beat, plus whichever move this whale is doing
      w.bv += (-70 * w.by - 5.5 * w.bv) * dt; w.by += w.bv * dt; w.sv += (-150 * w.sq - 9 * w.sv) * dt; w.sq += w.sv * dt; w.tk *= Math.exp(-dt * 5); let tuck = w.br >= 0 ? .75 : 0, roll = .10 * Math.sin(t * .8 + w.p) * live + .20 * beatS * (i % 2 ? 1 : -1) * this.en * live, curl = .55 * Math.sin((a.beats + a.phase) * Math.PI * .5 + w.p) * this.en * live, mx = 0, my = 0, mp = 0, mw = 0;
      if (w.q.length && (w.q[0][1] -= dt) <= 0) { const k = w.q.shift()[0]; if (k === 'breach') { w.br = 0; } else w.mv = { k, t: 0, L: { roll: 1.05, loop: 1.75, spin: 1.7, flick: .8 }[k] * (w.s < 1 ? .8 : 1), d: r() < .5 ? -1 : 1, p: 0 }; }
      if (w.mv) { const m = w.mv; m.t += dt / m.L; const u = Math.min(1, m.t), e = u * u * (3 - 2 * u), S = Math.sin(u * Math.PI);
        if (m.k !== 'flick') tuck = 1; if (m.k === 'roll') { roll += m.d * 6.2832 * e; my = .55 * S * w.s * .6; mx = .8 * S; curl += 1.0 * S * m.d; }
        if (m.k === 'loop') { const R = (w.s < 1 ? 1.0 : .95) * (.6 + .5 * w.s), th = 6.2832 * e; mp = th; mx = R * Math.sin(th); my = R * (1 - Math.cos(th)) * .85; }
        if (m.k === 'spin') { const st = Math.min(1, u * 4) * Math.min(1, (1 - u) * 4); mp = 1.25 * st * st * (3 - 2 * st); my = .9 * S * w.s * .7; roll += m.d * 12.566 * e; }
        if (m.k === 'flick') { mp = -.45 * Math.sin(u * 6.283) ; mw = 1.1 * S; my = .4 * S; }
        if (!m.p && u > .45) { m.p = 1; this.spout(w, m.k === 'roll' ? 9 : 18); }
        if (u >= 1) w.mv = null; }
      w.ph += dt * (1.7 + 2.8 * this.en + 2.0 * a.kick * live + (w.mv ? 2.5 : 0)) * (w.s < 1 ? 1.5 : 1); w.l *= Math.exp(-dt * 3.0); let y = w.h[1] + .35 * Math.sin(t * .5 + w.p) + .10 * Math.sin(w.ph) * this.en + w.by * (.7 + .25 * w.s) + my, pit = .08 * Math.cos(t * .5 + w.p) + w.bv * .045 + .10 * beatS * this.en * live, x = w.h[0] + .9 * Math.sin(t * .37 + w.p * 2) + mx;
      if (w.br >= 0) { // breach: dive for a beat, then burst out of the deck, hang, and crash back in
        w.br += dt / 3.4; const u = w.br, d = u < .16 ? -2.4 * Math.sin(u / .16 * Math.PI / 2) : u < .72 ? -2.4 + 6.0 * Math.sin((u - .16) / .56 * Math.PI) : -2.4 * (1 - (u - .72) / .28); y += d; pit += u < .16 ? -.5 * u / .16 : u < .72 ? L(1.05, -.95, (u - .16) / .56) : L(-.95, 0, (u - .72) / .28); const bot = y < deck + 2.2 && ((u > .14 && u < .30) || (u > .58 && u < .74)); if (bot && !w.sp) { this.splash(x, w.h[2], w.s, u > .5 ? 1.2 : 1); w.sp = 1; } if (u > .4 && u < .5) w.sp = 0; if (u >= 1) { w.br = -1; w.sp = 0; } }
      w.tu = L(w.tu ?? 0, tuck, Math.min(1, dt * 11)); w.pp = L(w.pp ?? pit, pit, Math.min(1, dt * 8)); const flip = 1; A.set([x, y, w.h[2], w.s], i * 4); B.set([w.ph, w.y + .10 * Math.sin(t * .5 + w.p), w.pp + mp, .55 + .70 * this.en + .30 * w.tk + mw], i * 4); M.set([roll, curl, Math.max(-.16, Math.min(.16, w.sq * .9)), w.tu], i * 4); w.x = x; w.yy = y; Lx.set([w.lx, w.ly, 0, w.l * (.7 + .6 * r())], i * 4); Lc.set(w.c, i * 3); });
    const cam = [.25 * Math.sin(t * .19), .55 + .15 * Math.sin(t * .27), 0], look = [.03 + .05 * Math.sin(t * .13), .045 + .02 * Math.sin(t * .21)], K = this.K;
    E.pass('scene', 'fin', { tNz: 'nz', tOld: 'fin' }, { uFrame: this.fr % 64, uCam: cam, uLook: look, uZ: this.z, uDeck: deck, uA: A, uB: B, uM: M, uL: Lx, uLc: Lc, uS0: K[0], uS1: K[1], uS2: K[2], uSun: K[3] }); E.pass('copy', 'scn', { tS: 'fin' });
    const cy = Math.cos(look[0]), sy = Math.sin(look[0]), cp = Math.cos(look[1]), sp = Math.sin(look[1]);
    const proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; const X = cy * x - sy * z, Z1 = sy * x + cy * z, Y = cp * y - sp * Z1, Z = sp * y + cp * Z1; if (Z < .5) return null; return [(X / Z * 1.35 + asp) * .5, (Y / Z * 1.35 + 1) * .5, .675 / Z]; };
    for (const q of this.D) { q.t += dt; q.vy -= 2.6 * dt; q.x += (q.vx - .6) * dt; q.y += q.vy * dt; q.z += q.vz * dt; const P = proj(q.x, q.y, q.z), P2 = proj(q.x - q.vx * dt * 1.4, q.y - q.vy * dt * 1.4, q.z); if (!P || !P2) continue; const x = 1 - q.t / q.L, w = Math.max(.0007, q.s * P[2]), c = K[3].map((v, i) => v * .55 + q.c[i] * .35); this.st.line([{ x: P2[0], y: P2[1], w, c, k: 0, a: 0 }, { x: P[0], y: P[1], w, c, k: .9 * x * q.k, a: .35 * x }]); }
    this.D = this.D.filter(q => q.t < q.L).slice(-1900); this.st.flush('scn', 'over', .3);
    // birds riding along
    if (!this.birds) this.birds = Array.from({ length: 22 }, (_, i) => ({ x: (r() - .5) * 13, y: 2.2 + 3 * r(), z: 9 + 7 * r(), p: r() * 9 })); for (const b of this.birds) { const x = b.x + Math.sin(t * .3 + b.p) * 1.4, y = b.y + .4 * Math.sin(t * .6 + b.p * 2), P = proj(x, y, b.z); if (!P) continue; const f = Math.sin(t * 7 + b.p * 3 + this.z), s = .20 * P[2], c = K[2].map(v => v * .4); this.st.line([{ x: P[0] - s * 1.0, y: P[1] + s * .5 * f, w: s * .03, c, k: 1, a: 1 }, { x: P[0] - s * .45, y: P[1] + s * (.28 + .3 * f), w: s * .10, c, k: 1, a: 1 }, { x: P[0], y: P[1], w: s * .13, c, k: 1, a: 1 }, { x: P[0] + s * .45, y: P[1] + s * (.28 + .3 * f), w: s * .10, c, k: 1, a: 1 }, { x: P[0] + s, y: P[1] + s * .5 * f, w: s * .03, c, k: 1, a: 1 }]); } this.st.flush('scn', 'over', 0);
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .5, uCA: E.tier.post > 1 ? .003 : 0, uThresh: .8 });
  },
  spout(w, n) { const r = () => this.r(), c = Math.cos(w.y), s = w.s; for (let i = 0; i < n * 4; i++) this.D.push({ x: (w.x ?? w.h[0]) + c * .95 * s, y: (w.yy ?? w.h[1]) + .52 * s, z: w.h[2] - .1, vx: (r() - .5) * .9, vy: 1.6 + 2.0 * r(), vz: (r() - .5) * .5, s: .010 + .022 * r() ** 3, t: 0, L: .8 + .9 * r(), k: 1, c: w.c }); },
  splash(x, z, s, k) { const r = () => this.r(); for (let i = 0; i < 620; i++) { const an = r() * 6.283, v = (.8 + 2.6 * r()) * k; this.D.push({ x: x + Math.cos(an) * s * r(), y: -2.0 + r() * .5, z: z + Math.sin(an) * s * .5 * r() - .6, vx: Math.cos(an) * v, vy: 1.8 + 4.2 * r() * k, vz: Math.sin(an) * v * .6, s: .012 + .05 * r() ** 4, t: 0, L: 1 + 1.3 * r(), k: 1, c: [1, 1, 1] }); } },
};

export default viz;

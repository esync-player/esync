// LIVING LOOM: a tapestry being woven in front of you. Every weft row is a real row of the
// design, thrown and beaten in to the music, then carried down the cloth; the shader builds
// each yarn (over-under path, twist, wool sheen) from the design map. Above the working edge
// are the open warp threads, the shuttle and the beater, which comes down on every kick.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { THREADKIT } from "./thread";
const { hex, mix, ramp } = THREADKIT;
const FS = `uniform sampler2D tPat;uniform float uW,uRowsN,uColsN,uHy,uHx,uFell,uBeat,uShut,uShutD,uShed,uSag;uniform vec4 uRip[5];uniform vec2 uLamp;uniform vec3 uShutC;
float asp;
float cloth(vec2 p){float h=.050*uSag*(noise(p*vec2(1.5,1.1)+vec2(uTime*.25,uTime*.35))+.4*noise(p*3.6-vec2(uTime*.3,0.)));
 for(int i=0;i<5;i++){float d=length((p-uRip[i].xy)*vec2(.75,1.)),x=d-uRip[i].z;h+=uRip[i].w*.045*exp(-x*x*34.)*cos(x*13.);}
 return h*smoothstep(uFell+.005,uFell-.20,p.y);}
vec4 pat(float r,float c){return texelFetch(tPat,ivec2(clamp(c,0.,uColsN-1.),mod(r,uRowsN)),0);}
vec3 wood(vec2 q){float g=noise(q*vec2(9.,120.))*.6+noise(q*vec2(3.,34.))*.4;return mix(vec3(.10,.030,.010),vec3(.42,.17,.055),g);}
float hsh(float n){return fract(sin(n*12.9898)*43758.5453);}
void main(){vec2 uv=gl_FragCoord.xy/uRes;asp=uRes.x/uRes.y;vec2 p=uv*vec2(asp,1.);
 vec3 L0=vec3(uLamp,.0);
 vec3 col=vec3(0);
 float e=.005,h=cloth(p);vec2 g=vec2(cloth(p+vec2(e,0))-h,cloth(p+vec2(0,e))-h)/e;
 vec3 N0=normalize(vec3(-g*1.7,1.)),L=normalize(vec3(uLamp-p,.60)),H=normalize(L+vec3(0,0,1));
 float at=1./(1.+.8*dot(uLamp-p,uLamp-p));
 vec2 q=p-g*.030;
 if(p.y<uFell){
  float rho=uW-(uFell-q.y)/uHy,r=floor(rho),fy=fract(rho)-.5,cx=(q.x-asp*.5)/uHx+uColsN*.5;
  float und=cos(PI*(cx+r));                                    // weft rides over and under the warp
  float c=floor(cx);
  // interlocked colour joins: neighbouring rows reach half a warp further
  c=floor(cx+.5*mod(r,2.)-.25);
  vec4 t=pat(r,c);
  float w=.47+.05*und,v=fy/w,rnd=hash(vec2(r,floor(cx*.5+r*.37)));
  float body=sqrt(max(1.-v*v,0.));
  float hgt=body*(.72+.28*und);
  vec3 N=normalize(N0+vec3(sin(PI*(cx+r))*.45,v*.95,0.)*1.);
  float tw=.5+.5*sin((cx*2.9+v*1.35)*3.3+r*1.7);             // two-ply twist
  float fz=noise(vec2(cx*9.,rho*7.))*.5+noise(vec2(cx*31.,rho*13.))*.5;
  float df=max(dot(N,L),0.),fold=max(dot(N0,L),0.);
  vec3 T=normalize(vec3(1.,sin(PI*(cx+r))*0.,-.45*sin(PI*(cx+r))-g.x*1.5));
  float th=dot(T,H),sheen=pow(max(1.-th*th,0.),18.);
  float gold=t.a>.75?1.:0.;
  vec3 k=t.rgb*(.72+.36*tw)*(.80+.40*fz)*(.88+.24*rnd);
  col=k*(.13+1.05*df*at*1.25)*(.45+.65*fold)+(k*.8+.12)*sheen*at*(.10+.18*uKick);
  if(gold>.5){float gl=pow(max(dot(N,H),0.),36.)*(.6+2.2*step(.82,fract(rnd*7.3+floor(uTime*8.)*.317))*(.3+uHigh));col=k*(.25+.9*df*at)+vec3(1.,.82,.42)*(sheen*.30+gl*1.1)*at;}
  float gap=smoothstep(.0,.42,hgt);vec3 warp=vec3(.12,.085,.06)*(.4+df);
  col=mix(warp*.35,col,gap);
  col*=mix(.55,1.,smoothstep(0.,.05,uFell-p.y));                // shade under the beater
 }else{
  // open warp: two sheds, plucked by the music
  col=mix(vec3(.010,.008,.022),vec3(.05,.02,.06),uv.x*.0+noise(p*3.)*.5);
  for(int s=0;s<2;s++){float fs=float(s),up=(p.y-uFell),op=(fs<.5?1.:-1.)*uShed*sin(clamp(up/.20,0.,1.)*PI);
   float x=(p.x-asp*.5)*(1.+up*.10)/uHx+uColsN*.5;x=(x-fs)*.5;float id=floor(x);
   float a=texture(tPat,vec2(0.)).a*0.+hsh(id+fs*77.);
   float amp=(.10+.55*uMid*step(.55,hsh(id*3.1+floor(uBeats)*1.7)))*sin(up/.20*PI*(2.+floor(a*3.)))*sin(uTime*55.+a*40.);
   float d=(fract(x)-.5+amp*.35)*2.*uHx*uRes.y;                   // pixels from the thread
   float wd=uHx*uRes.y*.17*(1.+.35*op*4.);
   float th=id/uColsN*2.;vec3 tc=.5+.5*cos(TAU*(th*1.+vec3(0.,.33,.67))+uTime*.15+fs);tc=pow(tc,vec3(1.6))*vec3(1.,.8,1.)+.03;
   float m=smoothstep(wd+.8,wd-.6,abs(d));float v=d/wd;
   vec3 k=tc*(.35+.75*sqrt(max(1.-v*v,0.)))*(.8+.3*sin(up*900.+v*2.))*(.55+op*5.)*(.8+.7*uKick)+.35*pow(max(1.-abs(v+.3),0.),6.);
   // the thread's own shadow gap between sheds
   col=mix(col*(1.-.35*smoothstep(wd*2.6,0.,abs(d-wd))),k,m);}
  // shuttle
  float sx=(uShutD>0.?uShut:1.-uShut)*(asp+.7)-.35;vec2 s=p-vec2(sx,uFell+.052);float dir=uShutD;s.x*=dir;
  // the thread it trails
  float lay=uFell+.004+.047*smoothstep(-.55,0.,s.x);if(s.x<0.){float d=abs(p.y-lay)*uRes.y;float m=smoothstep(3.4,2.,d);col=mix(col,uShutC*(1.2-.25*d),m);}
  float hh=.021*pow(max(1.-pow(abs(s.x)/.125,2.6),0.),.7);
  if(abs(s.y+.010)<hh+.012&&abs(s.x)<.12)col*=.55;
  if(abs(s.y)<hh){float v=s.y/hh;vec3 k=wood(vec2(s.x*1.2,s.y*1.5+3.))*1.7;vec3 n=normalize(vec3(s.x*3.,v*1.1,1.));k*=.35+1.0*max(dot(n,L),0.);k+=.6*pow(max(dot(n,H),0.),50.);
   if(abs(s.x)<.052&&abs(v)<.55){float cv=v/.55;k=uShutC*(.35+.8*sqrt(1.-cv*cv))*(.7+.5*sin(s.x*900.+cv*2.));}
   if(abs(s.x)>.108)k=vec3(.9,.75,.4)*(.4+.8*max(dot(n,L),0.));col=k;}
 }
 // beater: a wooden bar with a brass reed that swings down on the kick
 float by=uFell+.012+.115*(1.-uBeat),b=p.y-by;
 if(b>-.030&&b<0.){float d=abs(fract((p.x-asp*.5)/uHx+uColsN*.5)-.5)*uHx*uRes.y;float m=smoothstep(uHx*uRes.y*.20,uHx*uRes.y*.10,abs(d-uHx*uRes.y*.5));col=mix(col,vec3(.85,.60,.25)*(.35+.6*at)+.3*uKick,m*.85);}
 if(b>=0.&&b<.040){float v=b/.040*2.-1.;vec3 n=normalize(vec3(0.,v*.9,1.));col=wood(vec2(p.x*.5,b*1.2+1.))*(.35+1.4*max(dot(n,L),0.)*at)+.35*pow(max(dot(n,H),0.),40.)*at;if(abs(abs(v)-.72)<.09)col=vec3(.9,.62,.22)*(.3+at);}
 if(b<-.030&&b>-.060&&p.y<uFell)col*=mix(.6,1.,(-b-.030)/.030);
 O=vec4(col*(1.+.12*uKick),1);}`;
const DYES = [
  ['#c2061f', '#ff5a12', '#ffc21a', '#fff0d0', '#0a7a80', '#0a1f6a', '#e0307a', '#2a0a3a'],
  ['#0a2a9a', '#1fa0e0', '#7af0d8', '#fff6e0', '#ff4f8a', '#8a1fc2', '#ffb21a', '#0a0a3a'],
  ['#0a6a3a', '#8fd61e', '#ffe45a', '#fff8e0', '#ff6a1e', '#c2123a', '#1fb0c2', '#0a2030'],
].map(d => d.map(hex));
const GOLD = hex('#ffc04a'), mod = (a, n) => ((a % n) + n) % n;
const viz: OriginalViz = {
  fixedRate: 30, // tuned at 30 steps a second
  title: 'Living Loom',
  setup(E) {
    const asp = E.W / E.H; this.hy = E.tier.name === 'mobile' ? 1 / 84 : 1 / 104; this.hx = this.hy * 1.12; this.cols = Math.ceil(asp / this.hx) + 6; this.cols += this.cols % 2; this.rows = 256;
    E.buffer('scn', E.W, E.H); E.program('loom', FS); E.program('final', THREADKIT.FINAL);
    let s = 14; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.data = new Uint8Array(this.cols * this.rows * 4); const gl = E.gl; this.tx = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, this.tx);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.NEAREST], [gl.TEXTURE_MAG_FILTER, gl.NEAREST], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    this.W = 0; this.made = 0; this.des = 0; this.dye = 0; this.dr = 0; this.jit = Array.from({ length: this.cols }, () => this.rnd()); this.rips = []; this.beat = 0; this.shut = 0; this.sd = 1; this.lamp = 0; this.since = 0; this.ph = 0; this.sag = .3; this.kickRow = 0; this.vig = 0;
    while (this.made < 120) this.row(.5); this.W = this.made;
  },
  /** Weave one more row of the current design. */
  row(high) {
    const n = this.cols, R = this.made % this.rows, D = DYES[this.dye], r = this.dr++, mid = (n - 1) / 2, out = this.data, bw = 9;
    for (let c = 0; c < n; c++) {
      const x = c - mid, ax = Math.abs(x), edge = mid - ax; let col, gold = 0;
      if (r < 9) { const k = [0, 7, 6, 2, 3, 2, 6, 7, 0][r]; col = D[k]; gold = r === 4 ? 1 : 0; if (r === 4) col = GOLD; }
      else if (edge < bw) { const e = Math.floor(edge); col = e === 0 || e === 8 ? D[7] : e === 1 || e === 7 ? GOLD : D[[0, 2, 4, 6][Math.floor(mod(r + (e > 3 ? 7 - e : e), 16) / 4)]]; gold = e === 1 || e === 7 ? 1 : 0; }
      else if (this.des === 0) {              // eye-dazzler: serrated diamonds that breathe with the beat
        const P = 46, Q = 58, u = Math.abs(mod(x + P / 2, P) - P / 2), v = Math.abs(mod(r + (Math.floor((x + P / 2) / P) % 2 ? Q / 2 : 0), Q) - Q / 2), d = u * 1.25 + Math.floor(v / 2) * 2 + (Math.floor(u / 3) % 2) * 2, i = Math.floor((d - this.ph * 3) / 5), k = mod(i, 7); col = D[k]; if (d < 4) { col = GOLD; gold = 1; } }
      else if (this.des === 1) {              // ikat: dyed chevrons with feathered edges
        const j = this.jit[c] * 7 + this.jit[(c * 3) % n] * 3, y = r + j, z = Math.abs(mod(x + 24, 48) - 24) * 1.15, b = mod(y + z - this.ph * 4, 64) / 64 * 6, i = Math.floor(b), f = b - i, seq = [7, 5, 4, 3, 1, 0]; col = mix(D[seq[i]], D[seq[(i + 1) % 6]], f > .82 ? (f - .82) / .18 * (.4 + .6 * this.jit[(c * 7) % n]) : 0); const eye = Math.hypot(mod(x + 24, 48) - 24, (mod(y - this.ph * 4 + 30, 64) - 32) * .8); if (eye < 9 + 2 * this.jit[c]) col = eye < 4 ? D[7] : eye < 7 ? D[2] : D[6]; }
      else if (this.des === 2) {              // mountains, suns and rivers in bands
        const T = 74, y = mod(r, T), b = Math.floor(r / T), hill = (k, a, f) => a * (.5 + .5 * Math.sin(x * f + k * 2.3 + b)) + a * .4 * Math.abs(mod(x * f * 9 + k * 5, 10) - 5) / 5, sx = ((b * .37 + .28) % .8 - .4) * n, sd = Math.hypot(x - sx, (y - 48) * 1.05);
        if (y < 12) { const w = Math.floor((y + 2.4 * Math.sin(x * .30 + r * .35 + this.ph)) / 3); col = D[mod(w, 2) ? 5 : 1]; if (mod(w, 4) === 3) col = D[3]; }
        else if (y < 12 + hill(0, 13, .07)) { col = mod(Math.floor(x + y), 6) < 1 ? D[2] : D[4]; }
        else if (y < 20 + hill(1, 17, .045)) col = mod(y + Math.floor(ax / 2), 7) < 2 ? D[6] : D[5];
        else if (y < 27 + hill(2, 22, .03)) { col = y > 20 + hill(2, 22, .03) + 3 ? D[3] : D[7]; }
        else if (sd < 15) { col = mod(Math.floor(sd / 3), 2) ? D[2] : GOLD; gold = mod(Math.floor(sd / 3), 2) ? 0 : 1; }
        else { const ray = mod(Math.floor(Math.atan2(y - 48, x - sx) * 24 / 6.283 + 24), 2); col = mix(D[0], D[1], Math.max(0, Math.min(1, (y - 30) / 40))); if (ray && sd < 70) col = mix(col, D[2], .55 * (1 - sd / 70) + .2); } }
      else {                                 // star medallions with hooked arms
        const P = 74, xx = mod(x + P / 2, P) - P / 2, yy = mod(r, P) - P / 2, u = Math.abs(xx), v = Math.abs(yy), s = Math.min(Math.max(u, v), (u + v) * .72), k = Math.floor((s + this.ph * 2) / 4); if (s < 27) { col = D[[3, 0, 2, 5, 6, 4, 1][mod(k, 7)]]; if (s > 24.5) { col = GOLD; gold = 1; } } else { const h = mod(u, 12) < 3 && mod(v, 12) < 9 || mod(v, 12) < 3 && mod(u, 12) < 9; col = h ? D[1] : D[7]; } }
      if (this.kickRow > 0 && edge >= bw && r > 9 && mod(c + this.made, 4) < 2) { col = GOLD; gold = 1; }
      const o = (R * n + c) * 4; for (let k = 0; k < 3; k++) out[o + k] = Math.min(255, Math.sqrt(col[k]) * 255); out[o + 3] = gold ? 255 : 120;
    }
    if (this.kickRow > 0) this.kickRow--;
    this.made++; this.cur = [0, 1, 2].map(k => (out[(R * n + (n >> 1)) * 4 + k] / 255) ** 2);
  },
  frame(E, a, t, dt) {
    const sil = 1 - a.sil, asp = E.W / E.H;
    this.beat += ((a.kick > .55 ? 1 : 0) - this.beat) * (a.kick > .55 ? .75 : .16);
    if (a.hit > .3) { this.since++; this.ph++; this.kickRow = a.hit > .6 ? 1 : 0; this.shut = 0; this.sd = -this.sd; this.rips.push({ x: asp * (.2 + .6 * this.rnd()), y: .80, r: 0, a: .22 + .35 * a.hit + 1.5 * a.slam }); if (this.rips.length > 5) this.rips.shift();
      if (a.slam > .5 || this.since >= 11) { this.since = 0; this.des = (this.des + 1) % 4; this.dye = (this.dye + (a.slam > .5 ? 1 : 0)) % 3; this.dr = 0; } }
    this.shut = Math.min(1.2, this.shut + dt * 2.5 * (.3 + .7 * sil));
    // rows are thrown with the tune and driven in by the kick
    this.W += dt * (3 + 13 * a.mid + 34 * a.kick) * sil + dt * .4; while (this.made < this.W + 2) this.row(a.high);
    for (const r of this.rips) { r.r += dt * 1.0; r.a *= Math.exp(-dt * 1.7); r.y -= dt * .1; } const rip = []; for (let i = 0; i < 5; i++) { const r = this.rips[i]; rip.push(...(r ? [r.x, r.y, r.r, r.a] : [0, 0, 0, 0])); }
    this.sag += (.25 + .9 * a.sub * sil - this.sag) * .1; this.lamp += dt * (.3 + .8 * a.mid + 1.4 * a.kick);
    const gl = E.gl; gl.bindTexture(gl.TEXTURE_2D, this.tx); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1); gl.texImage2D(gl.TEXTURE_2D, 0, gl.SRGB8_ALPHA8, this.cols, this.rows, 0, gl.RGBA, gl.UNSIGNED_BYTE, this.data);
    E.pass('loom', 'scn', { tPat: this.tx }, { uW: this.W % (this.rows * 64), uRowsN: this.rows, uColsN: this.cols, uHy: this.hy, uHx: this.hx, uFell: .80, uBeat: this.beat, uShut: this.shut, uShutD: this.sd, uShutC: this.cur, uShed: .10 + .06 * a.high, uSag: this.sag, uRip: rip, uLamp: [asp * (.5 + .42 * Math.sin(this.lamp * .8)), .50 + .36 * Math.cos(this.lamp * .53)] });
    E.pass('final', null, { tScn: 'scn' });
  },
};

export default viz;

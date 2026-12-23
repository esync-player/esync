// DEJA VU: the song compared with itself. Pixel (x, y) asks one question: how much did the
// moment x ago sound like the moment y ago? Engine: a self-similarity matrix. Every frame the
// newest spectrum is correlated with the last 17 s of spectra in three bands (low, mid, high),
// giving one new row and column of a 512x512 ring texture (plain CPU, 33k multiplies). The
// shader lays that matrix out as a quadtree of enamel tiles that split where the memory is
// detailed. When the present repeats something, the tiles of that old moment light up.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const N = 512, NB = 64;
const REN = `uniform sampler2D tM,tR;uniform float uNow,uPunch,uAng,UNIT;
vec4 M(vec2 a){return texture(tM,(mod(floor(a),512.)+.5)/512.);}
float R(float a){return texture(tR,vec2((mod(floor(a),512.)+.5)/512.,.5)).r;}
vec3 hue(float h){return .5+.5*cos(TAU*(h+vec3(0.,.33,.67)));}
void main(){
 vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;float asp=uRes.x/uRes.y;
 p*=rot(uAng);
 // a slow lens, so the fabric bulges with the bass instead of lying flat
 float r2=dot(p,p);p*=1.+(.22*uPunch)*exp(-r2*5.)-.10*r2;
 vec2 s=sign(p),q=abs(p);
 vec2 age=210.*pow(q/1.02,vec2(1.18));
 vec2 T=uNow-age;                       // absolute time of the two moments
 vec2 dT=210.*1.18/1.02*pow(q/1.02+1e-4,vec2(.18))/uRes.y;  // frames per pixel, for the bevels
 // quadtree: start at 2 beats, split while the four children disagree
 float sz=UNIT*4.;vec2 c;float lev=0.;
 for(int i=0;i<4;i++){
  c=floor(T/sz)*sz;
  vec4 a=M(c+sz*vec2(.25,.25)),b=M(c+sz*vec2(.75,.25)),d=M(c+sz*vec2(.25,.75)),e=M(c+sz*.75);
  vec4 mn=min(min(a,b),min(d,e)),mx=max(max(a,b),max(d,e));
  float v=dot(mx-mn,vec4(.4,.4,.4,.6));
  bool now=any(greaterThan(c+sz,vec2(uNow)));
  if(i<3&&(now||v>.27+.13*float(i)||hash(c+sz)<.16)){sz*=.5;lev+=1.;}else break;
 }
 vec2 ctr=min(c+sz*.5,vec2(uNow-1.));
 vec4 m=.5*M(ctr)+.25*M(min(c+sz*.22,uNow-1.))+.25*M(min(c+sz*.78,uNow-1.));
 bool dead=min(ctr.x,ctr.y)<1.;
 vec2 f=(T-c)/sz;                       // 0..1 inside the tile
 vec2 edgePx=min(f,1.-f)*sz/dT;
 float e=min(edgePx.x,edgePx.y);
 // colour: which bands agree picks the enamel, how much they agree picks its depth
 vec3 w=pow(m.rgb,vec3(1.6));
 float tot=w.r+w.g+w.b+1e-3;
 float h=(w.g*.42+w.b*.78)/tot+.06*lev+.10*sin(ctr.x*.021)+.10*sin(ctr.y*.021)+.92;
 vec3 en=hue(h);en=pow(en,vec3(1.5));
 float g=m.a;
 vec3 deep=vec3(.010,.006,.03)+.055*hue(h+.45)*hue(h+.45);
 vec3 col=mix(deep,en*1.15,smoothstep(.16,.74,g));
 col=mix(col,vec3(1.25,1.1,.85),smoothstep(.86,.985,g)*.75);
 // inlay: a second quarter-tile set inside big tiles, turned by the lag between the moments
 vec2 k=abs(f-.5)*2.;float lag=abs(ctr.x-ctr.y);
 float dia=mix(max(k.x,k.y),k.x+k.y,step(.5,fract(lag/UNIT*.25)));
 float inl=smoothstep(.62,.62-2.5*max(dT.x,dT.y)/sz*2.,dia);
 col=mix(col,mix(hue(h+.5)*hue(h+.5),deep*1.5,step(.55,g)),inl*step(9.,sz/max(dT.x,dT.y))*.85);
 // bevel light, always from the upper left on screen
 vec2 n=vec2(0);float bw=clamp(sz/dT.x*.14,1.,5.);
 if(edgePx.x<edgePx.y)n.x=(f.x<.5?-1.:1.);else n.y=(f.y<.5?-1.:1.);
 n*=-s;                                  // time runs inward, so flip per quadrant
 float bev=smoothstep(bw,0.,e);
 col*=1.+bev*dot(n,normalize(vec2(-.6,.8)))*.75;
 col*=smoothstep(0.,1.3,e)*.93+.07;
 // recall: tiles whose two moments both sound like right now
 float rc=R(ctr.x)*R(ctr.y);
 col*=.50+.75*g;
 col+=(en*.8+.25)*pow(rc,1.5)*(.25+1.5*uKick);
 if(dead){float z=hash(c);col=vec3(.018,.01,.04)*(.5+z)+bev*vec3(.03,.015,.06);col*=smoothstep(0.,1.3,e);}
 col*=1.-.75*uSil*smoothstep(.0,.6,1.-g);
 O=vec4(col,1);}`;
const viz: OriginalViz = {
  title: 'Déjà Vu', fixedRate: 30, sub: 'The song compared with itself. Old moments light up when the music repeats them',
  setup(E) {
    E.program('ren', REN); this.unit = 7.03125; E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    const gl = E.gl, mk = (w, h) => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(w * h * 4));
      for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE); return t; };
    this.m = mk(N, N); this.r = mk(N, 1); this.hist = new Float32Array(N * NB); this.nrm = new Float32Array(N * 3);
    this.n = 0; this.off = 0; this.punch = 0; this.pv = 0; this.ang = .0; this.avg = new Float32Array(NB); this.rs = new Float32Array(N);
  },
  frame(E, a, t, dt) {
    if (this.n === 0 && a.hit === 0 && a.sub === 0) { this.idle = true; }
    const gl = E.gl, i = this.n % N, B = [0, 20, 40, 64];
    // feature: spectrum minus its slow average, so similarity means "same notes", not "same loudness"
    for (let k = 0; k < NB; k++) { this.avg[k] += (a.spec[k] - this.avg[k]) * .012; this.hist[i * NB + k] = a.spec[k] - this.avg[k] * .75; }
    for (let b = 0; b < 3; b++) { let s = 0; for (let k = B[b]; k < B[b + 1]; k++) s += this.hist[i * NB + k] ** 2; this.nrm[i * 3 + b] = Math.sqrt(s) + .12; }
    const row = new Uint8Array(N * 4), rec = new Uint8Array(N * 4);
    for (let j = 0; j < N; j++) {
      if (j > this.n) continue;
      let tot = 0;
      for (let b = 0; b < 3; b++) { let s = 0; for (let k = B[b]; k < B[b + 1]; k++) s += this.hist[i * NB + k] * this.hist[j * NB + k];
        s = Math.max(0, s / (this.nrm[i * 3 + b] * this.nrm[j * 3 + b])); tot += s / 3; row[j * 4 + b] = Math.min(255, s * 255); }
      row[j * 4 + 3] = Math.min(255, tot * 255);
      const ago = (i - j + N) % N;
      this.rs[j] += ((ago > 16 ? Math.max(0, (tot - .5) * 2) : 0) - this.rs[j]) * .35;
      rec[j * 4] = Math.min(255, this.rs[j] * 255);
    }
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.bindTexture(gl.TEXTURE_2D, this.m);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, i, N, 1, gl.RGBA, gl.UNSIGNED_BYTE, row);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, i, 0, 1, N, gl.RGBA, gl.UNSIGNED_BYTE, row);
    gl.bindTexture(gl.TEXTURE_2D, this.r); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, N, 1, gl.RGBA, gl.UNSIGNED_BYTE, rec);
    this.n++;
    this.pv += (-this.punch * 90 - this.pv * 9) * dt + a.hit * 3.2; this.punch += this.pv * dt;
    this.ang += dt * (.03 + .06 * a.mid) * (1 - a.sil);
    // tiles are half a beat of the live tempo (history rows are 1/30 s apart)
    this.unit += (Math.min(15, Math.max(4, (a.period || .47) * 15)) - this.unit) * .01;
    E.pass('ren', 'scn', { tM: this.m, tR: this.r }, { uNow: this.n - 1, uPunch: this.punch, uAng: this.ang, UNIT: this.unit });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .55, uCA: .002, uThresh: .75 });
  },
};

export default viz;

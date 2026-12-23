// NESTED MIND: a pattern made of patterns made of patterns. Engine: multi-scale Turing
// competition. Seven sizes of pattern all want every pixel; at each step a pixel obeys
// whichever size is least decided there. Nobody draws anything, the picture is the truce.
// The bands of the music feed the sizes: bass feeds the continents, mids the rivers between
// them, highs the lace. Blurs come from the mip chain, so seven scales cost about as much as one.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const NS = 7;
const STEP = `uniform sampler2D tS;uniform float uW[7];uniform vec4 uHitP;uniform float uInit,uFlow;
float B(vec2 uv,float l){                 // smooth blur of radius ~2^l: B-spline read of one mip level, 4 taps
 vec2 sz=vec2(textureSize(tS,int(l))),x=uv*sz-.5,f=fract(x);x-=f;
 vec2 w0=(1.-f)*(1.-f)*(1.-f)/6.,w1=(4.-6.*f*f+3.*f*f*f)/6.,w3=f*f*f/6.,w2=1.-w0-w1-w3;
 vec2 g0=w0+w1,g1=w2+w3,h0=(x-.5+w1/g0)/sz,h1=(x+1.5+w3/g1)/sz;
 return g0.y*(g0.x*textureLod(tS,h0,l).x+g1.x*textureLod(tS,vec2(h1.x,h0.y),l).x)
       +g1.y*(g0.x*textureLod(tS,vec2(h0.x,h1.y),l).x+g1.x*textureLod(tS,h1,l).x);}
void main(){vec2 uv=gl_FragCoord.xy/uRes;float asp=uRes.x/uRes.y;
 if(uInit>0.){float n=0.;for(float i=1.;i<7.;i++)n+=(noise(uv*vec2(asp,1)*exp2(i)*1.5+i*9.)-.5)*1.2/sqrt(i);O=vec4(n,n*n,.5,.5);return;}
 // everything drifts outward and turns, so new growth always has somewhere to be born
 vec2 p=(uv-.5)*vec2(asp,1);
 float sw=.0016*sin(uTime*.21)+.0012*uFlow;
 vec2 dr=p*(1.-.0028-.007*uFlow)*rot(sw);
 dr+=.0011*vec2(noise(p*3.+uTime*.15)-.5,noise(p*3.+40.-uTime*.13)-.5);
 vec2 u=dr/vec2(asp,1)+.5;
 vec4 c=textureLod(tS,u,0.);
 vec3 mean=textureLod(tS,vec2(.5),12.).xyz;
 float sd=sqrt(max(mean.y-mean.x*mean.x,1e-4));
 float s=(c.x-mean.x)/(sd*1.9);
 float best=9.,sgn=0.,k=0.,am=0.;
 float a=B(u,0.);
 for(int i=0;i<7;i++){float l=float(i)+1.;float b=B(u,l);
  float v=abs(a-b)/sd*(1.+.0*l)/(.35+uW[i]);
  if(v<best){best=v;sgn=a>b?1.:-1.;k=float(i);am=(.007+.021*float(i))*(.35+1.1*uW[i]);}
  a=b;}
 s+=sgn*am;
 // a hit turns a patch inside out: peaks become valleys and it has to renegotiate
 float d=length(p-uHitP.xy);
 s=mix(s,-s,uHitP.z*smoothstep(uHitP.w,uHitP.w*.75,d));
 s=clamp(s,-1.6,1.6);
 float h=mix(c.z,k/6.,.045);
 float act=mix(c.w,abs(s-c.x),.08);
 O=vec4(s,s*s,h,act);}`;
const REN = `uniform sampler2D tS;uniform float uHue;uniform vec2 uSR;
// a closed loop of glaze colours: ultramarine, magenta, vermilion, gold, jade, back to ultramarine
vec3 pal(float h){h=fract(h)*5.;float i=floor(h),f=h-i;f=f*f*(3.-2.*f);
 vec3 c[6];c[0]=vec3(.06,.12,.95);c[1]=vec3(.85,.03,.62);c[2]=vec3(1.,.16,.06);c[3]=vec3(1.,.68,.05);c[4]=vec3(.0,.72,.50);c[5]=c[0];
 int k=int(i);return mix(c[k],c[k+1],f);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,e=1./uSR;
 vec4 c=textureLod(tS,uv,0.);
 float gx=textureLod(tS,uv+vec2(e.x,0),0.).x-textureLod(tS,uv-vec2(e.x,0),0.).x;
 float gy=textureLod(tS,uv+vec2(0,e.y),0.).x-textureLod(tS,uv-vec2(0,e.y),0.).x;
 float bx=textureLod(tS,uv+vec2(e.x*5.,0),2.5).x-textureLod(tS,uv-vec2(e.x*5.,0),2.5).x;
 float by=textureLod(tS,uv+vec2(0,e.y*5.),2.5).x-textureLod(tS,uv-vec2(0,e.y*5.),2.5).x;
 vec3 n=normalize(vec3(-vec2(gx,gy)*.75-vec2(bx,by)*1.1,1.));
 vec3 L=normalize(vec3(-.55,.65,.55));float dif=max(dot(n,L),0.);
 vec3 H=normalize(L+vec3(0,0,1));float sp=pow(max(dot(n,H),0.),38.);
 float big=textureLod(tS,uv,5.).x,med=textureLod(tS,uv,3.).x;
 float x=c.x*.5+.5;
 // colour by who won here (scale), what the neighbourhood is, and the height itself
 float h=uHue+c.z*.85+big*.55+med*.16+.35*textureLod(tS,uv,6.).x;
 vec3 hi=pal(h)*1.25,lo=pal(h+.4)*.22;
 float top=smoothstep(.42,.80,x);
 vec3 col=mix(lo,hi,top);
 col*=.12+1.25*dif*dif;
 col*=mix(.10,1.,smoothstep(.10,.42,x));
 // oil-film edge where the surface tips away
 float fr=pow(1.-n.z,1.5);col+=pow(pal(h+fr*1.5+.25),vec3(1.8))*fr*.45*smoothstep(.1,.5,x);
 col+=vec3(1.,.96,.9)*sp*(.2+.4*uHigh);
 col*=1.-.7*uSil*(1.-smoothstep(.6,.95,x));
 O=vec4(col,1);}`;
const viz: OriginalViz = {
  title: 'Nested Mind', fixedRate: 30, sub: 'Seven sizes of pattern fight over every pixel. Bass feeds the biggest, highs the smallest',
  setup(E) {
    const w = Math.round(E.W * .75 * E.tier.scale), h = Math.round(w * E.H / E.W); this.sr = [w, h];
    E.buffer('s', w, h); E.program('step', STEP.replace(/uHitP\.w\*\.75/, 'uHitP.w*.75')); E.program('ren', REN); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    const gl = E.gl;
    for (const t of [E.bufs.s.a, E.bufs.s.b]) { gl.bindTexture(gl.TEXTURE_2D, t.t); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.MIRRORED_REPEAT); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.MIRRORED_REPEAT); }
    this.first = true; this.w = new Float32Array(NS).fill(.5); this.hue = .0; this.flow = 0; this.n = 0;
  },
  frame(E, a, t, dt) {
    const gl = E.gl, B = [[44, 64], [34, 48], [25, 38], [17, 28], [10, 20], [4, 12], [0, 6]];
    for (let i = 0; i < NS; i++) { let s = 0; for (let k = B[i][0]; k < B[i][1]; k++) s += a.spec[k]; s /= B[i][1] - B[i][0]; s = Math.min(1.3, s * 1.7); if (i > 4) s = Math.max(s, a.kick * 1.2);
      this.w[i] += (s - this.w[i]) * (s > this.w[i] ? .4 : .08); }
    this.hue += dt * (.018 + .05 * a.mid) + a.hit * .035; this.flow += (a.kick - this.flow) * .3;
    let hp = [9, 9, 0, .1];
    if (a.hit > .45) { this.n++; const g = this.n * 2.39996, asp = E.W / E.H; hp = [Math.cos(g) * asp * .32, Math.sin(g) * .3, 1, .10 + .16 * a.hit]; }
    const reps = this.first ? 60 : 1;
    for (let i = 0; i < reps; i++) {
      gl.useProgram(E.progs.step.p); gl.uniform1fv(E.progs.step.loc.uW.l, this.w);
      E.pass('step', 's', { tS: 's' }, { uHitP: i ? [9, 9, 0, .1] : hp, uInit: this.first && i === 0 ? 1 : 0, uFlow: this.flow });
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, E.bufs.s.read.t); gl.generateMipmap(gl.TEXTURE_2D);
    }
    this.first = false;
    E.pass('ren', 'scn', { tS: 's' }, { uSR: this.sr, uHue: this.hue });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .5, uCA: .002, uThresh: .8 });
  },
};

export default viz;

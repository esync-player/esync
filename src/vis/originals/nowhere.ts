// GOING NOWHERE: "motion without movement". A torrent that streams across the screen while
// every stroke stays exactly where it is.
// Engine: line-integral convolution as a quadrature pair. Once per picture, noise is
// integrated along the streamlines of a vortex field against a windowed cosine and sine.
// That gives each pixel a local phase. A frame only adds an offset to that phase, so the eye
// sees flow and nothing travels. Neighbouring currents run in opposite directions.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FIELD = `uniform float uSeed;
float psi(vec2 p){float s=0.;for(int j=-1;j<=1;j++)for(int i=-2;i<=2;i++){
  vec2 c=vec2(i,j);vec2 o=vec2(hash(c+uSeed),hash(c+uSeed+9.))-.5;
  vec2 q=p-(c*vec2(.46,.44)+o*.26);float r=.17+.15*hash(c+uSeed+4.);
  s+=(mod(float(i+j)+20.,2.)<.5?1.:-1.)*exp(-dot(q,q)/(r*r))*(.6+.6*hash(c+uSeed+2.));}
 return s+.35*(noise(p*3.1+uSeed)-.5)+p.y*.35*sin(uSeed)+p.x*.2;}
void main(){vec2 p=(gl_FragCoord.xy/uRes-.5)*vec2(uRes.x/uRes.y,1);float e=.004;
 vec2 g=vec2(psi(p+vec2(e,0))-psi(p-vec2(e,0)),psi(p+vec2(0,e))-psi(p-vec2(0,e)))/(2.*e);
 O=vec4(normalize(vec2(g.y,-g.x)+1e-5),psi(p),length(g));}`;
const LIC = `uniform sampler2D tF;uniform float uSeed;
void main(){float S=uRes.y/720.,st=2.*S;vec2 cs=vec2(0);
 for(int k=0;k<2;k++){vec2 x=gl_FragCoord.xy;float sg=k==0?1.:-1.;
  for(int i=0;i<72;i++){vec2 v=texture(tF,x/uRes).xy;v=texture(tF,(x+v*sg*st*.5)/uRes).xy;
   float s=(float(i)+.5)*st*sg;float w=exp(-s*s/(S*S*62.*62.));
   x+=v*sg*st;
   float n=noise(x/(8.*S)+uSeed*31.)-.5;cs+=w*n*vec2(cos(s/S*TAU/104.),sin(s/S*TAU/104.));}}
 O=vec4(cs,texture(tF,gl_FragCoord.xy/uRes).zw);}`;
const SHOW = `uniform sampler2D tA,tB;uniform vec4 uPh;uniform float uWipe,uHueA,uHueB;
vec3 pal(float t){t=fract(t)*6.;float f=smoothstep(.3,.7,fract(t));int i=int(t);
 vec3 c[7];c[0]=vec3(1.,.02,.38);c[1]=vec3(1.,.42,.0);c[2]=vec3(.98,.85,.05);c[3]=vec3(.0,.82,.55);c[4]=vec3(.0,.5,1.);c[5]=vec3(.5,.08,.95);c[6]=c[0];
 return mix(c[i],c[i+1],f);}
vec3 look(sampler2D t,vec2 uv,float hue){vec4 a=texture(t,uv);float k=a.z*4.2+20.;float b=floor(k),f=fract(k);
 float dir=mod(b,2.)<.5?1.:-1.;int g=int(mod(b,4.));
 float th=atan(a.y,a.x)/TAU;float q=fract(th+dir*uPh[g]);
 // four-step asymmetric luminance (the order the "rotating snakes" illusion uses)
 vec3 c1=pal(hue+b*.17),c2=pal(hue+b*.17+.10);
 vec3 dk=c1*vec3(.16,.13,.22),md=c1,hi=mix(c2,vec3(1),.8),lo=c2;float e=.05;
 vec3 c=mix(dk,md,smoothstep(.2-e,.2+e,q));c=mix(c,hi,smoothstep(.5-e,.5+e,q));c=mix(c,lo,smoothstep(.72-e,.72+e,q));c=mix(c,dk,smoothstep(1.-2.*e,1.,q));
 float am=length(a.xy);c*=.75+.25*smoothstep(.1,1.1,am);
 float ed=min(f,1.-f)/max(4.2*a.w,.3);           // distance to the bank between two currents
 c*=smoothstep(.0,.0065,ed);c*=.72+.28*smoothstep(.0,.05,ed);return c;}
void main(){vec2 uv=gl_FragCoord.xy/uRes;
 // the next picture takes over current by current
 float z=texture(tB,uv).z*.35+.5+.12*(noise(uv*vec2(60.,34.))-.5),w=uWipe*2.4-.7;
 vec3 c=z<w?look(tB,uv,uHueB):look(tA,uv,uHueA);
 float ed=1.-smoothstep(0.,.035,abs(z-w));if(uWipe<1.)c=mix(c,vec3(1.,.95,.85),ed*.55);
 vec2 d=uv-.5;c*=1.-.5*dot(d,d);O=vec4(c,1);}`;
const viz: OriginalViz = {
  title: 'Going Nowhere',
  setup(E) { E.program('field', FIELD); E.program('lic', LIC); E.program('show', SHOW);
    const w = E.W * E.tier.scale, h = E.H * E.tier.scale; E.buffer('f', w, h); E.buffer('A', w, h); E.buffer('B', w, h);
    this.seed = 1; this.paint(E, 'A'); this.paint(E, 'B'); this.wipe = 1; this.ph = [0, 0, 0, 0]; this.v = [0, 0, 0, 0]; this.hA = 0; this.hB = 0; this.last = -9; },
  paint(E, n) { E.U = { uTime: 0 }; E.pass('field', 'f', {}, { uSeed: this.seed }); E.pass('lic', n, { tF: 'f' }, { uSeed: this.seed }); },
  frame(E, a, t, dt) {
    const U = E.U, live = Math.max(0, 1 - a.sil * 1.6);
    if (a.slam > .25 && t - this.last > 1.6 && this.wipe >= 1) {   // a big hit paints a new picture
      this.last = t; const x = E.bufs.A; E.bufs.A = E.bufs.B; E.bufs.B = x; this.hA = this.hB; this.hB += .29;
      this.seed += 1.37; this.paint(E, 'B'); E.U = U; this.wipe = 0;
    }
    this.wipe = Math.min(1, this.wipe + dt / .7);
    const want = [.35 + 2.1 * a.kick, .35 + 1.5 * a.mid, .35 + 1.9 * a.sub, .35 + 1.9 * a.high];
    for (let i = 0; i < 4; i++) { this.v[i] += (want[i] * live - this.v[i]) * Math.min(1, dt * 12); if (live < .02) this.v[i] = 0; this.ph[i] = (this.ph[i] + this.v[i] * dt) % 1; }
    E.pass('show', null, { tA: 'A', tB: 'B' }, { uPh: this.ph, uWipe: this.wipe, uHueA: this.hA, uHueB: this.hB });
  },
};

export default viz;

// LIVING CELLS: artificial life. Lenia is a continuous cousin of the Game of Life: every
// point on screen looks at a ring around itself, and if the amount of "life" in that
// ring is just right it grows, otherwise it fades. With three species whose rings feed
// and starve each other, soft creatures appear: they crawl, divide, swallow each other
// and leave glowing wakes. Nothing here is animated by hand; every shape is alive.
// Music: the bass widens the band of "just right" (more growth, blooms), mids shift
// what each species eats, kicks drop fresh spores that hatch, highs speed up time,
// silence lets the colony starve down to embers.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const STEP = `uniform sampler2D tA;uniform float uMu,uSig,uStp,uMix,uInit;uniform vec4 uSpore[4];
float bump(float r,float b,float w){return exp(-pow((r-b)/w,2.));}
void main(){ivec2 ip=ivec2(gl_FragCoord.xy);vec2 R=uRes;
 vec3 a=texelFetch(tA,ip,0).rgb;
 if(uInit>0.){vec2 p=gl_FragCoord.xy/R;float n=noise(p*vec2(R.x/R.y,1)*7.)*noise(p*13.+5.);
  float z=noise(p*vec2(R.x/R.y,1)*3.+11.);a=vec3(step(.5,n)*hash(p*91.)*step(z,.33),step(.5,n)*hash(p*57.)*step(.33,z)*step(z,.66),step(.5,n)*hash(p*33.)*step(.66,z));}
 vec3 U=vec3(0),S=vec3(0);
 const int K=9;
 for(int y=-K;y<=K;y++)for(int x=-K;x<=K;x++){float r=length(vec2(x,y))/float(K);if(r>1.||r==0.)continue;
  vec3 v=texelFetch(tA,ivec2(mod(vec2(ip+ivec2(x,y)),R)),0).rgb;
  vec3 k=vec3(bump(r,.5,.15),bump(r,.35,.12),bump(r,.7,.12));
  U+=k*v;S+=k;}
 U/=S;
 // each species feels a mix of the others: red eats green, green eats blue, blue eats red
 vec3 Ux=vec3(U.r*(1.-uMix)+U.g*uMix,U.g*(1.-uMix)+U.b*uMix,U.b*(1.-uMix)+U.r*uMix);
 vec3 mu=uMu+vec3(0,.012,-.01),sg=uSig*vec3(1.,.9,1.15);
 vec3 G=2.*exp(-(Ux-mu)*(Ux-mu)/(2.*sg*sg))-1.;
 G-=1.5*vec3(U.g+U.b,U.b+U.r,U.r+U.g)*step(.2,vec3(a.g+a.b,a.b+a.r,a.r+a.g));   // species crowd each other out
 G-=3.*max(0.,U.r+U.g+U.b-.4);   // overcrowding starves everyone, so it never fills into soup
 a=clamp(a+uStp*G,0.,1.);
 for(int i=0;i<4;i++){if(uSpore[i].z<=0.)continue;vec2 d=gl_FragCoord.xy-uSpore[i].xy*R;float q=length(d)/uSpore[i].z;
  if(q<1.){float c=uSpore[i].w;vec3 m=c<.5?vec3(1,0,0):c<1.5?vec3(0,1,0):vec3(0,0,1);a=max(a,m*hash(gl_FragCoord.xy+uTime)*step(.3,q*(1.-q)*4.));}}
 O=vec4(a,1);}`;
const TRAIL = `uniform sampler2D tA,tW;
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec3 a=texture(tA,uv).rgb,w=texture(tW,uv).rgb;O=vec4(max(a,w*.96),1);}`;
const SHOW = `uniform sampler2D tA,tW;uniform vec2 uAR;uniform float uHue;
void main(){vec2 uv=gl_FragCoord.xy/uRes,px=1./uAR;vec3 a=texture(tA,uv).rgb,w=texture(tW,uv).rgb;
 vec3 cR=vec3(1.,.15,.35),cG=vec3(.15,1.,.55),cB=vec3(.25,.45,1.);
 cR=mix(cR,vec3(1.,.55,.05),uHue);cB=mix(cB,vec3(.75,.2,1.),uHue);
 vec3 body=cR*a.r+cG*a.g+cB*a.b;
 // cell membranes: bright where the field changes fast
 vec3 gx=texture(tA,uv+vec2(px.x,0)).rgb-texture(tA,uv-vec2(px.x,0)).rgb,gy=texture(tA,uv+vec2(0,px.y)).rgb-texture(tA,uv-vec2(0,px.y)).rgb;
 float mem=length(gx)+length(gy);
 vec3 c=body*.6+(cR*w.r+cG*w.g+cB*w.b)*.2+(cR*length(vec2(gx.r,gy.r))+cG*length(vec2(gx.g,gy.g))+cB*length(vec2(gx.b,gy.b)))*.9;
 // nuclei: dense cores glow
 c+=body*smoothstep(.75,1.,max(a.r,max(a.g,a.b)))*1.2;
 O=vec4(c,1);}`;
const viz: OriginalViz = {
  title: 'Living Cells',
  setup(E) {
    const sw = Math.round(E.W * (E.tier.name === 'mobile' ? .22 : .3)), sh = Math.round(sw * E.H / E.W);
    this.ar = [sw, sh];
    E.buffer('a', sw, sh); E.buffer('w', sw, sh);
    E.program('step', STEP); E.program('trail', TRAIL); E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.first = true; this.seed = 71; this.hue = 0;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    const S = [];
    for (let i = 0; i < 4; i++) S.push(...(a.hit > .3 && i < 1 + (a.hit > .7 ? 2 : 0) ? [rnd(), rnd(), 10 + 10 * a.hit, Math.floor(rnd() * 3)] : [0, 0, 0, 0]));
    this.hue += ((a.cent > .5 ? 1 : 0) - this.hue) * dt * .3;
    E.pass('step', 'a', { tA: 'a' }, { uMu: .15 - .025 * a.sil, uSig: .0155 + .005 * a.sub, uStp: (.08 + .1 * a.high) * (1 - .5 * a.sil), uMix: .25 + .3 * a.mid, uInit: this.first ? 1 : 0, uSpore: S });
    this.first = false;
    E.pass('trail', 'w', { tA: 'a', tW: 'w' });
    E.pass('show', 'scn', { tA: 'a', tW: 'w' }, { uAR: this.ar, uHue: this.hue });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .7, uCA: E.tier.post > 1 ? .008 : 0, uThresh: .7 });
  },
};

export default viz;

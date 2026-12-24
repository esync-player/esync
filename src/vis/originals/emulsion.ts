// OIL EMULSION: two liquids that refuse to mix, oil and dyed water, shaken by the music.
// Left alone they separate the way real oil and water do: tiny droplets merge into
// blobs, blobs into rivers (this is called spinodal decomposition), with glossy rims.
// Engine: the Cahn-Hilliard equation (the physics of unmixing; it needs a Laplacian of
// a Laplacian, so two passes per step), carried along by a swirling flow. A second,
// passive dye layer rides on top so the water carries colour that keeps changing.
// Music: the bass shakes the flow (stirring breaks the rivers back into droplets),
// kicks squirt in new oil, mids twist the flow, highs make the rims sparkle.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const MU = `uniform sampler2D tC;uniform float uG;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;float c=texture(tC,uv).x;
 float l=texture(tC,uv+vec2(px.x,0)).x+texture(tC,uv-vec2(px.x,0)).x+texture(tC,uv+vec2(0,px.y)).x+texture(tC,uv-vec2(0,px.y)).x-4.*c;
 O=vec4(c*c*c-c-uG*l,0,0,1);}`;
const STEP = `uniform sampler2D tC,tM;uniform float uH,uFlow,uTw,uInit;uniform vec4 uSq[3];
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;vec2 p=uv*vec2(uRes.x/uRes.y,1);
 float e=.02,t=uTime*.2;vec2 q=p*2.;
 vec2 v=vec2(noise(q+vec2(0,e)+t)-noise(q-vec2(0,e)+t),-(noise(q+vec2(e,0)+t)-noise(q-vec2(e,0)+t)))/(2.*e);
 v=rot(uTw)*v*uFlow;
 vec4 s=texture(tC,uv-v*px);
 float lm=texture(tM,uv+vec2(px.x,0)).x+texture(tM,uv-vec2(px.x,0)).x+texture(tM,uv+vec2(0,px.y)).x+texture(tM,uv-vec2(0,px.y)).x-4.*texture(tM,uv).x;
 float c=s.x+uH*lm;
 // dye: water picks up the hue of where it is, slowly
 float dye=s.y;
 if(uInit>0.){c=(hash(gl_FragCoord.xy)-.5)*.2-.15;dye=noise(p*2.);}
 for(int i=0;i<3;i++){if(uSq[i].z<=0.)continue;float d=length(p-uSq[i].xy*vec2(uRes.x/uRes.y,1));
  if(d<uSq[i].z){c=1.;dye=uSq[i].w;}}
 dye=mix(dye,fract(noise(p*1.5+uTime*.05)+uTime*.02),.002);
 O=vec4(clamp(c,-1.2,1.2),dye,0,1);}`;
const SHOW = `uniform sampler2D tC;uniform vec2 uCR;uniform float uHue;
vec3 hsv(float h,float s,float v){vec3 k=clamp(abs(fract(h+vec3(0,2,1)/3.)*6.-3.)-1.,0.,1.);return v*mix(vec3(1),k,s);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,px=1./uCR;vec2 s=texture(tC,uv).xy;
 float c=s.x;
 vec2 g=vec2(texture(tC,uv+vec2(px.x,0)).x-texture(tC,uv-vec2(px.x,0)).x,texture(tC,uv+vec2(0,px.y)).x-texture(tC,uv-vec2(0,px.y)).x);
 float oil=smoothstep(-.15,.15,c);
 vec3 water=hsv(fract(s.y*.6+uHue),.85,.55);
 vec3 oilc=hsv(fract(s.y*.4+uHue+.5),.9,.95);
 vec3 col=mix(water,oilc,oil);
 // glossy dome on the oil and a bright rim at the interface
 vec3 n=normalize(vec3(-g*6.,1.));
 col+=vec3(1.,.96,.9)*pow(max(dot(reflect(vec3(0,0,-1),n),normalize(vec3(-.4,.5,1.))),0.),40.)*oil*.9;
 col+=hsv(fract(uHue+.25),.5,1.)*smoothstep(.2,1.,length(g))*(.5+uHigh);
 col*=1.-.25*(1.-oil)*smoothstep(.0,.6,length(g));
 O=vec4(col*(1.-.5*uSil),1);}`;
const viz: OriginalViz = {
  title: 'Oil Emulsion', fixedRate: 60, // simulation steps per frame were tuned at 60 frames a second
  setup(E) {
    const s = E.tier.name === 'mobile' ? .3 : .42;
    this.cr = [Math.round(E.W * s), Math.round(E.H * s)];
    E.buffer('c', this.cr[0], this.cr[1]); E.buffer('m', this.cr[0], this.cr[1]);
    E.program('mu', MU); E.program('step', STEP); E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.first = true; this.seed = 41; this.hue = 0; this.tw = 0;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    const S = []; for (let i = 0; i < 3; i++) S.push(...(a.hit > .3 && i < (a.hit > .7 ? 2 : 1) ? [rnd(), rnd(), .03 + .06 * a.hit, rnd()] : [0, 0, 0, 0]));
    this.hue += dt * (.015 + .04 * a.cent);
    this.tw += dt * (a.mid - .4) * 1.5;
    const n = E.tier.name === 'mobile' ? 8 : 16;
    for (let i = 0; i < n; i++) {
      E.pass('mu', 'm', { tC: 'c' }, { uG: 1.5 });
      E.pass('step', 'c', { tC: 'c', tM: 'm' }, { uH: .011, uFlow: (.4 + 4 * a.sub * a.sub + 3 * a.kick) / n, uTw: this.tw, uInit: this.first ? 1 : 0, uSq: i ? new Array(12).fill(0) : S });
      this.first = false;
    }
    E.pass('show', 'scn', { tC: 'c' }, { uCR: this.cr, uHue: this.hue });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .6, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .95 });
  },
};

export default viz;

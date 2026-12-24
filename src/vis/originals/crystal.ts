// LIQUID CRYSTAL: the screen is a thin cell of liquid crystal between crossed polarisers,
// as seen through a polarising microscope. Rod-shaped molecules line up with their
// neighbours; where they can't agree they form defects, and the light that gets through
// paints them as rainbow "schlieren" brushes radiating from each defect point.
// Engine: the molecule direction is stored as a doubled-angle vector (so a rod pointing
// left equals one pointing right) and relaxes toward its neighbours every frame; the
// colour is real birefringence: the transmitted brightness sin^2(2*angle) times the
// thin-plate interference colour for the local cell thickness (Michel-Levy colours).
// Music: kicks scramble a disc of molecules (new defects burst out, then anneal), the
// bass swells the cell thickness (colours climb the interference orders), mids rotate
// an aligning field, the polarisers turn slowly with the bars so the brushes sweep.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const DIR = `uniform sampler2D tD;uniform vec4 uKk[3];uniform float uField,uFieldK,uInit;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;vec2 p=uv*vec2(uRes.x/uRes.y,1);
 vec2 q=texture(tD,uv).xy;
 if(uInit>0.){float a=noise(p*5.)*TAU*2.+noise(p*13.)*3.;q=vec2(cos(2.*a),sin(2.*a));}
 vec2 s=texture(tD,uv+vec2(px.x,0)).xy+texture(tD,uv-vec2(px.x,0)).xy+texture(tD,uv+vec2(0,px.y)).xy+texture(tD,uv-vec2(0,px.y)).xy;
 vec2 d=texture(tD,uv+px).xy+texture(tD,uv-px).xy+texture(tD,uv+vec2(px.x,-px.y)).xy+texture(tD,uv-vec2(px.x,-px.y)).xy;
 q=mix(q,s*.25*.8+d*.25*.2,.6);
 // a gently rotating aligning field (like an electric field on the cell)
 q+=vec2(cos(2.*uField),sin(2.*uField))*uFieldK;
 for(int i=0;i<3;i++){if(uKk[i].z<=0.)continue;vec2 k=p-uKk[i].xy*vec2(uRes.x/uRes.y,1);
  if(length(k)<uKk[i].z){float a=atan(k.y,k.x)*uKk[i].w+hash(gl_FragCoord.xy)*.3;q=vec2(cos(2.*a),sin(2.*a));}}
 float l=length(q);q=l>1e-4?q/l:vec2(1,0);
 O=vec4(q,0,1);}`;
const SHOW = `uniform sampler2D tD;uniform float uPol,uThick;
float tf(float r,float lam){return .5-.5*cos(TAU*r/lam);}
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec2 p=uv*vec2(uRes.x/uRes.y,1);
 vec2 q=texture(tD,uv).xy;float th=.5*atan(q.y,q.x);
 float b=sin(2.*(th-uPol));b*=b;
 // retardation (nm): a wedge plus waves of cell thickness
 float R=uThick*(380.+520.*noise(p*1.3+uTime*.05)+260.*noise(p*3.1-uTime*.03));
 vec3 c=vec3(tf(R,640.)+tf(R,600.),tf(R,540.)+tf(R,510.),tf(R,460.)+tf(R,430.))*.5;
 c=pow(c,vec3(1.4))*1.5;
 vec3 col=c*b*1.6;
 col+=vec3(.02,.015,.03);
 O=vec4(col*(1.-.5*uSil),1);}`;
const viz: OriginalViz = {
  title: 'Liquid Crystal', fixedRate: 60, // simulation steps per frame were tuned at 60 frames a second
  setup(E) {
    const s = E.tier.name === 'mobile' ? .35 : .5;
    E.buffer('d', E.W * s, E.H * s);
    E.program('dir', DIR); E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.first = true; this.k = []; this.seed = 17; this.thick = 1; this.field = 0;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    const K = [];
    if (a.hit > .25) this.k.push([rnd(), rnd(), .12 + .25 * a.hit, [1, -1, 2, -2][Math.floor(rnd() * 4)]]);
    for (let i = 0; i < 3; i++) K.push(...(this.k[i] || [0, 0, 0, 0]));
    this.k = this.k.slice(3);
    this.thick += ((.8 + .9 * a.sub) - this.thick) * Math.min(1, dt * 3);
    this.field += dt * (.1 + .6 * a.mid);
    const it = E.tier.name === 'mobile' ? 2 : 4;
    for (let i = 0; i < it; i++) {
      E.pass('dir', 'd', { tD: 'd' }, { uKk: i ? [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] : K, uField: this.field, uFieldK: .004 * a.mid, uInit: this.first ? 1 : 0 });
      this.first = false;
    }
    E.pass('show', 'scn', { tD: 'd' }, { uPol: a.beats * .04 + t * .05, uThick: this.thick });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .6, uCA: 0, uThresh: .9 });
  },
};

export default viz;

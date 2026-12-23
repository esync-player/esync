// INK MARBLING (suminagashi / ebru): inks floating on a bath, moved by the exact marbling
// transforms. A drop of radius r at c pushes every point outward:
//   p -> c + (p-c) * sqrt(1 + r^2/|p-c|^2)
// and a comb tine drawn along m displaces points by  a*l/(d+l) * m  (d = distance to the
// tine). The bath is a feedback texture; each frame applies the inverse transforms and
// resamples with Catmull-Rom so the ink lines stay sharp.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const INK = `uniform sampler2D tInk;uniform vec4 uDrop[6];uniform vec3 uDropCol[6];uniform vec4 uComb;uniform float uWave;
vec4 cr(vec2 uv){ // Catmull-Rom 4x4
 vec2 sz=uRes,p=uv*sz-.5,f=fract(p),i=floor(p);
 vec4 wx0=vec4(-.5,1.5,-1.5,.5),c=vec4(0);
 vec2 f2=f*f,f3=f2*f;
 vec4 wx=vec4(-.5*f3.x+f2.x-.5*f.x,1.5*f3.x-2.5*f2.x+1.,-1.5*f3.x+2.*f2.x+.5*f.x,.5*f3.x-.5*f2.x);
 vec4 wy=vec4(-.5*f3.y+f2.y-.5*f.y,1.5*f3.y-2.5*f2.y+1.,-1.5*f3.y+2.*f2.y+.5*f.y,.5*f3.y-.5*f2.y);
 for(int y=0;y<4;y++)for(int x=0;x<4;x++){ivec2 q=clamp(ivec2(i)+ivec2(x-1,y-1),ivec2(0),ivec2(sz)-1);c+=texelFetch(tInk,q,0)*wx[x]*wy[y];}
 return c;}
void main(){float asp=uRes.x/uRes.y;vec2 p=gl_FragCoord.xy/uRes.y;
 // comb: parallel tines along direction m, spaced uComb.y apart, wavy for feathering
 vec2 m=vec2(cos(uComb.x),sin(uComb.x)),nr=vec2(-m.y,m.x);
 float across=dot(p,nr)+uWave*.03*sin(dot(p,m)*14.+uTime);
 float d=abs(fract(across/uComb.y+uComb.w)-.5)*uComb.y;
 float lam=.035;
 p-=m*uComb.z*lam/(d+lam);
 // drops (inverse): pull the old picture inward; inside the drop is fresh ink
 vec3 fresh=vec3(-1);
 for(int i=0;i<6;i++){float r=uDrop[i].z;if(r<=0.)continue;vec2 c=uDrop[i].xy*vec2(asp,1);vec2 d2=p-c;float l2=dot(d2,d2);
  if(l2<r*r){fresh=uDropCol[i];p=c;}else p=c+d2*sqrt(1.-r*r/l2);}
 vec4 o=cr(p/vec2(asp,1));
 if(fresh.x>=0.)o=vec4(fresh,1);
 O=vec4(clamp(o.rgb,0.,1.2),1);}`;
const SHOW = `uniform sampler2D tInk;
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5;
 vec3 c=texture(tInk,uv).rgb;
 // a faint wet sheen and paper grain
 float g=hash(gl_FragCoord.xy*.73)*.03-.015;
 c+=g;c*=1.-.5*dot(d,d);
 O=vec4(pow(max(c,0.),vec3(1./1.08)),1);}`;
const viz: OriginalViz = {
  title: 'Ink Marbling',
  setup(E) {
    E.buffer('ink', E.W * Math.min(1, E.tier.scale + .2), E.H * Math.min(1, E.tier.scale + .2));
    E.program('ink', INK); E.program('show', SHOW);
    this.seed = 11; this.pending = []; this.ci = 0; this.combPh = 0;
    // brand inks: crimson, titanium white, gunmetal, deep rose, on an obsidian bath
    this.inks = [[.85, .02, .14], [.95, .95, .96], [.16, .17, .2], [.55, .05, .12], [.95, .95, .96], [.85, .02, .14], [.4, .42, .46]];
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    const asp = E.W / E.H;
    // kicks drop ink (spread over a few frames so it blooms); several kicks at the same spot
    // make rings. Highs spatter tiny drops.
    if (a.hit > .2 || (rnd() < a.mid * .04)) {
      const same = this.last && rnd() < .55, x = same ? this.last[0] : .12 + .76 * rnd(), y = same ? this.last[1] : .12 + .76 * rnd();
      this.last = [x, y];
      const R = (.12 + .17 * a.hit) * (same ? .8 : 1), col = this.inks[this.ci++ % this.inks.length];
      for (let k = 0; k < 6; k++) this.pending.push({ x, y, r: R / Math.sqrt(6), col, at: k });
    }
    if (rnd() < a.high * .35) { const col = this.inks[Math.floor(rnd() * 3)]; for (let k = 0; k < 3; k++) this.pending.push({ x: rnd(), y: rnd(), r: (.006 + .012 * rnd()), col, at: 0 }); }
    const now = this.pending.filter(p => p.at <= 0).slice(0, 6); this.pending = this.pending.filter(p => !now.includes(p)); this.pending.forEach(p => p.at--);
    const D = [], C = [];
    for (let i = 0; i < 6; i++) { const p = now[i]; D.push(p ? p.x : 0, p ? p.y : 0, p ? p.r : 0, 0); C.push(...(p ? p.col : [0, 0, 0])); }
    // the comb follows the mids; it turns 90 degrees every two bars
    const ang = Math.floor(a.beats / 8) * Math.PI / 2 + .35;
    const comb = [ang, .1 + .05 * Math.sin(t * .2), a.mid * .018 * (1 - a.sil), (this.combPh += dt * .01) % 1];
    if (this.first === undefined) { this.first = 1;
      // seed the bath with a few rings so the first frame is already marbled
      for (let k = 0; k < 26; k++) { const x = .1 + .8 * rnd(), y = .1 + .8 * rnd(); for (let j = 0; j < 4; j++) this.pending.push({ x, y, r: .1 + .06 * rnd(), col: this.inks[(k + j) % this.inks.length], at: k * 0 + j }); }
      for (let k = 0; k < 40; k++) { const P = this.pending.splice(0, 6); const D2 = [], C2 = []; for (let i = 0; i < 6; i++) { const p = P[i]; D2.push(p ? p.x : 0, p ? p.y : 0, p ? p.r : 0, 0); C2.push(...(p ? p.col : [0, 0, 0])); }
        E.pass('ink', 'ink', { tInk: 'ink' }, { uDrop: D2, uDropCol: C2, uComb: [k % 2 ? 0 : 1.57, .12, k > 20 ? .02 : 0, 0], uWave: .5 }); } this.pending = []; }
    E.pass('ink', 'ink', { tInk: 'ink' }, { uDrop: D, uDropCol: C, uComb: comb, uWave: a.mid });
    E.pass('show', null, { tInk: 'ink' });
  },
};

export default viz;

// LIGHTNING TREE: Lichtenberg figures, the branching scars that high voltage burns into
// acrylic, grown live in colour. Each kick fires a new discharge from where it lands; it
// forks and races outward, glows white-hot, cools to a coloured ember and fades, while
// the next ones grow through the gaps.
// Engine: the dielectric breakdown model, the physics behind real lightning shapes, in
// its fast "charge" form: every cell of a tree is a charge, the electric potential at
// each candidate cell next to the tree is the sum of their contributions, and one
// candidate breaks down at a time with a chance proportional to potential^eta. That one
// rule makes tips race ahead and side branches starve: true fractal lightning. The trees
// live on a coarse grid on the CPU; the GPU draws the glow, heat and colour.
// Music: kicks fire new trees (bigger hits fire several), the bass makes bolts grow
// faster, highs lower eta (bushier, fizzier branching), each tree takes the colour of the
// moment it was born.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const SHOW = `uniform sampler2D tT;uniform vec2 uTR;uniform float uNow,uLife;
vec3 hsv(float h,float s,float v){vec3 k=clamp(abs(fract(h+vec3(0,2,1)/3.)*6.-3.)-1.,0.,1.);return v*mix(vec3(1),k,s);}
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec2 g=uv*uTR;
 vec3 c=vec3(0);
 ivec2 b=ivec2(g);
 for(int y=-2;y<=2;y++)for(int x=-2;x<=2;x++){ivec2 q=b+ivec2(x,y);vec4 s=texelFetch(tT,q,0);if(s.x<.5)continue;
  // s: x on, y birth time, z hue, w tree birth
  float age=uNow-s.y,life=uNow-s.w;float fade=smoothstep(uLife,uLife*.4,life);
  vec2 d=g-(vec2(q)+.5);float r2=dot(d,d);
  float core=exp(-r2*6.),glow=exp(-r2*.6);
  vec3 hot=mix(vec3(1.,.97,.95),hsv(s.z,.85,1.),smoothstep(0.,.6,age));
  c+=hot*fade*(core*(.6+1.8*exp(-age*4.))+glow*.05*(1.+3.*exp(-age*3.)));}
 c+=vec3(.012,.01,.025);
 O=vec4(c,1);}`;
const viz: OriginalViz = {
  title: 'Lightning Tree', fixedRate: 60, // simulation steps per frame were tuned at 60 frames a second
  setup(E) {
    const gw = E.tier.name === 'mobile' ? 150 : 220;
    this.gw = gw; this.gh = Math.round(gw * E.H / E.W);
    this.grid = new Float32Array(this.gw * this.gh * 4);
    this.occ = new Int32Array(this.gw * this.gh).fill(-1);
    const gl = E.gl;
    this.tex = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, this.tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, this.gw, this.gh, 0, gl.RGBA, gl.FLOAT, null);
    E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.seed = 13; this.now = 0; this.first = true; this.trees = []; this.life = 3.5;
  },
  rnd() { return (this.seed = (this.seed * 16807) % 2147483647) / 2147483647; },
  newTree(x, y, hue) {
    const T = { id: this.trees.length ? this.trees[this.trees.length - 1].id + 1 : 0, born: this.now, hue, cells: [], cand: new Map() };
    this.trees.push(T); this.addCell(T, x, y);
  },
  addCell(T, x, y) {
    const { gw, gh } = this, i = y * gw + x;
    if (this.occ[i] >= 0) return;
    this.occ[i] = T.id; T.cells.push([x, y]);
    this.grid.set([1, this.now, T.hue, T.born], i * 4);
    T.cand.delete(i);
    // the new charge changes every candidate's potential: phi += 1 - R/r
    for (const [k, c] of T.cand) { const dx = c.x - x, dy = c.y - y; c.phi += 1 - .5 / Math.sqrt(dx * dx + dy * dy); }
    for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
      const nx = x + dx, ny = y + dy; if (nx < 0 || ny < 0 || nx >= gw || ny >= gh) continue;
      const j = ny * gw + nx; if (this.occ[j] >= 0 || T.cand.has(j)) continue;
      let phi = 0; for (const [cx, cy] of T.cells) { const ex = nx - cx, ey = ny - cy; phi += 1 - .5 / Math.sqrt(ex * ex + ey * ey); }
      T.cand.set(j, { x: nx, y: ny, phi });
    }
  },
  grow(T, eta) {
    if (!T.cand.size) return;
    let lo = Infinity, hi = -Infinity; for (const c of T.cand.values()) { lo = Math.min(lo, c.phi); hi = Math.max(hi, c.phi); }
    const span = Math.max(hi - lo, 1e-6); let sum = 0; const w = [];
    for (const c of T.cand.values()) { const p = Math.pow((c.phi - lo) / span, eta); w.push([c, p]); sum += p; }
    let r = this.rnd() * sum; for (const [c, p] of w) { r -= p; if (r <= 0) { this.addCell(T, c.x, c.y); return; } }
  },
  frame(E, a, t, dt) {
    this.now += dt;
    const n = this.first ? 2 : a.hit > .25 ? (a.hit > .75 ? 2 : 1) : 0;
    for (let i = 0; i < n; i++) this.newTree(Math.floor(this.gw * (.15 + .7 * this.rnd())), Math.floor(this.gh * (.15 + .7 * this.rnd())), (t * .05 + this.rnd() * .6) % 1);
    this.first = false;
    // retire old trees and free their cells
    for (const T of this.trees) if (this.now - T.born > this.life && !T.dead) {
      T.dead = true; for (const [x, y] of T.cells) { const i = y * this.gw + x; if (this.occ[i] === T.id) { this.occ[i] = -1; this.grid[i * 4] = 0; } }
    }
    this.trees = this.trees.filter(T => !T.dead);
    const eta = 4.2 - 1.6 * a.high, k = Math.round((E.tier.name === 'mobile' ? 6 : 10) * (1 + 2 * a.sub));
    for (const T of this.trees) { const g = this.now - T.born < 2.2 ? k : 0; for (let i = 0; i < g && T.cells.length < 1500; i++) this.grow(T, eta); }
    const gl = E.gl; gl.bindTexture(gl.TEXTURE_2D, this.tex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, this.gw, this.gh, gl.RGBA, gl.FLOAT, this.grid);
    E.pass('show', 'scn', { tT: this.tex }, { uTR: [this.gw, this.gh], uNow: this.now, uLife: this.life });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: 1.2, uCA: E.tier.post > 1 ? .008 : 0, uThresh: .55 });
  },
};

export default viz;

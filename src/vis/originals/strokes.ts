// Geometry support for the engine: custom vertex/fragment programs drawn with blending into
// a named buffer, plus a soft-edged stroke batch (bolts, fountains, tentacles).
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import { Engine } from "./engine";
Engine.prototype.geoProgram = function (name, vs, fs) {
  const gl = this.gl, H = '#version 300 es\nprecision highp float;\n';
  const mk = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, H + s); gl.compileShader(o);
    if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error(name + ': ' + gl.getShaderInfoLog(o)); return o; };
  const p = gl.createProgram(); gl.attachShader(p, mk(gl.VERTEX_SHADER, vs)); gl.attachShader(p, mk(gl.FRAGMENT_SHADER, fs)); gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(name + ': ' + gl.getProgramInfoLog(p));
  this.geo = this.geo || {}; this.geo[name] = { p, vao: gl.createVertexArray(), vbo: gl.createBuffer() };
};
/** Draw interleaved triangles over the current contents of `target` (no swap).
 *  layout: [[attribName, size], ...]; blend: 'add' or 'over' (premultiplied). */
Engine.prototype.drawGeo = function (name, target, data, nVerts, layout, blend, uni = {}) {
  if (!nVerts) return;
  const gl = this.gl, G = this.geo[name], b = this.bufs[target];
  gl.useProgram(G.p); gl.bindFramebuffer(gl.FRAMEBUFFER, b.read.fb); gl.viewport(0, 0, b.w, b.h);
  gl.bindVertexArray(G.vao); gl.bindBuffer(gl.ARRAY_BUFFER, G.vbo); gl.bufferData(gl.ARRAY_BUFFER, data, gl.STREAM_DRAW);
  const st = layout.reduce((s, l) => s + l[1], 0) * 4; let off = 0;
  for (const [n, s] of layout) { const l = gl.getAttribLocation(G.p, n); if (l >= 0) { gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, s, gl.FLOAT, false, st, off); } off += s * 4; }
  for (const [k, v] of Object.entries(uni)) { const l = gl.getUniformLocation(G.p, k); if (l) typeof v === 'number' ? gl.uniform1f(l, v) : gl['uniform' + v.length + 'fv'](l, v); }
  gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, blend === 'add' ? gl.ONE : gl.ONE_MINUS_SRC_ALPHA);
  gl.drawArrays(gl.TRIANGLES, 0, nVerts);
  gl.disable(gl.BLEND); gl.bindVertexArray(null);
};
/** Batch of soft strokes in screen units (y up, height = 1, x = 0..aspect). */
export class Strokes {
  constructor(E, max) { this.E = E; this.max = max * 6; this.d = new Float32Array(this.max * 7); this.n = 0;
    E.geoProgram('stroke', `in vec2 aP;in vec4 aC;in float aS;out vec4 vC;out float vS;uniform float uAsp;
void main(){vC=aC;vS=aS;gl_Position=vec4(aP.x/uAsp*2.-1.,aP.y*2.-1.,0,1);}`,
    `in vec4 vC;in float vS;out vec4 O;uniform float uCore;
void main(){float x=abs(vS);float g=max(0.,1.-x);float body=smoothstep(1.,.55,x);O=vec4(vC.rgb*mix(body,g*g+pow(g,8.)*2.,uCore),vC.a*body);}`); }
  v(x, y, c, k, a, s) { const o = this.n++ * 7, d = this.d; d[o] = x; d[o + 1] = y; d[o + 2] = c[0] * k; d[o + 3] = c[1] * k; d[o + 4] = c[2] * k; d[o + 5] = a; d[o + 6] = s; }
  /** pts: array of {x,y,w,c,k,a} joined with shared (mitred) normals. */
  line(pts) {
    let px, py; const L = pts.length;
    for (let i = 0; i < L; i++) {
      const a = pts[Math.max(0, i - 1)], b = pts[Math.min(L - 1, i + 1)], q = pts[i];
      let nx = -(b.y - a.y), ny = b.x - a.x; const l = Math.hypot(nx, ny) || 1; nx = nx / l * q.w; ny = ny / l * q.w;
      if (i && this.n + 6 <= this.max) { const p = pts[i - 1];
        this.v(p.x + px, p.y + py, p.c, p.k, p.a, 1); this.v(p.x - px, p.y - py, p.c, p.k, p.a, -1); this.v(q.x + nx, q.y + ny, q.c, q.k, q.a, 1);
        this.v(q.x + nx, q.y + ny, q.c, q.k, q.a, 1); this.v(p.x - px, p.y - py, p.c, p.k, p.a, -1); this.v(q.x - nx, q.y - ny, q.c, q.k, q.a, -1); }
      px = nx; py = ny;
    }
  }
  flush(target, blend, core) { this.E.drawGeo('stroke', target, this.d.subarray(0, this.n * 7), this.n, [['aP', 2], ['aC', 4], ['aS', 1]], blend, { uAsp: this.E.W / this.E.H, uCore: core }); this.n = 0; }
}

// The engine behind eSync's own visualizers: a small multi-pass WebGL2 graph with
// ping-pong buffers, quality tiers and one shared block of audio values.
// Each visualizer is { title, setup(E), frame(E, audio, time, dt) }.
//
// Portability: GLSL ES 3.00 only (runs on ANGLE/D3D, Metal and GLES3), highp
// coordinates, half-float buffers where the device can render to them and plain
// 8-bit buffers where it can't.
import type { AudioFrame } from "./dsp";

export interface Tier {
  name: "desktop" | "mobile";
  /** Fraction of the screen's pixels the scene is drawn at. */
  scale: number;
  /** Simulation grid size factor. */
  sim: number;
  /** Solver iteration factor. */
  iter: number;
  /** Ray-march step factor. */
  steps: number;
  /** Post-processing level (1 = bloom only, 2 = bloom + chromatic fringe). */
  post: number;
}

export const TIERS: Record<Tier["name"], Tier> = {
  desktop: { name: "desktop", scale: 1.0, sim: 1.0, iter: 1.0, steps: 1.0, post: 2 },
  mobile: { name: "mobile", scale: 0.7, sim: 0.45, iter: 0.4, steps: 0.5, post: 1 },
};

export interface OriginalViz {
  title: string;
  /** Light paper look (dark captions). */
  light?: boolean;
  /** One-line description. */
  sub?: string;
  /** Simulation steps a second it was tuned for: frame() runs at this rate and the last
   *  picture stays on screen between steps. Unset: one step per screen frame. */
  fixedRate?: number;
  /** Loads anything setup() needs first, such as fonts. Awaited once before setup. */
  prepare?(): Promise<void>;
  setup(E: Engine): void;
  frame(E: Engine, a: AudioFrame, t: number, dt: number): void;
}

const GLSL_HEAD = `#version 300 es
precision highp float;
precision highp sampler2D;
uniform vec2 uRes;      // size of the target being drawn
uniform vec2 uScreen;   // size of the final screen
uniform float uTime, uDt;
// shared audio block (see dsp.ts): every visualizer gets the same meaning
uniform float uKick, uHit, uSub, uMid, uHigh, uCent, uPhase, uSil, uBeats;
uniform float uTier;    // 0 desktop, 1 mobile
out vec4 O;
#define PI 3.14159265
#define TAU 6.2831853
float hash(vec2 p){vec3 p3=fract(vec3(p.xyx)*.1031);p3+=dot(p3,p3.yzx+33.33);return fract((p3.x+p3.y)*p3.z);}
float hash1(float n){return fract(sin(n*12.9898)*43758.5453);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
`;
const VS = `#version 300 es
void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}`;

interface Target {
  t: WebGLTexture;
  fb: WebGLFramebuffer;
  w: number;
  h: number;
}
export interface PingPong {
  a: Target;
  b: Target;
  w: number;
  h: number;
  /** Last result. */
  readonly read: Target;
  /** Where the next pass writes. */
  readonly write: Target;
  swap(): void;
}
interface Program {
  p: WebGLProgram;
  loc: Record<string, { l: WebGLUniformLocation; t: number; s: number }>;
  /** Geometry programs (see draw): their vertex array and buffer. */
  geo: { vao: WebGLVertexArrayObject; vbo: WebGLBuffer; stride: number } | null;
}
type Uniform = number | number[];

export class Engine {
  readonly gl: WebGL2RenderingContext;
  readonly tier: Tier;
  /** Can render to half-float buffers. */
  readonly half: boolean;
  W = 1;
  H = 1;
  progs: Record<string, Program> = {};
  bufs: Record<string, PingPong> = {};
  audioTex: WebGLTexture | null = null;
  private U: Record<string, Uniform> = {};
  private owned: { tex: WebGLTexture[]; fb: WebGLFramebuffer[]; prog: WebGLProgram[]; sh: WebGLShader[]; vao: WebGLVertexArrayObject[]; vbo: WebGLBuffer[] } = { tex: [], fb: [], prog: [], sh: [], vao: [], vbo: [] };
  private specBytes = new Uint8Array(64);

  constructor(gl: WebGL2RenderingContext, tier: Tier, w: number, h: number) {
    this.gl = gl;
    this.tier = tier;
    this.half = !!(gl.getExtension("EXT_color_buffer_half_float") || gl.getExtension("EXT_color_buffer_float"));
    gl.getExtension("OES_texture_float_linear");
    this.W = w;
    this.H = h;
  }

  /** vs: optional vertex shader body for geometry programs (see draw); attrs: [[name, size], ...]. */
  program(name: string, body: string, vs?: string, attrs?: [string, number][]) {
    const gl = this.gl;
    const mk = (type: number, src: string) => {
      const o = gl.createShader(type)!;
      gl.shaderSource(o, src);
      gl.compileShader(o);
      if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error(`${name}: ${gl.getShaderInfoLog(o)}`);
      this.owned.sh.push(o);
      return o;
    };
    const p = gl.createProgram()!;
    gl.attachShader(p, mk(gl.VERTEX_SHADER, vs ? GLSL_HEAD.replace("out vec4 O;", "") + vs : VS));
    gl.attachShader(p, mk(gl.FRAGMENT_SHADER, GLSL_HEAD + body));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(`${name}: ${gl.getProgramInfoLog(p)}`);
    this.owned.prog.push(p);
    const n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) as number;
    const loc: Program["loc"] = {};
    for (let i = 0; i < n; i++) {
      const u = gl.getActiveUniform(p, i);
      const l = u && gl.getUniformLocation(p, u.name);
      if (u && l) loc[u.name.replace("[0]", "")] = { l, t: u.type, s: u.size };
    }
    let geo: Program["geo"] = null;
    if (attrs) {
      const vao = gl.createVertexArray()!;
      const vbo = gl.createBuffer()!;
      this.owned.vao.push(vao);
      this.owned.vbo.push(vbo);
      geo = { vao, vbo, stride: attrs.reduce((n, a) => n + a[1], 0) };
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
      let off = 0;
      for (const [an, sz] of attrs) {
        const l = gl.getAttribLocation(p, an);
        if (l >= 0) {
          gl.enableVertexAttribArray(l);
          gl.vertexAttribPointer(l, sz, gl.FLOAT, false, geo.stride * 4, off * 4);
        }
        off += sz;
      }
      gl.bindVertexArray(null);
    }
    this.progs[name] = { p, loc, geo };
  }

  private tex(w: number, h: number, half: boolean): Target {
    const gl = this.gl;
    const t = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, t);
    const f = half && this.half;
    gl.texImage2D(gl.TEXTURE_2D, 0, f ? gl.RGBA16F : gl.RGBA8, w, h, 0, gl.RGBA, f ? gl.HALF_FLOAT : gl.UNSIGNED_BYTE, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    const fb = gl.createFramebuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    this.owned.tex.push(t);
    this.owned.fb.push(fb);
    return { t, fb, w, h };
  }

  /** A ping-pong buffer: .read is the last result; pass() writes .write then swaps. */
  buffer(name: string, w: number, h: number, half = true): PingPong {
    w = Math.max(8, Math.round(w));
    h = Math.max(8, Math.round(h));
    const b = {
      a: this.tex(w, h, half),
      b: this.tex(w, h, half),
      w,
      h,
      get read() {
        return this.a;
      },
      get write() {
        return this.b;
      },
      swap() {
        const t = this.a;
        this.a = this.b;
        this.b = t;
      },
    };
    this.bufs[name] = b;
    return b;
  }

  /** Draw a full-screen pass. target: buffer name (written then swapped) or null (the screen).
   *  inputs: { samplerName: bufferName | texture }. */
  pass(prog: string, target: string | null, inputs: Record<string, string | WebGLTexture | null> = {}, uni: Record<string, Uniform> = {}) {
    const b = target ? this.bufs[target] : null;
    this.bind(prog, b ? b.write : null, inputs, uni);
    this.gl.drawArrays(this.gl.TRIANGLES, 0, 3);
    if (b) b.swap();
  }

  /** Draw triangles from an interleaved Float32Array over what the target already holds
   *  (its last result). blend: "over" (premultiplied), "add", or none. The target can't
   *  also be an input. */
  draw(prog: string, target: string | null, data: Float32Array, inputs: Record<string, string | WebGLTexture | null> = {}, uni: Record<string, Uniform> = {}, blend: "over" | "add" | null = "over") {
    const gl = this.gl;
    const g = this.progs[prog].geo;
    if (!g) throw new Error(`${prog} has no geometry`);
    const n = data.length / g.stride;
    if (!n) return;
    this.bind(prog, target ? this.bufs[target].read : null, inputs, uni);
    gl.bindVertexArray(g.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, g.vbo);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.DYNAMIC_DRAW);
    if (blend) {
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, blend === "add" ? gl.ONE : gl.ONE_MINUS_SRC_ALPHA);
    }
    gl.drawArrays(gl.TRIANGLES, 0, n);
    gl.disable(gl.BLEND);
    gl.bindVertexArray(null);
  }

  private bind(prog: string, tgt: Target | null, inputs: Record<string, string | WebGLTexture | null>, uni: Record<string, Uniform>) {
    const gl = this.gl;
    const P = this.progs[prog];
    gl.useProgram(P.p);
    const w = tgt ? tgt.w : this.W;
    const h = tgt ? tgt.h : this.H;
    gl.bindFramebuffer(gl.FRAMEBUFFER, tgt ? tgt.fb : null);
    gl.viewport(0, 0, w, h);
    let unit = 0;
    for (const [k, v] of Object.entries(inputs)) {
      const t = typeof v === "string" ? this.bufs[v].read.t : v;
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, t);
      if (P.loc[k]) gl.uniform1i(P.loc[k].l, unit);
      unit++;
    }
    const all: Record<string, Uniform> = { uRes: [w, h], uScreen: [this.W, this.H], uTier: this.tier.name === "mobile" ? 1 : 0, ...this.U, ...uni };
    for (const [k, v] of Object.entries(all)) {
      const L = P.loc[k];
      if (!L) continue;
      if (typeof v === "number") gl.uniform1f(L.l, v);
      else if (L.t === gl.FLOAT_VEC2) gl.uniform2fv(L.l, v);
      else if (L.t === gl.FLOAT_VEC3) gl.uniform3fv(L.l, v);
      else if (L.t === gl.FLOAT_VEC4) gl.uniform4fv(L.l, v);
      else if (L.t === gl.FLOAT) gl.uniform1fv(L.l, v);
    }
  }

  /** The audio block for this frame (uniforms + the 64-band spectrum texture). */
  setAudio(a: AudioFrame, t: number, dt: number) {
    this.U = { uTime: t, uDt: dt, uKick: a.kick, uHit: a.hit, uSub: a.sub, uMid: a.mid, uHigh: a.high, uCent: a.cent, uPhase: a.phase, uSil: a.sil, uBeats: a.beats };
    const gl = this.gl;
    if (!this.audioTex) {
      this.audioTex = gl.createTexture()!;
      this.owned.tex.push(this.audioTex);
      gl.bindTexture(gl.TEXTURE_2D, this.audioTex);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    }
    for (let i = 0; i < 64; i++) this.specBytes[i] = Math.round(Math.min(1, Math.max(0, a.spec[i] ?? 0)) * 255);
    gl.bindTexture(gl.TEXTURE_2D, this.audioTex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, 64, 1, 0, gl.RED, gl.UNSIGNED_BYTE, this.specBytes);
  }

  /** Free every GPU object this engine made (the context itself stays). */
  dispose() {
    const gl = this.gl;
    this.owned.fb.forEach((f) => gl.deleteFramebuffer(f));
    this.owned.tex.forEach((t) => gl.deleteTexture(t));
    this.owned.prog.forEach((p) => gl.deleteProgram(p));
    this.owned.sh.forEach((s) => gl.deleteShader(s));
    this.owned.vao.forEach((v) => gl.deleteVertexArray(v));
    this.owned.vbo.forEach((b) => gl.deleteBuffer(b));
    this.owned = { tex: [], fb: [], prog: [], sh: [], vao: [], vbo: [] };
    this.progs = {};
    this.bufs = {};
    this.audioTex = null;
  }
}

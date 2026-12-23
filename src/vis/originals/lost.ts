// LIGHT GETS LOST: branched flow, the way light really travels through a soap bubble. Threads
// of light leave in perfect order, cross a landscape too gentle to see, and split into rivers
// that split into streams. Engine: thousands of rays integrated through a drifting random
// potential (CPU, one table lookup per step), drawn as one-pixel additive lines in HDR.
// Bass deepens the landscape, so the branches start sooner. Every sound leaves the source as
// light and runs down the threads, so the far ends show what you heard a second ago.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const LV = `#version 300 es
precision highp float;
#define TAU 6.2831853
layout(location=0) in vec2 aP;layout(location=1) in vec2 aD;
uniform vec2 uAsp;uniform float uSteps,uRays,uStart;uniform sampler2D tH;out vec3 vC;
uniform float uHue;
vec3 pal(float h){h=fract(h)*6.;float i=floor(h),f=h-i;f=f*f*(3.-2.*f);
 vec3 c[7];c[0]=vec3(.05,.10,1.);c[1]=vec3(.50,.03,1.);c[2]=vec3(1.,.03,.42);c[3]=vec3(1.,.28,.02);c[4]=vec3(1.,.75,.18);c[5]=vec3(.02,.85,.62);c[6]=c[0];
 int k=int(i);return mix(c[k],c[k+1],f);}
void main(){gl_Position=vec4(aP/uAsp,0,1);
 float ray=aD.x,s=aD.y;                      // 0..1 across the fan, 0..1 down the thread
 vec4 h=texture(tH,vec2(s*.98+.005,.5));       // what was playing when this light set out
 float k=min(floor(ray*3.),2.),u=ray*3.-k;     // which flower, where along it
 float r=fract(sin(ray*7919.)*43758.5);
 float band=k<.5?h.x*1.25:k<1.5?h.y*1.0+h.x*.35:h.z*1.1+h.x*.35;   // one hears the kick, one the melody, one the highs
 float e=.34+1.5*band;
 float tw=u;                                    // hue runs from the root of the plume to its tip
 vec3 c=pal(uHue+k*.333+.24*tw+.30*s+.05*(r-.5));
 // threads are packed along the spine: ease each one in so the spine glows instead of burning
 float pack=clamp(s*5.,.16,1.);
 vC=c*e*mix(.24,2.2,r*r*r)*pack*smoothstep(1.,.45,s);}`;
const LF = `#version 300 es
precision highp float;in vec3 vC;uniform float uGain;out vec4 O;void main(){O=vec4(vC*uGain,1);}`;
const REN = `uniform sampler2D tL;
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec3 c=texture(tL,uv).rgb;
 // HDR to film: many threads on one pixel burn toward white-gold, single threads keep colour
 float m=max(c.r,max(c.g,c.b))+1e-4;vec3 h=c/m;float v=log2(1.+m*2.2)*.66;
 c=mix(h,vec3(1.,.95,.86),smoothstep(1.0,2.6,v)*.8)*v;
 c+=vec3(.003,.002,.014);
 O=vec4(c,1);}`;
const GW = 192, GH = 128;
const viz: OriginalViz = {
  title: 'Light Gets Lost', fixedRate: 30, // the sound history moves one texel a step, tuned at 30
  sub: 'Three lights lost in the same landscape. One hears the kick, one the melody, one the highs',
  setup(E) {
    const gl = E.gl, mk = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error('lost ' + gl.getShaderInfoLog(o)); return o; };
    const p = this.p = gl.createProgram(); gl.attachShader(p, mk(gl.VERTEX_SHADER, LV)); gl.attachShader(p, mk(gl.FRAGMENT_SHADER, LF)); gl.linkProgram(p);
    this.u = {}; for (const k of ['uAsp', 'uSteps', 'uHue', 'tH', 'uGain']) this.u[k] = gl.getUniformLocation(p, k);
    const mob = E.tier.name === 'mobile'; this.R = mob ? 1200 : 3600; this.S = mob ? 150 : 230;
    const n = this.R * this.S; this.pos = new Float32Array(n * 2); const d = new Float32Array(n * 2), ix = new Uint32Array(this.R * (this.S - 1) * 2); let q = 0;
    for (let r = 0; r < this.R; r++) for (let s = 0; s < this.S; s++) { const i = r * this.S + s; d[i * 2] = r / this.R; d[i * 2 + 1] = s / (this.S - 1); if (s) { ix[q++] = i - 1; ix[q++] = i; } }
    this.vao = gl.createVertexArray(); gl.bindVertexArray(this.vao);
    this.vb = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, this.vb); gl.bufferData(gl.ARRAY_BUFFER, this.pos.byteLength, gl.DYNAMIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    const db = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, db); gl.bufferData(gl.ARRAY_BUFFER, d, gl.STATIC_DRAW); gl.enableVertexAttribArray(1); gl.vertexAttribPointer(1, 2, gl.FLOAT, false, 0, 0);
    const ib = gl.createBuffer(); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, ix, gl.STATIC_DRAW); this.cnt = q; gl.bindVertexArray(null);
    // two frozen random landscapes that slide over each other: smooth, never repeats soon
    let sd = 99; const rnd = () => (sd = (sd * 16807) % 2147483647) / 2147483647;
    this.land = [0, 1].map(() => { const f = new Float32Array(GW * GH);
      for (let k = 0; k < 110; k++) { const kx = Math.round((rnd() - .5) * 52), ky = Math.round((rnd() - .5) * 30), ph = rnd() * 6.283, l = Math.hypot(kx, ky * 1.5), am = Math.exp(-((l - 12) ** 2) / 45);
        for (let y = 0; y < GH; y++) for (let x = 0; x < GW; x++) f[y * GW + x] += am * Math.cos(6.28318 * (kx * x / GW + ky * y / GH) + ph); }
      let v = 0; for (const x of f) v += x * x; v = Math.sqrt(v / f.length); return f.map(x => x / v); });
    this.V = new Float32Array(GW * GH); this.gx = new Float32Array(GW * GH); this.gy = new Float32Array(GW * GH);
    const tx = (w, h) => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(w * h * 4)); for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE); return t; };
    this.HN = 40; this.h = new Uint8Array(this.HN * 4); this.ht = tx(this.HN, 1);
    E.program('ren', REN); E.program('post', POST_FS);
    E.buffer('l', E.W * E.tier.scale, E.H * E.tier.scale); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.dep = .5; this.hue = 0; this.ph = 0; this.sx = 0; this.t = 0; this.kick = 0; this.nh = 0; this.F = [0, 1, 2].map(k => ({ x: 0, y: 0, r: .012, vr: 0, a: k * 2.1 + .5, sw: k % 2 ? -.95 : .95, sv: 0, cu: 0, len: .5, tn: 1 }));
  },
  // each plume: threads leave both sides of a curved, open spine and sweep round it.
  // There is no centre point, so nothing puckers and nothing is left dark in the middle.
  trace(asp, F, dep) {
    const { R, S, pos, gx, gy } = this, W = 2.6 * asp, H = 2.6, L = 1.55 * asp / S, n = F.length, per = Math.floor(R / n);
    for (let r = 0; r < R; r++) {
      const k = Math.min(n - 1, Math.floor(r / per)), f = F[k], m = r - k * per, side = m % 2 ? 1 : -1, v = (m / (k === n - 1 ? R - k * per : per)) * 2 - 1;
      // spine: an arc of length 2*len whose bend swings with the kicks
      const be = f.sw * .9, q0 = f.a + be * v, px0 = Math.abs(be) < 1e-3 ? v * Math.cos(f.a) : (Math.sin(q0) - Math.sin(f.a)) / be, py0 = Math.abs(be) < 1e-3 ? v * Math.sin(f.a) : (Math.cos(f.a) - Math.cos(q0)) / be;
      // threads leave square to the spine and lean outward toward its ends, so the fan opens
      // almost all the way round; both sides turn the same way, like a pinwheel, never a mirror
      const a0 = q0 + side * (1.5708 - v * 1.05) + f.r * 5;
      let x = f.x + px0 * f.len, y = f.y + py0 * f.len, vx = Math.cos(a0), vy = Math.sin(a0), o = r * S * 2, cu = f.cu * f.tn / S;
      const dc = Math.exp(-4.2 / S);
      for (let s = 0; s < S; s++) {
        pos[o++] = x; pos[o++] = y;
        const fx = (x / W + 8) * GW, fy = (y / H + 8) * GH, ix = fx | 0, iy = fy | 0, tx = fx - ix, ty = fy - iy;
        const x0 = ix % GW, x1 = (ix + 1) % GW, y0 = (iy % GH) * GW, y1 = ((iy + 1) % GH) * GW;
        const w00 = (1 - tx) * (1 - ty), w10 = tx * (1 - ty), w01 = (1 - tx) * ty, w11 = tx * ty;
        const px = vx, d = dep * Math.min(1, s * 6 / S);
        vx -= d * (gx[y0 + x0] * w00 + gx[y0 + x1] * w10 + gx[y1 + x0] * w01 + gx[y1 + x1] * w11) + vy * cu;
        vy -= d * (gy[y0 + x0] * w00 + gy[y0 + x1] * w10 + gy[y1 + x0] * w01 + gy[y1 + x1] * w11) - px * cu; cu *= dc;
        const q = 1 / Math.sqrt(vx * vx + vy * vy); vx *= q; vy *= q; x += vx * L; y += vy * L;
      }
    }
  },
  frame(E, a, t, dt) {
    const gl = E.gl, asp = E.W / E.H; this.t += dt * (1 - .8 * a.sil);
    // three plumes wander the same landscape and keep out of each other's way
    this.kick += (a.kick - this.kick) * .25; this.ph += dt * (.14 + .30 * a.mid) * (1 - .9 * a.sil);
    if (a.hit > .3) { this.nh++; const f = this.F[this.nh % 3]; f.sv += (this.nh % 2 ? 1 : -1) * 2.6 * a.hit; f.vr += .22 * a.hit; }
    for (let k = 0; k < 3; k++) { const f = this.F[k], q = this.ph * .6 + k * 2.0944;
      f.x = asp * .58 * Math.cos(q) + .16 * Math.sin(this.ph * 1.7 + k * 2); f.y = .50 * Math.sin(q) + .14 * Math.cos(this.ph * 1.3 + k);
      f.a += dt * (k % 2 ? -.16 : .20) * (1 + a.mid) * (1 - .8 * a.sil); 
      const st = (k % 2 ? -1 : 1) * (.95 + .25 * Math.sin(this.ph + k)); f.sv += ((st - f.sw) * 14 - f.sv * 5) * dt; f.sw += f.sv * dt; f.cu = 4.2 + 1.6 * a.mid; f.tn = k % 2 ? -1 : 1; f.len = .52 + .10 * a.sub;
      f.vr += ((.010 + .012 * a.sub - f.r) * 60 - f.vr * 9) * dt; f.r = Math.max(.006, f.r + f.vr * dt); }
    this.dep += ((.0035 + .0095 * a.sub + .005 * this.kick) * (1 - a.sil) + .0004 - this.dep) * (this.first ? .10 : 1); this.first = true;
    // landscape
    const [A, B] = this.land, V = this.V, ox = this.t * 5.5, oy = this.t * 2.6, ix = Math.floor(ox), fx = ox - ix, iy = Math.floor(oy), fy = oy - iy;
    for (let y = 0; y < GH; y++) { const yb = ((y + iy) % GH) * GW, yc = ((y + iy + 1) % GH) * GW; for (let x = 0; x < GW; x++) { const xa = (x + ix) % GW, xb = (xa + 1) % GW; V[y * GW + x] = (A[y * GW + xa] * (1 - fx) + A[y * GW + xb] * fx + B[yb + x] * (1 - fy) + B[yc + x] * fy) * .7; } }
    for (let y = 0; y < GH; y++) { const u = ((y + 1) % GH) * GW, d = ((y + GH - 1) % GH) * GW; for (let x = 0; x < GW; x++) { const i = y * GW + x; this.gx[i] = V[y * GW + (x + 1) % GW] - V[y * GW + (x + GW - 1) % GW]; this.gy[i] = V[u + x] - V[d + x]; } }
    this.trace(asp, this.F, this.dep * 230 / this.S);
    // sound history: one texel per frame, newest at the source
    this.h.copyWithin(4, 0, this.HN * 4 - 4); this.h[0] = Math.min(255, (a.hit * .6 + a.kick * .4) * 255); this.h[1] = a.mid * 255; this.h[2] = a.high * 255; this.h[3] = 255;
    gl.bindTexture(gl.TEXTURE_2D, this.ht); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, this.HN, 1, gl.RGBA, gl.UNSIGNED_BYTE, this.h);
    this.hue += dt * (.015 + .03 * a.mid);
    { const b = E.bufs.l; gl.bindFramebuffer(gl.FRAMEBUFFER, b.write.fb); gl.viewport(0, 0, b.w, b.h); gl.clearColor(0, 0, 0, 1); gl.clear(gl.COLOR_BUFFER_BIT);
      gl.useProgram(this.p); gl.uniform2f(this.u.uAsp, asp, 1); gl.uniform1f(this.u.uHue, this.hue); gl.uniform1f(this.u.uGain, .30 * (b.h / 720)); gl.uniform1i(this.u.tH, 0); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, this.ht);
      gl.bindVertexArray(this.vao); gl.bindBuffer(gl.ARRAY_BUFFER, this.vb); gl.bufferSubData(gl.ARRAY_BUFFER, 0, this.pos); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); gl.drawElements(gl.LINES, this.cnt, gl.UNSIGNED_INT, 0); gl.disable(gl.BLEND); gl.bindVertexArray(null); b.swap(); }
    E.pass('ren', 'scn', { tL: 'l' });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .55, uCA: .0015, uThresh: .7 });
  },
};

export default viz;

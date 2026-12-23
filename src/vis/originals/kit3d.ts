// Small helpers for pieces built from real 3D geometry: static meshes, a multisampled HDR
// target with a depth buffer, and a shadow map. Sits beside Engine, which does full-screen passes.
// Ported from the preview build; not type-checked (it reaches into the engine's internals).
// @ts-nocheck
export const KIT3D = {
  /** attrs: [[name, size], ...]; data interleaved; idx optional Uint32Array */
  mesh(E, prog, attrs, data, idx) {
    const gl = E.gl, vao = gl.createVertexArray(), stride = attrs.reduce((n, a) => n + a[1], 0);
    gl.bindVertexArray(vao); gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
    let off = 0; attrs.forEach(([n, s], i) => { gl.enableVertexAttribArray(i); gl.vertexAttribPointer(i, s, gl.FLOAT, false, stride * 4, off * 4); off += s; });
    if (idx) { gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, idx, gl.STATIC_DRAW); }
    gl.bindVertexArray(null); return { vao, n: idx ? idx.length : data.length / stride, idx: !!idx };
  },
  scene(E, w, h, samples = 4) {
    const gl = E.gl, s = Math.min(samples, gl.getParameter(gl.MAX_SAMPLES)), fb = gl.createFramebuffer(), f = E.half ? gl.RGBA16F : gl.RGBA8;
    const c = gl.createRenderbuffer(), d = gl.createRenderbuffer(); w = Math.round(w); h = Math.round(h);
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.bindRenderbuffer(gl.RENDERBUFFER, c); gl.renderbufferStorageMultisample(gl.RENDERBUFFER, s, f, w, h);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, c);
    gl.bindRenderbuffer(gl.RENDERBUFFER, d); gl.renderbufferStorageMultisample(gl.RENDERBUFFER, s, gl.DEPTH_COMPONENT24, w, h);
    gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, d);
    const st = gl.checkFramebufferStatus(gl.FRAMEBUFFER); if (st !== gl.FRAMEBUFFER_COMPLETE) throw new Error('scene fb ' + st);
    return { fb, w, h };
  },
  shadow(E, n) {
    const gl = E.gl, t = gl.createTexture(), fb = gl.createFramebuffer(); gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.DEPTH_COMPONENT24, n, n, 0, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT, null);
    for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.NEAREST], [gl.TEXTURE_MAG_FILTER, gl.NEAREST], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, t, 0);
    gl.drawBuffers([gl.NONE]); gl.readBuffer(gl.NONE); return { fb, t, w: n, h: n };
  },
  begin(E, tgt, col) {
    const gl = E.gl; gl.bindFramebuffer(gl.FRAMEBUFFER, tgt.fb); gl.viewport(0, 0, tgt.w, tgt.h); gl.enable(gl.DEPTH_TEST); gl.depthMask(true);
    if (col) gl.clearColor(...col, 1); gl.clear(gl.DEPTH_BUFFER_BIT | (col ? gl.COLOR_BUFFER_BIT : 0)); E._tgt = tgt;
  },
  draw(E, prog, mesh, inputs, uni) {
    const gl = E.gl, tgt = E._tgt; E.bind(prog, tgt, inputs, uni); const P = E.progs[prog];
    for (const [k, v] of Object.entries(uni)) if (P.loc[k] && P.loc[k].t === gl.FLOAT_MAT4) gl.uniformMatrix4fv(P.loc[k].l, false, v);
    gl.bindVertexArray(mesh.vao); if (mesh.idx) gl.drawElements(gl.TRIANGLES, mesh.n, gl.UNSIGNED_INT, 0); else gl.drawArrays(gl.TRIANGLES, 0, mesh.n); gl.bindVertexArray(null);
  },
  /** resolve the multisampled scene into a sampleable Engine buffer of the same size */
  end(E, src, buf) {
    const gl = E.gl, b = E.bufs[buf]; gl.disable(gl.DEPTH_TEST);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, src.fb); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, b.write.fb);
    gl.blitFramebuffer(0, 0, src.w, src.h, 0, 0, b.w, b.h, gl.COLOR_BUFFER_BIT, gl.NEAREST); b.swap();
  },
  mul(a, b) { const o = new Float32Array(16); for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) o[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k]; return o; },
  persp(fy, asp, n, f) { const t = 1 / Math.tan(fy / 2); return [t / asp, 0, 0, 0, 0, t, 0, 0, 0, 0, (f + n) / (n - f), -1, 0, 0, 2 * f * n / (n - f), 0]; },
  ortho(w, h, n, f) { return [1 / w, 0, 0, 0, 0, 1 / h, 0, 0, 0, 0, -2 / (f - n), 0, 0, 0, -(f + n) / (f - n), 1]; },
  look(e, c, up = [0, 1, 0]) {
    const sub = (a, b) => a.map((v, i) => v - b[i]), nm = a => { const l = Math.hypot(...a); return a.map(v => v / l); }, cr = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], dt = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    const z = nm(sub(e, c)), x = nm(cr(up, z)), y = cr(z, x); return [x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, -dt(x, e), -dt(y, e), -dt(z, e), 1];
  },
};
/** Soft bloom: bright parts shrunk to quarter size, then two blur passes. Result in buffer 'bl'. */
KIT3D.bloomInit = function (E) {
  E.buffer('bl', E.W / 4, E.H / 4);
  E.program('bdn', `uniform sampler2D tA;uniform float uTh;void main(){vec2 uv=gl_FragCoord.xy/uRes,e=1./uRes;vec3 s=vec3(0);for(int y=0;y<6;y++)for(int x=0;x<6;x++)s+=min(max(textureLod(tA,uv+(vec2(x,y)-2.5)/6.*e,0.).rgb-uTh,0.),vec3(12.));O=vec4(s/36.,1.);}`);
  E.program('bbl', `uniform sampler2D tA;uniform vec2 uD;void main(){vec2 uv=gl_FragCoord.xy/uRes;vec3 s=vec3(0);float w=0.;for(int i=-9;i<=9;i++){float k=exp(-float(i*i)/30.);s+=textureLod(tA,uv+uD*float(i)/uRes,0.).rgb*k;w+=k;}O=vec4(s/w,1.);}`);
};
KIT3D.bloom = function (E, src, th, wide = 1) { E.pass('bdn', 'bl', { tA: src }, { uTh: th }); E.pass('bbl', 'bl', { tA: 'bl' }, { uD: [wide, 0] }); E.pass('bbl', 'bl', { tA: 'bl' }, { uD: [0, wide] }); };

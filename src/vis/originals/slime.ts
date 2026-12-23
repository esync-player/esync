// SLIME MOLD: tens of thousands of single-cell "agents" crawl over the screen like the
// real slime mould Physarum. Each one sniffs the trail ahead of it, turns toward the
// strongest scent, and lays more trail where it walks. Out of that tiny rule come living
// road networks that branch, merge and reroute themselves. Three rival colonies
// (magenta, cyan, gold) follow their own scent and avoid the others, so the screen
// becomes a map of territories that fight along their borders.
// Music: the bass sets how far ahead they sniff (bigger, smoother roads on heavy bass),
// mids set how sharply they turn, kicks send a shockwave that scatters every agent
// outward from a point and the network has to regrow; highs make them jittery.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const MOVE = `uniform sampler2D tA,tT;uniform vec2 uTRes;uniform float uSA,uSD,uRA,uSpeed,uJit,uInit;uniform vec4 uShock;
vec3 own(float s){return s<.5?vec3(1,-.6,-.6):s<1.5?vec3(-.6,1,-.6):vec3(-.6,-.6,1);}
float sense(vec2 p,float a,vec3 w){vec2 q=p+vec2(cos(a),sin(a))*uSD/uTRes;return dot(texture(tT,fract(q)).rgb,w);}
void main(){ivec2 ip=ivec2(gl_FragCoord.xy);vec4 s=texelFetch(tA,ip,0);
 float id=float(ip.x+ip.y*int(uRes.x));
 if(uInit>0.){float r=sqrt(hash1(id*.13))*.45,a=hash1(id*.71)*TAU;
  float sp=mod(id,3.);vec2 c=sp<.5?vec2(.25,.5):sp<1.5?vec2(.75,.3):vec2(.7,.75);
  s=vec4(hash(vec2(ip)*1.13+.5),hash(vec2(ip)*.71+9.3),hash(vec2(ip)*.37+4.1)*TAU,sp);}
 vec2 p=s.xy;float a=s.z;vec3 w=own(s.w);
 float F=sense(p,a,w),L=sense(p,a+uSA,w),R=sense(p,a-uSA,w);
 float rn=hash(vec2(id*.001,uTime*7.1));
 if(F<L||F<R){if(L>R)a+=uRA;else if(R>L)a-=uRA;else a+=(rn-.5)*2.*uRA;}
 a+=(rn-.5)*uJit;
 vec2 v=vec2(cos(a),sin(a))*uSpeed/uTRes;
 // shockwave: push outward from the kick point
 if(uShock.z>0.){vec2 d=(p-uShock.xy)*vec2(uTRes.x/uTRes.y,1);float r=length(d)+1e-3;
  float k=uShock.z*exp(-pow((r-uShock.w)/.08,2.));v+=d/r*k*.012*vec2(uTRes.y/uTRes.x,1);if(k>.3)a=atan(d.y,d.x);}
 p=fract(p+v);
 O=vec4(p,mod(a,TAU),s.w);}`;
const DIFF = `uniform sampler2D tT;uniform float uDecay;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;vec3 c=vec3(0);
 for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++)c+=texture(tT,fract(uv+vec2(x,y)*px)).rgb;
 c=mix(texture(tT,uv).rgb,c/9.,.5);O=vec4(min(c*uDecay,vec3(6.)),1);}`;
const DEP_VS = `#version 300 es
precision highp float;uniform sampler2D tA;uniform float uAW;out vec3 vC;
void main(){int i=gl_VertexID;ivec2 ip=ivec2(i%int(uAW),i/int(uAW));vec4 s=texelFetch(tA,ip,0);
 vC=s.w<.5?vec3(1,0,0):s.w<1.5?vec3(0,1,0):vec3(0,0,1);
 gl_Position=vec4(s.xy*2.-1.,0,1);gl_PointSize=1.;}`;
const DEP_FS = `#version 300 es
precision mediump float;in vec3 vC;uniform float uAmt;out vec4 O;void main(){O=vec4(vC*uAmt,0);}`;
const SHOW = `uniform sampler2D tT;uniform float uHue;
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec3 t=texture(tT,uv).rgb;
 vec3 A=vec3(1.,.12,.55),B=vec3(.05,.85,1.),C=vec3(1.,.72,.08);
 // colonies slowly trade colours with the song's brightness
 A=mix(A,vec3(.6,.2,1.),uHue);B=mix(B,vec3(.1,1.,.45),uHue);
 vec3 c=A*t.r+B*t.g+C*t.b;
 c=1.-exp(-c*.9);
 float edge=min(t.r,t.g)+min(t.g,t.b)+min(t.r,t.b);          // contested borders glow white
 c+=vec3(1.,.95,.9)*smoothstep(.4,1.5,edge)*.5;
 O=vec4(c*1.1,1);}`;
const viz: OriginalViz = {
  title: 'Slime Mold',
  setup(E) {
    const gl = E.gl;
    const aw = Math.round(384 * Math.sqrt(E.tier.sim + .2)), ah = aw; // ~150k agents desktop
    this.aw = aw; this.n = aw * ah;
    const tw = Math.round(E.W * .6 * Math.min(1, E.tier.scale + .1)), th = Math.round(tw * E.H / E.W);
    this.tr = [tw, th];
    E.buffer('ag', aw, ah); E.buffer('tr', tw, th);
    // agents need full float precision when the device has it
    if (gl.getExtension('EXT_color_buffer_float')) {
      const b = E.bufs.ag;
      for (const k of ['a', 'b']) { gl.bindTexture(gl.TEXTURE_2D, b[k].t); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, aw, ah, 0, gl.RGBA, gl.FLOAT, null);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST); }
    }
    E.program('move', MOVE); E.program('diff', DIFF); E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    const mk = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(o)); return o; };
    const p = gl.createProgram(); gl.attachShader(p, mk(gl.VERTEX_SHADER, DEP_VS)); gl.attachShader(p, mk(gl.FRAGMENT_SHADER, DEP_FS)); gl.linkProgram(p);
    this.dep = { p, tA: gl.getUniformLocation(p, 'tA'), aw: gl.getUniformLocation(p, 'uAW'), amt: gl.getUniformLocation(p, 'uAmt') };
    this.first = true; this.shock = null; this.seed = 9; this.hue = 0;
  },
  deposit(E, amt) {
    const gl = E.gl, b = E.bufs.tr;
    gl.bindFramebuffer(gl.FRAMEBUFFER, b.read.fb); gl.viewport(0, 0, b.w, b.h);
    gl.useProgram(this.dep.p); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, E.bufs.ag.read.t);
    gl.uniform1i(this.dep.tA, 0); gl.uniform1f(this.dep.aw, this.aw); gl.uniform1f(this.dep.amt, amt);
    gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); gl.drawArrays(gl.POINTS, 0, this.n); gl.disable(gl.BLEND);
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    if (a.hit > .3) this.shock = { x: rnd(), y: rnd(), r: 0, k: .6 + a.hit };
    let S = [0, 0, 0, 0];
    if (this.shock) { this.shock.r += dt * .9; this.shock.k *= Math.exp(-dt * 2); S = [this.shock.x, this.shock.y, this.shock.k, this.shock.r]; if (this.shock.k < .05) this.shock = null; }
    this.hue += ((a.cent > .5 ? 1 : 0) - this.hue) * dt * .3;
    const steps = E.tier.name === 'mobile' ? 1 : 2;
    for (let i = 0; i < steps; i++) {
      E.pass('move', 'ag', { tA: 'ag', tT: 'tr' }, { uTRes: this.tr, uSA: .35 + .5 * a.mid, uSD: 7 + 10 * a.sub, uRA: .2 + .35 * a.mid, uSpeed: (1 + 1.2 * a.sub + 1.5 * a.kick) * (1 - .7 * a.sil), uJit: .1 + .9 * a.high, uShock: S, uInit: this.first ? 1 : 0 });
      this.first = false;
      this.deposit(E, .05);
      E.pass('diff', 'tr', { tT: 'tr' }, { uDecay: .92 - .05 * a.sil });
    }
    E.pass('show', 'scn', { tT: 'tr' }, { uHue: this.hue });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .8, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .7 });
  },
};

export default viz;

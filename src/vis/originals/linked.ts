// EVERY LOOP IS LINKED: thousands of hair-fine loops, each passing through every other one
// exactly once, none of them ever touching. That is impossible to arrange by hand in 3D; it
// is the shadow of a four-dimensional sphere (the Hopf fibration). Engine: each loop is one
// point on an ordinary sphere, lifted to a circle in 4D, turned there, and projected down.
// Everything is computed in the vertex shader from two integers. The music turns the 4D
// sphere, so the whole tangle pours through its own centre and comes out the other side.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const LV = `#version 300 es
precision highp float;
uniform float uSeg,uPer,uFam,uAsp,uHue,uWob,uA,uB,uC,uCamA,uCamB,uZoom,uT,uPulse,uHigh;
out vec4 vC;
vec3 pal(float h){h=fract(h)*6.;float i=floor(h),f=h-i;f=f*f*(3.-2.*f);
 vec3 c[7];c[0]=vec3(.03,.05,.55);c[1]=vec3(.0,.55,.95);c[2]=vec3(.55,1.,.80);c[3]=vec3(1.,.72,.20);c[4]=vec3(1.,.12,.20);c[5]=vec3(.55,.0,.75);c[6]=c[0];
 int k=int(i);return mix(c[k],c[k+1],f);}
vec4 fib(float ct,float ph,float s){float a=sqrt(.5+.5*ct),b=sqrt(.5-.5*ct);return vec4(a*cos(s),a*sin(s),b*cos(s+ph),b*sin(s+ph));}
vec2 r2(vec2 v,float a){float c=cos(a),s=sin(a);return vec2(c*v.x-s*v.y,s*v.x+c*v.y);}
vec3 shadow(vec4 q){q.xw=r2(q.xw,uA);q.yz=r2(q.yz,uB);q.zw=r2(q.zw,uC);return q.xyz/(1.0001-q.w);}
vec3 cam(vec3 p){p.xz=r2(p.xz,uCamA);p.yz=r2(p.yz,uCamB);return p;}
void main(){
 int id=gl_InstanceID,v=gl_VertexID;
 float fam=floor(float(id)/uPer),k=(float(id)-fam*uPer)/uPer;     // which ribbon, where on it
 float s=6.2831853*float(v)/uSeg;
 // each family is a closed curve drawn on the little sphere: its loops make one silk surface
 float ph=6.2831853*k;float lat=-.86+1.72*(fam+.5)/uFam;
 float r=fract(sin(float(id)*12.9898)*43758.5453);
 float ct=clamp(lat+(.10+.16*uWob)*sin(ph*(2.+mod(fam,3.))+uT*.6+fam*1.9)+.012*(r-.5),-.985,.985);
 // leave a gap in every ribbon so one can see inside
 float gate=smoothstep(.0,.05,sin(ph*2.+fam*2.1+uT*.17)+.45);
 vec3 a=cam(shadow(fib(ct,ph,s))),b=cam(shadow(fib(ct,ph,s+.012)));
 vec3 T=normalize(b-a+1e-6);
 float z=a.z+uZoom;
 gl_Position=vec4(a.x*1.55/uAsp,a.y*1.55,(z-.1)*.9-.5,z);
 gl_Position.z=(1.0002*z-.12);                                   // near .06, far very far
 // silk light, headless like hair
 vec3 L=normalize(vec3(.5,.8,-.6)),V=normalize(-vec3(a.xy,z)),H=normalize(L+V);
 float tl=dot(T,L),th=dot(T,H);float dif=sqrt(max(1.-tl*tl,0.)),sp=pow(sqrt(max(1.-th*th,0.)),50.);
 float h=uHue+fam/uFam*.85+.10*sin(ph)+.05*(r-.5)+.06*sin(s);
 vec3 c=pal(h)*(.10+.95*dif*dif)*mix(.45,1.15,r)+(pal(h+.08)*.95+.05)*sp*(.4+.6*uHigh);
 // a pulse runs once round every loop at the same moment
 float w=fract(s/6.2831853-uPulse+fam*.13+.5)-.5;c+=pal(h+.15)*exp(-w*w*260.)*1.1*step(0.,uPulse)*(1.-uPulse);
 float fog=exp(-max(z-1.2,0.)*.42)*smoothstep(.08,.5,z);
 float gr=dot(c,vec3(.3,.6,.1));c=max(mix(vec3(gr),c,1.35),0.);
 vC=vec4(c*fog*.9,gate>.5?1.:0.);}`;
const LF = `#version 300 es
precision highp float;in vec4 vC;out vec4 O;void main(){if(vC.a<.5)discard;O=vec4(vC.rgb,1);}`;
const DOWN = `uniform sampler2D tL;void main(){vec2 uv=gl_FragCoord.xy/uRes,o=.25/uRes;vec3 c=vec3(0);
 for(int i=0;i<4;i++){vec3 s=texture(tL,uv+o*vec2(i%2==0?-1.:1.,i<2?-1.:1.)).rgb;c+=s*.25;}
 vec2 d=uv-.5;c+=vec3(.010,.004,.030)*(1.-dot(d,d));c*=1.-.5*uSil;O=vec4(c*1.25,1);}`;
const viz: OriginalViz = {
  title: 'Every Loop Is Linked', sub: 'Thousands of loops, each threaded through all the others. None of them touch',
  setup(E) {
    const gl = E.gl, mk = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error('linked ' + gl.getShaderInfoLog(o)); return o; };
    const p = this.p = gl.createProgram(); gl.attachShader(p, mk(gl.VERTEX_SHADER, LV)); gl.attachShader(p, mk(gl.FRAGMENT_SHADER, LF)); gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
    this.u = {}; for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) { const n = gl.getActiveUniform(p, i).name; this.u[n] = gl.getUniformLocation(p, n); }
    const mob = E.tier.name === 'mobile'; this.fam = 7; this.per = mob ? 260 : 620; this.seg = mob ? 120 : 220; this.ss = mob ? 1 : 2;
    E.buffer('l', E.W * E.tier.scale * this.ss, E.H * E.tier.scale * this.ss); const b = E.bufs.l;
    this.rb = gl.createRenderbuffer(); gl.bindRenderbuffer(gl.RENDERBUFFER, this.rb); gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, b.w, b.h);
    for (const t of [b.a, b.b]) { gl.bindFramebuffer(gl.FRAMEBUFFER, t.fb); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, this.rb); }
    E.program('ren', DOWN); E.program('post', POST_FS); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    this.a = .4; this.b = .2; this.c = 0; this.v = 0; this.hue = 0; this.t = 0; this.pl = 1; this.wob = .3; this.vz = 0; this.z = 0;
  },
  frame(E, a, t, dt) {
    // turning in 4D has inertia: kicks shove it, the sub keeps it rolling, silence lets it coast to a stop
    this.v += a.hit * 1.15 + ((.16 + .38 * a.sub) * (1 - a.sil) - this.v) * dt * 2.6; this.a += this.v * dt; this.b += this.v * dt * .37; this.c += dt * .09 * (1 - a.sil);
    this.t += dt * (.4 + a.mid) * (1 - .8 * a.sil); this.wob += (a.mid - this.wob) * .06; this.hue += dt * (.012 + .03 * a.mid);
    if (a.hit > .3 && this.pl > .45) this.pl = 0; this.pl = Math.min(1, this.pl + dt * 1.5);
    this.vz += (-this.z * 40 - this.vz * 7) * dt + a.hit * 1.1; this.z += this.vz * dt;
    { const gl = E.gl, b = E.bufs.l, U = this.u; gl.bindFramebuffer(gl.FRAMEBUFFER, b.write.fb); gl.viewport(0, 0, b.w, b.h); gl.clearColor(0, 0, 0, 1); gl.clearDepth(1); gl.enable(gl.DEPTH_TEST); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.useProgram(this.p); const S = (n, v) => U[n] && gl.uniform1f(U[n], v), asp = E.W / E.H;
      S('uSeg', this.seg); S('uPer', this.per); S('uFam', this.fam); S('uAsp', asp); S('uHue', this.hue); S('uWob', this.wob); S('uA', this.a); S('uB', this.b); S('uC', this.c); S('uCamA', this.t * .11); S('uCamB', .5 + .35 * Math.sin(this.t * .13)); S('uZoom', 1.75 - .3 * this.z); S('uT', this.t); S('uPulse', this.pl); S('uHigh', a.high);
      gl.bindVertexArray(null); gl.drawArraysInstanced(gl.LINE_STRIP, 0, this.seg + 1, this.fam * this.per); gl.disable(gl.DEPTH_TEST); b.swap(); }
    E.pass('ren', 'scn', { tL: 'l' });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .28, uCA: .0015, uThresh: .75 });
  },
};

export default viz;

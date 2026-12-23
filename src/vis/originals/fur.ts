// FUR WITHOUT AN ANIMAL: a coat with nothing inside it, combed by the music. Engine: an active
// nematic (the physics of liquid crystals that push themselves). The coat's direction is a
// headless field Q = S(cos 2a, sin 2a). It relaxes, but every bend also drives a flow, and the
// flow bends it again, so cowlicks are born in pairs, wander and cancel out. Hairs are drawn
// by smearing noise along the field (line integral convolution) and lit like real hair.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const SIM = `uniform sampler2D tQ;uniform vec4 uTw;uniform float uAct,uInit,uComb;
vec4 q(vec2 uv){return texture(tQ,uv);}
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;float asp=uRes.x/uRes.y;vec2 p=(uv-.5)*vec2(asp,1);
 if(uInit>0.){float a=TAU*(noise(p*2.4+3.)+.5*noise(p*5.+9.))*1.4;O=vec4(cos(a),sin(a),0,0);return;}
 vec4 c=q(uv),l=q(uv-vec2(px.x,0)),r=q(uv+vec2(px.x,0)),d=q(uv-vec2(0,px.y)),u=q(uv+vec2(0,px.y));
 vec4 l2=q(uv-vec2(px.x,px.y)),r2=q(uv+px),d2=q(uv+vec2(px.x,-px.y)),u2=q(uv+vec2(-px.x,px.y));
 // active force = -div Q; velocity remembers it (zw), smoothed by viscosity
 vec2 div=vec2((r.x-l.x)+(u.y-d.y),(r.y-l.y)-(u.x-d.x))*.5;
 vec2 V=(l.zw+r.zw+d.zw+u.zw)*.2+(l2.zw+r2.zw+d2.zw+u2.zw)*.05;
 V=V*.965-div*uAct*.034;V=clamp(V,-.7,.7);
 vec4 b=q(uv-V*px)*.8+(l+r+d+u)*.05;
 float w=((r.w-l.w)-(u.z-d.z))*.5;        // spin
 float ex=(r.z-l.z-u.w+d.w)*.25,ey=(u.z-d.z+r.w-l.w)*.25; // stretch
 vec2 Q=b.xy;Q+=w*vec2(-Q.y,Q.x)+.7*vec2(ex,ey);
 vec2 lap=(l.xy+r.xy+d.xy+u.xy)*.2+(l2.xy+r2.xy+d2.xy+u2.xy)*.05-c.xy;
 Q+=lap*.62+Q*(1.-dot(Q,Q))*.10;
 // a kick grabs a handful of coat and twists it
 vec2 e=p-uTw.xy;float g=exp(-dot(e,e)/(uTw.w*uTw.w));Q*=rot(-uTw.z*g*2.);
 V+=vec2(-e.y,e.x)/uTw.w*g*uTw.z*.35;
 // silence: an invisible hand strokes it flat
 float ca=2.*(.35+.5*sin(p.x*1.6+.6)*.6);Q=mix(Q,vec2(cos(ca),sin(ca)),uComb);
 float ql=length(Q);if(ql>1.3)Q*=1.3/ql;V=clamp(V,-.7,.7);
 if(!(ql<1e3)){Q=vec2(1,0);V=vec2(0);}
 O=vec4(Q,V);}`;
const LIC = `uniform sampler2D tQ,tN;uniform float uLen;
vec2 dir(vec2 uv,vec2 o){vec2 q=texture(tQ,uv).xy;float a=.5*atan(q.y,q.x+1e-5);vec2 d=vec2(cos(a),sin(a));return dot(d,o)<0.?-d:d;}
vec2 N(vec2 px){return texture(tN,px/512.).rg;}
void main(){vec2 px=1./uRes,f=gl_FragCoord.xy;vec2 uv=f*px;
 vec2 d0=dir(uv,vec2(1,0));vec2 s=N(f)*1.;float n=1.;
 for(int k=0;k<2;k++){vec2 x=f,o=k==0?d0:-d0;
  for(float i=1.;i<=16.;i++){if(i>uLen)break;o=dir(x*px,o);x+=o*1.7;float w=1.-.5*i/uLen;s+=N(x)*w;n+=w;}}
 s/=n;O=vec4(s,0,1);}`;
const REN = `uniform sampler2D tQ,tL;uniform float uHue;
// a closed loop of pelt colours: midnight, violet, hot pink, orange, cream, teal, back to midnight
vec3 pal(float h){h=fract(h)*6.;float i=floor(h),f=h-i;f=f*f*(3.-2.*f);
 vec3 c[7];c[0]=vec3(.010,.012,.10);c[1]=vec3(.26,.02,.62);c[2]=vec3(1.,.04,.36);c[3]=vec3(1.,.34,.02);c[4]=vec3(1.,.80,.42);c[5]=vec3(.0,.52,.55);c[6]=c[0];
 int k=int(i);return mix(c[k],c[k+1],f);}
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;
 vec4 Q=texture(tQ,uv);float S=length(Q.xy),a=.5*atan(Q.y,Q.x+1e-5);
 vec2 t=vec2(cos(a),sin(a)),n=vec2(-t.y,t.x);
 vec2 l=texture(tL,uv).rg;
 float hr=clamp((l.r-.5)*5.5+.5,0.,1.),fine=clamp((l.g-.5)*6.+.5,0.,1.);
 // tufts: strands on the lower side of each lock fall into shadow
 float sh=clamp((texture(tL,uv+vec2(-.7,.9)*px*2.5).r-l.r)*7.,-.6,1.);
 // the coat stands up where it bends: bend = divergence of Q
 vec2 e=vec2(3.)/vec2(textureSize(tQ,0));
 vec2 qx=texture(tQ,uv+vec2(e.x,0)).xy-texture(tQ,uv-vec2(e.x,0)).xy,qy=texture(tQ,uv+vec2(0,e.y)).xy-texture(tQ,uv-vec2(0,e.y)).xy;
 float bend=clamp(length(vec2(qx.x+qy.y,qx.y-qy.x))*.55,0.,1.);
 // hair light: two lobes that slide along the strand (Kajiya-Kay), plus iridescence by angle
 vec3 L=normalize(vec3(.55*cos(uTime*.25),.75,.5));
 if(dot(t,L.xy)<0.)t=-t;                 // hairs have no head or tail, so light must not see one
 vec3 T=normalize(vec3(t,.35+.5*bend+(hr-.5)*.5)),V=vec3(0,0,1),H=normalize(L+V);
 float tl=dot(T,L),th=dot(T,H);
 float dif=sqrt(max(1.-tl*tl,0.)),s1=pow(sqrt(max(1.-th*th,0.)),70.),s2=pow(sqrt(max(1.-pow(th-.22,2.),0.)),26.);
 float h=uHue+a/PI+.16*bend+.10*(hr-.5)+length(Q.zw)*.10;
 vec3 base=pal(h),tip=pal(h+.09)*1.2+.01;
 vec3 c=mix(base*.22,mix(base,tip,fine)*1.15,hr)*(.18+.95*dif);
 c*=1.-.55*max(sh,0.);
 c+=(tip*.8+.2)*s1*(.25+.8*uHigh)*(.3+hr)+pal(h+.5)*s2*.12*hr;
 // the eye of a cowlick is a dark parting with a hot rim
 float core=smoothstep(.75,.15,S);c*=1.-.92*core;
 c+=pal(.38)*.8*smoothstep(.25,.6,S)*smoothstep(.95,.6,S)*(.35+1.2*uKick)*(.3+hr);
 c*=1.-.55*uSil;
 O=vec4(c,1);}`;
const viz: OriginalViz = {
  title: 'Fur Without an Animal', fixedRate: 30, sub: 'A coat with nothing inside it. Every kick grabs a handful and twists',
  setup(E) {
    const h = E.tier.name === 'mobile' ? 90 : 130, w = Math.round(h * E.W / E.H);
    E.buffer('q', w, h); E.program('sim', SIM); E.program('lic', LIC); E.program('ren', REN); E.program('post', POST_FS);
    E.buffer('l', E.W * E.tier.scale, E.H * E.tier.scale, false); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    // two noises: coarse locks (R) and single hairs (G)
    const gl = E.gl, n = 512, d = new Uint8Array(n * n * 4); let s = 12345; const R = () => (s = (s * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff;
    const f = new Float32Array(n * n); for (let i = 0; i < n * n; i++) f[i] = R();
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) { let c = 0; for (let j = -1; j < 2; j++) for (let i = -1; i < 2; i++) c += f[((y + j + n) % n) * n + (x + i + n) % n] * (2 - Math.abs(i)) * (2 - Math.abs(j)) / 16;
      const o = (y * n + x) * 4; d[o] = Math.max(0, Math.min(255, ((c - .5) * 2.4 + .5) * 255)); d[o + 1] = f[y * n + x] * 255; d[o + 3] = 255; }
    this.nt = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, this.nt); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, n, n, 0, gl.RGBA, gl.UNSIGNED_BYTE, d);
    for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR);
    this.first = true; this.hue = 0; this.tw = [0, 0, 0, .2]; this.te = 0; this.k = 0; this.comb = 0;
  },
  frame(E, a, t, dt) {
    if (a.hit > .25) { this.k++; const g = this.k * 2.39996 + .8, asp = E.W / E.H; this.tw = [Math.cos(g) * asp * .36, Math.sin(g) * .33, 0, .11 + .10 * a.hit]; this.te = (this.k % 2 ? 1 : -1) * a.hit; }
    this.te *= Math.exp(-dt * 3.4);
    this.hue += dt * (.02 + .07 * a.mid) + a.hit * .02;
    this.comb += ((a.sil > .6 ? .03 : 0) - this.comb) * .08;
    const reps = this.first ? 40 : 6;
    for (let i = 0; i < reps; i++) { E.pass('sim', 'q', { tQ: 'q' }, { uInit: this.first && !i ? 1 : 0, uAct: (.25 + 1.1 * a.mid + .8 * a.sub) * (1 - a.sil), uTw: [this.tw[0], this.tw[1], this.first ? 0 : this.te * .13, this.tw[3]], uComb: this.comb }); }
    this.first = false;
    E.pass('lic', 'l', { tQ: 'q', tN: this.nt }, { uLen: E.tier.name === 'mobile' ? 9 : 16 });
    E.pass('ren', 'scn', { tQ: 'q', tL: 'l' }, { uHue: this.hue });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .45, uCA: .0015, uThresh: .8 });
  },
};

export default viz;

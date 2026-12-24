// Canopy: a drone's view over a rainforest at blue hour. Crowns are thousands of individual trees; wind from the
// bass crosses them in waves, and light wakes inside the leaves where the music lands.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
const SCENE = `uniform vec3 uCam;uniform vec2 uLook;uniform float uWind,uGust,uRoll;uniform vec4 uP[8];uniform vec3 uPc[8];uniform vec3 uK0,uK1,uK2;uniform float uLev;
uniform sampler2D tNz;uniform vec4 uBand0,uBand1;
float nz(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return textureLod(tNz,(i+f+.5)/256.,0.).r;}
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<5;i++){s+=a*nz(p);p=rot(.6)*p*2.03+3.1;a*=.5;}return s;}
float riv(vec2 q){return q.x-1.2-5.5*sin(q.y*.055+.4)-1.6*sin(q.y*.17);}
float ground(vec2 q){float r=abs(riv(q));return 3.4*fbm(q*.045+4.)*smoothstep(1.,16.,r)+9.*smoothstep(26.,70.,r)*fbm(q*.03);}
vec2 gust(vec2 q){float a=nz(q*.055+vec2(-uWind*.22,uWind*.10)),b=nz(q*.13+vec2(-uWind*.42,uWind*.05)+7.);return vec2(1.,.35)*(.25*sin(uWind*1.7+q.x*.5+q.y*.3)+1.9*smoothstep(.42,.85,a*.65+b*.45))*uGust;}
vec3 sky(vec3 rd){float y=max(rd.y,0.);vec3 c=mix(uK0,uK1,smoothstep(0.,.22,y));c=mix(c,uK2,smoothstep(.12,.7,y));
 vec2 q=vec2(rd.x,1.)/(y+.16);float a=fbm(q*vec2(.8,1.4)+vec2(uTime*.02,3.));c=mix(c,uK0*1.15+uK1*.2,smoothstep(.46,.8,a)*.55*smoothstep(.01,.1,y));
 vec2 st=vec2(atan(rd.x,rd.z),rd.y)*150.;vec2 si=floor(st);c+=step(.982,hash(si))*smoothstep(.36,.0,length(fract(st)-.5))*.7*smoothstep(.12,.4,y);
 vec3 md=normalize(vec3(.42,.235,1.));float m=dot(rd,md);c+=vec3(1.1,1.,.85)*smoothstep(.99915,.9993,m)*(.75+.35*nz(rd.xy*60.))+vec3(.30,.30,.36)*pow(max(m,0.),220.)*.7;return c;}
vec3 pulse(vec2 q){vec3 c=vec3(0);for(int i=0;i<8;i++){if(uP[i].w<=0.)continue;float d=length((q-uP[i].xy)*vec2(1.,.75))-uP[i].z;c+=uPc[i]*uP[i].w*(d>0.?exp(-d*d*1.6):exp(-d*d*.10));}return c;}
void main(){vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;p=rot(uRoll)*p;vec3 rd=normalize(vec3(p,1.35));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 ro=uCam;
 vec3 col=sky(rd);if(rd.y<.03){float t=2.;bool hit=false;for(int i=0;i<40;i++){vec3 q=ro+rd*t;float h=q.y-ground(q.xz);if(h<.01*t){hit=true;break;}t+=max(h*.7,.02*t);if(t>140.)break;}
  if(hit){vec3 q=ro+rd*t;float r=abs(riv(q.xz));vec3 md=normalize(vec3(.42,.30,1.));
   vec2 w=q.xz;vec3 nw=normalize(vec3(nz(w*vec2(2.6,1.)+vec2(0,uTime*1.3))-.5,8.,nz(w*vec2(2.6,1.)+vec2(9.,uTime*1.1))-.5));vec3 rf=reflect(rd,nw);rf.y=abs(rf.y)+.02;float fr=.10+.90*pow(1.-max(-rd.y,0.),4.);
   vec3 wa=mix(vec3(.004,.02,.026),sky(rf)*.95,fr)+vec3(1.,.9,.75)*pow(max(dot(rf,md),0.),160.)*1.3+pulse(w)*.5*(.3+nz(w*4.+vec2(0,uTime*2.)));
   vec3 so=vec3(.005,.010,.008)*(.4+fbm(w*2.))+pulse(w)*.07;col=mix(wa,so,smoothstep(1.7,2.1,r+nz(w*2.)*.5));
   float fog=1.-exp(-pow(t*.0145,1.7));col=mix(col,mix(uK1,uK0,.35)*.62+pulse(w)*.12,smoothstep(.3,.7,fbm(w*.10+vec2(-uWind*.03,uTime*.02)))*.6*smoothstep(10.,34.,t));col=mix(col,mix(uK0*.80,uK1,.25),fog);}}
 O=vec4(col,1);}`;
const HEAD = `uniform vec3 uCam;uniform vec2 uLook;uniform float uWind,uGust,uRoll,uAsp,uT;uniform vec4 uP[8];uniform vec3 uPc[8];uniform vec3 uK0,uK1,uK2;uniform float uLev;uniform vec4 uBand0,uBand1;
`;
const TVS = HEAD + `in vec2 aQ;in vec4 aT;in vec4 aO;in vec4 aX;in vec2 aS;                       // corner; tree x,z,height,id; offset + size; axis + kind; depth in crown, roll
out vec2 vU;out vec3 vN,vL,vP;out vec4 vI;
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float nz(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+1.),f.x),f.y);}
float fr(float x){return fract(sin(x*12.9898)*43758.5453);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
float riv(vec2 q){return q.x-1.2-5.5*sin(q.y*.055+.4)-1.6*sin(q.y*.17);}
void main(){vec2 b=aT.xy;b.y=uCam.z-2.+mod(b.y-uCam.z,78.);float r0=riv(b);float push=max(2.5-abs(r0),0.);b.x+=r0>0.?push:-push;     // the forest repeats ahead; trees step back from the river
 float gy=2.0*nz(b*.05+4.)*smoothstep(1.,16.,abs(r0))+5.*smoothstep(22.,60.,abs(r0));
 float a1=nz(b*.06+vec2(-uWind*.24,uWind*.10)),a2=nz(b*.15+vec2(-uWind*.46,uWind*.05)+7.);float gu=(.22*sin(uWind*1.7+b.x*.5+b.y*.3)+2.1*smoothstep(.40,.85,a1*.62+a2*.48))*uGust;
 vec3 o=aO.xyz;float H=min(aT.z,2.7+max(0.,abs(b.x-uCam.x)-2.6)*.62)+o.y;float k=H*H*.011;vec3 c=vec3(b.x,gy,b.y)+vec3(o.x,H,o.z);c.xz+=vec2(1.,.35)*gu*k*1.5;c.y-=gu*gu*k*.10;
 float fl=sin(uWind*4.2+aT.w*9.+o.x*3.+o.z*2.)*(.03+.06*min(gu,2.5));c+=vec3(fl,fl*.7,-fl)*.9;
 // camera axes
 vec3 R=vec3(1,0,0),U=vec3(0,1,0);R.xz=rot(uLook.x)*R.xz;vec3 F=vec3(0,0,1);F.yz=rot(uLook.y)*F.yz;F.xz=rot(uLook.x)*F.xz;U=cross(F,R);
 vec2 q=aQ;vec3 w;if(dot(aX.xyz,aX.xyz)<.01){q=rot(aS.y+fl*2.)*q;w=c+(R*q.x+U*q.y)*aO.w;}
 else{vec3 ax=aX.xyz;ax.y+=fl*1.5-gu*.10;vec3 sd=normalize(cross(ax,normalize(c-uCam)));w=c+ax*(q.x*.5+.5)*1.02+sd*q.y*aO.w;}
 vN=normalize(o*vec3(1.,1.4,1.)-vec3(0,.2,0));vP=w;vU=(aQ*.5+.5);if(dot(aX.xyz,aX.xyz)>.01)vU.x=(vU.x+aS.y)/3.;vI=vec4(aX.w,aS.x,aT.w,length(c-uCam));
 vec3 L=vec3(0);for(int i=0;i<8;i++){if(uP[i].w<=0.)continue;float d=length((b-uP[i].xy)*vec2(1.,.75))-uP[i].z;L+=uPc[i]*uP[i].w*(d>0.?exp(-d*d*1.6):exp(-d*d*.10))*(.30+.9*fr(aT.w+float(i)));}
 float bi=floor(fr(aT.w*2.7)*8.);float bv=bi<4.?uBand0[int(bi)]:uBand1[int(bi)-4];vec3 own=mix(uPc[0],uPc[1],fr(aT.w*5.1));own=mix(own,uPc[2],step(.75,fr(aT.w*7.7)));vL=L*2.2+own*bv*uLev*2.1;vL/=1.+dot(vL,vec3(.33))*.75;
 vec3 v=w-uCam;v.xz=rot(-uLook.x)*v.xz;v.yz=rot(-uLook.y)*v.yz;v.xy=rot(-uRoll)*v.xy;gl_Position=vec4(v.x*1.35/uAsp,v.y*1.35,(v.z*1.004-.8),v.z);}`;
const TFS = `precision highp float;
` + HEAD + `uniform sampler2D tLeaf;in vec2 vU;in vec3 vN,vL,vP;in vec4 vI;out vec4 O;float fr(float x){return fract(sin(x*12.9898)*43758.5453);}
void main(){float kd=floor(vI.x+.5);vec2 u=vec2((clamp(vU.x,.01,.99)+kd)*.25,clamp(vU.y,.01,.99));vec4 l=texture(tLeaf,u);if(l.a<.32)discard;float sp=fr(vI.z*1.3),dp=vI.y;
 vec3 a=mix(vec3(.030,.095,.030),vec3(.075,.135,.030),sp);a=mix(a,vec3(.020,.085,.070),step(.74,sp));if(kd>2.5)a=mix(vec3(.75,.20,.10),vec3(.80,.62,.16),step(.5,fr(vI.z*3.)));if(kd==0.&&l.b>.5&&false)a*=2.;
 vec3 n=normalize(vN),md=normalize(vec3(.42,.42,.80)),rd=normalize(vP-uCam);float ao=mix(.05,1.,dp*dp)*(.22+.78*smoothstep(-.5,.85,n.y));
 float dif=max(dot(n,md),0.),thr=pow(max(dot(rd,md),0.),3.);vec3 c=a*(.35+1.5*l.r)*(uK2*4.5*(.4+.6*max(n.y,0.))+uK1*1.1+vec3(1.10,.95,.75)*dif*1.9+uK0*thr*1.5*smoothstep(-.3,.5,n.y))*ao;
 // light wakes along the veins and pools deep in the crown
 float gl=l.g*(.35+.9*dp)+(1.-dp)*(1.-dp)*1.5+pow(l.r,3.)*.30;c+=vL*gl*(.10+.55*l.r*l.r)*mix(1.15,.55,smoothstep(-.2,.9,n.y));
 float t=vI.w;float mist=exp(-max(vP.y-1.8,0.)*.55)*smoothstep(9.,34.,t)*.75;c=mix(c,mix(uK1,uK0,.35)*.62+vL*.10,mist);
 c=mix(c,mix(uK0*.80,uK1,.25),1.-exp(-pow(t*.0165,1.8)));O=vec4(c,1);}`;
/** leaf atlas, painted once: r = shade, g = veins, a = shape */
export function leafAtlas() {
  const S = 512, c = document.createElement('canvas'); c.width = S * 4; c.height = S; const x = c.getContext('2d'); let sd = 5; const r = () => (sd = (sd * 16807) % 2147483647) / 2147483647;
  const leaf = (px, py, an, L, W, sh) => { x.save(); x.translate(px, py); x.rotate(an); const g = x.createLinearGradient(0, -W, 0, W); const v = k => `rgb(${Math.round(255 * Math.min(1, sh * k))},0,0)`; g.addColorStop(0, v(1.15)); g.addColorStop(.5, v(.72)); g.addColorStop(.52, v(1)); g.addColorStop(1, v(.6)); x.fillStyle = g; x.beginPath(); x.moveTo(0, 0); x.bezierCurveTo(L * .25, -W, L * .7, -W * .9, L, 0); x.bezierCurveTo(L * .7, W * .9, L * .25, W, 0, 0); x.fill(); x.strokeStyle = `rgba(${Math.round(255 * sh)},235,0,.95)`; x.lineWidth = Math.max(1.2, W * .10); x.beginPath(); x.moveTo(0, 0); x.lineTo(L * .93, 0); for (let i = 1; i < 6; i++) { const u = i / 6.5 * L; x.moveTo(u, 0); x.lineTo(u + L * .13, -W * .55); x.moveTo(u, 0); x.lineTo(u + L * .13, W * .55); } x.stroke(); x.restore(); };
  for (let k = 0; k < 2; k++) { const n = k ? 130 : 58, M = S * k + S / 2; const o = Array.from({ length: n }, () => { const a = r() * 6.283, d = Math.sqrt(r()) * S * .34; return [a, d]; }).sort((p, q) => q[1] - p[1]); for (const [a, d] of o) { const L = (k ? 58 : 104) * (.7 + .5 * r()); leaf(M + Math.cos(a) * d, S / 2 + Math.sin(a) * d, a + (r() - .5) * 1.5, L, L * (k ? .24 : .22), .35 + .65 * r()); } }
  x.save(); x.beginPath(); x.rect(S * 2, 0, S, S); x.clip(); for (let i = 1; i < 27; i++) for (const s of [-1, 1]) { const u = i / 27; leaf(S * 2 + u * S * .93, S / 2, s * (1.25 - .75 * u + .1 * r()), S * .47 * Math.sin(Math.min(1, u * 1.15 + .18) * 2.75), 6.5, .4 + .6 * r()); } x.strokeStyle = 'rgb(200,255,0)'; x.lineWidth = 5; x.beginPath(); x.moveTo(S * 2, S / 2); x.lineTo(S * 2.97, S / 2); x.stroke(); x.restore();
  for (let i = 0; i < 46; i++) { const a = r() * 6.283, d = Math.sqrt(r()) * S * .36, px = S * 3.5 + Math.cos(a) * d, py = S / 2 + Math.sin(a) * d; for (let j = 0; j < 5; j++) leaf(px, py, j * 1.257 + a, 40, 13, .5 + .5 * r()); }
  return c;
}
const NZ = `void main(){O=vec4(hash(floor(gl_FragCoord.xy)),0,0,1);}`;
const viz: OriginalViz = {
  title: 'Canopy', sub: 'Over the rainforest at blue hour: bass is the wind, and the trees softly light up with the music',
  setup(E) {
    const s = E.tier.scale; E.buffer('scn', E.W * s, E.H * s); E.program('nz', NZ); E.program('copy', `uniform sampler2D tS;void main(){O=texelFetch(tS,ivec2(gl_FragCoord.xy),0);}`); E.program('scene', SCENE); E.program('post', POST_FS); E.buffer('nz', 256, 256, false);
    const gl = E.gl; for (const b of ['a', 'b']) { gl.bindTexture(gl.TEXTURE_2D, E.bufs.nz[b].t); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT); } E.pass('nz', 'nz');
    this.st = new Strokes(E, 9000); this.sd = 31; this.plant(E); this.wind = 0; this.gust = .4; this.z = 0; this.P = Array.from({ length: 8 }, () => ({ x: 0, z: 0, r: 0, w: 0, k: 0, c: [0, 0, 0] })); this.pi = 0; this.mood = 0; this.K = null; this.B = []; this.bands = new Float32Array(8); this.lev = .1;
    this.F = Array.from({ length: 70 }, () => ({ x: (this.r() - .5) * 26, y: 3 + 5 * this.r(), z: 5 + 24 * this.r(), p: this.r() * 9, s: .5 + this.r() }));
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  /** the forest: every tree is a few lobes, every lobe a dome of leaf clusters. Built once, moved on the GPU. */
  plant(E) {
    const gl = E.gl, r = () => this.r(), D = [], add = (T, o, s, ax, kd, dp, roll) => D.push(T[0], T[1], T[2], T[3], o[0], o[1], o[2], s, ax[0], ax[1], ax[2], kd, dp, roll), Z = [0, 0, 0], dens = E.tier.post > 1 ? 1 : .5;
    for (let gz = 0; gz < 78; gz += 2.05) for (let gx = -42; gx < 44; gx += 2.2) {
      const X = gx + (r() - .5) * 1.9, zz = gz + (r() - .5) * 1.6, id = r() * 100, q = r(), T = [X, (zz + 78) % 78, 0, id];
      if (q < .15) { T[2] = 4.0 + 2.4 * r(); for (let i = 0; i < 15; i++) { const a = i * 2.4 + r() * .4, L = 1.0 + .35 * r(); let up = .95 - i * .045, p = [0, 0, 0]; for (let j = 0; j < 3; j++) { const d = [Math.cos(a) * L * .62, (up - j * .62) * L * .62, Math.sin(a) * L * .62]; add(T, p, .46, d, 2, .35 + .25 * j, j); p = p.map((v, k) => v + d[k]); } } }
      else { const em = q > .88, R = em ? 2.3 + .7 * r() : 1.25 + .55 * r(), fl = em ? .42 : .72, nl = em ? 9 : 6, kd = r() < .5 ? 0 : 1, bl = r() < .07; T[2] = em ? 6.6 + 1.8 * r() : 2.7 + 1.7 * r();
        for (let l = 0; l < nl; l++) { const a = l * 2.4 + r(), d = l ? R * (.45 + .35 * r()) : 0, lr = R * (em ? .42 : .55) * (.8 + .4 * r()), cx = Math.cos(a) * d, cz = Math.sin(a) * d, cy = fl * (R - d * .75) * .8, n = Math.round((em ? 15 : 13) * dens);
          for (let i = 0; i < n; i++) { const th = r() * 6.283, ph = Math.acos(1 - 1.25 * r()), sh = .55 + .5 * r() ** .5, ox = Math.sin(ph) * Math.cos(th) * lr * sh, oz = Math.sin(ph) * Math.sin(th) * lr * sh, oy = Math.cos(ph) * lr * .85 * sh; add(T, [cx + ox, cy + oy, cz + oz], (em ? .52 : .44) * (.75 + .5 * r()), Z, bl && r() < .5 && sh > .85 ? 3 : kd, Math.max(0, Math.min(1, (sh - .5) * 1.5 + (oy > 0 ? .3 : -.1))), r() * 6.283); } } }
    }
    const V = new Float32Array(D); this.n = V.length / 14; const mk = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, '#version 300 es\nprecision highp float;\n' + s); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error('trees: ' + gl.getShaderInfoLog(o)); return o; };
    const p = this.tp = gl.createProgram(); gl.attachShader(p, mk(gl.VERTEX_SHADER, TVS)); gl.attachShader(p, mk(gl.FRAGMENT_SHADER, TFS)); gl.linkProgram(p); if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
    this.va = gl.createVertexArray(); gl.bindVertexArray(this.va); const q = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, q); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW); let l = gl.getAttribLocation(p, 'aQ'); gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, 2, gl.FLOAT, false, 0, 0);
    const b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, V, gl.STATIC_DRAW); let off = 0; for (const [n, k] of [['aT', 4], ['aO', 4], ['aX', 4], ['aS', 2]]) { l = gl.getAttribLocation(p, n); gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, k, gl.FLOAT, false, 56, off); gl.vertexAttribDivisor(l, 1); off += k * 4; } gl.bindVertexArray(null);
    const t = this.lt = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, leafAtlas()); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameterf(gl.TEXTURE_2D, gl.TEXTURE_MAX_LOD, 5);
    // multisampled target with depth, resolved into the scene buffer
    const w = E.bufs.scn.w, h = E.bufs.scn.h, S = E.tier.post > 1 ? 4 : 0; this.ms = gl.createFramebuffer(); gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); const rc = gl.createRenderbuffer(); gl.bindRenderbuffer(gl.RENDERBUFFER, rc); gl.renderbufferStorageMultisample(gl.RENDERBUFFER, S, E.half ? gl.RGBA16F : gl.RGBA8, w, h); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, rc); const rd = gl.createRenderbuffer(); gl.bindRenderbuffer(gl.RENDERBUFFER, rd); gl.renderbufferStorageMultisample(gl.RENDERBUFFER, S, gl.DEPTH_COMPONENT24, w, h); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, rd);
    this.ul = {}; for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) { const u = gl.getActiveUniform(p, i); this.ul[u.name.replace('[0]', '')] = [gl.getUniformLocation(p, u.name), u.type]; }
  },
  /** background and trees share one multisampled frame; the leaf cut-outs use alpha to coverage */
  trees(E, U) {
    const gl = E.gl, b = E.bufs.scn, w = b.w, h = b.h; const bg = E.progs.scene; gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); gl.viewport(0, 0, w, h); gl.clearDepth(1); gl.clear(gl.DEPTH_BUFFER_BIT);
    gl.useProgram(E.progs.copy.p); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, b.read.t); gl.uniform1i(E.progs.copy.loc.tS.l, 0); gl.bindVertexArray(null); gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.useProgram(this.tp); gl.bindVertexArray(this.va); gl.bindTexture(gl.TEXTURE_2D, this.lt); for (const [k, [l, ty]] of Object.entries(this.ul)) { const v = k === 'tLeaf' ? 0 : U[k]; if (v === undefined) continue; if (ty === gl.SAMPLER_2D) gl.uniform1i(l, 0); else if (ty === gl.FLOAT) gl.uniform1f(l, v); else gl[ty === gl.FLOAT_VEC2 ? 'uniform2fv' : ty === gl.FLOAT_VEC3 ? 'uniform3fv' : 'uniform4fv'](l, v); }
    gl.enable(gl.DEPTH_TEST); gl.depthFunc(gl.LESS); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, this.n); gl.disable(gl.DEPTH_TEST); gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.ms); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, b.read.fb); gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.NEAREST);
  },
  flock(n, S) { const r = () => this.r(), sx = r() < .5 ? -1 : 1, cx = -sx * (3 + 5 * r()), cz = this.z + 11 + 7 * r(); for (let i = 0; i < n; i++) this.B.push({ x: cx + (r() - .5) * 5, y: 3.6 + r() * .8, z: cz + (r() - .5) * 5, vx: sx * (2.2 + 1.8 * r()), vy: 2.6 + 2.0 * r(), vz: (r() - .25) * 2.6, f: r() * 6, s: .30 + .14 * r(), t: -r() * .5, c: S[Math.floor(r() * S.length)] }); },
  frame(E, a, t, dt) {
    const live = 1 - a.sil, asp = E.W / E.H, L = (p, q, k) => p + (q - p) * k, r = () => this.r();
    this.wind += dt * (.55 + 1.5 * a.sub + .9 * a.mid) * (.35 + .65 * live); const G = (.35 + 1.15 * a.sub + .5 * a.kick) * (.25 + .75 * live) + (a.slam > .4 ? 1.6 : 0); this.gust += (G - this.gust) * Math.min(1, dt * (G > this.gust ? 5 : 1.1)); this.z += dt * (.75 + .5 * a.mid) * (.4 + .6 * live);
    if (a.slam > .4) this.mood++;
    const PC = [[[.15, 1.3, .85], [.75, 1.3, .20], [1.5, .55, .15]], [[.20, .60, 1.7], [.10, 1.3, 1.2], [1.3, .25, 1.1]], [[1.6, .50, .15], [1.5, .20, .60], [1.3, 1.1, .25]], [[.75, .30, 1.7], [.15, 1.1, 1.4], [1.5, .35, .75]]][this.mood % 4];
    const KS = [[[.70, .34, .24], [.20, .13, .30], [.018, .038, .11]], [[.32, .42, .62], [.10, .14, .34], [.010, .028, .10]], [[.80, .26, .22], [.28, .08, .24], [.030, .022, .10]], [[.42, .30, .60], [.15, .10, .34], [.016, .020, .10]]][this.mood % 4];
    if (!this.K) { this.K = KS.map(v => [...v]); this.C = PC.map(v => [...v]); } KS.forEach((v, i) => v.forEach((x, j) => this.K[i][j] = L(this.K[i][j], x, dt * 1.2))); PC.forEach((v, i) => v.forEach((x, j) => this.C[i][j] = L(this.C[i][j], x, dt * 3)));
    // a hit lights one part of the forest and the glow travels outward from crown to crown
    if (a.hit > .15) { const q = this.P[this.pi++ % 8], big = a.slam > .4; Object.assign(q, { x: big ? 0 : (r() - .5) * 20, z: this.z + (big ? 6 : 7 + 15 * r()), r: 0, w: (.35 + .75 * a.hit) * (big ? 1.9 : 1), v: big ? 17 : 4.5 + 5 * a.hit, k: big ? .75 : 1.5, c: PC[Math.floor(r() * 3)] }); if (big) this.flock(46, [[1.1, .07, .05], [1.1, .07, .05], [.08, .30, 1.1], [1.1, .65, .06]]); else if (a.hit > .5 && r() < .5) this.flock(9, [[.9, .85, .75], [1.1, .07, .05]]); }
    const U = new Float32Array(32), C = new Float32Array(24); this.P.forEach((q, i) => { q.r += (q.v || 0) * dt; q.w *= Math.exp(-dt * (q.k || 1)); U.set([q.x, q.z, q.r, q.w < .01 ? 0 : q.w], i * 4); C.set(q.w > .01 ? q.c : this.C[i % 3], i * 3); });
    for (let i = 0; i < 3; i++) if (U[i * 4 + 3] === 0) C.set(this.C[i], i * 3);
    for (let i = 0; i < 8; i++) { let v = 0; for (let j = 0; j < 7; j++) v = Math.max(v, a.spec[1 + i * 7 + j] || 0); v *= live; this.bands[i] += (v * v - this.bands[i]) * Math.min(1, dt * (v * v > this.bands[i] ? 14 : 2.6)); }
    const cam = [.8 + 5.5 * Math.sin(this.z * .055 + .4) * .75, 8.6 + .5 * Math.sin(t * .23), this.z - 2], look = [.10 + .10 * Math.sin(t * .12) + .02 * this.gust * Math.sin(t * 2.1), -.235 + .02 * Math.sin(t * .2) + .010 * this.gust * Math.sin(t * 2.7)], roll = .035 * Math.sin(t * .31);
    const TU = { uCam: cam, uLook: look, uRoll: roll, uWind: this.wind, uGust: this.gust, uP: U, uPc: C, uK0: this.K[0], uK1: this.K[1], uK2: this.K[2], uBand0: [...this.bands.slice(0, 4)], uBand1: [...this.bands.slice(4)], uLev: .42, uAsp: asp, uT: t };
    E.pass('scene', 'scn', { tNz: 'nz' }, TU); this.trees(E, TU);
    const cy = Math.cos(look[0]), sy = Math.sin(look[0]), cp = Math.cos(look[1]), sp = Math.sin(look[1]), cr = Math.cos(roll), sr = Math.sin(roll);
    const proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; const X = cy * x - sy * z, Z1 = sy * x + cy * z, Y = cp * y - sp * Z1, Z = sp * y + cp * Z1; if (Z < .5) return null; const px = X / Z * 1.35, py = Y / Z * 1.35; return [(cr * px - sr * py + asp) * .5, (sr * px + cr * py + 1) * .5, .675 / Z]; };
    // macaws
    for (const b of this.B) { b.t += dt; if (b.t < 0) continue; b.vy += (.5 - b.vy) * dt * .8; b.x += b.vx * dt; b.y += b.vy * dt; b.z += b.vz * dt; b.f += dt * (15 - 4 * Math.min(1, b.t * .4)); const h = Math.hypot(b.vx, b.vz), dx = b.vx / h, dz = b.vz / h, s = b.s, fl = Math.sin(b.f), k = .45 + .8 * a.kick * live, dk = b.c.map(v => v * .28);
      const pt = (f, o, u, w, c) => { const P = proj(b.x + dx * f * s - dz * o * s, b.y + u * s, b.z + dz * f * s + dx * o * s); return P && { x: P[0], y: P[1], w: Math.max(.0007, w * s * P[2]), c, k: k, a: 1 }; };
      const lines = [[pt(-2.3, 0, -.25, .03, b.c), pt(-1.1, 0, -.05, .09, b.c), pt(0, 0, 0, .20, b.c), pt(.62, 0, .10, .15, b.c), pt(.85, 0, .06, .04, [.8, .7, .5])]]; for (const e of [-1, 1]) lines.push([pt(.15, 0, .05, .30, b.c), pt(.22, e * .75, .42 * fl, .30, [b.c[0] * .8 + .1, b.c[1] + .18, b.c[2] + .05]), pt(-.12, e * 1.55, .95 * fl - .1, .16, dk.map((v, i) => v + [.02, .10, .55][i])), pt(-.35, e * 1.95, 1.1 * fl - .2, .03, dk)]);
      for (const l of lines) if (l.every(Boolean)) this.st.line(l); }
    this.B = this.B.filter(b => b.t < 7); this.st.flush('scn', 'over', 0);
    // fireflies drift above the crowns, blinking on the high notes
    for (const f of this.F) { const z = this.z + ((f.z - this.z * .999) % 24 + 24) % 24 + 4, x = f.x + Math.sin(t * .5 * f.s + f.p) * 1.2 + this.gust * .4, y = f.y + Math.sin(t * .7 * f.s + f.p * 2) * .5, P = proj(x, y, z); if (!P) continue; const b = Math.max(0, Math.sin(t * 1.6 * f.s + f.p * 5)) ** 3 * (.12 + 1.5 * a.high) * live, w = Math.min(.0035, .030 * P[2]), c = this.C[Math.floor(f.p) % 3]; for (const [m, k] of [[1, 2.6], [4, .10]]) this.st.line([-1, -.5, 0, .5, 1].map(v => ({ x: P[0], y: P[1] + w * m * v, w: w * m * Math.sqrt(1.02 - v * v), c, k: b * k * (1 - .8 * Math.abs(v)), a: 0 }))); }
    this.st.flush('scn', 'add', 1);
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .55, uCA: E.tier.post > 1 ? .003 : 0, uThresh: .6 });
  },
};

export default viz;

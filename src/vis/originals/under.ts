// Under the Canopy: night on the forest floor, looking up. Neon runs through the veins of everything that grows,
// kicks climb the trunks as light, hits wake whole groves, and the stars show through the gaps overhead.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
import { leafAtlas } from "./canopy";
const COM = `uniform vec3 uCam;uniform vec2 uLook;uniform float uWind,uGust,uRoll,uAsp,uT,uStar,uGlow;uniform vec4 uP[8];uniform vec3 uPc[8];uniform vec3 uC0,uC1,uC2;uniform vec4 uK,uKa;uniform vec4 uBand0,uBand1;
`;
const HAZE = `vec3 haze(vec3 rd){float s=smoothstep(-.7,.7,rd.x+.25*sin(uT*.11));vec3 h=mix(uC0,uC1,s)*.042+uC2*.006;return h*(.55+.75*uGlow)*exp(-max(rd.y,0.)*2.6)+vec3(.002,.004,.012);}
`;
const SCENE = COM.replace('uniform float uWind,uGust,uRoll,uAsp,uT', 'uniform float uWind,uGust,uRoll,uAsp,uT') + HAZE + `uniform sampler2D tNz;
float nz(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return textureLod(tNz,(i+f+.5)/256.,0.).r;}
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<5;i++){s+=a*nz(p);p=rot(.6)*p*2.03+3.1;a*=.5;}return s;}
vec3 stars(vec3 rd){vec2 q=rd.xz/(rd.y+.55);q=rot(.5+uT*.004)*q;vec3 c=mix(vec3(.010,.018,.060),vec3(.004,.007,.030),smoothstep(.1,.9,rd.y));
 float band=exp(-pow((q.x*.9+q.y*.25-.12+.20*(fbm(q*2.)-.5))*2.7,2.));float cl=fbm(q*4.+2.),dk=fbm(q*6.5+9.);c+=band*(vec3(.12,.10,.25)*cl*1.5+mix(uC1,uC0,cl)*.13*cl)*smoothstep(.72,.36,dk)*uStar;
 for(int k=0;k<3;k++){float s=34.+float(k)*34.;vec2 g=q*s+float(k)*7.,i=floor(g);float h=hash(i+float(k)*31.);if(h>.80-.35*band){vec2 o=vec2(hash(i+3.1),hash(i+7.7))-.5;float d=length(fract(g)-.5-o*.7),m=pow(fract(h*91.7),5.)*1.5+.14;float tw=.65+.35*sin(uT*(2.+5.*fract(h*37.))+h*90.);tw=mix(tw,tw*(.6+2.2*uHigh),fract(h*53.));c+=mix(vec3(.65,.78,1.),vec3(1.,.82,.62),step(.72,fract(h*17.)))*m*tw*smoothstep(.115,.0,d)*(3.4-.6*float(k))*uStar;}}
 return c;}
void main(){vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;p=rot(uRoll)*p;vec3 rd=normalize(vec3(p,1.15));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 c=haze(rd);
 if(rd.y>0.)c+=stars(rd)*smoothstep(.16,.46,rd.y);else{float t=-uCam.y/rd.y;vec2 w=uCam.xz+rd.xz*t;float n=fbm(w*1.7),m=fbm(w*.7+5.);vec3 g=vec3(.006,.012,.012)*(.4+n);g+=mix(uC0,uC2,smoothstep(.4,.6,m))*pow(n,4.)*1.4*(.35+uGlow);for(int i=0;i<8;i++){float d=length(w-uP[i].xy)-uP[i].z;g+=uPc[i]*uP[i].w*exp(-d*d*1.8)*n*.5;}c=mix(g,c,1.-exp(-t*.07));}O=vec4(c,1);}`;
const VS = COM + `in vec2 aQ;in vec4 aT;in vec4 aO;in vec4 aX;in vec2 aS;out vec2 vU;out vec3 vN,vL,vP;out vec4 vI;
float h2(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float nz(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+1.),f.x),f.y);}
float fr(float x){return fract(sin(x*12.9898)*43758.5453);}mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
void main(){vec2 b=aT.xy;b.y=uCam.z-3.+mod(b.y-uCam.z,46.);float kd=aX.w,gu=(.25*sin(uWind*1.6+b.x*.4+b.y*.3)+1.9*smoothstep(.38,.85,nz(b*.09+vec2(-uWind*.35,uWind*.12))))*uGust,fl=sin(uWind*4.+aT.w*9.+aO.x*3.+aO.z*2.)*(.02+.05*min(gu,2.5));
 vec3 R=vec3(1,0,0),F=vec3(0,0,1);R.xz=rot(uLook.x)*R.xz;F.yz=rot(uLook.y)*F.yz;F.xz=rot(uLook.x)*F.xz;vec3 U=cross(F,R);bool ax=dot(aX.xyz,aX.xyz)>.0001;float e=aQ.x*.5+.5;vec3 c=vec3(b.x,0.,b.y)+aO.xyz,w;
 if(!ax){float H=c.y*c.y*.0035;c.xz+=vec2(1.,.3)*gu*H;if(kd>2.5&&kd<3.5&&aS.x>0.)c.xz+=vec2(sin(uWind*1.3+aT.w),cos(uWind*1.1+aT.w*2.)*.6)*uGust*aS.x*aS.x*.024;c+=vec3(fl,fl*.7,-fl);vec2 q=rot(aS.y+fl*2.)*aQ;w=c+(R*q.x+U*q.y)*aO.w;}
 else{vec3 a=aX.xyz;if(kd>6.5||(kd>1.5&&kd<2.5)){a.y+=fl*1.6-gu*.06+uK.w*.0;a.x+=gu*.10;}w=c+a*e;float wd=aO.w;if(kd>3.5&&kd<4.5){wd*=.62+1.5*exp(-w.y*1.5)+.25*smoothstep(6.,9.,w.y);}if(kd>4.5&&kd<5.5){float hg=aS.x+e*length(a);w.xz+=vec2(sin(uWind*1.3+aT.w),cos(uWind*1.1+aT.w*2.)*.6)*uGust*hg*hg*.024*step(.001,aS.x+step(a.y,0.));}
  w.xz+=vec2(1.,.3)*gu*w.y*w.y*.0035*step(kd,5.5)*step(3.5,kd);vec3 sd=normalize(cross(a,normalize(w-uCam)));w+=sd*aQ.y*wd;c=c+a*.5;}
 vN=normalize(aO.xyz-vec3(0.,aT.z,0.)+vec3(0,.01,0));vP=w;vU=aQ*.5+.5;if(kd>1.5&&kd<2.5)vU.x=(vU.x+aS.y)/3.;vI=vec4(kd,aS.x,aT.w,length(w-uCam));
 vec3 L=vec3(0);for(int i=0;i<8;i++){if(uP[i].w<=0.)continue;float d=length(b-uP[i].xy)-uP[i].z+c.y*.25;L+=uPc[i]*uP[i].w*(d>0.?exp(-d*d*.9):exp(-d*d*.12))*(.35+.9*fr(aT.w+float(i)));}
 int bi=int(floor(fr(aT.w*2.7)*8.));float bv=bi<4?uBand0[bi]:uBand1[bi-4];float s=fr(aT.w*5.1);vec3 own=s<.42?uC0:s<.78?uC1:uC2;vL=own*(.16+.95*bv+.25*uGlow)+L*1.25;vL/=1.+dot(vL,vec3(.33))*.45;vL=max(mix(vec3(dot(vL,vec3(.33))),vL,1.4),0.);
 vec3 v=w-uCam;v.xz=rot(-uLook.x)*v.xz;v.yz=rot(-uLook.y)*v.yz;v.xy=rot(-uRoll)*v.xy;gl_Position=vec4(v.x*1.15/uAsp,v.y*1.15,v.z*1.004-.5,v.z);}`;
const FS = COM + HAZE + `uniform sampler2D tLeaf,tNz;in vec2 vU;in vec3 vN,vL,vP;in vec4 vI;out vec4 O;float fr(float x){return fract(sin(x*12.9898)*43758.5453);}
float nz(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return textureLod(tNz,(i+f+.5)/256.,0.).r;}
void main(){float kd=floor(vI.x+.5),A=1.,t=vI.w;vec3 rd=normalize(vP-uCam),c;vec2 q=vU*2.-1.;float under=exp(-max(vP.y,0.)*.20);vec3 amb=vec3(.010,.020,.034)+haze(vec3(rd.x,0.,rd.z))*1.1*under;
 if(kd<3.5){vec4 l=texture(tLeaf,vec2((clamp(vU.x,.01,.99)+kd)*.25,clamp(vU.y,.01,.99)));A=clamp((l.a-.38)/max(fwidth(l.a),.001)+.5,0.,1.);if(A<.02)discard;
  vec3 a=mix(vec3(.10,.42,.24),vec3(.12,.30,.42),fr(vI.z*1.3));if(kd<1.5){c=a*(.25+1.4*l.r)*amb*3.2+vL*(l.g*l.g*.62+.16*pow(l.r,3.)+.012)*(.85+.8*under)*(.30+1.*vI.y*vI.y);c+=vec3(.16,.22,.42)*pow(l.r,2.)*smoothstep(.2,1.,vN.y)*.10*uStar;}
  else if(kd<2.5){c=a*(.25+1.2*l.r)*amb*3.+vL*(l.g*l.g*.95+.20*l.r*l.r);}
  else c=vL*(.10+1.5*pow(l.r,3.))+vec3(1.,.85,.6)*l.g*l.g*.30*dot(vL,vec3(.33));}
 else if(kd<4.5){float v=clamp(q.y,-1.,1.),z=sqrt(max(1.-v*v,0.)),an=asin(v)+vI.z*3.,y=vP.y;float rg=nz(vec2(an*7.,y*1.1+vI.z))*.6+nz(vec2(an*17.,y*3.1))*.4,cr=smoothstep(.35,.62,rg);A=clamp((1.-abs(q.y))/max(fwidth(q.y),.001),0.,1.);
  c=vec3(.42,.36,.40)*(.25+.9*cr)*amb*(1.2+2.2*pow(abs(v),2.5));float k=0.;for(int i=0;i<4;i++){float d=y-(uK[i]*7.5-.5);k+=uKa[i]*(d>0.?exp(-d*d*5.):exp(-d*d*.55));}
  float h1=abs(fract(an*.318+y*.17+.10*sin(y*1.3+vI.z*7.)+.12*nz(vec2(y*2.,vI.z)))-.5)*2.,h3=abs(fract(-an*.477+y*.26+.12*sin(y*2.1+vI.z*3.)+.5)-.5)*2.;float w1=smoothstep(.10,.015,h1)+.55*smoothstep(.08,.01,h3),g1=exp(-h1*9.)+.5*exp(-h3*11.);
  c+=vL*(w1*(.45+3.2*k)+g1*(.10+.75*k))*(.35+.65*z)*exp(-max(y-5.,0.)*.25)*(.55+.6*rg);float ms=smoothstep(.55,.75,nz(vec2(an*2.,y*.9+3.)))*exp(-y*.7);c+=vL*ms*cr*.30;}
 else if(kd<5.5){A=clamp((1.-abs(q.y))/max(fwidth(q.y),.001),0.,1.);c=vec3(.10,.25,.16)*amb*2.+vL*(.30+.9*pow(max(sin(vP.y*5.-uT*3.+vI.z*8.),0.),6.))*(1.-q.y*q.y);}
 else if(kd<6.5){float r=length(q*vec2(1.,q.y>0.?1.15:2.6));A=clamp((1.-r)/max(fwidth(r),.001),0.,1.);if(A<.02)discard;float gi=.6+.4*sin(atan(q.x,q.y+.9)*46.);c=q.y>.0?vL*(.10+.55*pow(r,5.))+vec3(.25,.20,.22)*amb*2.*(1.-r*.5):vL*(1.3*gi*(1.-r*.45)+.25);}
 else if(kd>7.5){A=clamp((1.-abs(q.y))/max(fwidth(q.y),.001),0.,1.);c=vec3(.30,.27,.30)*amb*(1.-.6*q.y*q.y)+vL*.05;}
 else{float u=clamp(vU.x,0.,1.),v=abs(q.y),w=.97*sqrt(max(u*1.0,0.))*pow(max(1.-u,0.),.62)*1.62;w=min(w,.97);float vw=v/max(w,.02),f=fract(u*4.6-v*1.15+vw*vw*.25+.15);float cut=smoothstep(.42,.62,vw)*step(.20,u)*step(u,.93);float slot=min(f,1.-f)-.085*smoothstep(.42,1.,vw)-.015;float d=min((w-v)*2.2,mix(1.,slot*1.5,cut));A=clamp(d/max(fwidth(d),.001),0.,1.);if(A<.02)discard;float rib=exp(-v*42.),sv=exp(-abs(f-.5)*26.)*smoothstep(1.,.2,vw),fv=smoothstep(.62,.80,nz(vec2(u*46.-v*20.,v*34.)));
  float sh=.5+.5*sin(f*6.283-1.6);c=vec3(.08,.42,.27)*(.25+1.0*sh)*amb*3.4+vL*(rib*1.3+sv*.70+fv*.10+.10*sh*sh+.50*exp(-d*30.));}
 if(A<.02)discard;float fg=1.-exp(-pow(t*.052,1.6));c=mix(c,haze(rd)*1.25,fg*(.55+.45*under));O=vec4(max(c,0.),A);}`;
const NZ = `void main(){O=vec4(hash(floor(gl_FragCoord.xy)),0,0,1);}`;
const PAL = [[[.05, 1.25, 1.15], [1.45, .12, .95], [.45, 1.35, .15]], [[.95, .15, 1.6], [.05, .85, 1.6], [1.5, .45, .10]], [[.10, 1.4, .50], [.35, .25, 1.75], [1.55, .20, .55]], [[1.5, .15, .45], [.05, 1.15, 1.35], [1.35, .95, .10]]];
const viz: OriginalViz = {
  title: 'Under the Canopy', sub: 'Night in a neon jungle: kicks climb the trunks, hits wake the leaves, stars show through the gaps',
  setup(E) {
    const s = E.tier.scale, gl = E.gl; E.buffer('scn', E.W * s, E.H * s); E.program('nz', NZ); E.program('copy', `uniform sampler2D tS;void main(){O=vec4(texelFetch(tS,ivec2(gl_FragCoord.xy),0).rgb,1.);}`); E.program('scene', SCENE); E.program('post', POST_FS); E.buffer('nz', 256, 256, false);
    for (const b of ['a', 'b']) { gl.bindTexture(gl.TEXTURE_2D, E.bufs.nz[b].t); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT); } E.pass('nz', 'nz');
    this.st = new Strokes(E, 6000); this.sd = 77; this.wind = 0; this.gust = .4; this.z = 0; this.glow = .2; this.P = Array.from({ length: 8 }, () => ({ x: 0, z: 0, r: 0, w: 0, k: 1, v: 0, c: [0, 0, 0] })); this.pi = 0; this.mood = 0; this.C = null; this.bands = new Float32Array(8); this.K = [9, 9, 9, 9]; this.Ka = [0, 0, 0, 0]; this.ki = 0; this.pk = 0; this.star = 1; this.M = []; this.plant(E);
    this.F = Array.from({ length: 34 }, () => ({ x: (this.r() - .5) * 12, y: .5 + 4 * this.r(), z: 24 * this.r(), p: this.r() * 9, s: .5 + this.r() }));
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  /** trees, vines, shelf fungi, ferns and split leaves: one instanced mesh, built once and moved on the GPU */
  plant(E) {
    const gl = E.gl, r = () => this.r(), D = [], hi = E.tier.post > 1, dens = hi ? 1 : .55, O0 = [0, 0, 0], add = (T, o, s, ax, kd, dp = 1, roll = 0) => D.push(T[0], T[1], T[2], T[3], o[0], o[1], o[2], s, ax[0], ax[1], ax[2], kd, dp, roll);
    const vine = (T, o, len, big) => { let p = [...o]; const n = Math.max(3, Math.round(len / .8)); for (let j = 0; j < n; j++) { const a = [(r() - .5) * .10, -len / n, (r() - .5) * .10]; add(T, p, big ? .022 : .013, a, 5, Math.max(.002, o[1] - p[1])); if (r() < .75) add(T, [p[0] + (r() - .5) * .14, p[1] - .2, p[2]], .12 + .10 * r(), O0, 0, Math.min(1, .3 + r()), r() * 6.28); p = p.map((v, k) => v + a[k]); } add(T, p, .12 + .11 * r(), O0, 3, o[1] - p[1], r() * 6.28); };
    for (let gz = 0; gz < 46; gz += 3.1) for (let gx = -19; gx < 20; gx += 3.3) {
      let x = gx + (r() - .5) * 2.3; if (Math.abs(x) < 2.1) x = (x < 0 ? -1 : 1) * (2.1 + .9 * r()); const top = 6.6 + 3.6 * r(), T = [x, (gz + r() * 2.4) % 46, top, r() * 100], tw = .15 + .20 * r() ** 1.6, bx = (r() - .5) * 1.1, bz = (r() - .5) * 1.1; let p = [0, -.1, 0]; const N = 11;
      for (let j = 0; j < N; j++) { const u = ((j + 1) / N) ** 1.7, q = [bx * u * u + .10 * Math.sin(u * 7 + T[3]), top * u, bz * u * u]; add(T, p, tw, q.map((v, k) => (v - p[k]) * 1.015), 4); p = q; }
      const R = 1.45 + .75 * r(), kd = r() < .5 ? 0 : 1; for (let l = 0; l < 6; l++) { const a = l * 2.4 + r(), d = l ? R * (.5 + .45 * r()) : 0, C = [p[0] + Math.cos(a) * d, top + .3 + (R - d) * .5 + r() * .5, p[2] + Math.sin(a) * d]; if (l) add(T, [p[0], top - .7 - .5 * r(), p[2]], .034, C.map((v, k) => v - [p[0], top - .7, p[2]][k]), 8, 0); const lr = R * .52, n = Math.round(13 * dens); for (let i = 0; i < n; i++) { const th = r() * 6.283, ph = Math.acos(1 - 2 * r()), sh = .4 + .6 * r() ** .5; add(T, [C[0] + Math.sin(ph) * Math.cos(th) * lr * sh, C[1] + Math.cos(ph) * lr * .55 * sh, C[2] + Math.sin(ph) * Math.sin(th) * lr * sh], .50 * (.7 + .6 * r()), O0, kd, .3 + .7 * sh * (Math.cos(ph) < .2 ? 1 : .5), r() * 6.283); } }
      for (let i = 0, n = 1 + Math.floor(r() * 3); i < n; i++) { const a = r() * 6.283, d = .7 + 1.4 * r(); vine(T, [p[0] + Math.cos(a) * d, top + .1, p[2] + Math.sin(a) * d], 2 + 4.2 * r(), r() < .4); }
      if (r() < .62) { let y = .5 + r(); const sx = x > 0 ? -1 : 1, n = 3 + Math.floor(5 * r()); for (let i = 0; i < n; i++) { const s = (.13 + .15 * r()) * (1 - i / n * .5), u = y / top; add(T, [bx * u * u + .10 * Math.sin(u * 7 + T[3]) + sx * tw * (.5 + .35 * (i % 2)), y, bz * u * u - tw * 1.1], s, O0, 6, 1, (r() - .5) * .3); y += .22 + .28 * r(); } } }
    for (let i = 0; i < Math.round(190 * dens); i++) { let x = (r() - .5) * 20; if (Math.abs(x) < 1.0) x = Math.sign(x || 1) * (1.0 + .8 * r()); const T = [x, r() * 46, 0, r() * 100], q = r();
      if (q < .46) { const n = 9 + Math.floor(r() * 4), L = .55 + .55 * r(); for (let k = 0; k < n; k++) { const a = k * 2.4 + r() * .4; let up = 1.15 + .3 * r(), p = [0, .05, 0]; for (let j = 0; j < 3; j++) { const d = [Math.cos(a) * L * .55, (up - j * .62) * L * .55, Math.sin(a) * L * .55]; add(T, p, .24 * L, d, 2, .5, j); p = p.map((v, m) => v + d[m]); } } }
      else if (q < .86) { const n = 4 + Math.floor(r() * 4), S = .55 + .65 * r(); for (let k = 0; k < n; k++) { const a = k * 2.4 + r(), h = S * (.7 + .8 * r()), p = [Math.cos(a) * .28 * S, h, Math.sin(a) * .28 * S]; add(T, [0, 0, 0], .016, p, 5, 0); add(T, p, .40 * S, [Math.cos(a) * .85 * S, (.30 - .55 * r()) * S, Math.sin(a) * .85 * S], 7, 1); } }
      else for (let k = 0; k < 6; k++) { const a = r() * 6.28, d = .35 * r(), h = .12 + .4 * r(); add(T, [Math.cos(a) * d, 0, Math.sin(a) * d], .014, [0, h, 0], 5, 0); add(T, [Math.cos(a) * d, h, Math.sin(a) * d], .07 + .10 * r(), O0, 6, 1, 0); } }
    const V = new Float32Array(D); this.n = V.length / 14; const mk = (t, q) => { const o = gl.createShader(t); gl.shaderSource(o, '#version 300 es\nprecision highp float;\n' + q); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error('jungle: ' + gl.getShaderInfoLog(o)); return o; };
    const p = this.tp = gl.createProgram(); gl.attachShader(p, mk(gl.VERTEX_SHADER, VS)); gl.attachShader(p, mk(gl.FRAGMENT_SHADER, FS)); gl.linkProgram(p); if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
    this.va = gl.createVertexArray(); gl.bindVertexArray(this.va); const q = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, q); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW); let l = gl.getAttribLocation(p, 'aQ'); gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, 2, gl.FLOAT, false, 0, 0);
    const b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, V, gl.STATIC_DRAW); let off = 0; for (const [n, k] of [['aT', 4], ['aO', 4], ['aX', 4], ['aS', 2]]) { l = gl.getAttribLocation(p, n); gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, k, gl.FLOAT, false, 56, off); gl.vertexAttribDivisor(l, 1); off += k * 4; } gl.bindVertexArray(null);
    const t = this.lt = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, leafAtlas()); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameterf(gl.TEXTURE_2D, gl.TEXTURE_MAX_LOD, 5);
    const w = E.bufs.scn.w, h = E.bufs.scn.h, S = this.S = hi ? 4 : 0; this.ms = gl.createFramebuffer(); gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); for (const [fm, at] of [[E.half ? gl.RGBA16F : gl.RGBA8, gl.COLOR_ATTACHMENT0], [gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT]]) { const rb = gl.createRenderbuffer(); gl.bindRenderbuffer(gl.RENDERBUFFER, rb); gl.renderbufferStorageMultisample(gl.RENDERBUFFER, S, fm, w, h); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, at, gl.RENDERBUFFER, rb); }
    this.ul = {}; for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) { const u = gl.getActiveUniform(p, i); this.ul[u.name.replace('[0]', '')] = [gl.getUniformLocation(p, u.name), u.type]; }
  },
  jungle(E, U) {
    const gl = E.gl, b = E.bufs.scn, w = b.w, h = b.h; gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); gl.viewport(0, 0, w, h); gl.clearDepth(1); gl.clear(gl.DEPTH_BUFFER_BIT); gl.useProgram(E.progs.copy.p); gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, b.read.t); gl.uniform1i(E.progs.copy.loc.tS.l, 0); gl.bindVertexArray(null); gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.useProgram(this.tp); gl.bindVertexArray(this.va); gl.bindTexture(gl.TEXTURE_2D, this.lt); gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, E.bufs.nz.read.t); gl.activeTexture(gl.TEXTURE0); for (const [k, [l, ty]] of Object.entries(this.ul)) { if (ty === gl.SAMPLER_2D) { gl.uniform1i(l, k === 'tNz' ? 1 : 0); continue; } const v = U[k]; if (v === undefined) continue; if (ty === gl.FLOAT) gl.uniform1f(l, v); else gl[ty === gl.FLOAT_VEC2 ? 'uniform2fv' : ty === gl.FLOAT_VEC3 ? 'uniform3fv' : 'uniform4fv'](l, v); }
    gl.enable(gl.DEPTH_TEST); gl.depthFunc(gl.LESS); if (this.S) gl.enable(gl.SAMPLE_ALPHA_TO_COVERAGE); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, this.n); gl.disable(gl.SAMPLE_ALPHA_TO_COVERAGE); gl.disable(gl.DEPTH_TEST); gl.bindVertexArray(null); gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.ms); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, b.read.fb); gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.NEAREST);
  },
  frame(E, a, t, dt) {
    const live = 1 - a.sil, asp = E.W / E.H, L = (p, q, k) => p + (q - p) * k, r = () => this.r(), kick = a.kick > this.pk + .22; this.pk = a.kick;
    this.wind += dt * (.5 + 1.4 * a.sub + .7 * a.mid) * (.35 + .65 * live); const G = (.35 + 1.1 * a.sub + .4 * a.kick) * (.25 + .75 * live) + (a.slam > .4 ? 1.5 : 0); this.gust += (G - this.gust) * Math.min(1, dt * (G > this.gust ? 5 : 1.1)); this.z += dt * (.45 + .45 * a.mid + .3 * a.sub) * (.35 + .65 * live);
    if (a.slam > .4) this.mood++; const PC = PAL[this.mood % 4]; if (!this.C) this.C = PC.map(v => [...v]); PC.forEach((v, i) => v.forEach((x, j) => this.C[i][j] = L(this.C[i][j], x, Math.min(1, dt * 9))));
    // kicks send light up the trunks; hits send a ring of light through the grove
    this.K = this.K.map(v => v + dt); if (kick || a.hit > .15) { const i = this.ki++ % 4; this.K[i] = 0; this.Ka[i] = Math.min(1.3, .45 + .5 * a.kick + .6 * a.hit) * live; } const Ka = this.Ka.map((v, i) => v * Math.max(0, 1 - this.K[i] / 1.7));
    if (a.hit > .15) { const q = this.P[this.pi++ % 8], big = a.slam > .4; Object.assign(q, { x: big ? 0 : (r() - .5) * 11, z: this.z + (big ? 1 : 3 + 11 * r()), r: 0, w: (.40 + .8 * a.hit) * (big ? 1.8 : 1), v: big ? 13 : 4 + 4 * a.hit, k: big ? .9 : 1.7, c: PC[Math.floor(r() * 3)] }); if (big) for (let i = 0; i < 3; i++) this.M.push({ x: .15 * asp + r() * asp * .7, y: .74 + .26 * r(), dx: (r() < .5 ? -1 : 1) * (.7 + .6 * r()), dy: -.22 - .25 * r(), t: -.28 * i, L: .75 }); }
    this.glow += ((.12 + .55 * a.sub + .35 * a.kick) * live + .04 - this.glow) * dt * 5; this.star += ((a.sil > .5 ? 1.55 : 1.0) - this.star) * dt * 1.2;
    const U = new Float32Array(32), C = new Float32Array(24); this.P.forEach((q, i) => { q.r += q.v * dt; q.w *= Math.exp(-dt * q.k); U.set([q.x, q.z, q.r, q.w < .01 ? 0 : q.w], i * 4); C.set(q.c, i * 3); });
    for (let i = 0; i < 8; i++) { let v = 0; for (let j = 0; j < 7; j++) v = Math.max(v, a.spec[1 + i * 7 + j] || 0); v *= live; this.bands[i] += (v * v - this.bands[i]) * Math.min(1, dt * (v * v > this.bands[i] ? 14 : 3)); }
    const cam = [.45 * Math.sin(t * .17), 1.15 + .10 * Math.sin(t * .31), this.z], look = [.16 * Math.sin(t * .13), .47 + .07 * Math.sin(t * .19) + .006 * this.gust * Math.sin(t * 2.3)], roll = .05 * Math.sin(t * .23);
    const TU = { uCam: cam, uLook: look, uRoll: roll, uWind: this.wind, uGust: this.gust, uP: U, uPc: C, uC0: this.C[0], uC1: this.C[1], uC2: this.C[2], uBand0: [...this.bands.slice(0, 4)], uBand1: [...this.bands.slice(4)], uAsp: asp, uT: t, uK: this.K, uKa: Ka, uStar: this.star, uGlow: this.glow };
    E.pass('scene', 'scn', { tNz: 'nz' }, TU);
    // shooting stars, drawn behind the leaves
    for (const m of this.M) { m.t += dt; if (m.t < 0) continue; const u = m.t / m.L, e = Math.max(0, Math.sin(Math.min(1, u) * Math.PI)), pt = k => ({ x: m.x + m.dx * (u - k), y: m.y + m.dy * (u - k), w: .0042 * (1 - k * 3), c: [.8, .92, 1], k: 1.15 * e * (1 - k * 3.2), a: 0 }); this.st.line([pt(.30), pt(.2), pt(.1), pt(.03), pt(0)]); } this.M = this.M.filter(m => m.t < m.L); this.st.flush('scn', 'add', .3);
    this.jungle(E, TU);
    const cy = Math.cos(look[0]), sy = Math.sin(look[0]), cp = Math.cos(look[1]), sp = Math.sin(look[1]), cr = Math.cos(roll), sr = Math.sin(roll), proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; const X = cy * x - sy * z, Z1 = sy * x + cy * z, Y = cp * y - sp * Z1, Z = sp * y + cp * Z1; if (Z < .8) return null; const px = X / Z * 1.15, py = Y / Z * 1.15; return [(cr * px - sr * py + asp) * .5, (sr * px + cr * py + 1) * .5, .575 / Z]; };
    for (const f of this.F) { const z = this.z + ((f.z - this.z) % 20 + 20) % 20 + 1.5, at = k => proj(f.x + Math.sin((t - k) * .5 * f.s + f.p) * 1.2, f.y + Math.sin((t - k) * .7 * f.s + f.p * 2) * .5, z), P = at(0), Q = at(.10), R = at(.22); if (!P || !Q || !R) continue; const b = Math.max(0, Math.sin(t * 1.5 * f.s + f.p * 5)) ** 3 * (.15 + 1.6 * a.high), w = Math.min(.0036, .022 * P[2]), c = this.C[Math.floor(f.p) % 3]; this.st.line([{ x: R[0], y: R[1], w: w * .2, c, k: 0, a: 0 }, { x: Q[0], y: Q[1], w: w * .7, c, k: b * .5, a: 0 }, { x: P[0], y: P[1], w, c, k: b * 1.1, a: 0 }]); } this.st.flush('scn', 'add', 1);
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .55, uCA: E.tier.post > 1 ? .003 : 0, uThresh: .7 });
  },
};

export default viz;

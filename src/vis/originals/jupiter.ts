// GREAT STORM: low over a gas giant whose cloud bands are a living fluid.
// Engine: zonal jets + drifting vortices + curl turbulence advect a wrap-around cloud map
// (bicubic, so filaments stay sharp), shaded with relief on a planet with rings and a night side.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const NV = 24;
const N3 = `float h3(vec3 p){p=fract(p*.1031);p+=dot(p,p.zyx+31.32);return fract((p.x+p.y)*p.z);}
float n3(vec3 x){vec3 i=floor(x),f=fract(x);f=f*f*(3.-2.*f);return mix(mix(mix(h3(i),h3(i+vec3(1,0,0)),f.x),mix(h3(i+vec3(0,1,0)),h3(i+vec3(1,1,0)),f.x),f.y),mix(mix(h3(i+vec3(0,0,1)),h3(i+vec3(1,0,1)),f.x),mix(h3(i+vec3(0,1,1)),h3(i+vec3(1,1,1)),f.x),f.y),f.z);}
// the map is 2 wide, 1 high and wraps in x: sample noise on a cylinder so there is no seam
vec3 cyl(vec2 p,float s){float a=p.x*PI;return vec3(cos(a)*.3183,sin(a)*.3183,p.y)*s;}`;
const VEL = N3 + `uniform vec4 uV[${NV}];uniform float uFlow,uTurb,uJet;
float psi(vec2 p){return n3(cyl(p,9.)+vec3(0,0,uFlow*.35))+.42*n3(cyl(p,23.)-vec3(uFlow*.5,0,3.))+.16*n3(cyl(p,60.)+vec3(0,uFlow*.8,7.));}
void main(){vec2 p=gl_FragCoord.xy/uRes*vec2(2.,1.);
 float U=.050*sin(p.y*37.)+.030*sin(p.y*61.+1.7)+.018*sin(p.y*17.);
 vec2 v=vec2(U*uJet,0.);float e=.004;
 v+=vec2(psi(p+vec2(0,e))-psi(p-vec2(0,e)),-(psi(p+vec2(e,0))-psi(p-vec2(e,0))))/(2.*e)*.0036*uTurb;
 for(int i=0;i<${NV};i++){vec4 k=uV[i];if(k.w<=0.)continue;vec2 d=p-k.xy;d.x=mod(d.x+1.,2.)-1.;d.y*=1.45;float r2=dot(d,d)/(k.w*k.w);
  float g=exp(-r2*.9);v=mix(v,vec2(0),g*.75);v+=vec2(-d.y/1.2,d.x)*k.z*g/k.w;}
 O=vec4(v,0,1);}`;
const DYE = N3 + `uniform sampler2D tDye,tVel;uniform vec4 uV[${NV}];uniform vec4 uP0,uP1,uP2;uniform float uInit,uFlow;
vec4 cr(vec2 uv){vec2 sz=uRes,p=uv*sz-.5,f=fract(p),i=floor(p);vec4 c=vec4(0);vec2 f2=f*f,f3=f2*f;
 vec4 wx=vec4(-.5*f3.x+f2.x-.5*f.x,1.5*f3.x-2.5*f2.x+1.,-1.5*f3.x+2.*f2.x+.5*f.x,.5*f3.x-.5*f2.x),wy=vec4(-.5*f3.y+f2.y-.5*f.y,1.5*f3.y-2.5*f2.y+1.,-1.5*f3.y+2.*f2.y+.5*f.y,.5*f3.y-.5*f2.y);
 ivec2 s=ivec2(sz);for(int y=0;y<4;y++)for(int x=0;x<4;x++){ivec2 q=ivec2(i)+ivec2(x-1,y-1);q.x=(q.x+s.x)%s.x;q.y=clamp(q.y,0,s.y-1);c+=texelFetch(tDye,q,0)*wx[x]*wy[y];}vec4 a=texelFetch(tDye,ivec2((int(i.x)+s.x)%s.x,clamp(int(i.y),0,s.y-1)),0),b=texelFetch(tDye,ivec2((int(i.x)+1+s.x)%s.x,clamp(int(i.y)+1,0,s.y-1)),0),e=texelFetch(tDye,ivec2((int(i.x)+1+s.x)%s.x,clamp(int(i.y),0,s.y-1)),0),g=texelFetch(tDye,ivec2((int(i.x)+s.x)%s.x,clamp(int(i.y)+1,0,s.y-1)),0);
 return clamp(c,min(min(a,b),min(e,g)),max(max(a,b),max(e,g)));}
void plume(inout vec4 o,vec2 p,vec4 P){if(P.w<=0.)return;vec2 d=p-P.xy;d.x=mod(d.x+1.,2.)-1.;float r=length(d*vec2(1.,1.3))/P.z;r+=(n3(cyl(p,70.)+uFlow)-.5)*.9;float k=smoothstep(1.,.2,r)*P.w;o.b=mix(o.b,1.,k);o.g=mix(o.g,n3(cyl(p,150.)+uFlow*3.),k*.8);}
void main(){vec2 p=gl_FragCoord.xy/uRes*vec2(2.,1.);
 vec2 v=texture(tVel,p/vec2(2.,1.)).xy;vec4 o=cr((p-v*uDt)/vec2(2.,1.));
 float fine=n3(cyl(p,70.)*vec3(1.,1.,2.6)+vec3(0,0,uFlow*.2))*.45+n3(cyl(p,190.)*vec3(1.,1.,2.))*.55;
 float band=p.y+.020*(n3(cyl(p,14.)+vec3(uFlow*.1))-.5);
 if(uInit>.5)o=vec4(band,fine,0,0);
 float sp=length(v);
 o.r=mix(o.r,band,.0045);o.g=mix(o.g,fine,.010+.05*smoothstep(.12,.0,sp)*.5);o.b*=.9965;o.a=mix(o.a,sp,.1);
 for(int i=0;i<${NV};i++){vec4 k=uV[i];if(k.w<=0.)continue;vec2 d=p-k.xy;d.x=mod(d.x+1.,2.)-1.;d.y*=1.45;float r=length(d)/k.w;
  float an=atan(d.y,d.x),arm=.5+.5*sin(an*2.+log(r+.05)*7.*sign(k.z)-uFlow*1.2);
  o.r=mix(o.r,k.y+(i==0?.30:.13)+.07*arm*r,smoothstep(1.05,.55,r)*.06);}
 plume(o,p,uP0);plume(o,p,uP1);plume(o,p,uP2);
 O=o;}`;
const SHOW = N3 + `uniform sampler2D tDye,tVel;uniform vec3 uCam;uniform vec2 uLook;uniform float uLon,uPal,uRoll;uniform vec4 uF0,uF1,uF2,uF3,uWv;
vec3 ramp(float x,vec3 a,vec3 b,vec3 c,vec3 d,vec3 e){x=fract(x)*5.;vec3 k=x<1.?mix(a,b,x):x<2.?mix(b,c,x-1.):x<3.?mix(c,d,x-2.):x<4.?mix(d,e,x-3.):mix(e,a,x-4.);return k;}
vec3 pal(float r,float w){                                         // three worlds, crossed over on the big hits
 float x=r*11.+.22*sin(r*61.);
 vec3 A=ramp(x,vec3(1.0,.90,.72),vec3(.96,.66,.34),vec3(.80,.27,.08),vec3(.36,.09,.09),vec3(.22,.48,.62));
 vec3 B=ramp(x,vec3(.14,.08,.50),vec3(.52,.10,.66),vec3(.95,.14,.46),vec3(1.0,.58,.32),vec3(.10,.50,.82));
 vec3 C=ramp(x,vec3(.04,.12,.32),vec3(.03,.42,.44),vec3(.42,.86,.66),vec3(1.0,.82,.40),vec3(.94,.34,.24));
 return w<1.?mix(A,B,w):w<2.?mix(B,C,w-1.):mix(C,A,w-2.);}
vec2 sph(vec3 ro,vec3 rd,float R){float b=dot(ro,rd),c=dot(ro,ro)-R*R,d=b*b-c;return d<0.?vec2(-1):vec2(-b-sqrt(d),-b+sqrt(d));}
float ringD(float r){float x=(r-1.42)/1.05;if(x<0.||x>1.)return 0.;float b=.35+.65*noise(vec2(x*26.,1.));b*=.55+.45*noise(vec2(x*110.,4.));b*=1.-.93*smoothstep(.018,.0,abs(x-.58));return b*smoothstep(0.,.06,x)*smoothstep(1.,.93,x);}
float H(vec2 uv){vec4 t=texture(tDye,uv);return .16*sin(t.r*60.)+t.g*.50+t.b*.60;}
void main(){vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;p=rot(uRoll)*p;
 vec3 rd=normalize(vec3(p,1.25));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 ro=uCam;
 vec3 sun=normalize(vec3(-.86,.40,-.10)),rn=normalize(vec3(.42,.82,-.38));
 vec3 col=vec3(.004,.004,.012);
 vec2 sc=rd.xy/max(rd.z,.2)*95.;vec2 si=floor(sc);col+=step(.985,hash(si))*smoothstep(.3,.0,length(fract(sc)-.5))*vec3(.6,.7,.9)*hash(si+5.);
 vec2 mo=sph(ro-vec3(1.55,1.02,2.6),rd,.115);                    // an ice moon
 if(mo.x>0.){vec3 q=ro+rd*mo.x-vec3(1.55,1.02,2.6);vec3 n=normalize(q);float cr=noise(n.xy*11.)*.6+noise(n.xy*31.)*.4;col=mix(vec3(.55,.62,.74),vec3(.85,.60,.48),cr)*(.4+.9*cr)*max(dot(n,sun),0.)*1.1+vec3(.02,.01,.03);}
 vec2 hit=sph(ro,rd,1.);
 float tr=-dot(ro,rn)/dot(rd,rn);vec3 rp=ro+rd*tr;float rr=length(rp);float rg=tr>0.?ringD(rr):0.;
 vec3 rc=mix(vec3(.75,.62,.50),pal(rr*.55,uPal),.55)*(.35+.65*rg)*1.0;
 {vec2 s2=sph(rp,sun,1.);if(s2.y>0.&&s2.x>0.)rc*=.05;}
 bool front=hit.x<=0.||tr<hit.x;
 if(!front)rg=0.;
 if(hit.x>0.){vec3 q=ro+rd*hit.x,n=q;
  float lat=asin(clamp(n.y,-1.,1.)),lon=atan(n.x,-n.z)+uLon;vec2 uv=vec2(lon/TAU*2.,lat/2.6+.5);
  vec4 d=texture(tDye,uv);vec2 e=1.2/vec2(textureSize(tDye,0));
  // cloud grain that shears along the real flow: two phases of a short flow map, cross-faded
  vec2 mp=uv*vec2(2.,1.),fv=texture(tVel,uv).xy;float ph=uTime*.55,a0=fract(ph),a1=fract(ph+.5),wt=abs(a0*2.-1.);
  vec2 m0=mp-fv*(a0-.5)*2.6,m1=mp-fv*(a1-.5)*2.6;float o0=floor(ph)*7.3,o1=floor(ph+.5)*7.3+3.;
  float g0=n3(cyl(m0,85.)*vec3(.30,.30,1.5)+o0)*.45+n3(cyl(m0,210.)*vec3(.35,.35,1.4)+o0)*.33+n3(cyl(m0,520.)+o0)*.22,g1=n3(cyl(m1,85.)*vec3(.30,.30,1.5)+o1)*.45+n3(cyl(m1,210.)*vec3(.35,.35,1.4)+o1)*.33+n3(cyl(m1,520.)+o1)*.22;
  float grain=mix(g0,g1,wt);grain=clamp((grain-.5)*1.7+.5,0.,1.);
  float h=H(uv),hx=H(uv+vec2(e.x,0))-H(uv-vec2(e.x,0)),hy=H(uv+vec2(0,e.y))-H(uv-vec2(0,e.y));
  float h2x=H(uv+vec2(e.x*5.,0))-H(uv-vec2(e.x*5.,0)),h2y=H(uv+vec2(0,e.y*5.))-H(uv-vec2(0,e.y*5.));
  vec3 T=normalize(vec3(-n.z,0,n.x)+1e-4),B=cross(n,T);T=-T;B=B.y<0.?-B:B;
  vec3 nb=normalize(n-T*(hx*1.5+h2x*.55)-B*(hy*1.5+h2y*.55));
  float dl=dot(n,sun),li=smoothstep(-.12,.35,dl)*max(dot(nb,sun)*1.15+.10,0.);
  vec3 c=pal(d.r+(grain-.5)*.006,uPal);d.g=mix(d.g,grain,.50);c=mix(c,c*c*1.35,.85);c*=.22+1.55*d.g*(.6+.8*d.g);
  c=mix(c,vec3(1.05,1.0,.95)*(.55+.75*d.g),smoothstep(.05,.9,d.b));                    // fresh white ice thrown up from below
  c*=1.+.5*smoothstep(.10,.45,d.a);
  vec2 s3=vec2(0);float ts=-dot(q,rn)/dot(sun,rn);if(ts>0.)li*=1.-.75*ringD(length(q+sun*ts));                      // ring shadow
  vec3 lit=c*li*vec3(1.95,1.70,1.45);
  vec3 term=vec3(1.1,.20,.10)*exp(-pow((dl-.02)*7.,2.))*.35;lit+=c*term;
  lit+=c*vec3(.012,.018,.050);
  float nt=smoothstep(.45,-.10,dl);                                    // lightning buried in the clouds, plain on the night side
  vec4 F[4];F[0]=uF0;F[1]=uF1;F[2]=uF2;F[3]=uF3;
  for(int i=0;i<4;i++){vec2 g=uv*vec2(2.,1.)-F[i].xy;g.x=mod(g.x+1.,2.)-1.;float r2=dot(g,g);lit+=mix(vec3(.45,.60,1.7),vec3(1.5,.5,1.2),float(i)/3.)*F[i].z*(exp(-r2*900.)*1.6+exp(-r2*110.)*.35)*(.15+1.5*d.g*d.g+.7*c.r)*(.25+nt);}
  vec2 wd=uv*vec2(2.,1.)-uWv.xy;wd.x=mod(wd.x+1.,2.)-1.;float wr=length(wd);lit+=c*vec3(1.,.8,.7)*exp(-pow((wr-uWv.z)*26.,2.))*uWv.w;         // pressure front from a big eruption
  float fr=pow(1.-max(dot(n,-rd),0.),3.);lit+=mix(vec3(.10,.30,.75),pal(.35,uPal),.35)*fr*(smoothstep(-.25,.5,dl)*1.25+.04);
  col=lit;
 }else{float b=length(cross(ro,rd))-1.;if(dot(ro,rd)<0.){vec3 lp=normalize(ro-rd*dot(ro,rd));float s=smoothstep(-.3,.5,dot(lp,sun));col+=mix(vec3(.12,.35,.9),pal(.35,uPal),.3)*(exp(-b*55.)*.9+exp(-b*14.)*.16)*s;}}
 col=mix(col,rc,min(rg*1.15,.93));
 O=vec4(col,1);}`;
const viz: OriginalViz = {
  title: 'Great Storm', fixedRate: 30, blurb: 'Low over a gas giant: hits erupt through the clouds and spin up new storms',
  setup(E) {
    const gl = E.gl, k = Math.sqrt(E.tier.sim); E.buffer('vel', 512 * k, 256 * k); E.buffer('dye', 1408 * k, 704 * k); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    for (const n of ['vel', 'dye']) for (const b of [E.bufs[n].a, E.bufs[n].b]) { gl.bindTexture(gl.TEXTURE_2D, b.t); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT); }
    E.program('vel', VEL); E.program('dye', DYE); E.program('show', SHOW); E.program('post', POST_FS);
    this.sd = 17; this.flow = 0; this.lon = 0; this.pal = 0; this.palT = 0; this.F = [0, 1, 2, 3].map(() => [0, 0, 0, 0]); this.fi = 0; this.wv = [0, 0, 9, 0]; this.dolly = 0; this.shake = 0; this.P = []; this.first = 1; this.spin = 0;
    this.V = [{ x: 1.02, y: .625, g: -.34, r: .078, r0: .078, big: 1, L: 1e9, t: 0 }];
    const lat = [.715, .54, .715, .54, .77, .715, .54, .67, .715, .54, .77, .40, .33, .67]; lat.forEach((y, i) => this.V.push({ x: (.72 + i * .13) % 2, y: y + (this.r() - .5) * .012, g: (y > .6 && y < .75 ? -1 : 1) * .17, r: .017 + .014 * this.r(), r0: 0, L: 1e9, t: 0 })); this.V.forEach(v => v.r0 = v.r);
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  frame(E, a, t, dt) {
    const r = () => this.r(), live = 1 - a.sil;
    const cx = () => ((this.lon + 2.95) / Math.PI + (r() - .5) * .55 + 4) % 2, cyv = () => .52 + .24 * r();
    this.flow += dt * (.15 + 1.1 * a.mid + .9 * a.sub) * (.2 + .8 * live); this.shake *= Math.exp(-dt * 5);
    if (a.hit > .2) {
      const x = cx(), y = cyv(); this.P.push({ x, y, r: .022 + .045 * a.hit, t: 0, L: .35 + .3 * a.hit });
      if (a.hit > .4) { const g = r() < .5 ? -1 : 1; this.V.push({ x, y, g: g * (.22 + .25 * a.hit), r: .01, r0: .035 + .05 * a.hit, L: 6 + 4 * r(), t: 0 }); if (this.V.length > NV) this.V.splice(this.V.length - 2, 1); }
      const F = this.F[this.fi++ % 4]; F[0] = x; F[1] = y; F[2] = 1.2 + 2 * a.hit; this.spin += a.hit;
      if (a.slam > .4) { this.palT++; this.wv = [x, y, .01, 1.5]; this.shake = 1; for (let i = 0; i < 2; i++) this.P.push({ x: cx(), y: cyv(), r: .05 + .03 * r(), t: 0, L: .6 }); }
    }
    this.spin *= Math.exp(-dt * 1.6);
    if (r() < a.high * .3 + a.mid * .12) { const F = this.F[this.fi % 4]; if (F[2] < .4) { this.fi++; F[0] = cx() + .16; F[1] = cyv(); F[2] = .8 + 1.4 * a.high; } }
    for (const F of this.F) F[2] *= Math.exp(-dt * 6.5); this.wv[2] += dt * .42; this.wv[3] *= Math.exp(-dt * 1.5);
    const jet = (.35 + 1.5 * a.sub + .5 * a.mid) * (.25 + .75 * live), sw = (.55 + 1.1 * a.sub + .9 * this.spin) * (.3 + .7 * live);
    for (const v of this.V) { v.t += dt; const U = (.050 * Math.sin(v.y * 37) + .030 * Math.sin(v.y * 61 + 1.7)) * jet; v.x = (v.x + U * (v.big ? .15 : .6) * dt + 2) % 2; v.r += (v.r0 * Math.min(1, (v.L - v.t)) - v.r) * Math.min(1, dt * 3); }
    this.V = this.V.filter(v => v.t < v.L - .1);
    const U = new Float32Array(NV * 4); this.V.forEach((v, i) => { U.set([v.x, v.y, v.g * sw, v.r * (v.big ? 1 + .12 * a.sub : 1)], i * 4); });
    const pl = {}; for (const i of [0, 1, 2]) { const q = this.P[i]; pl['uP' + i] = q ? [q.x, q.y, q.r * (.5 + q.t / q.L), Math.min(1, (1 - q.t / q.L) * 1.2) * .5] : [0, 0, 0, 0]; }
    for (const q of this.P) q.t += dt; this.P = this.P.filter(q => q.t < q.L);
    const S = this.first ? 110 : 1;
    for (let i = 0; i < S; i++) { const V2 = { uV: U, uFlow: this.flow + (this.first ? i * .05 : 0), uTurb: this.first ? 1.4 : (.35 + 1.7 * a.mid + .8 * a.kick) * (.35 + .65 * live), uJet: this.first ? 1.5 : jet, uDt: this.first ? .10 : dt }; if (!this.first || i % 8 === 0) E.pass('vel', 'vel', {}, V2); E.pass('dye', 'dye', { tDye: 'dye', tVel: 'vel' }, { ...V2, ...pl, uInit: this.first && i === 0 ? 1 : 0 }); } if (this.first) this.flow += 6; this.first = 0;
    this.pal += (this.palT - this.pal) * Math.min(1, dt * 1.5); this.lon += dt * (.035 + .10 * a.sub + .05 * a.mid) * (.4 + .6 * live); this.dolly += (.055 * a.sub + .05 * a.kick - this.dolly) * dt * 3;
    // keep the great spot in the scene to begin with
    const lon = this.lon + 2.95, D = 1.25 - this.dolly, el = .06 + .05 * Math.sin(t * .13);
    const cam = [0, D * Math.sin(el), -D * Math.cos(el)], look = [.10 * Math.sin(t * .09) + (r() - .5) * .012 * this.shake, .42 + .03 * Math.sin(t * .17) - el + (r() - .5) * .012 * this.shake];
    this.viewLon = lon;
    E.pass('show', 'scn', { tDye: 'dye', tVel: 'vel' }, { uCam: cam, uLook: look, uLon: lon, uPal: this.pal % 3, uRoll: -.16 + .04 * Math.sin(t * .11), uF0: this.F[0], uF1: this.F[1], uF2: this.F[2], uF3: this.F[3], uWv: this.wv });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .4, uCA: E.tier.post > 1 ? .004 : 0, uThresh: .85 });
  },
};

export default viz;

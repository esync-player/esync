// THE S: the pointy S every kid drew in class, inked onto notebook pages one line per hit.
// Ink lives in a persistent page buffer (tint + how much gel sits there). When the big S is
// finished it is cut out of the page as a chiselled solid, ray marched, and the page is turned.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { KIT3D } from "./kit3d";
const SEG = [ // the 14 lines, in the order everybody draws them
  [-1, 1.5, -1, .5], [0, 1.5, 0, .5], [1, 1.5, 1, .5], [-1, -.5, -1, -1.5], [0, -.5, 0, -1.5], [1, -.5, 1, -1.5],
  [-1, 1.5, 0, 2.5], [0, 2.5, 1, 1.5], [-1, -1.5, 0, -2.5], [0, -2.5, 1, -1.5], [-1, .5, 0, -.5], [0, .5, 1, -.5], [1, .5, .5, 0], [-1, -.5, -.5, 0]];
const INKVS = `layout(location=0) in vec4 aP;layout(location=1) in vec4 aC;layout(location=2) in vec4 aL;out vec4 vC;out vec4 vL;void main(){vC=aC;vL=aL;gl_Position=vec4(aP.xy*2.-1.,0.,1.);}`;
// one capsule of gel ink. alpha channel = amount of gel, used for its thickness later
const INKFS = `in vec4 vC;in vec4 vL;void main(){float x=clamp(vL.x,0.,vL.y);float d=length(vec2(vL.x-x,vL.z));float w=vL.w*(.86+.22*noise(gl_FragCoord.xy*.11));
 float k=smoothstep(w,w-1.6,d);k*=.90+.10*noise(gl_FragCoord.xy*vec2(.5,.35));float e=smoothstep(w*.2,w,d);O=vec4(vC.rgb*(1.-.25*e*vC.a),1.)*k;}`;
const COMMON = `uniform vec4 uCam;uniform float uTheme;
// notebook, looked at from a slowly drifting angle: screen -> page
vec2 page(vec2 s){vec2 p=s;float w=1.+p.y*uCam.w;p=p/w*uCam.z;return rot(uCam.y)*p;}
`;
const PAGE = COMMON + `uniform sampler2D tInk,tOld;uniform vec4 uTurn;uniform float uOldTheme,uAsp,uGlit,uBoil;uniform vec4 uS3;uniform sampler2D tS;uniform vec3 uShk;
float ln(float x,float w){float a=fwidth(x);return smoothstep(w+a,w-a,abs(x));}
vec3 paper(vec2 p,float th,out float hole){vec2 q=p*vec2(1.,1.);float g=noise(q*230.)*.5+noise(q*90.)*.5,f=noise(q*vec2(14.,9.));vec3 c;hole=0.;
 float y=mod(q.y+.012,.074)-.037;float hx=length(vec2(q.x+uAsp*.5-.045,mod(q.y+.21,.42)-.21));
 if(th<.5){c=vec3(.93,.915,.86)*(.955+.05*g+.02*f);c=mix(c,vec3(.36,.58,.86),ln(y,.0011)*.75);c=mix(c,vec3(.93,.25,.33),ln(q.x+uAsp*.5-.115,.0014)*.85);}
 else if(th<1.5){c=vec3(.010,.009,.016)*(.75+.6*g);c+=vec3(.007)*f;}
 else if(th<2.5){c=vec3(.86,.93,.86)*(.95+.06*g);vec2 z=abs(mod(q+.02,.046)-.023);float a=fwidth(q.x);c=mix(c,vec3(.25,.62,.50),max(smoothstep(.0010+a,.0010-a,z.x),smoothstep(.0010+a,.0010-a,z.y))*.55);}
 else{vec2 t=rot(.78)*q*150.;float wv=sin(t.x*1.6)*.5+.5;c=mix(vec3(.035,.075,.20),vec3(.12,.22,.45),wv*(.55+.45*noise(q*vec2(180.,34.)))*(.6+.6*f));}
 if(th<2.5&&!(th>.5&&th<1.5)||th>.5&&th<1.5)hole=smoothstep(.0175,.0160,hx)*(th<2.5?1.:0.);
 float rim=smoothstep(.024,.0175,hx)*(1.-hole);c*=1.-.18*rim;return c;}
vec3 inked(vec2 p,sampler2D ink,float th,vec2 lamp){float hole;vec3 c=paper(p,th,hole);float bt=floor(uTime*8.);p+=(vec2(noise(p*13.+bt*3.7),noise(p*13.+40.-bt*5.1))-.5)*uBoil;vec2 uv=vec2(p.x/uAsp+.5,p.y+.5); // the drawings fidget, redrawn eight times a second
 if(uv.x<0.||uv.x>1.||uv.y<0.||uv.y>1.){return c*.9;}
 vec2 e=1./vec2(textureSize(ink,0));vec4 k=texture(ink,uv);float hx=texture(ink,uv+vec2(e.x*1.4,0)).a-texture(ink,uv-vec2(e.x*1.4,0)).a,hy=texture(ink,uv+vec2(0,e.y*1.4)).a-texture(ink,uv-vec2(0,e.y*1.4)).a;
 vec3 col=k.rgb/max(k.a,.001);bool dark=th>.5&&th<1.5||th>2.5;
 vec3 g=dark?col*1.25:col*col*.8+col*.08;c=mix(c,g,k.a*(dark?.96:.9));
 vec3 n=normalize(vec3(-hx*.9,-hy*.9,1.));vec3 L=normalize(vec3(lamp-p,.55));float sp=pow(max(dot(reflect(-L,n),vec3(0,0,1)),0.),26.);c+=sp*k.a*.42*(abs(hx)+abs(hy)>.02?1.:.35);
 // glitter gel: flakes that light up as the lamp moves
 vec2 cell=floor(uv*vec2(textureSize(ink,0))/2.2);float r=hash(cell),a=hash(cell+7.)*TAU;float tw=pow(max(cos(a+uTime*(1.+r*2.)+lamp.x*9.+r*40.),0.),18.);c+=(col*.7+.5)*step(.86,r)*tw*k.a*uGlit*(dark?2.6:1.2);
 return c;}
void main(){vec2 uv=gl_FragCoord.xy/uRes,s=(uv-.5)*vec2(uRes.x/uRes.y,1.)+uShk.xy;vec2 p=page(s);
 vec2 lamp=vec2(sin(uTime*.45)*.55,.35+.2*cos(uTime*.37));vec3 c;float sh=1.;
 // page turn: the old sheet rolls up around a cylinder moving right to left
 float R=.13;vec2 dir=normalize(vec2(1.,-.24));float t=uTurn.x;float line=mix(uAsp*.5+.5,-uAsp*.5-.75,t);
 if(t>0.&&t<1.){float x=dot(p,dir)-line;
  if(x<-R){c=inked(p,tOld,uOldTheme,lamp);sh=1.;}
  else if(x<R){float a=asin(clamp(x/R,-1.,1.));                       // back of the sheet on top of the roll
   float len=(PI-a)*R;vec2 b=p+dir*(len-x);float asp=uAsp*.5;bool on=abs(b.x)<asp&&abs(b.y)<.5;
   if(on){float h;c=paper(b,uOldTheme,h)*mix(1.,.93,.5);vec2 bu=vec2(b.x/uAsp+.5,b.y+.5);vec4 k=texture(tOld,bu);c=mix(c,k.rgb/max(k.a,.001),k.a*.10);c*=.55+.5*cos(a-.5);c+=pow(max(cos(a-.75),0.),30.)*.12;}
   else{float len2=a*R;b=p+dir*(len2-x);on=abs(b.x)<asp&&abs(b.y)<.5&&x<R;if(on&&x>0.){c=inked(b,tOld,uOldTheme,lamp)*(.35+.65*cos(a));}else{c=inked(p,tInk,uTheme,lamp);sh=.45+.55*smoothstep(-R,R*2.6,x);}}}
  else{c=inked(p,tInk,uTheme,lamp);sh=.35+.65*smoothstep(R,R*3.4,x);}
 }else c=inked(p,tInk,uTheme,lamp);
 // desk-lamp pool
 float l=length(p-lamp*.6);bool dk=uTheme>.5&&uTheme<1.5;c*=sh*(dk?.55+.7*exp(-l*l*1.9):.78+.75*exp(-l*l*1.9));
 // the solid S and the shadow it throws
 if(uS3.w>0.){float d=0.;for(int i=0;i<10;i++){float a=float(i)*2.4,r=sqrt((float(i)+.5)/10.)*uS3.z;d+=texture(tS,uv+(uS3.xy+vec2(cos(a),sin(a))*r)*vec2(uRes.y/uRes.x,1.)).a;}c*=1.-.62*uS3.w*d/10.;
  vec4 q=texture(tS,uv);c=c*(1.-clamp(q.a,0.,1.))+q.rgb;}
 O=vec4(c,1);}`;
const SOLID = `uniform vec4 uPose;uniform vec4 uRot;uniform float uDepth,uSkin,uShine,uFl,uFlK;uniform vec2 uBox0,uBox1;
const vec2 V[12]=vec2[12](vec2(0,2.5),vec2(1,1.5),vec2(1,.5),vec2(.5,0),vec2(1,-.5),vec2(1,-1.5),vec2(0,-2.5),vec2(-1,-1.5),vec2(-1,-.5),vec2(-.5,0),vec2(-1,.5),vec2(-1,1.5));
float sg(vec2 p,vec2 a,vec2 b){p-=a;b-=a;return length(p-b*clamp(dot(p,b)/dot(b,b),0.,1.));}
float poly(vec2 p){float d=1e9,s=1.;for(int i=0,j=11;i<12;j=i,i++){vec2 e=V[j]-V[i],w=p-V[i],b=w-e*clamp(dot(w,e)/dot(e,e),0.,1.);d=min(d,dot(b,b));
 bvec3 c=bvec3(p.y>=V[i].y,p.y<V[j].y,e.x*w.y>e.y*w.x);if(all(c)||all(not(c)))s=-s;}return s*sqrt(d);}
float groove(vec2 p){return min(min(sg(p,vec2(0,1.5),vec2(0,.5)),sg(p,vec2(0,-.5),vec2(0,-1.5))),min(sg(p,vec2(0,.5),vec2(1,-.5)),sg(p,vec2(-1,.5),vec2(0,-.5))));}
// two roof-shaped ribbons, cut like a chrome car badge
float map(vec3 p){float o=poly(p.xy);float g=min(-o,groove(p.xy)-.028);float h=uDepth*(.55+min(max(g,-.03),.26)*1.75);
 return max(o,(abs(p.z)-h)*.60);}
vec3 nor(vec3 p){vec2 e=vec2(.004,-.004);return normalize(e.xyy*map(p+e.xyy)+e.yyx*map(p+e.yyx)+e.yxy*map(p+e.yxy)+e.xxx*map(p+e.xxx));}
vec3 env(vec3 d){ // airbrushed T-shirt chrome: blue sky, white horizon, hot desert floor
 float h=d.y+.10*sin(d.x*3.+uShine)+.03*sin(d.x*11.);vec3 a=mix(vec3(.55,.90,1.),vec3(.01,.08,.55),smoothstep(.0,.85,h)),b=mix(vec3(.10,.02,.12),vec3(1.,.55,.12),smoothstep(-.02,-.75,h));b=mix(b,vec3(.55,.03,.30),smoothstep(-.45,-1.,h));
 vec3 c=mix(b,a,smoothstep(-.012,.012,h));c+=vec3(1.5)*exp(-abs(h-.03)*24.);c*=1.-.92*smoothstep(-.02,-.05,h)*smoothstep(-.30,-.06,h);c+=vec3(3.)*smoothstep(.965,.985,dot(d,normalize(vec3(-.5,.65,.6))));c+=vec3(1.2)*smoothstep(.03,.0,abs(fract(d.x*.8+uShine*.12)-.5))*step(0.,h)*.35;return c;}
vec3 skin(vec3 p,vec3 r){vec3 e=env(r);if(uSkin<.5)return e;
 if(uSkin<1.5){ // hot-rod flames over gloss black
  vec3 c=vec3(.006,.006,.012);float y=p.y+2.5;
  for(int l=0;l<3;l++){float f=float(l),x=p.x*1.05+f*.37+p.z*.5+.16*sin(y*2.1-uFl*2.6+f*2.)*y*.35,id=floor(x/.42),u=abs(fract(x/.42)-.5)*2.;
   float top=1.5+1.9*hash1(id+f*17.)+.45*sin(uFl*3.+id*2.1+f)-f*.25+uFlK*.7,w=1.-y/top;float k=u-1.15*sqrt(max(w,0.))*(w>0.?1.:0.);
   vec3 fc=mix(vec3(1.,.95,.25),vec3(1.,.20,.0),smoothstep(.15,.65,y/top+u*.25));fc=mix(fc,vec3(.85,.0,.05),smoothstep(.6,1.,y/top));
   if(w>0.||k<.2)c=mix(c,vec3(.05,.45,1.3),smoothstep(.13,.08,k)*step(0.,w));c=mix(c,fc,smoothstep(.03,-.03,k)*step(0.,w));}
  return c*1.15+e*.22;}
 if(uSkin<2.5){vec3 c=.5+.5*cos(TAU*(p.y*.22+p.x*.12+r.y*.35+r.x*.3+uShine*.05+vec3(0.,.33,.67)));return c*c*1.3+e*.38;}
 vec2 q=p.xy;q.x+=.0;float z=sin(q.x*9.+sin(q.y*2.6+uFl)*2.2+q.y*1.2);vec3 c=mix(vec3(.02),vec3(.15,1.,.12),smoothstep(-.12,.12,z+.15));return c+e*.30;}
void main(){vec2 uv=gl_FragCoord.xy/uRes;O=vec4(0);if(uPose.z<=0.||uv.x<uBox0.x||uv.x>uBox1.x||uv.y<uBox0.y||uv.y>uBox1.y)return;
 vec2 s=(uv-.5)*vec2(uRes.x/uRes.y,1.);float F=2.2;vec3 ro=vec3(0,0,F),rd=normalize(vec3(s,-F)); // screen plane at z=0
 mat2 a=rot(uRot.z),b=rot(uRot.x),c=rot(uRot.y);
 ro-=vec3(uPose.xy,uPose.w);
 ro.xy=a*ro.xy;rd.xy=a*rd.xy;ro.yz=b*ro.yz;rd.yz=b*rd.yz;ro.xz=c*ro.xz;rd.xz=c*rd.xz;ro/=uPose.z;
 vec3 bb=vec3(1.05,2.55,.62),m=1./rd,n0=m*ro,k=abs(m)*bb,t1=-n0-k,t2=-n0+k;float tn=max(max(t1.x,t1.y),t1.z),tf=min(min(t2.x,t2.y),t2.z);if(tn>tf||tf<0.)return;
 float t=max(tn,0.),d=1.,px=1./(uRes.y*uPose.z)*1.1,mn=9.;for(int i=0;i<56;i++){d=map(ro+rd*t);if(d<.0025||t>tf)break;t+=d*.92;}
 if(t>tf)return;vec3 p=ro+rd*t,n=nor(p),r=reflect(rd,n);
 vec3 rw=normalize(r+vec3(p.x*.30,p.y*.16+.05*sin(p.y*7.+p.x*3.),0.));rw.xz=rw.xz*c;rw.yz=rw.yz*b;rw.xy=rw.xy*a;float f=pow(1.-max(dot(n,-rd),0.),4.);
 vec3 o=skin(p,rw);o+=env(rw)*f*.5;
 float ed=poly(p.xy),gr=groove(p.xy)-.028;float line=max(smoothstep(-.055,-.035,ed),smoothstep(.022,.008,gr));if(abs(n.z)<.12)line=.0;
 o=mix(o,vec3(.004,.004,.012),line*.92);if(abs(n.z)<.12)o*=.55;
 O=vec4(o,1.);}`;
const FIN = `uniform sampler2D tScn,tBl;uniform float uB;
vec3 tm(vec3 x){return 1.-exp(-x*1.35);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5,a;vec3 c=texture(tScn,uv).rgb;c+=texture(tBl,uv).rgb*.9;c*=1.-.5*dot(d,d);c=tm(c);c=mix(vec3(dot(c,vec3(.3,.59,.11))),c,1.15);O=vec4(pow(clamp(c,0.,1.),vec3(1./2.2)),1);}`;
const PENS = [ // per page: ink colours (linear light)
  [[.03, .06, .62], [.72, .01, .22], [.30, .03, .60], [.01, .38, .30], [.85, .16, .0], [.02, .02, .04]],
  [[1., .10, .55], [.05, .85, 1.], [.35, 1., .10], [1., .62, .03], [.62, .25, 1.], [1., .95, .85]],
  [[.55, .02, .50], [.02, .20, .70], [.80, .05, .05], [.0, .32, .12], [.02, .02, .04], [.88, .30, .0]],
  [[1., .97, .9], [1., .28, .60], [1., .80, .12], [.45, .95, 1.], [.60, 1., .35], [1., .97, .9]]];
const C = (n, f) => Array.from({ length: n + 1 }, (_, i) => f(i / n));
// everything else that ended up in the margins; unit size, y up, lists of polylines
const DOODLES = {
  star: () => [C(5, u => [Math.sin(u * 5 * 2.5133) * 1, Math.cos(u * 5 * 2.5133)])],
  bolt: () => [[[.1, 1], [-.5, -.05], [0, -.05], [-.2, -1], [.5, .2], [.05, .2], [.45, 1], [.1, 1]]],
  heart: () => [C(26, u => { const a = u * 6.283; return [Math.sin(a) ** 3 * .95, (13 * Math.cos(a) - 5 * Math.cos(2 * a) - 2 * Math.cos(3 * a) - Math.cos(4 * a)) / 16]; })],
  cube: () => [[[-.8, -.8], [.3, -.8], [.3, .3], [-.8, .3], [-.8, -.8]], [[-.3, -.3], [.8, -.3], [.8, .8], [-.3, .8], [-.3, -.3]], [[-.8, -.8], [-.3, -.3]], [[.3, -.8], [.8, -.3]], [[.3, .3], [.8, .8]], [[-.8, .3], [-.3, .8]]],
  swirl: () => [C(60, u => [Math.cos(u * 22) * u, Math.sin(u * 22) * u])],
  eye: () => [C(16, u => [-1 + 2 * u, .62 * Math.sin(u * 3.1416)]), C(16, u => [1 - 2 * u, -.5 * Math.sin(u * 3.1416)]), C(18, u => [.36 * Math.cos(u * 6.283), .04 + .36 * Math.sin(u * 6.283)]), C(8, u => [.12 * Math.cos(u * 6.283), .04 + .12 * Math.sin(u * 6.283)]), [[-.7, .6], [-.85, .85]], [[-.25, .75], [-.3, 1.05]], [[.25, .75], [.3, 1.05]], [[.7, .6], [.85, .85]]],

  flower: () => [C(50, u => { const a = u * 6.283, r = .62 + .36 * Math.cos(a * 5); return [Math.cos(a) * r, Math.sin(a) * r]; }), C(14, u => [.2 * Math.cos(u * 6.283), .2 * Math.sin(u * 6.283)])],
  bubble: () => [C(20, u => [.95 * Math.cos(u * 5.6 - 1.9), .25 + .62 * Math.sin(u * 5.6 - 1.9)]).concat([[-.62, -.9], [-.31, -.34]])],
  smile: () => [C(24, u => [.9 * Math.cos(u * 6.283), .9 * Math.sin(u * 6.283)]), C(10, u => [.52 * Math.cos(3.45 + u * 2.55), .52 * Math.sin(3.45 + u * 2.55)]), [[-.3, .42], [-.3, .15]], [[.3, .42], [.3, .15]]],
  check: () => { const o = []; for (let i = 0; i < 4; i++) for (let j = 0; j < 4; j++) if ((i + j) % 2 === 0) for (let k = 0; k < 5; k++) o.push([[-1 + i * .5, -1 + j * .5 + .05 + k * .1], [-.52 + i * .5, -1 + j * .5 + .05 + k * .1]]); return o; },
  arrow: () => [C(12, u => [-1 + 1.7 * u, .35 * Math.sin(u * 6.283)]), [[.35, .42], [.75, 0], [.3, -.38]]],
  s: () => SEG.map(q => [[q[0] / 2.5, q[1] / 2.5], [q[2] / 2.5, q[3] / 2.5]]),
};
const viz: OriginalViz = {
  title: 'The S', keeps: ['ink', 'old'],
  setup(E) {
    const mob = E.tier.name === 'mobile'; this.asp = E.W / E.H; const k = mob ? 1 : 1.5;
    for (const b of ['ink', 'old']) E.buffer(b, E.W * k * 1.1, E.H * k * 1.1); E.buffer('sol', E.W * (mob ? 1 : 1.5), E.H * (mob ? 1 : 1.5)); E.buffer('scn', E.W, E.H);
    E.program('ink', INKFS, INKVS, [['aP', 4], ['aC', 4], ['aL', 4]]); E.program('copy', 'uniform sampler2D tA;void main(){O=texelFetch(tA,ivec2(gl_FragCoord.xy),0);}'); E.program('clr', 'void main(){O=vec4(0);}');
    E.program('page', PAGE); E.program('solid', SOLID); E.program('fin', FIN); KIT3D.bloomInit(E);
    let s = 23; this.r = () => (s = (s * 16807) % 2147483647) / 2147483647; this.pageNo = -1; this.turn = 1; this.old = 0; this.shk = 0; this.fl = 0; this.sh = 0; this.newPage(true);
  },
  newPage(first) {
    this.pageNo++; this.old = first ? 0 : this.theme; this.theme = this.pageNo % 4; this.turn = first ? 1 : .002; this.wipe = true; this.live = []; this.next = 0; this.fill = 0; this.solid = null; this.since = 0; this.n = 0;
    const a = this.asp, r = this.r; this.sz = Math.min(.165, a * .30); this.pc = 0; this.spots = [];
    // margin spots, kept clear of the big S
    for (let t = 0; t < 2500 && this.spots.length < 75; t++) { const z = .045 + .062 * r(), x = (r() - .5) * (a - .1), y = (r() - .5) * .92; if (Math.abs(x) < this.sz * 1.25 + z && Math.abs(y) < this.sz * 2.7 + z) continue; if (this.spots.some(q => Math.hypot(q[0] - x, q[1] - y) < (q[2] + z) * 1.04)) continue; this.spots.push([x, y, z]); }
  },
  pen(i) { return PENS[this.theme][i % 6]; },
  /** queue a polyline (page units) to be drawn over `dur` seconds */
  stroke(pts, w, col, dur, delay = 0) { const L = [0]; for (let i = 1; i < pts.length; i++) L.push(L[i - 1] + Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])); this.live.push({ pts, L, w, col, t: -delay, dur, u: 0 }); },
  doodle() {
    const q = this.spots.pop(); if (!q) return; const r = this.r, ks = Object.keys(DOODLES), kind = r() < .27 ? 's' : ks[Math.floor(r() * ks.length)], A = (r() - .5) * .7, c = Math.cos(A), s = Math.sin(A), col = this.pen(Math.floor(r() * 6));
    let d = 0; for (const l of DOODLES[kind]()) { const p = l.map(([x, y]) => [q[0] + q[2] * (x * c - y * s), q[1] + q[2] * (x * s + y * c)]), len = p.reduce((m, v, i) => i ? m + Math.hypot(v[0] - p[i - 1][0], v[1] - p[i - 1][1]) : 0, 0), du = .03 + len * .9; this.stroke(p, .0030 + .0012 * r(), col, du, d); d += du; }
  },
  bigLine() { const z = this.sz, q = SEG[this.next++], j = () => (this.r() - .5) * .02; const a = [(q[0] + j()) * z, (q[1] + j()) * z], b = [(q[2] + j()) * z, (q[3] + j()) * z], m = [(a[0] + b[0]) / 2 + j() * z, (a[1] + b[1]) / 2 + j() * z]; for (let k = 0; k < 2; k++) this.stroke([[a[0] + j() * z * .5, a[1] + j() * z * .5], m, [b[0] + j() * z * .5, b[1] + j() * z * .5]], .0075, this.pen(0), .11, k * .09); },
  scribble() { // colour in one block of the S with a fast zigzag
    const B = [[-1, 1.5, 0, .5], [0, 1.5, 1, .5], [-1, -.5, 0, -1.5], [0, -.5, 1, -1.5], [-.75, .25, .75, -.25], [-.55, 2.05, .55, 1.5], [-.55, -1.5, .55, -2.05]], q = B[this.fill++], z = this.sz, p = []; if (!q) return;
    for (let i = 0; i <= 15; i++) { const u = i / 15, x = i % 2 ? q[2] - .10 : q[0] + .10; p.push([x * z, (q[1] + (q[3] - q[1]) * (.07 + .86 * u)) * z]); } this.stroke(p, .0062, this.pen(1 + this.fill % 4), .28);
  },
  pop(big) { this.solid = { t: 0, big, skin: this.pageNo % 4, sp: 0, ry: 0, rx: 0, rv: 0, out: -1, hop: 0, hv: 0 }; this.hits = 0; this.shk = big ? 1 : .5; },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // keep a stall from flinging the motion
    const live = 1 - a.sil, hit = a.hit > .12, slam = a.slam > .5; this.since += dt; this.fl += dt * (.25 + 1.5 * a.mid * live + a.kick); this.sh += dt * (.6 + 2.2 * a.mid * live + 1.5 * a.kick);
    if (this.turn < 1) this.turn = Math.min(1, this.turn + dt * 1.5);
    const step = hit || (this.since > .9 && live > .5 && a.mid > .15);
    if (step) {
      this.since = 0; this.n++; const S = this.solid;
      if (S) { this.hits++; S.rv += (this.hits % 2 ? 1 : -1) * (2.2 + 3 * a.hit); S.hv += 1.1 + a.hit; if (this.hits % 3 === 0) { S.skin = (S.skin + 1) % 4; S.rv *= 2.2; } if (slam || this.hits > 8) { if (S.out < 0) S.out = 0; } }
      else if (slam && this.n > 3) { while (this.next < 14) this.bigLine(); this.pop(true); }
      else if (this.next < 14) { for (let i = 0; i < (this.next < 6 ? 3 : 2) && this.next < 14; i++) this.bigLine(); }
      else if (this.fill < 7) { this.scribble(); this.scribble(); if (this.fill >= 7) this.ripe = true; }
      else this.pop(false);
      this.doodle(); this.doodle(); if (slam) for (let i = 0; i < 4; i++) this.doodle();
    }
    // the tune keeps the pen in the margins busy
    this.pc += dt * live * (.5 * a.mid + 2.2 * a.high); if (this.pc > .3) { this.pc = 0; this.doodle(); }
    const S = this.solid; let pose = [0, 0, 0, 0], rt = [0, 0, 0, 0], sh = 0;
    if (S) {
      S.t += dt; S.rv *= Math.exp(-dt * 1.8); const spin = Math.max(0, 1 - S.t / .9); S.ry += dt * (S.rv + 7 * spin * spin * (S.big ? 1.5 : 1)); S.ry += (Math.round(S.ry / Math.PI) * Math.PI - S.ry) * (1 - Math.exp(-dt * 1.7)) * (S.t > .8 ? 1 : 0);
      S.hv += (-70 * S.hop - 6 * S.hv) * dt; S.hop += S.hv * dt; const u = Math.min(1, S.t / .45), e = 1 - (1 - u) ** 3; let z = this.sz * (.90 + .30 * S.hop + .05 * a.sub), lift = .10 + .28 * e, x = 0, y = .015 * Math.sin(t * 1.7), rz = .10 * Math.sin(t * .9);
      if (S.out >= 0) { S.out += dt; const o = S.out / .55; lift += o * o * 1.7; x += o * o * .25; y += o * .10; S.ry += dt * 9; rz += o * .5; if (o > .55 && this.turn >= 1 && !S.left) { S.left = true; this.keepSolid = S; const k = this.solid; this.newPage(); this.solid = k; } if (o >= 1) this.solid = null; }
      pose = [x, y, z, lift]; rt = [.16 * Math.sin(t * 1.1) - .1 * S.hop, S.ry + .28 * Math.sin(t * .8), rz, 0]; sh = Math.min(1, S.t * 5);
    }
    this.shk *= Math.exp(-dt * 5);
    if (this.wipe) { E.pass('copy', 'old', { tA: 'ink' }); E.pass('clr', 'ink'); this.wipe = false; }
    // ink the part of each queued line that was drawn this frame
    const v = [], A = this.asp, px = E.bufs.ink.h;
    for (const l of this.live) {
      l.t += dt; if (l.t <= 0) continue; const T = l.L[l.L.length - 1], u1 = Math.min(1, l.t / l.dur) * T, u0 = l.u;
      for (let i = 1; i < l.pts.length; i++) { const s0 = Math.max(u0, l.L[i - 1]), s1 = Math.min(u1, l.L[i]), d = l.L[i] - l.L[i - 1]; if (s1 <= s0 || d <= 0) continue; const p = l.pts[i - 1], q = l.pts[i], at = s => [p[0] + (q[0] - p[0]) * (s - l.L[i - 1]) / d, p[1] + (q[1] - p[1]) * (s - l.L[i - 1]) / d]; this.quad(v, at(s0), at(s1), l.w, l.col, A, px); }
      l.u = u1;
    }
    this.live = this.live.filter(l => l.t < l.dur); if (v.length) E.draw('ink', 'ink', new Float32Array(v), {}, {}, 'over');
   
    const cam = [0, .05 * Math.sin(t * .31), .97 - .05 * a.kick * .5 + .02 * Math.sin(t * .4), -.10 + .05 * Math.sin(t * .23)], sk = this.shk * .012;
    if (pose[2]) { const m = pose[2] * 2.75 * 2.2 / (2.2 - pose[3]), cx = pose[0] * 2.2 / (2.2 - pose[3]) / A + .5, cy = pose[1] * 2.2 / (2.2 - pose[3]) + .5; E.pass('solid', 'sol', {}, { uPose: pose, uRot: rt, uDepth: .62, uSkin: S.skin, uShine: this.sh, uFl: this.fl, uFlK: a.kick, uBox0: [cx - m / A, cy - m], uBox1: [cx + m / A, cy + m] }); }
    E.pass('page', 'scn', { tInk: 'ink', tOld: 'old', tS: 'sol' }, { uCam: cam, uTheme: this.theme, uOldTheme: this.old, uTurn: [this.turn, 0, 0, 0], uAsp: A * 1.0, uGlit: .5 + 1.4 * a.high, uBoil: .0035 + .013 * a.kick * live, uShk: [sk * Math.sin(t * 71), sk * Math.cos(t * 83), 0], uS3: [-.03 - .10 * pose[3], .05 + .13 * pose[3], .01 + .05 * pose[3], sh * Math.max(0, 1 - pose[3] * .35)] });
    KIT3D.bloom(E, 'scn', .95, 1.3); E.pass('fin', null, { tScn: 'scn', tBl: 'bl' });
  },
  quad(v, a, b, w, col, A, px) { const dx = b[0] - a[0], dy = b[1] - a[1], L = Math.hypot(dx, dy) || 1e-6, ux = dx / L, uy = dy / L, e = w + 2 / px, C = (s, n) => [(a[0] + ux * s - uy * n) / A + .5, a[1] + uy * s + ux * n + .5, 0, 1, col[0], col[1], col[2], 1, s * px, L * px, n * px, w * px]; const p = [C(-e, -e), C(L + e, -e), C(L + e, e), C(-e, e)]; for (const i of [0, 1, 2, 0, 2, 3]) v.push(...p[i]); },
};

export default viz;

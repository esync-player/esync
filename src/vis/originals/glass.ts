// CATHEDRAL GLASS: a leaded window that is glazed live. The panes are a real Voronoi tiling
// computed as polygons on the CPU (half-plane clipping), so every pane is its own piece of
// geometry that can bulge, glow or spin in its lead frame. The picture in the window is a set
// of curved lead lines evaluated in the pane shader. Coloured light then pours out of the
// panes as shafts (radial light-scattering pass at quarter size).
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const ATTR = [['aPos', 2], ['aEdge', 1], ['aNrm', 2], ['aCtr', 2], ['aCell', 4]];
const VS = `in vec2 aPos;in float aEdge;in vec2 aNrm;in vec2 aCtr;in vec4 aCell; // cell: hash, scene, spin, glow
uniform float uLead;uniform vec2 uCam;
out vec2 vP;out vec2 vC;out float vE;flat out vec2 vN;flat out vec4 vCell;
void main(){vP=aPos;vC=aCtr;vE=aEdge;vN=aNrm;vCell=aCell;
 vec2 p=aPos;
 if(uLead<.5){float a=aCell.x*TAU;vec2 ax=vec2(cos(a),sin(a));vec2 d=p-aCtr;p-=ax*dot(d,ax)*(1.-abs(cos(aCell.z)));}
 p=(p-vec2(uScreen.x/uScreen.y,1)*.5)*uCam.x;
 gl_Position=vec4(p*2.*vec2(uScreen.y/uScreen.x,1),0,1);}`;
const PIC = `
uniform vec2 uSun;uniform float uSway,uSwell,uFlow;
struct G{vec3 c;float b;};            // glass colour, distance to the nearest drawn lead line
vec3 pal(float t,vec3 a,vec3 b,vec3 c,vec3 d){t=clamp(t,0.,1.)*3.;return t<1.?mix(a,b,t):t<2.?mix(b,c,t-1.):mix(c,d,t-2.);}
// 1: sun over a rolling sea
G sea(vec2 p,vec2 c){
 G g;vec2 s=uSun;float r=length(p-s),a=atan(p.y-s.y,p.x-s.x);
 float k=14.,wa=a+.13*sin(r*7.-uFlow*.9)+uFlow*.04,f=wa*k/TAU,id=floor(f);
 float bRay=abs(fract(f)-.5);bRay=(.5-bRay)*TAU/k*r;
 float rc=length(c-s);
 vec3 warm=pal(rc*.95,vec3(1.,.82,.16),vec3(1.,.36,.04),vec3(.93,.04,.22),vec3(.36,.05,.62));
 vec3 cool=pal(rc*.95,vec3(1.,.94,.5),vec3(1.,.58,.1),vec3(1.,.2,.4),vec3(.12,.16,.85));
 g.c=mod(id,2.)<.5?warm:cool;g.b=r>.17?bRay:1.;
 float ds=abs(r-.17);g.b=min(g.b,ds);if(r<.17)g.c=mix(vec3(1.,.95,.62),vec3(1.,.7,.12),smoothstep(.02,.17,r));
 for(int i=0;i<6;i++){float n=float(i),y0=.40-.078*n;
  float ph=p.x*(4.6-.35*n)+n*2.1+uFlow*(.5+.16*n)*(mod(n,2.)<.5?1.:-1.);
  float am=.03+.028*uSwell+.004*n;
  float w=y0+am*sin(ph)+am*.55*sin(ph*2.+.9)*cos(ph*.5);
  float d=w-p.y;
  if(d>0.){g.b=d;float u=clamp((y0-c.y)/.08,0.,1.);
   vec3 deep=pal(n/5.,vec3(.0,.75,.72),vec3(0.,.42,.85),vec3(.05,.16,.8),vec3(.2,.05,.55));
   g.c=mix(deep*1.35+vec3(.05,.1,.05),deep,u);
   if(d<.016+.012*sin(ph*2.)*sin(ph*2.)){g.c=vec3(.86,1.,.95);}
   g.b=min(g.b,abs(d-(.016+.012*sin(ph*2.)*sin(ph*2.))));}
  else g.b=min(g.b,-d);}
 return g;}
// 2: peacock feathers, overlapping like roof tiles
G feather(vec2 p,vec2 c){
 G g;g.c=vec3(.0,.3,.35);g.b=1.;float W=.36,H=.21;
 for(int row=6;row>=-2;row--){float ro=float(row);
  float x=p.x/W+.5*mod(ro+20.,2.);float ci=floor(x);
  float best=0.;
  {vec2 o=vec2((ci+.5-.5*mod(ro+20.,2.))*W,ro*H-.06);
   float sw=uSway*.22*sin(uFlow*1.1+ci*1.7+ro*.8);
   vec2 q=rot(-sw)*(p-o);
   float edge=W*.60-length((q-vec2(0.,.02))*vec2(1.,.82));     // the tile
   if(edge>0.){g.b=edge;float h=hash(vec2(ci,ro+9.));
    float an=atan(q.x,q.y+.24),bi=floor(an*17.+.5);                 // barbs
    vec3 bc=mix(vec3(.02,.62,.32),vec3(.05,.5,.72),.5+.5*sin(bi*2.4+h*9.));
    if(mod(bi,3.)<.5)bc=vec3(.55,.78,.1);
    g.c=bc;g.b=min(g.b,abs(fract(an*17.+.5)-.5)>.0?(.5-abs(fract(an*17.+.5)-.5))/17.*length(q+vec2(0.,.24)):1.);
    vec2 e=q-vec2(0.,.055);
    float r1=length(e*vec2(1.,.86))-.118,r2=length((e-vec2(0.,-.008))*vec2(1.,.9))-.086,r3=length(e-vec2(0.,-.016))-.056,r4=length((e-vec2(0.,-.034))*vec2(1.,1.1))-.024;
    if(r1<.004){g.b=abs(r1);g.c=vec3(1.,.62,.08);}
    if(r1<0.)g.b=min(abs(r1),abs(r2));
    if(r2<0.){g.c=mix(vec3(.0,.85,.8),vec3(.05,.6,.95),h);g.b=min(abs(r2),abs(r3));}
    if(r3<0.){g.c=vec3(.16,.08,.85);g.b=min(abs(r3),abs(r4));}
    if(r4<0.){g.c=vec3(.95,.06,.36);g.b=abs(r4);}
   }else g.b=min(g.b,-edge);}
 }
 return g;}
// 3: big flowers on leaves
void flower(inout G g,vec2 p,vec2 o,float R,float n,float tw,vec3 a,vec3 b,vec3 m){
 vec2 q=p-o;float r=length(q);if(r>R*1.25)return;
 for(int l=0;l<3;l++){float fl=float(l),rr=R*(1.-.29*fl);
  float an=atan(q.y,q.x)+tw*(1.-.6*fl)+fl*PI/n+.35*sin(r/R*2.5)*(.4+uSway);
  float f=an*n/TAU,u=abs(fract(f)-.5)*2.;                          // 0 petal axis, 1 seam
  float edge=rr*(1.-.34*pow(u,2.4)*1.-.07*(1.-u)*(1.-u))-r;
  if(edge>0.){vec3 col=mix(a,b,fl*.42+.35*smoothstep(rr,rr*.3,r));
   float seam=(1.-u)*PI/n*r,rib=abs(r-rr*.66);
   g.c=r<rr*.66?mix(col,m,.45):col;g.b=min(edge,min(seam,r<rr*.98?rib:1.));}
  else g.b=min(g.b,-edge);}
 float c=r-R*.17;if(c<0.)g.c=vec3(1.,.8,.1);g.b=min(g.b,abs(c));}
G garden(vec2 p,vec2 c){
 G g;float asp=uScreen.x/uScreen.y;
 vec2 q=rot(.6)*p*3.2;q.x+=.35*sin(q.y*1.6+uFlow*.5);float ix=floor(q.x);
 float y=q.y+hash1(ix)*3.;float iy=floor(y*.62);float fx=fract(q.x)-.5,fy=fract(y*.62)-.5;
 float leaf=.47*cos(fy*PI)-abs(fx);
 float h=hash(vec2(ix,iy));
 g.c=leaf>0.?mix(vec3(.05,.62,.2),vec3(.35,.8,.08),h):mix(vec3(.03,.2,.75),vec3(.18,.08,.6),h);
 g.b=min(abs(leaf)/3.2,leaf>0.?abs(fx)/3.2:1.);
 float s=uFlow*.12;
 flower(g,p,vec2(asp*.98,.98),.30,7.,-s,vec3(.5,.1,.95),vec3(.95,.3,1.),vec3(.2,.3,1.));
 flower(g,p,vec2(asp*.02,.95),.33,6.,s,vec3(1.,.5,.02),vec3(1.,.85,.15),vec3(1.,.2,.05));
 flower(g,p,vec2(asp*.86,.10),.36,8.,s,vec3(1.,.38,.03),vec3(1.,.8,.1),vec3(.95,.08,.1));
 flower(g,p,vec2(asp*.10,.18),.31,7.,-s,vec3(.95,.1,.55),vec3(1.,.55,.75),vec3(.6,.05,.85));
 flower(g,p,vec2(asp*.48,.55),.46,9.,s*.8,vec3(.92,.02,.13),vec3(1.,.3,.12),vec3(1.,.05,.42));
 return g;}
G picture(float sc,vec2 p,vec2 c){if(sc<.5)return sea(p,c);if(sc<1.5)return feather(p,c);return garden(p,c);}
`;
const PANE = `in vec2 vP;in vec2 vC;in float vE;flat in vec2 vN;flat in vec4 vCell;
uniform float uLead;uniform vec4 uWave[4];uniform vec2 uLamp;
float fb(vec2 p){return noise(p)*.55+noise(p*2.1+7.)*.3+noise(p*4.3+3.)*.15;}`+PIC+`
const float LW=.0052;
void main(){
 float asp=uScreen.x/uScreen.y;
 G g=picture(vCell.y,vP,vC);
 float px=1./uScreen.y;
 if(uLead>.5){                                   // the lead: rounded came, lit from the room side
  float d=vE/LW,e=min(d,g.b/(LW*1.25));
  bool pane=d<g.b/(LW*1.25);
  if(e>1.+px/LW)discard;
  float z=sqrt(max(1.-e*e,0.));
  vec2 n2=pane?vN*e:vec2(dFdx(g.b),dFdy(g.b))/px*e*-1.;
  vec3 N=normalize(vec3(n2,z+.25));vec3 L=normalize(vec3(uLamp-vP,.45));
  float df=max(dot(N,L),0.),sp=pow(max(dot(N,normalize(L+vec3(0,0,1))),0.),30.);
  vec3 c=vec3(.004,.004,.006)+vec3(.014,.015,.019)*df+vec3(.34,.32,.3)*sp*(.3+.9*uKick);
  c*=.7+.6*noise(vP*220.);
  float a=smoothstep(1.+px/LW,1.-px/LW,e);
  O=vec4(c*a,a);return;}
 float h=vCell.x;vec2 rp=rot(h*TAU)*(vP-vC);
 // hand-blown glass: streaks, seeds (bubbles), thicker rims
 float st=fb(rp*vec2(9.,46.)+h*50.+1.2*fb(rp*12.+h*9.));
 float body=.38+1.05*st+.5*(h-.5);
 vec2 bp=rp*70.+h*31.,bi=floor(bp);float bh=hash(bi);float bub=bh>.93?smoothstep(.32,.2,length(fract(bp)-.5))-smoothstep(.22,.08,length(fract(bp)-.5-.06))*.8:0.;
 float rim=smoothstep(0.,.022,min(vE,g.b));
 g.c=pow(max(g.c,0.),vec3(1.9));   // display colour to transmittance
 vec3 c=pow(g.c,vec3(1.+.6*(1.-rim)));   // thicker glass = deeper colour
 // daylight behind the window: hot near the sun, with slow clouds passing
 float sun=exp(-dot(vP-uSun,vP-uSun)*2.6);
 float cloud=fb(vP*1.7+vec2(uTime*.12,0.));
 float day=.13+.45*sun+1.25*cloud*cloud;
 float w=0.;for(int i=0;i<4;i++){float d=length(vP-uWave[i].xy)-uWave[i].z;w+=uWave[i].w*exp(-d*d*90.);}
 float glint=step(.86,fract(h*91.7+floor(uTime*7.)*.317))*uHigh;
 float li=day*(1.-.45*uSil)+.95*w+.9*vCell.w+.45*glint+.12*uKick;
 c*=body*li;
 c+=g.c*bub*.35*li+vec3(1.)*max(st-.78,0.)*1.2*li*g.c;
 // spinning pane: edge-on it catches raw daylight
 float sp=abs(cos(vCell.z));c=mix(vec3(1.6,.8,.25)*(li+.3),c,smoothstep(0.,.45,sp));
 // facet sheen, one direction per pane
 float fac=dot(normalize(rp+1e-4),normalize(uLamp-vC));c+=g.c*.12*fac*smoothstep(.03,.0,vE);
 O=vec4(max(c,0.)*1.55,1);}`;
const BRIGHT = `uniform sampler2D tScn;void main(){vec3 c=texture(tScn,gl_FragCoord.xy/uRes).rgb;O=vec4(c*smoothstep(.15,1.,max(c.r,max(c.g,c.b))),1);}`;
const SHAFT = `uniform sampler2D tSrc;uniform vec2 uSunUv;uniform float uLen;
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=(uv-uSunUv)*uLen;vec3 c=vec3(0);float w=1.,s=0.;
 float j=hash(gl_FragCoord.xy)*.9;
 for(int i=0;i<16;i++){vec2 q=uv-d*(float(i)+j)/16.;c+=texture(tSrc,q).rgb*w;s+=w;w*=.93;}
 O=vec4(c/s,1);}`;
const FINAL = `uniform sampler2D tScn,tRay,tGlow;uniform vec2 uSunUv;
vec3 aces(vec3 x){return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5;float asp=uRes.x/uRes.y;
 vec3 c=texture(tScn,uv).rgb;
 vec3 r=texture(tRay,uv).rgb;
 // dust drifting in the shafts
 vec2 q=uv*vec2(asp,1.);float du=noise(q*5.+vec2(uTime*.2,-uTime*.1))*.6+noise(q*13.-vec2(uTime*.3,0.))*.4;
 c+=r*(.16+.24*uKick+.1*uSub)*(.3+1.3*du);
 c*=1.-.55*dot(d,d);
 c=aces(c*.92);float l=dot(c,vec3(.3,.59,.11));c=mix(vec3(l),c,1.14);
 O=vec4(pow(max(c,0.),vec3(1./2.2)),1);}`;

/** Clip a convex polygon [x0,y0,x1,y1,...] to the side of the bisector nearest (ax, ay). */
function clip(poly, ax, ay, bx, by) {
  const mx = (ax + bx) / 2, my = (ay + by) / 2, nx = bx - ax, ny = by - ay, out = [], n = poly.length;
  let px = poly[n - 2], py = poly[n - 1], pd = (px - mx) * nx + (py - my) * ny;
  for (let i = 0; i < n; i += 2) {
    const x = poly[i], y = poly[i + 1], d = (x - mx) * nx + (y - my) * ny;
    if ((d < 0) !== (pd < 0)) { const k = pd / (pd - d); out.push(px + (x - px) * k, py + (y - py) * k); }
    if (d < 0) out.push(x, y);
    px = x; py = y; pd = d;
  }
  return out;
}
const viz: OriginalViz = {
  title: 'Cathedral Glass',
  setup(E) {
    E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    for (const b of ['src', 'ray', 'ray2']) E.buffer(b, E.W / 4, E.H / 4);
    E.program('pane', PANE, VS, ATTR); E.program('bright', BRIGHT); E.program('shaft', SHAFT); E.program('final', FINAL);
    E.program('clear', 'uniform vec2 uSun;void main(){vec2 p=gl_FragCoord.xy/uRes.y;float d=length(p-uSun);O=vec4(mix(vec3(2.4,1.5,.5),vec3(1.1,.16,.05),smoothstep(0.,1.,d))*(.7+.6*noise(p*6.)),1);}');
    this.asp = E.W / E.H;
    let s = 5; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    const n = E.tier.name === 'mobile' ? 230 : 400; this.cells = [];
    for (let i = 0; i < n; i++) this.cells.push({ x: this.rnd() * this.asp, y: this.rnd(), vx: 0, vy: 0, h: this.rnd(), sc: 0, spin: 0, next: 0, wait: -1, glow: 0 });
    for (let k = 0; k < 12; k++) { this.tile(); for (const c of this.cells) { c.x = c.cx; c.y = c.cy; } }
    for (const c of this.cells) { c.hx = c.x; c.hy = c.y; }
    this.waves = []; this.scene = 0; this.since = 0; this.flow = 0; this.cam = 0; this.camV = 0;
  },
  /** Voronoi polygons for every cell, using a neighbour grid. Also finds centroids. */
  tile() {
    const C = this.cells, asp = this.asp, m = .08, gs = Math.sqrt(asp / C.length) * 1.25;
    const gw = Math.ceil((asp + 2 * m) / gs), gh = Math.ceil((1 + 2 * m) / gs), grid = Array.from({ length: gw * gh }, () => []);
    const at = (v, n) => Math.max(0, Math.min(n - 1, Math.floor((v + m) / gs)));
    C.forEach(c => grid[at(c.y, gh) * gw + at(c.x, gw)].push(c));
    for (const c of C) {
      let p = [-m, -m, asp + m, -m, asp + m, 1 + m, -m, 1 + m];
      const gx = at(c.x, gw), gy = at(c.y, gh), near = [];
      for (let y = Math.max(0, gy - 2); y <= Math.min(gh - 1, gy + 2); y++) for (let x = Math.max(0, gx - 2); x <= Math.min(gw - 1, gx + 2); x++)
        for (const o of grid[y * gw + x]) if (o !== c) near.push([(o.x - c.x) ** 2 + (o.y - c.y) ** 2, o]);
      near.sort((a, b) => a[0] - b[0]);
      for (const [d2, o] of near) {
        let r = 0; for (let i = 0; i < p.length; i += 2) r = Math.max(r, (p[i] - c.x) ** 2 + (p[i + 1] - c.y) ** 2);
        if (d2 > 4 * r) break;
        p = clip(p, c.x, c.y, o.x, o.y);
      }
      let A = 0, X = 0, Y = 0;
      for (let i = 0; i < p.length; i += 2) { const j = (i + 2) % p.length, k = p[i] * p[j + 1] - p[j] * p[i + 1]; A += k; X += (p[i] + p[j]) * k; Y += (p[i + 1] + p[j + 1]) * k; }
      c.cx = X / (3 * A); c.cy = Y / (3 * A); c.poly = p;
    }
  },
  frame(E, a, t, dt) {
    const asp = this.asp, rnd = this.rnd;
    this.flow += dt * (.35 + 1.9 * a.mid * (1 - a.sil) + 1.6 * a.kick);
    this.since += a.hit > .6 ? 1 : 0;
    if (a.hit > .3) {
      const x = asp * (.1 + .8 * rnd()), y = .1 + .8 * rnd(), big = a.slam > .8;
      this.waves.push({ x: big ? asp / 2 : x, y: big ? .5 : y, r: 0, a: .5 + .6 * a.hit + a.slam });
      if (this.waves.length > 4) this.waves.shift();
      for (const c of this.cells) { const dx = c.x - x, dy = c.y - y, d = Math.hypot(dx, dy) + .02, f = (.55 + 1.3 * a.slam) * a.hit * Math.exp(-d * 3.2); c.vx += dx / d * f; c.vy += dy / d * f; }
      this.camV += .25 * a.hit + .9 * a.slam;
      // a very hard hit, or a long enough phrase, re-glazes the window: panes spin round to the next picture
      if (big || this.since >= 12) {
        this.scene = (this.scene + 1) % 3; this.since = 0; const w = this.waves[this.waves.length - 1];
        for (const c of this.cells) { c.next = this.scene; c.wait = Math.hypot(c.x - w.x, c.y - w.y) / (big ? 1.5 : .9) + .08 * rnd(); }
      }
    }
    for (const w of this.waves) { w.r += dt * 1.5; w.a *= Math.exp(-dt * 1.7); }
    for (const c of this.cells) {
      const k = 34; c.vx += ((c.hx - c.x) * k - c.vx * 4.2) * dt; c.vy += ((c.hy - c.y) * k - c.vy * 4.2) * dt;
      const wob = .010 * a.mid; c.x += c.vx * dt + wob * dt * Math.sin(t * 2 + c.h * 40); c.y += c.vy * dt + wob * dt * Math.cos(t * 1.7 + c.h * 60);
      c.glow *= Math.exp(-dt * 6); if (rnd() < a.high * .02) c.glow = .8;
      if (c.wait >= 0) { c.wait -= dt; if (c.wait < 0) { c.wait = -1; c.spin = .001; } }
      if (c.spin > 0) { c.spin += dt * 9; if (c.spin > Math.PI / 2) c.sc = c.next; if (c.spin >= Math.PI) c.spin = 0; }
    }
    this.camV += (-this.cam * 60 - this.camV * 9) * dt; this.cam += this.camV * dt;
    this.tile();
    const v = [];
    for (const c of this.cells) { const p = c.poly;
      for (let i = 0; i < p.length; i += 2) {
        const j = (i + 2) % p.length, ex = p[j] - p[i], ey = p[j + 1] - p[i + 1], l = Math.hypot(ex, ey); if (l < 1e-5) continue;
        const nx = ey / l, ny = -ex / l, h = (p[i] - c.x) * nx + (p[i + 1] - c.y) * ny, tail = [nx, ny, c.x, c.y, c.h, c.sc, c.spin, c.glow];
        v.push(c.x, c.y, h, ...tail, p[i], p[i + 1], 0, ...tail, p[j], p[j + 1], 0, ...tail);
      } }
    const data = new Float32Array(v), W = []; for (let i = 0; i < 4; i++) { const w = this.waves[i]; W.push(...(w ? [w.x, w.y, w.r, w.a] : [0, 0, 0, 0])); }
    const sun = [asp * (.5 + .16 * Math.sin(t * .23 - .4)), .70 + .05 * Math.sin(t * .31)];
    const u = { uWave: W, uSun: sun, uSunUv: [sun[0] / asp, sun[1]], uFlow: this.flow, uSway: a.mid, uSwell: a.sub, uLamp: [asp * (.5 + .4 * Math.sin(t * .5)), .3], uCam: [1.03 + this.cam, 0] };
    E.pass('clear', 'scn', {}, u);
    E.draw('pane', 'scn', data, {}, { ...u, uLead: 0 }, null);
    E.draw('pane', 'scn', data, {}, { ...u, uLead: 1 });
    E.pass('bright', 'src', { tScn: 'scn' });
    E.pass('shaft', 'ray', { tSrc: 'src' }, { ...u, uLen: .75 });
    E.pass('shaft', 'ray2', { tSrc: 'ray' }, { ...u, uLen: .09 });
    E.pass('final', null, { tScn: 'scn', tRay: 'ray2' }, u);
  },
};

export default viz;

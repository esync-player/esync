// FLIP SEQUINS: thousands of two-sided sequins hanging from their threads. Each one is a
// hinged disc with its own angle and momentum in a small state texture; an unseen hand draws
// through them on the kicks and they tumble over to their other colour. While a side is
// hidden it is re-dyed, so the cloth never shows the same picture twice.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const COM = `uniform vec2 uGrid;uniform float uSp;
vec2 ctr(vec2 ij){return vec2((ij.x+.5*mod(ij.y,2.))*uSp,(ij.y+.5)*uSp*.62);}`;
const SIM = `uniform sampler2D tSt;uniform vec4 uBr[8];uniform vec4 uRing;uniform float uGen,uFirst;uniform vec4 uRip[4];
`+COM+`
// r: angle, g: speed, b: goal side, a: dyes (front*16+back)
void main(){vec4 s=texelFetch(tSt,ivec2(gl_FragCoord.xy),0);vec2 ij=floor(gl_FragCoord.xy),c=ctr(ij);float rn=hash(ij+3.);
 if(uFirst>.5){O=vec4(0.,0.,0.,16.*0.+1.);return;}
 bool hit=false;float push=0.;
 for(int i=0;i<8;i++){vec4 b=uBr[i];if(b.z<=0.)continue;vec2 d=c-b.xy;float l=length(d);if(l<b.z*(.86+.22*rn)){hit=true;push=max(push,b.w);}
  else if(l<b.z*1.35)s.g+=(b.w)*3.*(1.35-l/b.z)*(s.b>.5?-1.:1.);}
 if(uRing.w>0.){float l=length(c-uRing.xy);if(abs(l-uRing.z)<.07+.03*rn){hit=true;push=max(push,uRing.w);}}
 float front=floor(s.a/16.),back=mod(s.a,16.);
 if(hit){float shown=s.b>.5?back:front;if(shown!=uGen){if(s.b>.5)front=uGen;else back=uGen;s.b=1.-s.b;s.g+=(s.b>.5?1.:-1.)*(7.+6.*rn)*push;}}
 float goal=s.b*PI;
 for(int i=0;i<4;i++){float l=length(c-uRip[i].xy)-uRip[i].z;s.g+=uRip[i].w*exp(-l*l*160.)*3.2*(s.b>.5?-1.:1.);}
 s.g+=(goal-s.r)*(150.+60.*rn)*uDt;s.g*=exp(-uDt*(8.+4.*rn));s.r+=s.g*uDt;
 if(s.r<-.55){s.r=-.55;s.g*=-.4;}if(s.r>PI+.55){s.r=PI+.55;s.g*=-.4;}
 s.a=front*16.+back;O=s;}`;
const SHOW = `uniform sampler2D tSt;uniform vec4 uRip[4];uniform float uLampT,uSag,uBase;
`+COM+`
vec3 hsv(float h,float s,float v){vec3 k=clamp(abs(fract(h+vec3(0.,.667,.333))*6.-3.)-1.,0.,1.);return v*mix(vec3(1.),k*k*(3.-2.*k),s);}
vec3 dye(float g,vec2 p,float rn){float asp=uScreen.x/uScreen.y;vec2 q=p-vec2(asp,1.)*.5;float r=length(q),a=atan(q.y,q.x);
 if(g<.5)return mix(mix(vec3(.02,.55,.62),vec3(.22,.05,.85),smoothstep(.0,1.,p.y+.25*sin(p.x*3.))),vec3(.0,.95,.55),smoothstep(.55,1.,sin(p.x*4.+p.y*6.)));
 if(g<1.5)return mix(vec3(1.,.02,.10),mix(vec3(1.,.28,.0),vec3(1.,.72,.05),smoothstep(.5,1.,p.y)),smoothstep(.1,.7,p.y+.18*sin(p.x*4.+1.)));
 if(g<2.5){float f=fract(r*3.-a/TAU*2.);return f<.33?vec3(1.,.03,.42):f<.66?vec3(.02,.62,1.):vec3(1.,.80,.05);}
 if(g<3.5){float z=fract(p.y*3.2+abs(fract(p.x*2.2)-.5)*1.7);return z<.25?vec3(.02,.85,.45):z<.5?vec3(.05,.10,.75):z<.75?vec3(.75,.05,.95):vec3(1.,.55,.05);}
 if(g<4.5)return mix(vec3(1.,.66,.16),vec3(1.,.30,.22),smoothstep(-.2,.9,sin(p.x*3.-p.y*4.)));
 if(g<5.5)return hsv(p.x*.42+p.y*.35,.96,1.);
 if(g<6.5){vec2 t=fract(p*vec2(3.2,3.2)+vec2(.5*mod(floor(p.y*3.2),2.),0.))-.5;t.y+=.06;float hrt=length(vec2(t.x,t.y-.45*sqrt(abs(t.x))))-.27;return hrt<0.?vec3(1.,.02,.16):vec3(.02,.42,.85);}
 return mix(vec3(.45,.02,.75),vec3(.0,.75,.95),.5+.5*sin(r*16.));}
float cloth(vec2 p){float h=.05*uSag*(noise(p*1.7+vec2(uTime*.22,uTime*.13))+.45*noise(p*4.1-vec2(uTime*.25,0.)));
 for(int i=0;i<4;i++){float x=length(p-uRip[i].xy)-uRip[i].z;h+=uRip[i].w*.035*exp(-x*x*60.)*cos(x*18.);}return h;}
vec3 env(vec3 r){ // a dark room with moving coloured stage lights
 vec3 c=vec3(.10)+.22*smoothstep(-.4,1.,r.y);
 for(int i=0;i<5;i++){float f=float(i),a=uLampT*(.5+.13*f)+f*1.257;vec3 d=normalize(vec3(cos(a)*.95,sin(a*1.27+f)*.75,.75));float k=max(dot(r,d),0.);c+=(vec3(1.)*.55+.45*cos(TAU*(f*.2+vec3(0.,.33,.67))))*(pow(k,14.)*1.25+pow(k,120.)*7.);}
 return c;}
void main(){float asp=uScreen.x/uScreen.y;vec2 p=gl_FragCoord.xy/uRes.y;
 float e=.006,h0=cloth(p);vec2 g=vec2(cloth(p+vec2(e,0))-h0,cloth(p+vec2(0,e))-h0)/e;p-=g*.015;
 float R=uSp*.66,best=-9.;vec3 col=dye(uBase,p,.5)*.10;
 float bj=floor(p.y/(uSp*.62));float shade=1.;
 for(int j=-3;j<=3;j++){float y=bj+float(j);if(y<0.||y>=uGrid.y)continue;float bi=floor(p.x/uSp-.5*mod(y,2.)+.0);
  for(int i=-1;i<=1;i++){vec2 ij=vec2(bi+float(i),y);if(ij.x<0.||ij.x>=uGrid.x)continue;
   vec4 s=texelFetch(tSt,ivec2(ij),0);float rn=hash(ij),ct=cos(s.r),st=sin(s.r);
   vec2 hinge=ctr(ij)+vec2(0.,R*.12);                        // sewn through a hole near the top
   vec2 d=p-hinge;float ry=d.y/(max(abs(ct),.30)*(ct<0.?-1.:1.));vec2 q=vec2(d.x,ry+R*.42);   // back onto the disc
   float l=length(q)/R;if(l>1.)continue;
   float z=st*(-ry)*1.0/R+.10*(ct>0.?1.:-1.)*(float(j))*1.+rn*.004;                              // standing ones are nearest; hanging ones overlap like scales
   if(z>best){best=z;bool bk=ct<0.;float dy=bk?mod(s.a,16.):floor(s.a/16.);vec3 k=dye(dy,ctr(ij),rn);
    if(length(d)<R*.13){col=k*.30;continue;}
    vec2 jt=vec2(hash(ij+7.)-.5,hash(ij+17.)-.5)*.20;
    vec3 n=normalize(vec3(q.x/R*.30+jt.x-g.x*1.9,(q.y/R*.30+jt.y)*1.-g.y*1.9+st*1.25*(bk?-1.:1.),max(abs(ct),.12)));  // dished disc
    vec3 v=normalize(vec3((p-vec2(asp,1.)*.5)*.55,-1.6)),r=reflect(v,n);
    vec3 ev=env(r);float fr=pow(1.-max(-dot(v,n),0.),3.);
    vec3 irid=.5+.5*cos(TAU*(vec3(0.,.33,.67)+l*.5+dot(n.xy,vec2(1.2,.8))+rn*.15));
    col=k*(.10+ev*.95)+k*irid*.16+ev*ev*.022+fr*.20*irid;
    float rim=smoothstep(.86,.97,l);col=mix(col,col*1.5+k*.12,rim*.6);col*=1.-.55*smoothstep(.93,1.,l);
    float tw=step(.972,fract(rn*37.1+floor(uTime*9.+rn*9.)*.6180));col+=(k*.4+.6)*tw*uHigh*2.4*smoothstep(.6,.0,l);}
  }}
 O=vec4(col*(1.+.22*uKick),1);}`;
const FINAL = `uniform sampler2D tScn;
vec3 aces(vec3 x){return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5,a=vec2(uRes.y/uRes.x,1.);vec3 c=texture(tScn,uv).rgb,b=vec3(0);
 for(int i=0;i<12;i++){float t=float(i)*2.4,r=sqrt((float(i)+.5)/12.)*.022;b+=max(texture(tScn,uv+vec2(cos(t),sin(t))*a*r).rgb-1.1,0.);}
 for(int i=1;i<=6;i++){float r=float(i)*.0055,w=(1.-float(i)/7.)*.55;vec3 s=max(texture(tScn,uv+vec2(r,0.)*a).rgb-1.6,0.)+max(texture(tScn,uv-vec2(r,0.)*a).rgb-1.6,0.)+max(texture(tScn,uv+vec2(0.,r)*a).rgb-1.6,0.)+max(texture(tScn,uv-vec2(0.,r)*a).rgb-1.6,0.);b+=s*w;}   // four-point sparkle
 c+=b/12.*1.6;c*=1.-.7*dot(d,d);c=aces(c*.95);float l=dot(c,vec3(.3,.59,.11));c=mix(vec3(l),c,1.18);O=vec4(pow(max(c,0.),vec3(1./2.2)),1);}`;
const viz: OriginalViz = {
  fixedRate: 30, // tuned at 30 steps a second
  title: 'Flip Sequins', keeps: ['st'],
  setup(E) {
    const asp = this.asp = E.W / E.H, sp = this.sp = E.tier.name === 'mobile' ? .036 : .0265; this.gx = Math.ceil(asp / sp) + 2; this.gy = Math.ceil(1 / (sp * .62)) + 3;
    E.buffer('st', this.gx, this.gy); const k = E.tier.name === 'mobile' ? 1 : 1.5; E.buffer('scn', E.W * k, E.H * k);
    E.program('sim', SIM); E.program('show', SHOW); E.program('final', FINAL);
    let s = 8; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647; this.gen = 1; this.pair = [0, 1]; this.ch = 0; this.swipes = []; this.rips = []; this.ring = null; this.lamp = 0; this.first = true; this.k3 = 0; this.n = 0; this.sag = .4;
  },
  /** Paths the hand can take, u = 0..1. */
  path(k, r) {
    const a = this.asp, x0 = a * (.2 + .6 * r()), y0 = .25 + .5 * r(), ph = r() * 6.28, d = r() < .5 ? 1 : -1;
    return [u => [a * (d > 0 ? u * 1.2 - .1 : 1.1 - u * 1.2), y0 + .26 * Math.sin(u * 7 + ph)], u => [x0 + Math.cos(ph + d * u * 9) * (.05 + .40 * u), y0 + Math.sin(ph + d * u * 9) * (.05 + .40 * u)],
      u => [a * (.5 + .44 * Math.sin(u * 6.283 + ph)), .5 + .36 * Math.sin(2 * u * 6.283 + ph)], u => [a * (.05 + .9 * (d > 0 ? u : 1 - u)), .5 + .42 * (Math.abs(((u * 3 + .25) % 1) - .5) * 4 - 1)], u => [x0 + .30 * d * Math.sin(u * 3.6), -.08 + 1.16 * u]][k];
  },
  frame(E, a, t, dt) {
    const r = this.rnd, asp = this.asp, sil = 1 - a.sil;
    if (a.hit > .3) { this.n++; const big = a.slam > .5; if (big || this.n % 14 === 0) { this.ch++; this.pair = [[0, 1], [2, 7], [5, 0], [6, 4], [3, 1]][this.ch % 5]; this.gen = this.pair[0]; } else this.gen = this.pair[this.gen === this.pair[1] && this.k3++ % 4 === 3 ? 0 : 1];
      const c = [asp * (.3 + .4 * r()), .35 + .3 * r()];
      if (big || this.n % 14 === 0) { this.ring = { x: c[0], y: c[1], r: 0 }; this.swipes = []; } else if (!this.ring) this.swipes.push({ f: this.path(Math.floor(r() * 5), r), u: 0, R: .085 + .075 * a.hit * (.6 + .8 * r()), g: this.gen, v: 1.7 + .7 * r() });
      this.rips.push({ x: c[0], y: c[1], r: 0, a: .25 + .3 * a.hit + 1.0 * a.slam }); if (this.rips.length > 4) this.rips.shift(); }
    // hits land under the hand; between them the tune keeps a finger moving
    this.fg = (this.fg || 0) + dt * (.12 + .5 * a.mid) * sil; const br = []; let gen = this.gen;
    if (this.swipes.length > 2) this.swipes.shift();
    for (const s of this.swipes) { for (let k = 0; k < 4; k++) { s.u += dt * s.v / 4; const p = s.f(Math.min(1, s.u)); if (br.length < 28) br.push(p[0], p[1], s.R * (.55 + .45 * Math.sin(Math.min(1, s.u) * 3.14)), 1); } gen = s.g; } this.swipes = this.swipes.filter(s => s.u < 1);
    if (br.length < 32 && a.mid > .3 && !this.ring) br.push(asp * (.5 + .46 * Math.sin(this.fg * 5.1)), .5 + .44 * Math.sin(this.fg * 7.3 + 1), .022 + .020 * a.mid, .7);
    while (br.length < 32) br.push(0, 0, 0, 0);
    if (this.ring) { this.ring.r += dt * 1.9; if (this.ring.r > 2.1) this.ring = null; }
    for (const q of this.rips) { q.r += dt * 1.1; q.a *= Math.exp(-dt * 2); } const rip = []; for (let i = 0; i < 4; i++) { const q = this.rips[i]; rip.push(...(q ? [q.x, q.y, q.r, q.a] : [0, 0, 0, 0])); }
    this.lamp += dt * (.35 + 1.1 * a.mid + 1.6 * a.kick); this.sag += (.35 + 1.0 * a.sub * sil - this.sag) * .1;
    const u = { uGrid: [this.gx, this.gy], uSp: this.sp, uRip: rip }, R = this.ring;
    E.pass('sim', 'st', { tSt: 'st' }, { ...u, uBr: br, uRing: R ? [R.x, R.y, R.r, 1.6] : [0, 0, 0, 0], uGen: gen, uFirst: this.first ? 1 : 0 }); this.first = false;
    E.pass('show', 'scn', { tSt: 'st' }, { ...u, uLampT: this.lamp, uBase: this.pair[0], uSag: this.sag }); E.pass('final', null, { tScn: 'scn' });
  },
};

export default viz;

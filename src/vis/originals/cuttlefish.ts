// CUTTLEFISH: the living skin of a giant cuttlefish, thousands of pigment sacs under muscle
// control, with one enormous eye watching back.
// Engine: Barkley excitable medium (the nerve net) -> three layers of elastic chromatophore
// sacs that absorb light over a thin-film iridophore layer -> embossed wet skin relief.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const NERVE = `uniform sampler2D tN;uniform vec4 uS0,uS1;uniform float uCalm;
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;float asp=uRes.x/uRes.y;
 vec2 c=texture(tN,uv).xy;
 float l=texture(tN,uv+vec2(px.x,0)).x+texture(tN,uv-vec2(px.x,0)).x+texture(tN,uv+vec2(0,px.y)).x+texture(tN,uv-vec2(0,px.y)).x-4.*c.x;
 float b=.03+.07*noise(uv*vec2(asp,1)*9.+uTime*.2)+uCalm*.25,th=(c.y+b)/.75;
 float u=c.x+.022*(c.x*(1.-c.x)*(c.x-th)/.02)+l*.13;
 float v=c.y+.022*(c.x-c.y);
 vec2 p=uv*vec2(asp,1);
 if(uS0.z>0.&&abs(length(p-uS0.xy)-uS0.w)<uS0.z)u=1.;
 if(uS1.z>0.&&abs(length(p-uS1.xy)-uS1.w)<uS1.z)u=1.;
 O=vec4(clamp(u,0.,1.),clamp(v,0.,1.),0,1);}`;
const PATTERN = `uniform vec4 uEye;uniform float uPat,uPat2,uMixP,uFlow;
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<4;i++){s+=a*noise(p);p=rot(.7)*p*2.03+1.7;a*=.5;}return s;}
// body patterns the animal switches between: zebra, eyespots, passing clouds, flame mottle
float pat(float k,vec2 p){
 vec2 q=p+.16*(vec2(fbm(p*2.),fbm(p*2.+9.))-.5);float r=length(p-uEye.xy);
 if(k<.5)return smoothstep(-.35,.35,sin(q.y*17.+4.*fbm(p*2.6)+q.x*5.-uFlow*2.));
 if(k<1.5){vec2 g=q*3.1,i=floor(g),f=fract(g)-.5;f+=(vec2(hash(i),hash(i+7.))-.5)*.35;float d=length(f);return smoothstep(.05,-.05,abs(d-.27-.05*sin(uFlow*2.+hash(i)*6.))-.07)+smoothstep(.13,.07,d);}
 if(k<2.5)return smoothstep(-.1,.6,sin(r*13.-uFlow*4.+2.*fbm(p*3.)));
 return smoothstep(.42,.60,fbm(q*4.5+vec2(-uFlow*.5,uFlow*.2)));}
float P(vec2 p){return mix(pat(uPat,p),pat(uPat2,p),uMixP);}
void main(){vec2 p=gl_FragCoord.xy/uRes.y;O=vec4(P(p),0,0,1);}`;
const RELIEF = `uniform sampler2D tN;uniform vec4 uEye;uniform float uPap,uFlow;
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<4;i++){s+=a*noise(p);p=rot(.7)*p*2.03+1.7;a*=.5;}return s;}
float wv(vec2 p){return texture(tN,p*vec2(uRes.y/uRes.x,1)).x;}
float relief(vec2 p){
 float r=length(p-uEye.xy)/uEye.z;
 float h=fbm(p*3.+uFlow*.05)*.35;
 vec2 g=p*7.,i=floor(g);float b=0.;for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){vec2 id=i+vec2(x,y);vec2 c=id+.5+(vec2(hash(id),hash(id+3.1))-.5)*.7;float l=length(g-c);b+=pow(max(0.,1.-l*1.15),2.)*(.35+hash(id+9.));}
 h+=b*(.10+uPap*.75)*smoothstep(1.05,1.9,r);                 // papillae stand up on the hits
 h+=.50*exp(-pow((r-1.18)*4.2,2.))+.10*sin(r*13.+fbm(p*3.5)*11.+atan(p.y-uEye.y,p.x-uEye.x)*2.)*exp(-pow((r-1.5)*3.2,2.));  // folds round the eye
 return h;}
void main(){O=vec4(relief(gl_FragCoord.xy/uRes.y),0,0,1);}`;
const SKIN = `uniform sampler2D tN,tP,tR;uniform vec4 uEye;uniform vec3 uGaze;uniform float uPat,uPat2,uMixP,uPap,uLid,uPupil,uFlow,uHue;
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<4;i++){s+=a*noise(p);p=rot(.7)*p*2.03+1.7;a*=.5;}return s;}
vec3 rainbow(float x){return .5+.5*cos(TAU*(x+vec3(0.,.33,.67)));}
float wv(vec2 p){return texture(tN,p*vec2(uRes.y/uRes.x,1)).x;}
// one layer of sacs: returns coverage; every sac samples the nerves at its own centre
vec2 sacs(vec2 p,vec2 of,float sc,float seed,int layer){
 vec2 g=(p+of)*sc,i=floor(g);float cov=0.,sh=0.;
 for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){vec2 id=i+vec2(x,y);vec2 h=vec2(hash(id+seed),hash(id+seed+41.3));
  vec2 c=id+.5+(h-.5)*.75;vec2 cw=c/sc-of;
  float n=wv(cw),v=texture(tN,cw*vec2(uRes.y/uRes.x,1)).y,pt=texture(tP,cw*vec2(uRes.y/uRes.x,1)).x,e;
  if(layer==0)e=.40+.75*v+.40*(1.-pt);          // yellow follows the wake of the wave
  else if(layer==1)e=.04+.62*n+.72*pt*(.55+.45*uMid)-.18*(1.-pt);   // red
  else e=.06+.80*n*smoothstep(.1,.5,v+.2)+.80*pt*pt*(.62+.38*uSub)-.05;     // near-black
  e*=1.-.72*uSil;e+=.10*h.x+.16*uHigh*step(.86,fract(h.y*7.+uTime*3.));
  float R=.13+.58*clamp(e,0.,1.15);
  vec2 d=g-c;float a=atan(d.y,d.x);R*=1.+.09*sin(a*7.+h.x*30.)*smoothstep(.2,.6,R);
  float l=length(d);float k=smoothstep(R+.045,R-.045,l);cov=max(cov,k);sh=max(sh,k*smoothstep(R,R*.45,l));}
 return vec2(cov,sh);}
float relief(vec2 p){return texture(tR,p*vec2(uRes.y/uRes.x,1)).x;}
void main(){
 float asp=uRes.x/uRes.y;vec2 p=gl_FragCoord.xy/uRes.y;
 p+=.010*vec2(sin(p.y*4.+uTime*.8),cos(p.x*3.+uTime*.7))*(.6+uSub);
 float e=.004;float h0=relief(p);vec2 gr=vec2(relief(p+vec2(e,0))-h0,relief(p+vec2(0,e))-h0)/e;
 vec3 n=normalize(vec3(-gr*.16,1.));
 vec2 q=p+gr*.0010;                                              // pigment rides on the relief
 // iridophores: thin film stacks, structural colour that slides with angle and sound
 float film=fbm(q*5.)*1.1+dot(n.xy,vec2(.9,.6))*.8+uHue+uCent*.35;
 float flake=noise(q*vec2(150.,190.));
 vec3 ir=mix(vec3(.0,.50,.62),vec3(.02,.12,.75),smoothstep(-.4,.9,sin(film*5.)));ir=mix(ir,vec3(.95,.12,.55),smoothstep(.35,1.,sin(film*5.+2.4))*.75);ir=mix(ir,vec3(.15,.95,.55),smoothstep(.55,1.,sin(film*5.+4.4))*.7);ir*=.40+.62*flake+.5*uHigh*step(.8,flake);
 ir=mix(ir,vec3(.80,.72,.62)*(.7+.4*flake),uSil*.72);
 vec3 col=ir*1.15;
 vec2 y=sacs(q,vec2(0),30.,1.,0),r=sacs(q,vec2(3.3),37.,5.,1),k=sacs(q,vec2(7.7),27.,9.,2);
 col*=mix(vec3(1),vec3(1.05,.62,.03),y.x*.90);
 col*=mix(vec3(1),vec3(1.05,.05,.16),r.x*.93);
 col+=vec3(.55,.02,.10)*r.y*.35;
 col*=mix(vec3(1),vec3(.13,.02,.075),k.x*.93);
 col+=vec3(.10,.0,.07)*k.y*.5;
 vec3 L=normalize(vec3(-.45,.65,.62));float df=max(dot(n,L),0.);
 col*=.35+1.05*df;
 vec3 hv=normalize(L+vec3(0,0,1));float sp=pow(max(dot(n,hv),0.),70.);
 col+=vec3(.75,.95,1.)*sp*.55;
 col+=vec3(.1,.8,1.)*pow(1.-n.z,1.6)*.5*(.4+uHigh);
 // ---- the eye
 vec2 d=(p-uEye.xy)/uEye.z;float rr=length(d*vec2(1.,1.06));
 float lidT=mix(.92,.04,uLid)+.10*cos(d.x*2.2),lidB=-mix(.86,.10,uLid)-.08*cos(d.x*2.);
 float open=smoothstep(.02,-.02,rr-1.02)*smoothstep(lidT+.02,lidT-.02,d.y)*smoothstep(lidB-.02,lidB+.02,d.y);
 if(open>0.){
  vec2 g=d-uGaze.xy*(1.-.4*rr*rr);float ri=length(g),an=atan(g.y,g.x);
  float fib=fbm(vec2(an*7.,ri*2.5-uTime*.1))*.6+noise(vec2(an*46.,ri*5.))*.4;
  vec3 iris=mix(vec3(1.35,.62,.05),vec3(.95,.07,.22),smoothstep(.35,.95,ri+.25*fib));
  iris=mix(iris,vec3(.05,.95,.85),smoothstep(.25,.05,abs(ri-.62-.10*fib))*(.35+.65*uMid));
  iris=iris*iris*(.05+2.1*fib*fib*fib*(1.+.7*uKick));iris+=rainbow(ri*1.6+fib*.4+uHue)*.05;
  // W-shaped pupil: a wavy slit that swells on the bass
  float x=clamp(g.x/.66,-1.,1.);float mid=.135*cos(x*TAU*.92)*(1.-.2*x*x)-.02;
  float th=(.065+.27*uPupil)*(.8+.2*cos(x*TAU*2.))*sqrt(max(1.-x*x,0.));
  float pd=abs(g.y-mid)-th;pd=max(pd,abs(g.x)-.66);
  float pu=smoothstep(.022,-.022,pd);
  iris+=vec3(1.5,.75,.15)*smoothstep(.09,.0,abs(pd))*.45*(1.-pu);
  vec3 ey=mix(iris,vec3(.004,.002,.012),pu);
  ey+=vec3(.02,.10,.22)*pu*smoothstep(.0,-.2,pd)*.35;
  ey*=smoothstep(1.02,.80,rr)*.92+.08;ey*=mix(.45,1.,smoothstep(lidT,lidT-.38,d.y));
  vec3 en=normalize(vec3(d*.95,sqrt(max(1.05-rr*rr*.9,.02))));
  vec2 w=en.xy-vec2(-.34,.42);float win=smoothstep(.17,.10,length(w*vec2(1.,1.5)+vec2(.3*w.y,0)));   // sky seen from underwater
  ey+=vec3(.75,.95,1.1)*win*.75+vec3(.4,.7,.9)*pow(max(dot(en,normalize(vec3(.5,-.45,.75))),0.),60.)*.5;
  col=mix(col,ey,open);
 }
 col*=1.-.65*smoothstep(.16,.0,abs(rr-1.02))*(1.-open);
 // moving surface light from far above
 float sun=noise(p*2.2+vec2(uTime*.25,-uTime*.1));col*=.72+.6*sun;
 O=vec4(max(col,0.)*1.12,1);}`;
const viz: OriginalViz = {
  title: 'Cuttlefish', fixedRate: 30, blurb: 'Living skin: thousands of color cells fire to the music while the eye watches you',
  setup(E) {
    const k = E.tier.sim ** .5; E.buffer('nrv', 288 * k * Math.min(1.8, Math.max(1, E.W / E.H)) / 1.2, 288 * k * Math.max(1, E.H / E.W) / 1.2); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale);
    E.program('nerve', NERVE); E.program('skin', SKIN); E.program('pattern', PATTERN); E.program('relief', RELIEF); E.buffer('pat', E.W * .3, E.H * .3); E.buffer('rel', E.W * E.tier.scale, E.H * E.tier.scale); E.program('post', POST_FS);
    this.sd = 9; this.flow = 0; this.pap = 0; this.papv = 0; this.lid = .05; this.lidT = 0; this.pu = .2; this.g = [0, 0]; this.gt = [0, 0]; this.pat = 0; this.pat2 = 2; this.mx = 0; this.hue = 0; this.cnt = 0; this.S = [];
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  frame(E, a, t, dt) {
    const r = () => this.r(), asp = E.W / E.H, live = 1 - a.sil, wide = asp > 1, eye = [wide ? asp * .665 : asp * .5, wide ? .53 : .62, wide ? .285 : .36 * asp, 0];
    this.flow += dt * (.12 + 1.5 * a.mid + 1.1 * a.sub + .9 * a.kick) * (.15 + .85 * live); this.hue += dt * (.02 + .12 * a.high + .1 * a.kick);
    if (a.hit > .2) { this.cnt++; this.S.push(a.slam > .4 ? [eye[0], eye[1], .02, eye[2] * 1.05] : [asp * r(), r(), .022 + .02 * a.hit, 0]); if (a.hit > .55) this.S.push([asp * r(), r(), .03, 0]);
      this.papv += a.hit * 7 + a.slam * 8; this.gt = [(r() - .5) * .55, (r() - .5) * .34]; if (a.slam > .4) this.lidT = 1;
      if (a.hit > .55 && this.mx >= 1 || a.slam > .4) { this.pat = this.mx > .5 ? this.pat2 : this.pat; this.pat2 = (this.pat + 1 + Math.floor(r() * 3)) % 4; this.mx = 0; } }
    if (a.sil < .5 && r() < a.mid * .08) this.S.push([asp * r(), r(), .018, 0]);
    this.mx = Math.min(1, this.mx + dt * 2.8);
    this.papv += (-this.pap * 70 - this.papv * 7) * dt; this.pap = Math.max(0, this.pap + this.papv * dt);
    this.lidT = Math.max(a.sil > .7 ? .62 : 0, this.lidT - dt * 7); this.lid += ((this.lidT > .1 ? Math.min(1, this.lidT) : .04) - this.lid) * Math.min(1, dt * (this.lidT > this.lid ? 28 : 6));
    this.pu += (.12 + .65 * a.sub + .4 * a.kick + a.sil * .2 - this.pu) * dt * 7; for (const i of [0, 1]) this.g[i] += (this.gt[i] - this.g[i]) * dt * 16;
    this.fired = this.S.slice(0, 2); // the two that start below, for the keyboard show (keys/shows.ts)
    const n = 9; for (let i = 0; i < n; i++) { const s = i ? [0, 0, 0, 0] : this.S.shift() || [0, 0, 0, 0], q = i ? s : this.S.shift() || s; E.pass('nerve', 'nrv', { tN: 'nrv' }, { uS0: s, uS1: q === s ? [0, 0, 0, 0] : q, uCalm: a.sil }); }
    const V = { uEye: eye, uGaze: [...this.g, 0], uPat: this.pat, uPat2: this.pat2, uMixP: this.mx * this.mx * (3 - 2 * this.mx), uPap: this.pap, uLid: this.lid, uPupil: Math.min(1, this.pu), uFlow: this.flow, uHue: this.hue };
    E.pass('pattern', 'pat', {}, V); E.pass('relief', 'rel', { tN: 'nrv' }, V); E.pass('skin', 'scn', { tN: 'nrv', tP: 'pat', tR: 'rel' }, V);
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .22, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .95 });
  },
};

export default viz;

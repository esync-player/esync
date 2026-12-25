// GLASS WEATHER: a corridor built of glass, flying through a stormy evening sky. Floor, walls
// and ceiling are a grid of square-cornered panes of tinted, frosted glass in two layers. The
// panes of the outer layer are played by the drums: every lane slides along the corridor one
// pane per beat, each lane in its own fixed direction and pace. The inner layer belongs to the
// melody: its rows glide across, left or right, as fast as the tune moves. Where the two
// layers cross, their colours multiply like real stained glass, and the biggest hits roll the
// whole corridor a quarter turn, so the floor becomes a wall.
// Engine: one pass. Every pixel's ray meets one side of the box (two layers of panes); each
// pane is found from the grid analytically, so there is no per-pane list and no limit on how
// many there are. The sky behind (fbm clouds, two low suns) is seen through the frost.
// The state lives on `this` (one object per running copy, made with Object.create), which
// TypeScript can't follow, so this file is not type-checked; the engine and the audio
// analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";

const FS = `uniform float uCam,uStep,uGlide,uSky,uSun,uGl,uRoll,uFar,uShine;uniform vec2 uS1,uS2;
const vec3 PAL[8]=vec3[8](vec3(.6,.1,.55),vec3(.05,.5,.5),vec3(.7,.6,.05),vec3(.15,.16,.7),vec3(.8,.25,.08),vec3(.12,.55,.2),vec3(.72,.1,.28),vec3(.08,.25,.62));
float fbm(vec2 p){float a=.5,s=0.;for(int i=0;i<5;i++){s+=a*noise(p);p=p*2.03+vec2(17.,9.);a*=.5;}return s;}
vec3 sky(vec3 d){
 vec2 q=d.xy/max(.2,d.z);
 float h=clamp(q.y*.5+.5,0.,1.);
 vec3 c=mix(vec3(.1,.085,.08),vec3(.02,.025,.04),h);
 // clouds: grey-brown banks lit from below by the suns
 float cl=fbm(q*1.6+vec2(uTime*.02,0.)),cl2=fbm(q*3.4-vec2(uTime*.035,uTime*.01));
 float sl=exp(-length(q-uS1)*4.)+exp(-length(q-uS2)*5.)*.7;
 c=mix(c,vec3(.12,.11,.12)*(.5+2.5*sl),smoothstep(.45,.75,cl)*.85);
 c=mix(c,vec3(.03,.025,.025),smoothstep(.5,.8,cl2)*.65);
 // the suns: small hot discs with a soft glow, dimmed where cloud passes over them
 for(int i=0;i<2;i++){vec2 s=i==0?uS1:uS2;float r=length(q-s);c+=vec3(1.,.85,.5)*(smoothstep(.045,.03,r)*3.+exp(-r*r*40.)*.7+exp(-r*r*4.)*.05)*uSun*(i==0?1.:.75)*(1.-.6*smoothstep(.5,.8,cl));}
 return c*uSky;}
// one layer of panes on one side. q.x runs across the side, q.y along the corridor.
// Even layers are the drum lanes (slide along, a pane per beat); odd layers are the melody rows.
vec4 layer(vec2 q,float id,out float ed,out vec2 st){
 const float LW=.85,CL=1.3;
 vec2 cell,f;
 if(mod(id,2.)<.5){float lane=floor(q.x/LW),h=hash(vec2(lane,id));
  float dir=h<.5?-1.:1.,m=(h<.2||h>.8)?2.:1.,y=q.y-dir*m*uStep*CL;
  cell=vec2(lane,floor(y/CL));f=vec2(fract(q.x/LW),fract(y/CL));}
 else{float row=floor(q.y/CL),h=hash(vec2(row,id+3.));
  float dir=h<.5?-1.:1.,x=q.x-dir*uGlide*(.6+h);
  cell=vec2(floor(x/LW),row);f=vec2(fract(x/LW),fract(q.y/CL));}
 ed=0.;st=vec2(0);
 float h=hash(cell+id*13.1);if(h<(mod(id,2.)<.5?.14:.5))return vec4(0);
 vec2 ins=vec2(.03+.17*hash(cell+1.7),.03+.2*hash(cell+2.9)),d=(abs(f-.5)-(.5-ins))*vec2(LW,CL);
 if(max(d.x,d.y)>0.)return vec4(0);
 float e=-max(d.x,d.y);ed=1.-smoothstep(0.,.035,e);
 st=f*vec2(LW,CL)*3.+cell*7.;
 return vec4(PAL[int(hash(cell+5.3+id)*8.)],.75+.25*hash(cell+8.1));}
void main(){vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;
 vec3 d=normalize(vec3(p,1.05));d.xy=rot(uRoll)*d.xy;
 const float BX=1.9,BY=1.25;
 vec3 T=vec3(1),add=vec3(0);vec2 off=vec2(0);
 for(int sf=0;sf<4;sf++)for(int ly=1;ly>=0;ly--){float o=float(ly)*.16,t;vec2 q;vec3 n;
  if(sf==0){if(d.y>=0.)continue;t=(-BY-o)/d.y;vec3 h=d*t;if(abs(h.x)>BX+o)continue;q=vec2(h.x,h.z+uCam);n=vec3(0,1,0);}
  else if(sf==1){if(d.y<=0.)continue;t=(BY+o)/d.y;vec3 h=d*t;if(abs(h.x)>BX+o)continue;q=vec2(-h.x,h.z+uCam);n=vec3(0,-1,0);}
  else if(sf==2){if(d.x>=0.)continue;t=(-BX-o)/d.x;vec3 h=d*t;if(abs(h.y)>BY+o)continue;q=vec2(h.y,h.z+uCam);n=vec3(1,0,0);}
  else{if(d.x<=0.)continue;t=(BX+o)/d.x;vec3 h=d*t;if(abs(h.y)>BY+o)continue;q=vec2(-h.y,h.z+uCam);n=vec3(-1,0,0);}
  float ed;vec2 st;vec4 k=layer(q,float(sf*2+ly),ed,st);if(k.a<=0.)continue;
  float fade=smoothstep(uFar,uFar*.45,t);
  // hammered frost: bends what is behind it and breaks up the colour
  vec2 g=vec2(noise(st*2.)-noise(st*2.+vec2(.1,0)),noise(st*2.)-noise(st*2.+vec2(0,.1)))*8.+(vec2(noise(st*9.),noise(st*9.+5.))-.5)*.6;
  off+=g*.016*fade;
  float fr=.55+.8*noise(st*5.)+length(g)*.1;
  T*=mix(vec3(1),k.rgb*fr*(1.+.3*uShine),k.a*fade);
  vec3 rf=reflect(d,n);float sh=pow(max(0.,dot(rf,normalize(vec3(uS1,1.)))),24.);
  add+=T*(vec3(1.,.95,.85)*ed*.5*uGl+vec3(1.,.9,.75)*sh*.3*uSun+k.rgb*.1*(.5+length(g)*.15))*fade;}
 vec3 col=sky(normalize(d+vec3(off,0)))*T+add;
 O=vec4(col,1);}`;

const viz: OriginalViz = {
  title: "Glass Weather",
  sub: "A corridor of square glass panes: the drums slide its lanes a pane per beat, the melody glides its rows across",
  fixedRate: 60,
  setup(E) {
    const s = E.tier.scale;
    E.buffer("scn", E.W * s, E.H * s);
    E.program("glass", FS);
    E.program("post", POST_FS);
    let sd = 5;
    this.r = () => (sd = (sd * 16807) % 2147483647) / 2147483647;
    this.cam = 0; this.step = 0; this.stepT = 0; this.glide = 0; this.roll = 0; this.rollT = 0; this.since = 9; this.cool = 0; this.shine = 0;
  },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30);
    const live = 1 - a.sil;
    this.since += dt; this.cool -= dt;
    // the drums: every kick moves every drum lane on by one pane, quickly and then still
    if (a.hit > .2 && this.cool <= 0) { this.stepT += 1; this.cool = .16; }
    this.step += (this.stepT - this.step) * Math.min(1, dt * 11);
    // the melody: the rows glide as fast as the tune moves
    this.glide += dt * (.08 + 1.3 * a.mid + .6 * a.high) * live;
    // the biggest hits roll the corridor a quarter turn
    if (a.slam > .3 && this.since > 1.5) { this.since = 0; this.rollT += (this.r() < .5 ? -1 : 1) * Math.PI / 2; }
    this.roll += (this.rollT - this.roll) * Math.min(1, dt * 3);
    this.shine = Math.max(this.shine * Math.exp(-dt * 4), a.hit);
    this.cam += dt * (.5 + .9 * a.sub) * (.3 + .7 * live);
    E.pass("glass", "scn", {}, { uCam: this.cam, uStep: this.step, uGlide: this.glide, uRoll: this.roll + .06 * Math.sin(t * .2), uFar: 34, uShine: this.shine, uSky: .3 + .2 * a.sub * live, uSun: .8 + .8 * a.mid * live + .6 * this.shine, uGl: .5 + 2 * a.high + 1.5 * this.shine, uS1: [.18 + .05 * Math.sin(t * .05), .02], uS2: [-.45, .1] });
    E.pass("post", null, { tScn: "scn" }, { uBloom: .55, uCA: E.tier.post > 1 ? .004 : 0, uThresh: .85 });
  },
};

export default viz;

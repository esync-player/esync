// ONE COLOR (second version): an endless rose in every colour, painted with a single beige.
// Engine: phyllotaxis in log-polar space. Petals are born at the heart, each at the golden
// angle from the last, and grow outward for ever; a pixel walks from the innermost petal out
// and stops at the first that covers it. A petal keeps the moment of music it was born in
// (length = the hit, colour = the brightness), so the flower is a record of the last seconds.
// Colour: every petal has the SAME beige paint, and beige is where each one rests. Beats send
// ink outward from the heart, petal by petal; it soaks from the base to the rim, then drains.
// Each hit skips a different third of the petals, voices and cymbals hold petals of their own. Four inks run over it as fine engraved
// lines whose widths vary, and the eye blends them (Munker-White assimilation). In silence
// the last ink drains and the whole flower is plain beige.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
const M = 52;
const FS = `uniform vec4 uP[${M}];uniform float uBase,uGrow,uSway,uRuff;uniform vec2 uC;
const vec3 PAINT=vec3(.99,.86,.69);const float GA=2.39996323,STEP=.088;
vec4 band(float h){h=fract(h)*4.;vec4 w=max(1.-abs(vec4(h,h-1.,h-2.,h-3.)),0.);w.x+=max(h-3.,0.);w=smoothstep(0.,1.,w);return w/(w.x+w.y+w.z+w.w);}
float cov(float f,float px,float a,float b){float s=0.;for(float i=-1.;i<1.5;i++)s+=clamp((min(f+i+px*.5,b)-max(f+i-px*.5,a))/px,0.,1.);return s;}
// one petal: v = 0 heart .. 1 rim, u = across, e = its length here
vec3 petal(vec2 p,float r,float V,float A,float R,float id,vec4 at,float sh){
 float asp=uRes.x/uRes.y,rim=smoothstep(.66,1.,V);vec2 er=p/r,et=vec2(-er.y,er.x);
 // surface: rises out of the heart, cups across, rolls over at the rim
 float sr=mix(-.80,1.7,rim*rim)+.22*sin(V*9.+id),st=-.95*A+.30*sin(A*9.+id*1.3)*V;
 vec3 n=normalize(vec3(er*sr+et*st,1.15)),L=normalize(vec3(-.5,.72,.62));
 float dif=clamp(dot(n,L)*.60+.46,0.,1.),lit=(.34+.98*dif)*sh*mix(.74,1.,smoothstep(.2,.7,V));
 float sp=pow(max(dot(reflect(-L,n),vec3(0,0,1)),0.),22.);
 // engraved lines that follow the petal's own curvature; four inks lie side by side
 float P=uTier>.5?.0185:.0142;
 float s=R*(V*1.02+.20*V*V-.16*A*A*V+.05*sin(A*5.+id))/P+id*.37,px=max((1.05+.4*V)/(uRes.y*P),.02);
 vec4 h=band(at.y+.24*V+.06*sin(A*3.));
 // ink soaks up the petal from its base, with an uneven edge, and drains the same way
 float q=at.w*1.55-V*.55-.10*sin(A*7.+id*2.)*V,ink=smoothstep(0.,.50,q);
 h*=(.72+.08*at.z)*ink;
 float f=fract(s),a=h.x,b=a+h.y,c=b+h.z,d=c+h.w;
 float k0=cov(f,px,0.,a),k1=cov(f,px,a,b),k2=cov(f,px,b,c),k3=cov(f,px,c,d);
 vec3 col=vec3(1.,.0,.40)*k0+vec3(1.,.70,.0)*k1+vec3(.0,.84,.38)*k2+vec3(.08,.25,1.)*k3+PAINT*clamp(1.-k0-k1-k2-k3,0.,1.);
 col*=mix(.80,1.,ink);                          // bare paint sits a little lower, so a fade is not a flash
 return col*lit*(1.+rim*(.10+.40*uKick)*at.x)+vec3(1.,.96,.9)*sp*.34*sh;}
void main(){float asp=uRes.x/uRes.y;vec2 p=(gl_FragCoord.xy/uRes-.5)*vec2(asp,1)-uC;
 float r=length(p)+1e-5,a=atan(p.y,p.x)+uSway*log(r*3.+.12);
 float sh=1.,left=1.;vec3 c=vec3(0);
 for(int i=0;i<${M};i++){
  float k=uBase-float(i);                         // absolute petal number, newest first
  float T=.030*exp(STEP*(float(i)+uGrow))*(1.+.30*uP[i].x);
  if(T*1.2<r*.55)continue;
  float d=mod(a-k*GA+PI,TAU)-PI,w=1.02+.10*sin(k*1.7);if(abs(d)>w)continue;
  float e=T*pow(cos(d/w*PI*.5),.36)*(1.+uRuff*(.045*sin(d*7.+k*2.3+uTime*1.6)+.028*sin(d*15.-k+uTime*2.3))-.06*exp(-d*d*26.));
  float v=r/e,al=clamp((e-r)*uRes.y*.75+.5,0.,1.);   // soft pixel edge: blend with the petal behind
  if(al>0.){c+=left*al*petal(p,r,min(v,1.),d/w,e,k,uP[i],sh);left*=1.-al;if(left<.02)break;}
  sh=min(sh,smoothstep(0.,.30,v-1.)*.74+.26);}     // shadow this petal throws on those behind
 vec2 q=gl_FragCoord.xy/uRes-.5;c*=1.-.38*dot(q,q);O=vec4(pow(clamp(c,0.,1.),vec3(.88)),1);}`;
const viz: OriginalViz = {
  title: 'One Color',
  setup(E) { E.program('b', FS); this.pet = []; for (let i = 0; i < M; i++) this.pet.push([.2, .02 * -i + 10, .5, 0]); this.base = M; this.grow = 0; this.v = 0; this.hue = 10; this.T = 0; this.waves = []; this.turn = 0; this.tgt = new Array(M).fill(0); this.ruff = .4; this.peak = 0; this.last = -9; this.sway = .3; this.jump = 0; this.asp = E.W / E.H; },
  frame(E, a, t, dt) {
    const live = 1 - a.sil; this.T += dt * live;
    // growth has momentum: the beat pushes the flower open
    this.v += ((live * (1.6 + 3.2 * a.sub + 1.5 * a.mid)) - this.v) * Math.min(1, dt * 5); this.v += a.hit * (5 + 9 * a.slam) * live;
    this.peak = Math.max(this.peak * Math.exp(-dt * 5), a.hit * (.7 + .5 * a.slam));
    if (a.slam > .25 && t - this.last > 1) { this.last = t; this.hue += .36; }
    this.grow += this.v * dt;
    while (this.grow >= 1) { this.grow--; this.base++; this.hue += .017 + .02 * a.cent; this.pet.unshift([Math.min(1.2, this.peak), this.hue + .12 * (a.cent - .5), a.high, this.pet[0][3]]); this.pet.pop(); this.tgt.unshift(this.tgt[0]); this.tgt.pop(); }
    this.ruff += (.35 + 1.5 * a.high + .8 * a.mid - this.ruff) * Math.min(1, dt * 5);
    this.sway = .30 + .16 * Math.sin(this.T * .5) + .14 * a.kick * live;
    // ink waves: every hit starts one at the heart, skipping every third petal in turn; the hardest take all
    if (a.hit > .2) this.waves.push({ x: -1, f: Math.min(1, .85 + .4 * a.hit), odd: this.turn = (this.turn + 1) % 3, all: a.slam > .25 });
    for (const w of this.waves) {
      const x1 = w.x + dt * 95;
      for (let i = Math.max(0, Math.ceil(w.x)); i < Math.min(M, x1); i++) if (w.all || (this.base - i) % 3 !== w.odd) this.tgt[i] = Math.max(this.tgt[i], w.f);
      w.x = x1;
    }
    this.waves = this.waves.filter(w => w.x < M);
    const fall = Math.exp(-dt / (a.sil > .3 ? .26 : .62)), rise = 1 - Math.exp(-dt * 11);
    for (let i = 0; i < M; i++) {
      const g = (this.base - i) % 7; this.tgt[i] *= fall;
      const hold = g === 3 ? Math.max(0, a.mid * 1.7 - .45) : g === 5 || g === 0 ? Math.max(0, a.high * 1.8 - .25) : 0;   // sung and shimmering petals
      this.pet[i][3] += (Math.min(1, Math.max(this.tgt[i], hold * live)) - this.pet[i][3]) * rise;
    }
    E.pass('b', null, {}, { uP: this.pet.flat(), uBase: this.base, uGrow: this.grow, uSway: this.sway, uRuff: this.ruff,
      uC: [.06 * this.asp * Math.sin(this.T * .31), .05 * Math.sin(this.T * .47)] });
  },
};

export default viz;

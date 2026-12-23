// WRITTEN BY NOBODY: an alphabet no one invented, and every stroke of every letter is a
// window onto another page of smaller writing, forever. Engine: a recursive grammar evaluated
// per pixel. Each page is a grid of letters; a letter is 3-4 random strokes (arcs, bars, hooks,
// dots) as a distance field; pixels inside a stroke move on to the next page at 11x the scale,
// turned a little. The zoom never ends because one stroke always covers the point we fall
// into. Each letter listens to its own frequency band and re-writes itself with it.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const REN = `uniform float uZoom,uBase,uJolt;uniform sampler2D tA;
const float S=13.;
const vec2 F=vec2(.5,.5);
float band(float h){return texture(tA,vec2(.04+.9*h,.5)).r;}
// chisel cuts: flat ended bars, flat ended arcs, diamond dots
float seg(vec2 p,vec2 a,vec2 b,float w){vec2 v=b-a;float L=length(v);v/=L;p-=.5*(a+b);
 vec2 q=abs(vec2(dot(p,v),dot(p,vec2(-v.y,v.x))))-vec2(.5*L,w);return length(max(q,0.))+min(max(q.x,q.y),0.);}
float arc(vec2 p,float r,float a0,float ap,float w){p*=rot(a0);p.x=abs(p.x);ap=min(ap,3.0);
 vec2 e=vec2(sin(ap),cos(ap));                      // direction of the cut end
 float cut=p.x*e.y-p.y*e.x;                          // >0 is past the end
 float ring=abs(length(p)-r)-w;
 if(cut<=0.)return ring;
 vec2 q=vec2(cut,abs(dot(p,e)-r)-w);return length(max(q,0.));}
float dia(vec2 p,float r){p=abs(p);return (p.x+p.y-r)*.7071;}
// distance to the letter in cell c of page lv; loc is -.5...5
float glyph(vec2 loc,vec2 c,float lv){
 loc*=.88;
 float sd=hash(c+lv*17.31),h2=hash(c*1.7+lv*5.7+3.),h3=hash(c.yx*2.3+lv*9.1+7.),h4=hash(c.yx+lv*3.3+11.);
 float A=band(sd),d=9.;
 float a0=floor(sd*8.)*PI/4.;vec2 ac=vec2(0,(h3-.5)*.10);
 float w=.052;
 if(c==vec2(0))d=seg(loc,vec2(-.33,0),vec2(.33,0),.105);   // the stroke we fall into
 float op=.8+1.5*h2+A;
 if(h4<.6){d=min(d,arc(loc-ac,.29,a0+A*.9,op,.026));d=min(d,arc(loc-ac,.19,a0-A*.9,op*.9,.034));}  // two rails that turn against each other
 else d=min(d,arc(loc-ac,.25,a0+A*.9,op,.058));
 vec2 e=vec2(cos(floor(h2*4.)*PI/4.),sin(floor(h2*4.)*PI/4.)),n=vec2(-e.y,e.x);
 vec2 o=vec2(h4-.5,sd-.5)*.26;
 d=min(d,seg(loc,o-e*.32,o+e*(.14+.18*A),w*.9));
 if(h3<.4)d=min(d,seg(loc,o+e*.10-n*.02,o+e*.10+n*(.24+.08*h4)*sign(sd-.5),w*.7));
 else if(h3<.7)d=min(d,arc(loc-vec2(.2*sign(h2-.5),-.2),.12,h4*TAU,1.6+.8*A,w*.7));
 // satellites: diamonds that swing round the letter, and a hairline echo of its arc
 float an=h4*TAU+A*1.6;d=min(d,dia(loc-.36*vec2(cos(an),sin(an)),.062));
 if(sd>.4)d=min(d,dia(loc-.36*vec2(cos(an+.42),sin(an+.42)),.045));
 if(h2>.35)d=min(d,arc(loc,.405,a0+PI-A*1.3,.35+.6*h4,.011));
 return d;}
vec3 ink(float lv){                       // page colours: dark page, loud ink, dark page, loud ink
 int k=int(mod(lv,8.));
 return k==0?vec3(.012,.010,.060):k==1?vec3(1.,.13,.10):k==2?vec3(.085,.004,.10):k==3?vec3(1.,.60,.03):
        k==4?vec3(.0,.050,.065):k==5?vec3(1.,.08,.48):k==6?vec3(.035,.010,.14):vec3(.02,.82,.72);}
void main(){
 vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;float px=1./uRes.y;
 p+=vec2(.16,-.05);                      // the fall-in point sits off centre
 float r=length(p);
 float z=pow(S,-uZoom);                  // uZoom 0..1 inside one level, then uBase steps
 float sc=1.15*z;vec2 q=p*sc;q*=rot(-.42*uZoom+uJolt*.12*exp(-r*2.));
 float pw=px*sc;                         // pixel size in page units
 vec3 col=ink(uBase);float shade=1.;
 for(int i=0;i<4;i++){
  float lv=uBase+float(i);
  vec2 g=q+F;vec2 c=floor(g),loc=g-c-.5;
  float d=glyph(loc,c,lv);
  float A=band(hash(c+lv*17.31));
  float aa=max(pw*1.1,1e-5);
  float in_=smoothstep(aa,-aa,d);
  float vis=smoothstep(.42,.10,pw);       // letters too small to see melt into their mean ink
  vec3 next=ink(lv+1.);
  // light: the page has thickness, so its cut edge throws a shadow into the window below
  float ds=glyph(loc+vec2(-.022,.036),c,lv);
  float sh=smoothstep(.05,-.05,ds);
  float rim=smoothstep(2.5*aa+.010,0.,abs(d+.004));
  vec3 page=col*(1.+.0*A);
  page*=.86+.22*smoothstep(.0,.35,d);
  page+=(col+.12*next)*rim*.9*step(0.,d+.008);
  vec2 w4=smoothstep(.5,.34,abs(loc));page+=mix(next,ink(lv+2.),.15)*exp(-max(d,0.)*30.)*A*A*.8*w4.x*w4.y;     // a letter glows when its note sounds
  if(pw>.42){break;}
  if(in_<.004){col=mix(mix(col,next,.42),page,vis);shade*=1.;col*=shade;shade=-1.;break;}
  vec3 below=next*(.9+.9*A*A);
  float s2=mix(.38,1.,sh);
  if(in_<.996){vec3 mx=mix(page,below*s2,in_);col=mix(mix(col,next,.42),mx,vis)*shade;shade=-1.;break;}
  shade*=mix(1.,s2,vis);
  col=mix(mix(col,next,.42),below,vis);
  q=q*S*rot(.42)*1.;pw*=S;
 }
 if(shade>0.)col*=shade;
 col*=1.+.25*uKick*exp(-r*2.5);
 col*=1.-.8*uSil*(1.-.55*exp(-r*2.));
 O=vec4(col*1.1,1);}`;
const viz: OriginalViz = {
  title: 'Written by Nobody', sub: 'An alphabet nobody invented. Every stroke is a window onto another page',
  setup(E) { E.program('ren', REN); E.program('post', POST_FS); E.buffer('scn', E.W * E.tier.scale, E.H * E.tier.scale); this.z = .15; this.v = 0; this.j = 0; this.jv = 0; this.tw = 0;
    this.sm = new Float32Array(64); },
  frame(E, a, t, dt) {
    // falling speed has weight: kicks shove, drag slows it again, silence lets it hang
    this.v += (a.hit * .75) + ((.16 + .16 * a.sub) * (1 - a.sil) - this.v) * dt * 4.5; this.z += this.v * dt;
    this.jv += (-this.j * 70 - this.jv * 7) * dt + a.hit * (a.beats % 2 ? 4 : -4); this.j += this.jv * dt;
    // smooth the bands so letters bend instead of flicker
    const s = a.spec.map((v, i) => (this.sm[i] += (v - this.sm[i]) * (v > this.sm[i] ? .45 : .10)));
    E.setAudio(Object.assign({}, a, { spec: s }), t, dt);
    E.pass('ren', 'scn', { tA: E.audioTex }, { uZoom: this.z % 1, uBase: Math.floor(this.z) + 1, uJolt: this.j });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .35, uCA: .0025, uThresh: .85 });
  },
};

export default viz;

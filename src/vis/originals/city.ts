// THE FOLDING CITY: a neon city that rolls up around you until its own rooftops hang overhead.
// Engine: rays marched through conformally curved space. The city is stored flat; a complex-log
// map bends the space itself, so streets climb the sky and close into a tube as the bass hits.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const FS = `
uniform vec3 uCam;uniform float uR,uTw,uWave,uWA,uLook,uRoll,uSS,uFlow,uHue;
const float C=4.4;
vec3 toCity(vec3 p,out float sc){
 vec2 v=vec2(p.x,uR-p.y);float r=max(length(v),.02);sc=r/uR;
 float an=atan(v.x,v.y)+uTw*(p.z-uCam.z);an-=TAU*round(an/TAU);
 return vec3(an*uR,uR*log(uR/r),p.z);}
float seam(float X){return 1.-smoothstep(.0,5.,abs(X)-(PI*uR-6.));}
vec3 bsize(vec2 id,float X,out float h2){float a=hash(id+3.1),b=hash(id+7.7),c=hash(id+1.3);
 float h=mix(1.2,7.5,a*a)+(c>.86?3.5:0.);h*=seam(X);h2=h*mix(.45,.8,b);
 return vec3(1.05+.4*b,h,1.05+.4*c);}
float bx(vec3 p,vec3 b){vec3 q=abs(p)-b;return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.);}
float city(vec3 c,out vec2 id){
 id=floor(c.xz/C);vec2 q=c.xz-(id+.5)*C;float h2;vec3 b=bsize(id,(id.x+.5)*C,h2);
 float d=min(bx(vec3(q.x,c.y,q.y),vec3(b.x,h2,b.z)),bx(vec3(q.x,c.y,q.y),vec3(b.x*.66,b.y,b.z*.66)));
 float edge=C*.5-max(abs(q.x),abs(q.y));
 return min(min(d,c.y),edge+.75);}
vec3 neon(float h){h=fract(h+uHue);return .5+.5*cos(TAU*(h+vec3(.0,.36,.62)));}
vec3 trace(vec2 px){
 vec2 p=(px-.5*uRes)/min(uRes.x,uRes.y);p*=rot(uRoll);
 vec3 rd=normalize(vec3(p.x+uLook*.3,p.y+.1,.72)),ro=uCam;
 float t=.1,sc=1.;vec3 c;vec2 id;vec3 glow=vec3(0);bool hit=false;
 for(int i=0;i<120;i++){
  c=toCity(ro+rd*t,sc);float d=city(c,id);
  if(d<.0022*t/sc&&c.y<11.9){hit=true;break;}
  float rs=uR*exp(-12./uR),st=max(d*sc*.82,rs-sc*uR+.02);t+=st;
  float av=exp(-abs(c.x-C*round(c.x/C))*1.6)+exp(-abs(c.z-C*round(c.z/C))*1.6);
  float ring=exp(-pow((c.z-uWave)*.16,2.))*uWA;
  glow+=(neon(.08+.02*c.x+c.z*.006)*av*.05*exp(-c.y*.8)+neon(.55+c.y*.05)*ring*.022*exp(-c.y*.12))*min(st,2.)*exp(-t*.02);
  if(t>95.)break;}
 float dz=t*rd.z;
 vec3 far=mix(vec3(.075,.006,.12),vec3(.01,.04,.14),.5+.5*sin(uTime*.2+p.y*2.))*(1.+1.2*uKick);
 vec3 col=far;
 if(hit){
  vec3 cq,e=vec3(.004*max(t,1.),0,0);float s2;vec2 i2;vec3 q=ro+rd*t;
  // normal in city space
  float h0=.012;vec3 n=normalize(vec3(city(c+vec3(h0,0,0),i2)-city(c-vec3(h0,0,0),i2),city(c+vec3(0,h0,0),i2)-city(c-vec3(0,h0,0),i2),city(c+vec3(0,0,h0),i2)-city(c-vec3(0,0,h0),i2)));
  id=floor(c.xz/C);vec2 lq=c.xz-(id+.5)*C;float bh=hash(id+9.4),ring=exp(-pow((c.z-uWave)*.2,2.))*uWA;
  vec3 nc=neon(bh*.55+.0),nc2=neon(bh*.55+.45);float lod=smoothstep(14.,60.,t/sc*.7);
  if(c.y<.03||seam(c.x)<.03){
   vec2 a=c.xz-C*round(c.xz/C);col=vec3(.012,.012,.03);
   col+=mix(nc,nc2,.5)*.35*exp(-max(max(abs(lq.x),abs(lq.y))-1.,0.)*2.5);
   // traffic: streams of head and tail lights, faster with the bass
   for(int k=0;k<2;k++){vec2 s=k==0?a:a.yx;float al=k==0?c.z:c.x;float ln=round(C>0.?(k==0?c.x:c.z)/C:0.);
    float dir=s.x>0.?1.:-1.;float u=al*.55-dir*uFlow*(.8+.5*hash1(ln+dir))+hash1(ln*3.+dir)*9.;
    float car=smoothstep(.55,1.,fract(u*dir*-1.))*step(.3,hash(vec2(floor(u),ln+dir)));
    float w=exp(-pow((abs(s.x)-.27)*13.,2.));
    col+=(dir>0.?vec3(1.,.12,.08):vec3(1.,.85,.6))*mix(car,.25,lod)*w*4.5;}
   col+=neon(.3)*ring*.4;
   float sx=PI*uR-abs(c.x),zp=1.-smoothstep(4.,6.5,sx);                       // where the two edges of the city meet: a river of light
   vec3 rv=neon(.75)*(.5*exp(-sx*.9)+1.8*exp(-sx*sx*3.)*(.5+.5*sin(c.z*.5-uFlow*4.)+uKick));col=mix(col,rv,zp);
  }else if(n.y>.6){col=nc*.05+vec3(.01,.012,.03);vec2 r=abs(lq);float ed=max(r.x,r.y);
   col+=nc2*(.25+1.4*uKick)*smoothstep(.12,.0,abs(ed-.85))*.6;
  }else{
   float u=abs(n.x)>.5?lq.y:lq.x;vec2 g=vec2(u/.27,c.y/.36);vec2 gi=floor(g),gf=abs(fract(g)-.5);
   float on=hash(gi+id*17.+floor(uBeats*.5+hash(gi)*2.)*.0+(abs(n.x)>.5?31.:0.));
   float lit=step(.52-.25*uMid,on);
   float wn=lit*smoothstep(.4,.33,gf.x)*smoothstep(.38,.3,gf.y);wn=mix(wn,.28,lod);
   vec3 wc=mix(mix(vec3(1.,.72,.35),nc,step(.45,bh)),nc2,step(.86,on));
   col=nc*.03+wc*wn*(.55+.9*uKick*step(.7,on)+1.1*ring);
   float band=smoothstep(.05,.0,abs(fract(c.y/1.8+.5)-.5)*1.8);              // neon trims
   col+=nc2*band*step(.55,hash(id+5.))*(1.+2.5*uSub);
   float sg=step(.72,hash(id+2.2))*smoothstep(.16,.12,abs(abs(u)-.6))*step(.8,c.y); // vertical signs
   col+=neon(bh+.2)*sg*(.7+.6*sin(floor(c.y*3.)*2.+uFlow*3.)+1.5*uHigh);
   col+=nc*.35*exp(-c.y*1.6);
  }
  col=mix(far,col,exp(-t*.021));}
 return col+glow*(.55+.4*uKick);}
uniform sampler2D tBase;uniform float uPass;
void main(){vec2 x=gl_FragCoord.xy;
 if(uPass<.5){vec3 c=trace(x);O=vec4(min(c,vec3(9.)),1);return;}
 ivec2 i=ivec2(x);vec3 b=texelFetch(tBase,i,0).rgb,m=b,M=b;
 for(int k=0;k<4;k++){vec3 q=texelFetch(tBase,clamp(i+ivec2(k==0?1:k==1?-1:0,k==2?1:k==3?-1:0),ivec2(0),ivec2(uRes)-1),0).rgb;m=min(m,q);M=max(M,q);}
 vec3 e=(M-m)/(M+.12);
 if(max(e.r,max(e.g,e.b))>.16){vec3 c=trace(x+vec2(.33,.17));b+=min(c,vec3(9.));c=trace(x+vec2(-.2,-.35));b+=min(c,vec3(9.));b/=3.;}
 O=vec4(b,1);}`;
const viz: OriginalViz = { title: 'The Folding City', sub: 'The bass bends space until the city closes over your head.',
  setup(E) { const s = E.tier.scale; E.buffer('raw', E.W * s, E.H * s); E.buffer('scn', E.W * s, E.H * s); E.program('s', FS); E.program('post', POST_FS);
    this.z = 0; this.v = 4; this.k = 1 / 55; this.kv = 0; this.kt = 1 / 55; this.tw = 0; this.wave = 999; this.wa = 0; this.flow = 0; this.hue = 0; this.roll = 0; this.dir = 1; },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // keep a stall from flinging the springs
    if (a.hit > .28) { this.wave = this.z + 3; this.wa = .35 + a.hit; }
    if (a.slam > .5) { this.kt = 1 / 10.5; this.dir *= -1; }
    const rest = a.sil > .4 ? 1 / 90 : 1 / 26 + a.sub * (1 / 20);
    this.kt += (rest - this.kt) * Math.min(1, dt * (a.sil > .4 ? 1.6 : .35));
    this.kv += ((this.kt - this.k) * 30 - this.kv * 7.5) * dt; this.k = Math.max(1 / 140, this.k + this.kv * dt);
    this.tw += (this.dir * .021 * Math.min(1, this.k * 11) * (1 - a.sil) - this.tw) * Math.min(1, dt * 1.8);
    this.v += ((4 + 9 * a.sub + 8 * a.kick) * (1 - .6 * a.sil) - this.v) * Math.min(1, dt * 4); this.z += this.v * dt;
    this.wave += dt * 42; this.wa *= Math.exp(-dt * 1.3); this.flow += dt * (1.2 + 4 * a.sub); this.hue += dt * (.015 + .03 * a.cent);
    this.roll += (this.dir * .22 * a.sub - this.roll) * Math.min(1, dt * 1.5);
    const uni = { uCam: [0, 4.2 + .8 * Math.sin(t * .3), this.z], uR: 1 / this.k, uTw: this.tw, uWave: this.wave, uWA: this.wa, uLook: .5 * Math.sin(t * .25), uRoll: this.roll, uFlow: this.flow, uHue: this.hue };
    const fine = E.tier.name !== 'mobile'; // phones skip the edge-smoothing pass
    E.pass('s', 'raw', {}, { ...uni, uPass: 0 }); if (fine) E.pass('s', 'scn', { tBase: 'raw' }, { ...uni, uPass: 1 });
    E.pass('post', null, { tScn: fine ? 'scn' : 'raw' }, { uBloom: .75, uCA: E.tier.post > 1 ? .003 : 0, uThresh: .55 });
  } };

export default viz;

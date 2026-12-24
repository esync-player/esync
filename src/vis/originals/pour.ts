// The Pour: a waterfall in a jungle gorge at night. The song pours over the lip: every lane of the water carries one
// slice of the sound, so its colours fall, stretch and break on the ledges. Big hits change what the water is made of.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
import { Strokes } from "./strokes";
import { leafAtlas } from "./canopy";
const HIST = `uniform sampler2D tH;uniform float uE0,uE1,uMode;uniform vec3 uC0,uC1,uC2;uniform vec4 uB0,uB1;uniform float uPulse,uFlow;
void main(){vec2 u=gl_FragCoord.xy/uRes;vec4 o=texelFetch(tH,ivec2(gl_FragCoord.xy),0);float row=floor(gl_FragCoord.y),a=floor(uE0*60.),b=floor(uE1*60.);bool in_=false;for(float r=a+1.;r<=b;r++)if(abs(mod(r,256.)-row)<.5)in_=true;
 if(in_){float l=u.x*8.-.5;int i=int(clamp(floor(l),0.,6.));float f=smoothstep(0.,1.,clamp(l-float(i),0.,1.));float p=i<4?uB0[i]:uB1[i-4],q=i+1<4?uB0[i+1]:uB1[i-3];float v=mix(p,q,f);
  float k=u.x*2.+.35*sin(uE1*.9);vec3 c=mix(mix(uC0,uC1,smoothstep(0.,1.,k)),uC2,smoothstep(1.,2.,k));o=vec4(c*(.10+1.15*v)+mix(c,vec3(1.),.10)*uPulse*.62,uMode);}
 O=o;}`;
const SCENE = `uniform sampler2D tH,tNz;uniform vec3 uCam;uniform vec2 uLook;uniform float uT,uFlow,uBolt;uniform vec3 uK0,uK1,uGl;
float nz(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return textureLod(tNz,(i+f+.5)/256.,0.).r;}
float fbm(vec2 p){float s=0.,a=.5;for(int i=0;i<4;i++){s+=a*nz(p);p=rot(.6)*p*2.03+3.1;a*=.5;}return s;}
float lip(float x){return 11.6+.35*nz(vec2(x*.8,3.));}
// where the water runs, narrowing and splitting round rocks
float wet(vec2 q){float w=3.5+.6*uFlow;float wd=q.y>7.3?w:q.y>3.6?w*1.2+.3:w*1.4+.5;float e=(nz(vec2(q.x*.7,q.y*.35+2.))-.5)*1.5+(nz(vec2(q.x*2.8,q.y*.8))-.5)*.5;float m=smoothstep(.0,-.35,abs(q.x+.35*sin(q.y*.5))-wd+e);
 float r1=length((q-vec2(-2.0,6.0))*vec2(1.,.55))-.62,r2=length((q-vec2(2.5,2.5))*vec2(1.,.6))-.75,r3=length((q-vec2(1.0,9.2))*vec2(1.2,.5))-.36;float n=(nz(q*3.)-.5)*.35;m*=smoothstep(.0,.30,min(min(r1,r2),r3)+n);return m*step(q.y,lip(q.x)+.05);}
// the cliff: depth of the rock face at x,y. three tiers, basalt columns, boulders
float cliff(vec2 q){float z=14.6-2.7*smoothstep(7.9,7.1,q.y+(nz(vec2(q.x*.9,1.))-.5)*.8)-2.5*smoothstep(4.2,3.4,q.y+(nz(vec2(q.x*.8,7.))-.5)*.9)-1.5*smoothstep(.9,-.1,q.y);
 z-=smoothstep(3.9,9.5,abs(q.x+.2))*(3.4+1.8*nz(vec2(q.x*.4,q.y*.25)));float cx=q.x*1.55+.5*nz(vec2(q.y*.35,floor(q.x)))+4.;float ci=floor(cx),cf=fract(cx)-.5;float hh=hash1(ci+3.);z-=.62*sqrt(max(0.,.27-cf*cf))+.55*hh*step(.3,fract(q.y*.32+hh*3.))*smoothstep(3.6,5.2,abs(q.x));
 z-=(fbm(q*1.5)-.5)*.75+(nz(q*6.)-.5)*.10;
 z-=1.25*sqrt(max(0.,1.-pow(length((q-vec2(-2.0,6.0))*vec2(1.,.62))/.80,2.)))+1.2*sqrt(max(0.,1.-pow(length((q-vec2(2.5,2.5))*vec2(1.,.72))/.95,2.)))+.8*sqrt(max(0.,1.-pow(length((q-vec2(1.0,9.2))*vec2(1.2,.6))/.50,2.)));
 return q.y>lip(q.x)+.5*smoothstep(3.4,5.,abs(q.x))+2.4*smoothstep(4.,8.,abs(q.x))?60.:z;}
// seconds since this water left the lip
float fall(vec2 q){float y=lip(q.x)-q.y,t=0.;float a=clamp(y,0.,4.1);t+=.62*(sqrt(a+.25)-.5);float b=clamp(y-4.1,0.,3.7);t+=.60*(sqrt(b+.2)-.447)+.10*smoothstep(0.,.3,b);float c=max(y-7.8,0.);t+=.60*(sqrt(c+.2)-.447)+.10*smoothstep(0.,.3,c);return t+.10*nz(vec2(q.x*2.2,1.));}
vec4 hist(vec2 q,float e){return texture(tH,vec2(clamp((q.x+5.8)/11.6,.02,.98),(e*60.+.5)/256.));}
vec3 water(vec2 q,out float dens){float e=uT-fall(q);vec4 h=hist(q,e);vec3 c=h.rgb;c/=1.+.42*max(c.r,max(c.g,c.b));vec2 w=vec2(q.x,e);float m=floor(h.a+.5);
 float s1=nz(w*vec2(7.,3.2)),s2=nz(w*vec2(19.,6.)+5.),s3=nz(w*vec2(44.,11.)+9.);float st=s1*.5+s2*.32+s3*.18;dens=smoothstep(.22,.62,st+.12*uFlow);
 vec3 r=c*(.20+1.9*pow(st,2.4)*2.2)+(c*.25+uK1*.5+.03)*pow(s3*s2,2.)*3.2;                                                               // 0: glowing water
 if(m==1.){float f=nz(w*vec2(3.,1.6)+vec2(0.,uTime*.2));float g=pow(1.-abs(nz(w*vec2(5.,2.6)+f*2.)*2.-1.),5.);r=mix(vec3(.16,.035,.004),vec3(1.5,.62,.10),pow(st,1.6)*1.5)*(.35+length(c))+vec3(2.4,1.5,.5)*g*(.3+length(c));dens=.8+.2*dens;}        // 1: molten gold
 if(m==2.){vec2 g=w*vec2(3.4,3.0);g.x+=.5*floor(mod(g.y,2.));vec2 f=fract(g)-.5;vec2 i=floor(g);float a=hash(i)*6.28+uTime*2.*(hash(i+3.)-.5);vec2 d=rot(a)*(f-(vec2(hash(i+7.),hash(i+9.))-.5)*.3);float pr=length(d)/(.16+.24*pow(abs(cos(atan(d.y,d.x)*2.5)),.6));float pt=smoothstep(1.,.86,pr);vec3 pc=mix(vec3(1.4,.22,.45),vec3(1.5,.80,.62),hash(i+1.));pc=mix(pc,c*1.6+.1,.35);r=r*.45+pt*pc*(.35+.75*length(c))*(.55+.6*pr);r+=vec3(1.4,1.,.3)*smoothstep(.26,.12,pr)*.7;}  // 2: blossoms
 if(m==3.){vec2 g=w*vec2(9.,7.);vec2 i=floor(g);float sr=hash(i);float s=smoothstep(.36,.0,length(fract(g)-.5-(vec2(hash(i+3.),hash(i+5.))-.5)*.4))*step(.62,sr);vec3 neb=mix(vec3(.05,.03,.22),vec3(.55,.10,.62),fbm(w*vec2(1.3,1.1)+3.))+vec3(.0,.35,.5)*pow(fbm(w*vec2(2.1,1.6)),2.)*1.6;r=neb*(.30+1.1*length(c))+s*(vec3(1.2)+c)*(.5+1.6*uHigh)*1.4+c*.25;dens=.85;}                                                 // 3: night sky
 if(m==4.){vec2 g=w*vec2(4.6,3.6);g.x+=.5*mod(floor(g.y),2.);vec2 f=vec2(fract(g.x)-.5,fract(g.y));float d=length(vec2(f.x,f.y*.9));float sc=smoothstep(.52,.44,d);float hu=hash(floor(g))*.35+w.x*.09+w.y*.16;vec3 ir=.5+.5*cos(TAU*(hu+d*.55+vec3(0.,.33,.67)));r=ir*(.12+1.25*length(c))*(.30+1.2*sc*(1.-d*1.2))+vec3(1.)*pow(max(0.,1.-abs(d-.36)*7.),3.)*.22*length(c);dens=.95;} // 4: dragon scales
 return r;}
vec3 sky(vec3 rd){vec3 c=mix(uK0,uK1,smoothstep(.1,.7,rd.y));vec2 q=rd.xy/(rd.z+.2);c+=uK0*.7*smoothstep(.45,.8,fbm(q*2.2+uTime*.015));vec2 st=q*70.;vec2 i=floor(st);c+=step(.982,hash(i))*smoothstep(.36,.0,length(fract(st)-.5))*.9;vec3 md=normalize(vec3(-.17,.60,1.));float m=dot(rd,md);c+=vec3(1.,.96,.88)*smoothstep(.9992,.9994,m)*1.2+vec3(.35,.38,.5)*pow(max(m,0.),250.)*.6;return c;}
vec3 glow(vec3 q){vec3 g=vec3(0);for(int i=0;i<4;i++){float y=10.4-float(i)*3.1;vec4 h=hist(vec2(q.x*.5,y),uT-fall(vec2(0.,y)));float z=y>7.3?13.4:y>3.6?10.6:8.;vec3 d=q-vec3(clamp(q.x,-3.,3.),y,z);g+=h.rgb/(1.4+dot(d,d)*.34);}return g/(1.+.25*length(g))*.55;}
vec4 march(vec3 ro,vec3 rd,int N){float t=5.;t=max(t,(5.5-ro.z)/max(rd.z,.01));float lt=t;for(int i=0;i<90;i++){if(i>=N)break;vec3 q=ro+rd*t;float z=cliff(q.xy);if(z>50.){if(q.y>17.||q.z>19.)return vec4(q,-1.);z=17.;t+=.45;continue;}float w=wet(q.xy);z-=w*.16;float d=z-q.z;if(d<.01){float lo=lt,hi=t;for(int k=0;k<5;k++){float m=.5*(lo+hi);vec3 u=ro+rd*m;if(cliff(u.xy)-wet(u.xy)*.16-u.z<.0)hi=m;else lo=m;}return vec4(ro+rd*hi,hi);}lt=t;t+=clamp(d*.42,.02,.9);if(t>30.)break;}return vec4(ro+rd*t,-1.);}
vec3 shade(vec3 ro,vec3 rd,int N,out float T){vec4 h=march(ro,rd,N);T=h.w;if(h.w<0.){T=60.;return sky(rd);}vec3 q=h.xyz;float e=.03;float z0=cliff(q.xy);vec3 n=normalize(vec3(cliff(q.xy+vec2(e,0))-z0,cliff(q.xy+vec2(0,e))-z0,-e*1.0));n=normalize(vec3(clamp(n.x,-.96,.96),n.y,n.z));
 float up=.5+.5*n.y;float ms=smoothstep(.35,.75,up*.7+fbm(q.xy*1.2)*.6-.10);vec3 a=mix(vec3(.055,.058,.075)*(.5+fbm(q.xy*vec2(5.,2.))),mix(vec3(.018,.085,.030),vec3(.06,.13,.03),nz(q.xy*7.)),ms*.85);
 vec3 g=glow(q);vec3 gd=normalize(vec3(-q.x*.6,.35,-1.));float gl=.30+.85*max(dot(n,gd),0.);vec3 md=normalize(vec3(-.45,.8,-.45));vec3 c=a*(uK1*1.6*up+vec3(.42,.50,.70)*max(dot(n,md),0.)*.75+g*gl*2.3)+a*vec3(1.2,1.3,1.6)*uBolt*max(dot(n,md),0.)*2.;
 c+=g*pow(max(dot(reflect(rd,n),normalize(vec3(-q.x*.3,.5,-.4))),0.),10.)*.30*smoothstep(6.,1.5,abs(q.x));
 float w=wet(q.xy);if(w>.01){float d;vec3 wc=water(q.xy,d);float shd=.72+.28*max(dot(n,normalize(vec3(-.3,.4,-1.))),0.);c=mix(c,wc*shd+g*.10,clamp(w*(.35+.75*d),0.,1.));}
 float ld=exp(-pow((q.y-7.25)*2.2,2.))+exp(-pow((q.y-3.5)*2.0,2.));c+=(g*.5+uK1*.3)*ld*smoothstep(5.,3.,abs(q.x))*(.35+.9*nz(vec2(q.x*2.5,q.y*2.-uTime*2.)));                              // spray where it lands on a ledge
 return mix(c,uK1*.55+uK0*.25+g*.05,1.-exp(-max(h.w-7.,0.)*.030));}
void main(){vec2 p=(gl_FragCoord.xy*2.-uRes)/uRes.y;vec3 rd=normalize(vec3(p,1.30));rd.yz=rot(uLook.y)*rd.yz;rd.xz=rot(uLook.x)*rd.xz;vec3 ro=uCam;float T;vec3 c;float tp=rd.y<0.?ro.y/-rd.y:1e3;vec3 pq=ro+rd*tp;
 bool pool=tp<1e2&&pq.z<cliff(vec2(pq.x,.05))-.1;
 if(pool){vec2 w=pq.xz;vec2 src=w-vec2(clamp(w.x,-4.,4.),8.3);float r=length(src);vec2 gr=vec2(0);for(int i=0;i<3;i++){float k=float(i);vec2 o=vec2(nz(w*(1.3+k*1.7)+vec2(0,-uTime*(.7+k*.4)))-.5,nz(w*(1.3+k*1.7)+vec2(7.,-uTime*(.7+k*.4)))-.5);gr+=o*.55/(1.+k);}
  gr+=normalize(src+.001)*sin(r*5.-uTime*7.)*.10*exp(-r*.35)*(.4+uSub);vec3 n=normalize(vec3(gr.x*.32,1.,gr.y*.32));vec3 rf=reflect(rd,n);rf.y=abs(rf.y);rf.z=max(rf.z,.12);rf=normalize(rf);float T2;vec3 rc=shade(pq,rf,uTier>.5?26:44,T2);float fr=.10+.90*pow(1.-max(dot(n,-rd),0.),4.);
  vec3 g=glow(vec3(pq.x,.6,max(pq.z,5.)));c=mix(vec3(.004,.020,.026)+g*.09,rc*1.05,clamp(fr*1.25,0.,1.));
  float fo=smoothstep(2.6,.1,r)*(.45+.85*nz(w*5.+vec2(0,uTime*2.6)))+smoothstep(.62,.86,nz(w*vec2(2.,3.2)+vec2(0,uTime*.8))*.6+nz(w*7.+vec2(0,uTime))*.4)*.5*smoothstep(7.,1.5,r);c+=(g*.9+uK1*.25)*clamp(fo,0.,1.);T=tp;}
 else c=shade(ro,rd,uTier>.5?50:90,T);
 // mist rolling off the plunge, carrying the colour of the water that just landed
 float my=(ro+rd*min(T,8.)).y,mx=(ro+rd*8.).x;float mi=exp(-max(my,0.)*.62)*smoothstep(7.,1.,abs(mx))*(.35+.9*fbm(vec2(mx*.8+uTime*.1,my*.9-uTime*.35)));c+=(hist(vec2(mx*.5,0.),uT-2.6).rgb*.36+uGl*.16+uK1*.35)*mi*(.45+.75*uSub)*smoothstep(3.,7.,T);
 O=vec4(max(c,0.),1);}`;
const NZ = `void main(){O=vec4(hash(floor(gl_FragCoord.xy)),0,0,1);}`;
const LVS = `in vec2 aP;in vec2 aU;in vec4 aC;out vec2 vU;out vec4 vC;uniform float uAsp;void main(){vU=aU;vC=aC;gl_Position=vec4(aP.x/uAsp*2.-1.,aP.y*2.-1.,0,1);}`;
const LFS = `in vec2 vU;in vec4 vC;out vec4 O;uniform sampler2D tLeaf;void main(){vec4 l=texture(tLeaf,vU);float a=smoothstep(.25,.6,l.a);O=vec4((vC.rgb*(.12+1.3*l.r*l.r)+vC.rgb*l.g*.16)*a,a);}`;
const viz: OriginalViz = {
  title: 'The Pour', sub: 'The song pours over the cliff: its colors fall with the water, and big hits change what the water is made of',
  setup(E) {
    const s = E.tier.scale, gl = E.gl; E.buffer('scn', E.W * s, E.H * s); E.buffer('hist', 64, 256); E.buffer('nz', 256, 256, false); E.program('nz', NZ); E.program('hist', HIST); E.program('scene', SCENE); E.program('post', POST_FS); E.geoProgram('leaf', LVS, LFS);
    for (const n of ['nz', 'hist']) for (const b of ['a', 'b']) { gl.bindTexture(gl.TEXTURE_2D, E.bufs[n][b].t); if (n === 'nz') gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT); } E.pass('nz', 'nz');
    this.lt = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, this.lt); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, leafAtlas()); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    this.st = new Strokes(E, 9000); this.sd = 55; this.mode = 0; this.pal = 0; this.pulse = 0; this.flow = .5; this.b = new Float32Array(8); this.D = []; this.e = 0; this.e0 = -5; this.sway = 0; this.bolt = 0; this.gl = [0, 0, 0]; this.pend = []; const r = () => this.r(), asp = E.W / E.H;
    // foliage framing the gorge: hanging clusters above, ferns and palms below
    this.F = []; for (let i = 0; i < 170; i++) { const side = i % 2 ? 1 : -1, u = r(), top = i % 5 < 2; const d = (top ? .30 : .13) * u ** 1.6; const x = side < 0 ? d * asp - .04 : asp - d * asp + .04, y = top ? 1.05 - (.40 * r()) * (1 - u * .85) : r() * 1.0 * (1 - u * .9); this.F.push({ x, y, s: (.075 + .07 * r()) * (1.1 - .3 * u), k: r() < .16 ? 2 : r() < .5 ? 0 : 1, a: side < 0 ? (r() - .5) * 1.5 : Math.PI + (r() - .5) * 1.5, p: r() * 9, dk: .25 + .75 * r() * (u * .8 + .2), u }); } this.F.sort((p, q) => q.u - p.u);
    this.Vn = Array.from({ length: 15 }, (_, i) => ({ x: (i % 2 ? asp * (.70 + .24 * r()) : asp * (.06 + .24 * r())), l: .22 + .42 * r(), p: r() * 9, w: .0014 + .002 * r() }));
  },
  r() { return (this.sd = (this.sd * 16807) % 2147483647) / 2147483647; },
  frame(E, a, t, dt) {
    const r = () => this.r(), live = 1 - a.sil, asp = E.W / E.H, L = (p, q, k) => p + (q - p) * k; this.e += dt;
    if (a.slam > .4) { this.mode = [1, 2, 3, 4, 0][this.pal % 5]; this.pal++; this.bolt = 1; for (const d of [.55, 1.25, 1.95]) this.pend.push({ d, k: 1.3 }); }
    this.pulse = Math.max(this.pulse * Math.exp(-dt * 9), a.hit > .15 ? .5 + 1.3 * a.hit + a.slam : 0, a.kick * .55 * live); this.bolt *= Math.exp(-dt * 5); this.flow += (((.25 + .9 * a.sub + .3 * a.mid) * live + .05) - this.flow) * dt * 2.4; this.sway += dt * (.7 + 1.4 * a.sub);
    for (let i = 0; i < 8; i++) { let v = 0; for (let j = 0; j < 7; j++) v = Math.max(v, a.spec[1 + i * 7 + j] || 0); v *= v * live; this.b[i] += (v - this.b[i]) * Math.min(1, dt * (v > this.b[i] ? 22 : 6)); }
    const C = [[[.06, .55, 1.5], [.10, 1.35, .95], [.75, .25, 1.5]], [[1.5, .30, .10], [1.5, .75, .10], [1.4, .15, .50]], [[1.4, .20, .75], [.35, .45, 1.6], [.10, 1.2, 1.2]], [[.35, .25, 1.6], [1.2, .20, 1.3], [.10, .9, 1.5]], [[.10, 1.4, .60], [1.3, 1.1, .15], [1.4, .30, .45]]][this.pal % 5];
    E.pass('hist', 'hist', { tH: 'hist' }, { uE0: this.e0, uE1: this.e, uMode: this.mode, uC0: C[0], uC1: C[1], uC2: C[2], uB0: [...this.b.slice(0, 4)], uB1: [...this.b.slice(4)], uPulse: this.pulse, uFlow: this.flow }); this.e0 = this.e;
    const gT = C.map(c => c.map(v => v * (.15 + this.pulse))).reduce((p, c) => p.map((v, i) => v + c[i] / 3), [0, 0, 0]); this.gl = this.gl.map((v, i) => L(v, gT[i], Math.min(1, dt * 3)));
    const cam = [.35 * Math.sin(t * .15), 1.75 + .10 * Math.sin(t * .22), 1.5 + .5 * Math.sin(t * .1)], look = [.02 * Math.sin(t * .17) + (r() - .5) * .010 * this.bolt, .25 + .015 * Math.sin(t * .23) + (r() - .5) * .010 * this.bolt];
    E.pass('scene', 'scn', { tH: 'hist', tNz: 'nz' }, { uCam: cam, uLook: look, uT: this.e, uFlow: this.flow, uBolt: this.bolt, uK0: [.045, .085, .150], uK1: [.012, .022, .062], uGl: this.gl });
    const cy = Math.cos(look[0]), sy = Math.sin(look[0]), cp = Math.cos(look[1]), sp = Math.sin(look[1]);
    const proj = (x, y, z) => { x -= cam[0]; y -= cam[1]; z -= cam[2]; const X = cy * x - sy * z, Z1 = sy * x + cy * z, Y = cp * y - sp * Z1, Z = sp * y + cp * Z1; if (Z < .5) return null; return [(X / Z * 1.3 + asp) * .5, (Y / Z * 1.3 + 1) * .5, .65 / Z]; };
    // spray thrown off the two ledges and the pool
    const emit = (n, k) => { for (let i = 0; i < n; i++) { const g = Math.floor(r() * 3), x = (r() - .5) * [7.0, 8.4, 9.8][g]; this.D.push({ x, y: [7.4, 3.7, .1][g], z: [11.4, 8.9, 7.6][g], vx: (r() - .5) * 1.8 * k, vy: (1.0 + 2.6 * r()) * k, vz: -(.3 + 1.6 * r()) * k, s: .006 + .018 * r() ** 3, c: C[Math.min(2, Math.max(0, Math.floor((x + 4.8) / 3.2)))], t: 0 }); } };
    emit(Math.round((8 + 26 * a.sub + 30 * a.kick) * (.15 + .85 * live)), .8 + .5 * a.sub); for (const q of this.pend) { q.d -= dt; if (q.d <= 0) emit(420, q.k * 1.35); } this.pend = this.pend.filter(q => q.d > 0);
    for (const q of this.D) { q.t += dt; q.vy -= 5.5 * dt; q.x += q.vx * dt; q.y += q.vy * dt; q.z += q.vz * dt; const P = proj(q.x, q.y, q.z), O2 = proj(q.x - q.vx * dt, q.y - q.vy * dt, q.z - q.vz * dt); if (!P || !O2) continue; const w = Math.max(.0008, q.s * P[2]), k = Math.max(0, 1 - q.t / 1.6); this.st.line([{ x: O2[0], y: O2[1], w, c: q.c, k: 0, a: 0 }, { x: P[0], y: P[1], w, c: q.c.map(v => v * .7 + .25), k: .9 * k, a: 0 }]); } this.D = this.D.filter(q => q.t < 1.6 && q.y > -.1).slice(-2200); this.st.flush('scn', 'add', .3);
    // vines, then leaves, lit by the fall
    const gust = .3 + a.sub * .8, lit = x => { const e = Math.max(0, 1 - Math.abs(x - asp / 2) / (asp * .56)); return this.gl.map((v, i) => v * (.10 + .55 * e) + [.012, .030, .030][i]); };
    for (const v of this.Vn) { const P = [], c = lit(v.x); for (let i = 0; i <= 14; i++) { const u = i / 14; P.push({ x: v.x + Math.sin(this.sway + v.p + u * 2) * .016 * u * gust * 1.6, y: 1.02 - v.l * u, w: v.w, c: c.map(q => q * .35), k: 1, a: 1 }); if (i > 2) for (const s of [-1, 1]) { const h = Math.sin(i * 12.9 + v.p * 78 + s * 4) * 43758.5, j = h - Math.floor(h); if (j < .3) continue; const q = P[i]; this.st.line([{ x: q.x, y: q.y, w: .0016, c, k: .5, a: 1 }, { x: q.x + s * .010 * (.6 + j), y: q.y - .010 - .010 * j - .004 * Math.sin(this.sway * 2 + i), w: .0046 * (.6 + .6 * j), c, k: .35 + .5 * j, a: 1 }, { x: q.x + s * .015 * (.6 + j), y: q.y - .024 - .012 * j, w: .0006, c, k: .3, a: 1 }]); } } this.st.line(P); } this.st.flush('scn', 'over', 0);
    const V = []; for (const f of this.F) { const an = f.a + Math.sin(this.sway + f.p) * .10 * gust + a.kick * .03 * Math.sin(f.p * 3), ca = Math.cos(an), sa = Math.sin(an), c = lit(f.x).map((v, i) => v * f.dk * [.55, 1.15, .75][i] + [.004, .016, .008][i]), S = f.k === 2 ? f.s * 1.5 : f.s, h = f.k === 2 ? f.s * .62 : f.s, q = (u, v) => { const X = f.k === 2 ? (u * .5 + .5) * S * 1.5 : u * S, Y = v * h - (f.k === 2 ? ((u * .5 + .5) ** 2) * S * .22 * Math.sign(ca) * ca : 0); return [f.x + ca * X - sa * Y, f.y + sa * X + ca * Y, (f.k + .01 + .98 * (u * .5 + .5)) / 4, v * .49 + .5, c[0], c[1], c[2], 1]; }; const n = f.k === 2 ? 5 : 1; for (let i = 0; i < n; i++) { const u0 = -1 + 2 * i / n, u1 = -1 + 2 * (i + 1) / n; V.push(...q(u0, -1), ...q(u1, -1), ...q(u0, 1), ...q(u0, 1), ...q(u1, -1), ...q(u1, 1)); } }
    E.gl.activeTexture(E.gl.TEXTURE0); E.gl.bindTexture(E.gl.TEXTURE_2D, this.lt); E.drawGeo('leaf', 'scn', new Float32Array(V), V.length / 8, [['aP', 2], ['aU', 2], ['aC', 4]], 'over', { uAsp: asp });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .55, uCA: E.tier.post > 1 ? .003 : 0, uThresh: .7 });
  },
};

export default viz;

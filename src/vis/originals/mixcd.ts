// SUMMER MIX, the light show: one burned CD hangs in the dark and throws rainbow beams, while
// hundreds more fly around it in formation. Every disc solves the diffraction grating equation
// for its real 1.6 micron tracks, so the colours sweep because the discs move, not by palette.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { KIT3D } from "./kit3d";
import marker from "./fonts/permanent-marker-latin-400-normal.woff2?url";
// The disc labels are written in Permanent Marker (Apache 2.0, fonts/PermanentMarker-Apache-2.0.txt),
// which has to be loaded before setup() draws them.
let fontReady: Promise<void> | null = null;
function loadFont() {
  return fontReady ??= new FontFace("Permanent Marker", `url(${marker})`).load().then(f => { document.fonts.add(f); }, () => {});
}
const COUNT = 392;
const COM = `uniform vec4 uL[6];uniform vec4 uLC[6];uniform sampler2D tLab;uniform float uBoost;
vec3 bump(vec3 x){return max(1.-x*x,0.);}
vec3 spectrum(float w){float x=(w-395.)/310.;if(x<0.||x>1.)return vec3(0);vec3 k=clamp(abs(fract(.87*(1.-x)+vec3(0.,.667,.333))*6.-3.)-1.,0.,1.);return k*k*smoothstep(0.,.14,x)*smoothstep(1.,.90,x)*vec3(1.35,.72,1.2);} // wavelength (nm) to a pure colour
vec3 lamps(vec3 p,vec3 r,float sh){vec3 c=vec3(0);for(int i=0;i<6;i++){vec3 l=normalize(uL[i].xyz-p);c+=uLC[i].rgb*pow(max(dot(r,l),0.),sh)*uL[i].w;}return c;}
vec3 grating(vec3 p,vec3 v,vec3 n,vec3 g,vec3 tg,float d){vec3 c=vec3(0);for(int i=0;i<6;i++){vec3 h=normalize(uL[i].xyz-p)+v;if(dot(normalize(uL[i].xyz-p),n)<.0)continue;
  float u=abs(dot(h,g))*d,s=dot(h,tg);float w=exp(-s*s*22.)+.05*exp(-s*s*2.);vec3 k=vec3(0);for(float m=1.;m<6.;m++)k+=spectrum(u/m)/(m*m*.6+.4);
  c+=k*w*uL[i].w*mix(vec3(1.),uLC[i].rgb,.18);}return c;}
// looser version for the small discs, so nearly all of them catch some colour
vec3 sheen(vec3 p,vec3 v,vec3 g,vec3 tg){vec3 c=vec3(0);for(int i=0;i<4;i++){vec3 h=normalize(uL[i].xyz-p)+v;float u=abs(dot(h,g))*1600.,s=dot(h,tg);c+=(spectrum(u)+spectrum(u*.5)*.8+spectrum(u*.333)*.55)*(exp(-s*s*7.)+.10)*uL[i].w;}return c;}
`;
// ---- the swarm: positions and tilts are worked out per disc on the GPU ----
const SVS = `layout(location=0) in vec3 aQ;uniform mat4 uVP;uniform vec4 uForm;uniform vec4 uRip[5];uniform float uFly,uSpin,uBoom,uAsp;uniform float uE[12];
out vec3 vP;out vec2 vQ;flat out vec3 vN;flat out vec3 vX;flat out vec3 vI;
const float N=${COUNT}.;
vec3 place(float f,float i,out vec3 n){float u=i/N,g=i*2.399963,h=hash1(i),h2=hash1(i+7.7);vec3 p;
 if(f<.5){float z=mod(u*19.+uFly,19.);float a=g+uSpin*.35+z*.16;float r=1.75+.75*h+.35*sin(z*.7+uSpin);p=vec3(cos(a)*r*1.25,sin(a)*r,-16.+z);n=normalize(vec3(-cos(a)*.75,-sin(a)*.75,.9+.5*h2));}   // a pipe of discs rushing past
 else if(f<1.5){float c=28.,x=mod(i,c),y=floor(i/c);p=vec3((x-13.5+.5*mod(y,2.))*.56,(y-6.5)*.56,-3.1);float w=sin(p.x*1.1+uSpin*2.)+sin(p.y*1.5-uSpin*1.6);p.z+=.40*w;n=normalize(vec3(-cos(p.x*1.1+uSpin*2.)*.55,-cos(p.y*1.5-uSpin*1.6)*.55,1.));}   // a curtain rolling in waves
 else if(f<2.5){float k=mod(i,7.),j=floor(i/7.);float a=j/66.*TAU+uSpin*(.35+.09*k)*(mod(k,2.)<.5?1.:-1.),r=1.15+k*.42;p=vec3(cos(a)*r,sin(a)*r,0.);float t=.75+k*.33+uSpin*.22;p.yz=rot(t)*p.yz;p.xz=rot(k*.9+uSpin*.13)*p.xz;p.z-=1.6;n=normalize(vec3(p.xy*.8,p.z+1.6+.8));}   // gyroscope rings
 else{float y=1.-2.*(i+.5)/N,r=sqrt(1.-y*y);p=vec3(cos(g+uSpin*.5)*r,y,sin(g+uSpin*.5)*r);n=p;float b=2.35+.45*sin(g*3.+uSpin*2.);p*=vec3(b*1.25,b,b);p.z-=2.3;}   // a mirror ball seen from close up
 return p;}
void main(){float i=aQ.z,h=hash1(i+3.1);vec3 n0,n1;vec3 p0=place(uForm.x,i,n0),p1=place(uForm.y,i,n1);float m=smoothstep(0.,1.,clamp(uForm.z*1.6-h*.6,0.,1.));
 vec3 p=mix(p0,p1,m),n=normalize(mix(n0,n1,m)+vec3(0,0,.01));p+=normalize(p+vec3(0,0,1.))*sin(m*PI)*.9*(h-.2);
 float e=uE[int(mod(i,12.))];float d=length(p.xy);p.xy*=1.+uBoom*(.25+.55*h);p.z+=uBoom*(h-.35)*2.2;
 float fl=0.,near=0.;for(int k=0;k<5;k++){float x=(uRip[k].x-d-abs(p.z)*.12);fl+=smoothstep(0.,3.4,x)*uRip[k].z;near+=exp(-pow(x-.6,2.)*2.5)*uRip[k].y;}
 float a=fl*TAU+sin(uSpin*1.7+i)*.35+e*.42*(h>.5?1.:-1.);vec3 X=normalize(cross(vec3(.13,1.,.07),n)),Y=cross(n,X);float ax=h*TAU;vec3 A=cos(ax)*X+sin(ax)*Y,B=cross(n,A);
 n=cos(a)*n+sin(a)*B;B=cross(n,A);if(hash1(i+11.)>.87){n=-n;B=-B;}
 float R=.235*(.85+.4*hash1(i+5.))*(1.+.35*near+.35*e);float nearCam=uForm.x<.5||uForm.y<.5?1.35:1.;R*=nearCam;
 vP=p+(A*aQ.x+B*aQ.y)*R*1.02;vQ=aQ.xy*1.02;vN=n;vX=A;vI=vec3(mod(i,6.),near,e);gl_Position=uVP*vec4(vP,1.);
 float cr=length(p.xy)-R;if(p.z>-1.0&&cr<.62)gl_Position=vec4(9.,9.,9.,1.);}`; // never fly in front of the star
const SFS = COM + `uniform vec3 uEye;in vec3 vP;in vec2 vQ;flat in vec3 vN;flat in vec3 vX;flat in vec3 vI;
void main(){float r=length(vQ);if(r>1.||r<.125)discard;vec3 v=normalize(uEye-vP),n=vN,Y=cross(n,vX);bool sh=dot(v,n)>0.;vec3 N=sh?n:-n;vec3 g=(vX*vQ.x+Y*vQ.y)/max(r,.01),tg=cross(n,g),rf=reflect(-v,N);
 vec3 c;float w=fwidth(r)+.004;
 if(r<.37){c=vec3(.008,.008,.02)+lamps(vP,rf,40.)*.2+vec3(.12,.13,.22)*exp(-pow((r-.34)*40.,2.))*.5;}
 else if(sh){c=lamps(vP,rf,40.)*.10+sheen(vP,v,g,tg)*1.15*uBoost+vec3(.004,.004,.012);}
 else{vec2 lu=vec2(-vQ.x,vQ.y);float k=vI.x;vec2 st=(vec2(mod(k,3.),1.-floor(k/3.))+(lu*.5+.5))/vec2(3.,2.);vec4 T=texture(tLab,st);vec3 bs=(.5+.5*cos(TAU*(k/6.+vec3(0.,.33,.67))))*(.13+.5*dot(lamps(vP,rf,6.),vec3(.1)))+.012;vec3 ink=T.rgb/max(T.a,.001);c=mix(bs,ink*ink*.32,T.a);}
 c+=vec3(.6,.7,1.)*smoothstep(1.-w*2.5,1.-w,r)*.07;c*=1.+vI.y*.35+vI.z*.25;c=max(mix(vec3(dot(c,vec3(.33))),c,1.5),0.);c/=1.+.40*max(c.r,max(c.g,c.b));
 float l=length(vP-uEye);c*=exp(-max(l-2.6,0.)*.16)*smoothstep(.15,.7,l);O=vec4(c,1.);}`;
// ---- the star of the show ----
const HERO = `uniform vec4 uD[1];uniform vec4 uN[1];uniform vec4 uX[1];uniform vec4 uI[1];uniform sampler2D tScn;uniform vec3 uEye,uU,uV,uW;
` + COM + `
vec4 disc(int i,vec3 ro,vec3 rd){vec3 C=uD[i].xyz,n=uN[i].xyz,X=uX[i].xyz;float R=uD[i].w;float dn=dot(rd,n);if(abs(dn)<1e-4)return vec4(0);float t=dot(C-ro,n)/dn;if(t<0.)return vec4(0);
 vec3 p=ro+rd*t,q=(p-C)/R;float r=length(q);float aa=1.6/(uRes.y*R)/max(abs(dn),.12)*1.3;if(r>1.+aa)return vec4(0);
 vec3 Y=cross(n,X);vec2 uv=vec2(dot(q,X),dot(q,Y));bool shiny=dn<0.;vec3 v=-rd,N=shiny?n:-n;vec3 g=r>.001?q/r:X,tg=cross(n,g);
 float al=smoothstep(1.+aa,1.-aa,r)*smoothstep(.125-aa,.125+aa,r);vec3 rf=reflect(rd,N);float f=.05+.95*pow(1.-abs(dn),5.);vec3 c;float a;
 float brush=.8+.4*noise(vec2(r*240.,2.));
 if(r<.36){ // clear plastic hub with moulded rings
  float e=exp(-pow((r-.17)*90.,2.))+exp(-pow((r-.335)*110.,2.))*1.2+exp(-pow((r-.135)*110.,2.));c=vec3(.35,.45,.75)*.05+lamps(p,rf,60.)*(.45+f)+e*(vec3(.18,.2,.3)+lamps(p,normalize(rf+g*.5),10.)*.8);a=.30+.55*e;return vec4(c*al,al*clamp(a,0.,1.));}
 vec3 mir=lamps(p,rf,30.)*1.0+vec3(.05,.06,.10)*(.5+.5*rf.y);
 if(shiny){
  float rb=uN[i].w,b=smoothstep(rb+.004,rb-.004,r)*step(.41,r)*step(r,.968);float ang=atan(uv.y,uv.x);
  vec3 dye=mix(vec3(.42,.66,.95),vec3(.30,.52,.44),b);                   // the dye darkens where the laser has been
  float tr=.82+.18*noise(vec2(floor(r*150.)*3.1,ang*9.+floor(r*150.)))*b+.10*sin(r*620.)*b;
  vec3 gr=grating(p,v,n,g,tg,1600.);c=mir*dye*.20+gr*(r>.41&&r<.968?1.:.12)*mix(1.05,.80,b)*tr*1.25*uBoost;c*=brush*.3+.72;
  float e=exp(-pow((r-.972)*160.,2.))+exp(-pow((r-.41)*200.,2.));c+=e*lamps(p,normalize(rf+g*.4),8.)*.35;
  // the write laser and the hot spot trailing it
  float da=mod(uI[i].x-ang,TAU);float hot=exp(-abs(r-rb)*70.)*exp(-da*1.5);c+=vec3(1.,.05,.03)*hot*2.2*uI[i].y;vec2 lp=vec2(cos(uI[i].x),sin(uI[i].x))*rb;float ld=length(uv-lp);c+=(vec3(1.,.16,.06)*exp(-ld*22.)*1.6+vec3(1.,.8,.7)*exp(-ld*ld*5200.)*6.)*uI[i].y;
 }else{ // label side: frosted silver and a fat marker
  vec2 lu=vec2(-uv.x,uv.y);float k=uX[i].w;vec2 st=(vec2(mod(k,3.),1.-floor(k/3.))+(lu*.5+.5))/vec2(3.,2.);vec4 T=texture(tLab,st);
  vec3 bs=mix(vec3(.60,.62,.70),vec3(.80,.82,.88),.5+.5*N.y)*(.22+.27*max(N.z,0.))+lamps(p,rf,7.)*.13+grating(p,v,N,g,tg,1600.)*.10;bs*=.94+.06*noise(uv*150.);float rim=smoothstep(.385,.39,r)*smoothstep(.985,.98,r);bs*=mix(.72,1.,rim);
  vec3 ink=T.rgb/max(T.a,.001);ink*=ink;vec3 ic=ink*(.30+.35*max(N.z,0.))*1.25+lamps(p,rf,22.)*.07;c=mix(bs,ic,T.a*.96*rim);}
 c+=vec3(.8,.9,1.)*exp(-pow((r-.994)*220.,2.))*.35;
 return vec4(c*al,al);}

void main(){vec2 s=(2.*gl_FragCoord.xy-uRes)/uRes.y;vec3 rd=normalize(s.x*uU+s.y*uV+uW*2.);vec3 c=texelFetch(tScn,ivec2(gl_FragCoord.xy),0).rgb;
 float d=length(s)/uD[0].w;c*=1.-.6*smoothstep(1.5,.9,d);vec4 k=disc(0,uEye,rd);c=c*(1.-k.a)+k.rgb;O=vec4(c,k.a);}`;
// light leaving the disc: thin coloured fans, one per slice of the spectrum, smeared outwards after
const RAYS = COM + `uniform sampler2D tScn;uniform float uE[12];uniform float uTurn,uPow,uR0;
void main(){vec2 uv=gl_FragCoord.xy/uRes,s=(uv*2.-1.)*vec2(uRes.x/uRes.y,1.);vec3 c=max(textureLod(tScn,uv,0.).rgb-.75,0.)*.16;c=min(c,vec3(1.2));float r=length(s),a=atan(s.y,s.x);
 vec3 b=vec3(0);for(int i=0;i<12;i++){float f=float(i),A=f*.5236+uTurn*(mod(f,2.)<.5?1.:-.72)+.35*sin(uTurn*1.3+f*2.);float d=abs(mod(a-A+PI,TAU)-PI);float w=.045+.13*uE[i];float x=d/w;if(x<1.){float side=(mod(a-A+PI,TAU)-PI)/w;b+=spectrum(550.+140.*side)*(1.-x*x)*(.10+1.35*uE[i]*uE[i]);}}
 float ring=smoothstep(uR0*.80,uR0*1.02,r)*smoothstep(uR0*1.5,uR0*1.05,r);O=vec4(c+b*ring*uPow*(.75+.25*noise(vec2(a*40.,uTurn*3.))),1.);}`;
const BLUR = `uniform sampler2D tA;uniform float uLen,uFall;void main(){vec2 uv=gl_FragCoord.xy/uRes,d=(uv-.5)*uLen;vec3 s=vec3(0);float w=1.,W=0.;float j=hash(gl_FragCoord.xy)-.5;
 for(int i=0;i<20;i++){float f=(float(i)+.5+j)/20.;s+=textureLod(tA,uv-d*f,0.).rgb*w;W+=1.;w*=uFall;}O=vec4(s/W*2.,1.);}`;
const FIN = `uniform sampler2D tScn,tBl,tRy;uniform float uCA,uRy;void main(){vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5,k=d*dot(d,d)*uCA;vec4 q=texture(tScn,uv);vec3 c=vec3(texture(tScn,uv-k).r,q.g,texture(tScn,uv+k).b);
 c+=texture(tBl,uv).rgb*.55+texture(tRy,uv).rgb*uRy*(1.-.75*q.a);c+=vec3(.0015,.001,.005);c*=1.-.55*dot(d,d);c=1.-exp(-c*1.6);c=max(mix(vec3(dot(c,vec3(.3,.59,.11))),c,1.4),0.);O=vec4(pow(min(c,1.),vec3(1./2.2)),1.);}`;
function labels(n) { // six handwritten discs
  const cv = document.createElement('canvas'); cv.width = n * 3; cv.height = n * 2; const x = cv.getContext('2d'); let s = 77; const r = () => (s = (s * 16807) % 2147483647) / 2147483647 - .5;
  const W = (t, px, py, z, c, rot = 0) => { x.save(); x.translate(px, py); x.rotate(rot); x.font = `${z}px "Permanent Marker", cursive`; x.fillStyle = c; x.textAlign = 'center'; const w = x.measureText(t).width; let q = -w / 2; x.textAlign = 'left'; for (const ch of t) { x.save(); x.translate(q, r() * z * .07); x.rotate(r() * .07); x.fillText(ch, 0, 0); x.restore(); q += x.measureText(ch).width; } x.restore(); };
  const L = (p, c, w) => { x.strokeStyle = c; x.lineWidth = w; x.lineCap = x.lineJoin = 'round'; x.beginPath(); p.forEach(([a, b], i) => i ? x.lineTo(a, b) : x.moveTo(a, b)); x.stroke(); };
  const heart = (a, b, z, c, fill) => { const p = Array.from({ length: 30 }, (_, i) => { const t = i / 29 * 6.283; return [a + z * Math.sin(t) ** 3, b - z * (13 * Math.cos(t) - 5 * Math.cos(2 * t) - 2 * Math.cos(3 * t) - Math.cos(4 * t)) / 16]; }); L(p, c, z * .16); if (fill) { x.fillStyle = c; x.fill(); } };
  const star = (a, b, z, c) => L(Array.from({ length: 6 }, (_, i) => [a + z * Math.sin(i * 2.5133), b - z * Math.cos(i * 2.5133)]), c, z * .15);
  const bolt = (a, b, z, c) => { L([[a + .1 * z, b - z], [a - .5 * z, b + .05 * z], [a, b + .05 * z], [a - .2 * z, b + z], [a + .5 * z, b - .2 * z], [a + .05 * z, b - .2 * z], [a + .1 * z, b - z]], c, z * .12); };
  const cool = (a, b, z, c) => [[-1, 1.5, -1, .5], [0, 1.5, 0, .5], [1, 1.5, 1, .5], [-1, -.5, -1, -1.5], [0, -.5, 0, -1.5], [1, -.5, 1, -1.5], [-1, 1.5, 0, 2.5], [0, 2.5, 1, 1.5], [-1, -1.5, 0, -2.5], [0, -2.5, 1, -1.5], [-1, .5, 0, -.5], [0, .5, 1, -.5], [1, .5, .5, 0], [-1, -.5, -.5, 0]].forEach(q => L([[a + q[0] * z, b - q[1] * z], [a + q[2] * z, b - q[3] * z]], c, z * .26));
  const K = '#0a0a14', R = '#c8002c', B = '#1420b4', P = '#c400a0', G = '#007a3c', O = '#f04a00', u = n / 512;
  const at = (i, f) => { x.save(); x.translate((i % 3) * n, Math.floor(i / 3) * n); x.scale(u, u); f(); x.restore(); };
  at(0, () => { W('SUMMER', 256, 118, 78, K, -.04); W("MIX '03", 256, 458, 80, R, .03); star(96, 200, 30, B); star(420, 214, 24, O); star(74, 300, 20, P); W('vol. 2', 430, 306, 40, B, -.1); });
  at(1, () => { W('ROAD TRIP!!!', 256, 128, 58, B, .03); W('play it LOUD', 256, 420, 52, K, -.03); bolt(90, 250, 46, O); bolt(424, 250, 46, O); });
  at(2, () => { W('songs 2', 256, 112, 66, P, -.05); W('cry 2', 256, 440, 74, P, .02); heart(92, 256, 38, R, true); L([[92, 212], [80, 240], [104, 256], [84, 280], [94, 300]], '#c9ccd6', 9); heart(424, 262, 30, R); });
  at(3, () => { W('DO NOT TOUCH', 256, 130, 52, R, 0); W('(this means u)', 256, 412, 44, K, .03); L([[60, 146], [452, 142]], R, 8); cool(92, 262, 24, K); cool(424, 262, 24, K); });
  at(4, () => { W('POP PUNK', 256, 126, 66, K, .03); W('4 EVER', 256, 442, 76, G, -.03); star(90, 256, 34, K); for (let i = 0; i < 3; i++) for (let j = 0; j < 4; j++) if ((i + j) % 2) { x.fillStyle = K; x.fillRect(392 + i * 20, 220 + j * 20, 20, 20); } });
  at(5, () => { W('burned 4 u', 256, 124, 60, G, -.04); W('no skips', 256, 430, 62, B, .03); heart(94, 258, 32, P, true); W('<3', 424, 278, 56, R, .1); });
  return cv;
}
const nz = v => { const l = Math.hypot(...v); return v.map(q => q / l); }, cr = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const viz: OriginalViz = {
  prepare: loadFont,
  title: 'Summer Mix', keeps: [],
  setup(E) {
    const gl = E.gl, mob = E.tier.name === 'mobile', K = KIT3D; this.lab = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, this.lab); gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, labels(mob ? 512 : 1024)); gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    const k = mob ? .8 : 1.5, w = Math.round(E.W * k), h = Math.round(E.H * k); this.scene = K.scene(E, w, h, 4); E.buffer('raw', w, h); E.buffer('acc', w, h); E.program('mixin', 'uniform sampler2D tA,tB;uniform float uK;void main(){ivec2 p=ivec2(gl_FragCoord.xy);O=mix(texelFetch(tA,p,0),texelFetch(tB,p,0),uK);}'); E.buffer('scn', w, h); E.buffer('ry', E.W / 3, E.H / 3);
    E.program('sw', SFS, SVS); E.program('hero', HERO); E.program('rays', RAYS); E.program('blur', BLUR); E.program('fin', FIN); K.bloomInit(E);
    const q = []; for (let i = 0; i < COUNT; i++) for (const [x, y] of [[-1, -1], [1, -1], [1, 1], [-1, -1], [1, 1], [-1, 1]]) q.push(x, y, i); this.quads = K.mesh(E, 'sw', [['aQ', 3]], new Float32Array(q));
    let s = 31; this.r = () => (s = (s * 16807) % 2147483647) / 2147483647; this.h = { tx: 0, ty: 0, vx: 0, vy: 0, fl: 0, goal: 0, sp: 0, sv: 0, lab: 0, rb: .415, la: 0, px: 0, pv: 0 };
    this.e = new Array(12).fill(0); this.pk = new Array(12).fill(.2); this.rip = []; this.form = [0, 0, 1]; this.fly = 0; this.spin = 0; this.boom = 0; this.bv = 0; this.turn = 0; this.lt = 0; this.n = 0; this.since = 0; this.flipT = 9; this.pow = 0; this.roll = 0;
  },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // keep a stall from flinging the motion
    const r = this.r, live = 1 - a.sil, hit = a.hit > .12, slam = a.slam > .5, H = this.h; this.since += dt; this.flipT += dt; const beat = hit || (this.since > .9 && live > .5 && a.mid > .15);
    // twelve slices of the spectrum, each against its own recent peak, so quiet highs count too
    for (let i = 0; i < 12; i++) { let v = 0; for (let j = 0; j < 5; j++) v += a.spec[2 + i * 5 + j] / 5; this.pk[i] = Math.max(v, this.pk[i] * (1 - .12 * dt), .08); v = Math.max(0, v / this.pk[i] - .45) / .55 * live; this.e[i] += (v - this.e[i]) * (1 - Math.exp(-dt * (v > this.e[i] ? 9 : 3))); }
    if (beat) {
      this.since = 0; this.n++; const p = Math.max(.4, a.hit), an = this.n * 2.4 + r(); H.vx += Math.cos(an) * 2.8 * p; H.vy += Math.sin(an) * 2.8 * p; H.pv += 1.1 * p + a.slam; this.bv += .7 * p; this.rip.push([0, .5 * p + .5 * a.slam, slam || this.n % 4 === 2 ? 1 : 0]); if (this.rip.length > 5) this.rip.shift();
      if (slam || this.n > 12) { this.n = 0; this.flipT = 0; H.goal += Math.PI; H.sv += 6; this.bv += 5.5; this.form = [this.form[1], (this.form[1] + 1) % 4, 0]; }
      else if (Math.round(H.goal / Math.PI) % 2 && this.flipT > 1.9) { this.flipT = 0; H.goal += Math.PI; }
    }
    this.form[2] = Math.min(1, this.form[2] + dt * .85); for (const q of this.rip) q[0] += dt * 3.6; this.rip = this.rip.filter(q => q[0] < 10);
    this.bv += (-22 * this.boom - 5.5 * this.bv) * dt; this.boom += this.bv * dt; this.fly += dt * (.6 + 2.1 * a.mid + 2.4 * a.kick) * (.12 + .88 * live); this.spin += dt * (.18 + .55 * a.mid + .5 * a.kick) * (.2 + .8 * live); this.turn += dt * (.10 + .55 * a.mid + .5 * a.kick) * (.2 + .8 * live); this.lt += dt * (.14 + .36 * a.mid * live + .12 * a.kick);
    this.pow += ((.55 + 1.0 * a.kick + .7 * a.sub) * live + .10 * a.sil - this.pow) * (1 - Math.exp(-dt * 9));
    H.vx += (-26 * H.tx - 2.6 * H.vx) * dt; H.vy += (-26 * H.ty - 2.6 * H.vy) * dt; H.tx += H.vx * dt; H.ty += H.vy * dt; H.pv += (-60 * H.px - 7 * H.pv) * dt; H.px += H.pv * dt;
    const was = Math.round(H.fl / Math.PI); H.fl += (H.goal - H.fl) * (1 - Math.exp(-dt * 5.5)); H.sv *= Math.exp(-dt * 1.2); const lab = Math.cos(H.fl) < 0; H.sp += dt * (H.sv + (lab ? .1 : .5 + 1.5 * a.mid) * live); if (lab) H.sp += (Math.round(H.sp / 6.2832) * 6.2832 - H.sp) * (1 - Math.exp(-dt * 6)); if (was !== Math.round(H.fl / Math.PI) && !lab) { H.rb = .415; H.lab = (H.lab + 1) % 6; }
    H.la += dt * (5 + 9 * a.sub) * live; if (!lab) H.rb = Math.min(.967, H.rb + dt * (.03 + .13 * (a.mid * .6 + a.sub * .4)) * live);
    const c = Math.cos, s = Math.sin, tx = H.tx + .22 * s(this.lt * .83), ty = H.fl + H.ty + .26 * c(this.lt * .67), n = nz([s(ty) * c(tx), s(tx), c(ty) * c(tx)]), u0 = [c(ty), 0, -s(ty)], v0 = cr(n, u0), ax = u0.map((q, i) => q * c(H.sp) + v0[i] * s(H.sp)), R = .60 * (1 + .28 * H.px + .05 * a.sub);
    const eye = [.42 * s(this.spin * .31), .28 * s(this.spin * .43 + 1), 2.0 - .10 * a.kick], ro = .16 * s(this.spin * .27), W = nz(eye.map(q => -q)), U0 = nz(cr(W, [s(ro), c(ro), 0])), V0 = cr(U0, W), VP = KIT3D.mul(KIT3D.persp(2 * Math.atan(.5), E.W / E.H, .08, 60), KIT3D.look(eye, [0, 0, 0], [s(ro), c(ro), 0]));
    const L = [], C = [], e = this.e, B = [.8 + .4 * a.kick, .4 + .8 * e[4], .4 + .8 * e[8], .6, .4 + .7 * e[1], .4 + .7 * e[6]], K = [[1, .92, .85], [1, .2, .55], [.25, .8, 1], [1, .75, .3], [.6, .3, 1], [.3, 1, .6]];
    for (let i = 0; i < 6; i++) { const w = this.lt * (.5 + .11 * i) * (i % 2 ? -1 : 1) + i * 1.047, q = 1.5 + .9 * s(this.lt * .37 + i * 1.9); L.push(q * 1.6 * c(w), q * 1.2 * s(w), 3.0 + .8 * s(i * 2.2), B[i] * (.3 + .7 * live)); C.push(...K[i], 1); }
    const rip = []; for (let i = 0; i < 5; i++) rip.push(...(this.rip[i] || [0, 0, 0]), 0); const lt = { uL: L, uLC: C, uBoost: 1 + .3 * a.kick };
    KIT3D.begin(E, this.scene, [.0008, .0005, .003]); KIT3D.draw(E, 'sw', this.quads, { tLab: this.lab }, { ...lt, uVP: VP, uEye: eye, uForm: [...this.form, 0], uRip: rip, uFly: this.fly, uSpin: this.spin, uBoom: Math.max(-.25, this.boom), uE: e }); KIT3D.end(E, this.scene, 'raw'); E.pass('mixin', 'acc', { tA: 'acc', tB: 'raw' }, { uK: 1 - Math.pow(.42, dt * 30) }); // long exposure: discs trail light, and nothing strobes
    E.pass('hero', 'scn', { tLab: this.lab, tScn: 'acc' }, { ...lt, uEye: eye, uU: U0, uV: V0, uW: W, uD: [0, 0, 0, R], uN: [...n, H.rb], uX: [...ax, H.lab], uI: [H.la, live * (.4 + .8 * a.sub), 0, 0] });
    E.pass('rays', 'ry', { tScn: 'scn' }, { uE: e, uTurn: this.turn, uPow: this.pow, uR0: R }); E.pass('blur', 'ry', { tA: 'ry' }, { uLen: .72, uFall: .965 }); E.pass('blur', 'ry', { tA: 'ry' }, { uLen: .20, uFall: .985 });
    KIT3D.bloom(E, 'scn', .8, 1.2); E.pass('fin', null, { tScn: 'scn', tBl: 'bl', tRy: 'ry' }, { uCA: .02 + .10 * a.kick, uRy: 1.0 });
  },
};

export default viz;

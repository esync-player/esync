// PIXEL SORT: glitch art where the picture is literally being sorted, live, on the GPU.
// Engine: a vivid source picture is fed in; every frame runs a few passes of odd-even
// transposition sort along one axis, but only inside "spans" whose brightness lies in a
// window, so the bright parts melt into long streaks while the rest holds. The music
// opens and closes that window (bass), flips the sort axis and direction every bar,
// kicks wash fresh unsorted picture back in, so it is always sorting and unsorting.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const SRC = `uniform float uK;
vec3 hsv(float h,float s,float v){vec3 k=clamp(abs(fract(h+vec3(0,2,1)/3.)*6.-3.)-1.,0.,1.);return v*mix(vec3(1),k,s);}
void main(){vec2 p=(gl_FragCoord.xy-.5*uRes)/uRes.y;float t=uTime*.3;
 // a vivid, detailed picture: warped marble bands, hard-edged shapes and bright sparks
 vec2 q=p*2.2;
 for(int i=0;i<5;i++)q+=.35*vec2(sin(q.y*1.9+t*1.1+float(i)*1.3),cos(q.x*1.6-t*.9+float(i)*2.1));
 float band=fract(q.x*.6+q.y*.4);
 vec3 c=hsv(fract(t*.07+floor(band*6.)/6.+p.x*.15),.95,.25+.75*smoothstep(.0,.9,fract(band*6.)));
 // hard geometric shards
 vec2 g=rot(t*.2)*p*3.;float sh=step(.72,fract(g.x+floor(g.y)*.37))*step(.5,fract(g.y*.5));
 c=mix(c,hsv(fract(.5+t*.1+g.y*.05),.8,1.),sh);
 // sparks
 float sp=smoothstep(.985,1.,noise(p*9.+t*2.));c+=sp*hsv(fract(p.y+t),.3,1.);
 c*=.85+uK*.25;
 O=vec4(min(c,vec3(1)),1);}`;
const SORT = `uniform sampler2D tS,tSrc;uniform float uPass,uAxis,uDir,uLo,uHi,uWash,uSeed;
float key(vec3 c){return dot(c,vec3(.299,.587,.114));}
void main(){ivec2 ip=ivec2(gl_FragCoord.xy);
 vec3 me=texelFetch(tS,ip,0).rgb;
 // fresh picture washes back in (bands chosen per kick)
 float band=floor((uAxis>.5?gl_FragCoord.x:gl_FragCoord.y)/24.);
 if(hash(vec2(band,uSeed))<uWash){O=texelFetch(tSrc,ip,0);return;}
 int i=uAxis>.5?ip.y:ip.x;int n=uAxis>.5?int(uRes.y):int(uRes.x);
 int par=int(uPass);
 bool left=((i+par)&1)==0;
 int j=left?i+1:i-1;
 if(j<0||j>=n){O=vec4(me,1);return;}
 ivec2 jp=uAxis>.5?ivec2(ip.x,j):ivec2(j,ip.y);
 vec3 ot=texelFetch(tS,jp,0).rgb;
 float km=key(me),ko=key(ot);
 bool inm=km>uLo&&km<uHi,ino=ko>uLo&&ko<uHi;
 if(!(inm&&ino)){O=vec4(me,1);return;}
 bool asc=uDir>0.;
 // the lower index keeps the smaller key when ascending
 bool takeOther=left?(asc?ko<km:ko>km):(asc?ko>km:ko<km);
 O=vec4(takeOther?ot:me,1);}`;
const SHOW = `uniform sampler2D tS;
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec3 c=texture(tS,uv).rgb;
 O=vec4(c*.9,1);}`;
const viz: OriginalViz = {
  title: 'Pixel Sort',
  setup(E) {
    const s = .5 * Math.min(1, E.tier.scale + .2);
    E.buffer('src', E.W * s, E.H * s); E.buffer('st', E.W * s, E.H * s);
    E.program('src', SRC); E.program('sort', SORT); E.program('show', SHOW); E.program('post', POST_FS);
    E.buffer('scn', E.W * s, E.H * s);
    this.pass = 0; this.seed = 4; this.first = true;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    const bar = Math.floor(a.beats / 4);
    const axis = bar % 2, dir = (Math.floor(bar / 2) % 2) ? 1 : -1;
    // the brightness window: wide open on loud bass, shut in silence
    const lo = .35 - .3 * a.sub - .1 * a.kick, hi = .92 + .1 * a.high;
    const wash = this.first ? 1 : a.hit > .25 ? .25 + .45 * a.hit : .02;
    E.pass('src', 'src', {}, { uK: a.kick });
    const n = Math.round((E.tier.name === 'mobile' ? 16 : 32) * (.6 + .8 * a.mid));
    for (let k = 0; k < n; k++) {
      E.pass('sort', 'st', { tS: 'st', tSrc: 'src' }, { uPass: this.pass++ % 2, uAxis: axis, uDir: dir, uLo: a.sil > .5 ? 2 : lo, uHi: hi, uWash: k ? 0 : wash, uSeed: (Math.floor(a.beats) * .7317) % 91 });
    }
    this.first = false;
    E.pass('show', 'scn', { tS: 'st' });
    E.pass('post', null, { tScn: 'scn' }, { uBloom: .35, uCA: E.tier.post > 1 ? .006 : 0, uThresh: .9 });
  },
};

export default viz;

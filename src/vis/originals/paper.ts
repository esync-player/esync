// CUT PAPER: a thick stack of coloured sheets, and an invisible knife. The state is a map of
// how many sheets have been cut away at every point. A cut removes one sheet inside a shape;
// the piece does not vanish, it peels: the shape is rolled round a moving cylinder (exact
// page-curl mapping, so its cut pattern stays correct on the roll), flips over and flies off.
// Depth comes from ray-marching the stack map toward the lamp, which gives true paper shadows.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const SHAPE = `
// all shapes: q in units of the shape radius; negative inside
float sdShape(vec2 q,float ty,float va,float lv){
 float r=length(q),a=atan(q.y,q.x);
 if(ty<.5){float n=5.+floor(va*5.);                                    // blossom; each level is a turned, smaller one
  float w=cos(a*n+lv*PI);return (r-(.80+.17*w-.06*cos(2.*a*n)))*.72;}
 if(ty<1.5){float n=8.+2.*floor(va*3.);float u=abs(fract(a*n/TAU+.5*lv)-.5)*2.; // pointed star rosette
  return (r-mix(.98,.66,pow(u,.7)))*.62;}
 if(ty<2.5){vec2 p=abs(q);float d=length(vec2(p.x,p.y*.0)+vec2(.62,0.)+vec2(0.,q.y))-1.17; // leaf with serrated edge
  return d+.035*abs(fract(q.y*7.)-.5);}
 if(ty<3.5){return max(r-.95,-(length(q-vec2(.42,.12))-.72));}            // crescent
 if(ty<4.5){vec2 p=vec2(abs(q.x),q.y);                                      // butterfly
  float a1=length((rot(-.55)*(p-vec2(.50,.34)))*vec2(.78,1.25))-.42,a2=length((rot(.5)*(p-vec2(.38,-.38)))*vec2(.95,1.2))-.34;
  return min(min(a1,a2),max(p.x-.05,abs(q.y)-.55))*.8;}
 {                                                                           // lace: the openings of a folded or repeated cut; each level is a smaller opening
  float in_=lv*.0125,h=1e3;
  if(va<.5){                                                                 // folded into wedges, like a snowflake
   float n=va<.25?10.:12.,k=TAU/n,f=abs(mod(a+k*.5,k)-k*.5);
   h=abs(r-.115)-.035;h=max(h,.018-r*abs(sin(f)));
   for(int i=0;i<6;i++){float R=.225+.155*float(i),g=R*k*.5,w=min(g*.62,.082);
    vec2 e=r*vec2(cos(f),sin(f))-vec2(R,0.);
    vec2 m=r*vec2(cos(f-k*.5),sin(f-k*.5))-vec2(R+.078,0.);
    float A=mod(float(i),2.)<.5?(abs(e.x)*.62+abs(e.y)*1.0)-w*.80:length(e*vec2(.72,1.))-w*.78;            // diamonds, drops
    float t1=atan(m.y,m.x);float B=length(m)-w*(.66+.20*cos(5.*t1));                                          // rosettes on the seams
    h=min(h,min(A,B));}
  }else{                                                                     // papel picado: a repeated tile
   vec2 g=q*3.5;float row=floor(g.y);g.x+=.5*mod(row,2.);vec2 e=fract(g)-.5;float t1=atan(e.y,e.x),l=length(e);
   h=(l-(.29+.09*cos(6.*t1+PI*mod(row,2.))))/3.5;
   h=min(h,((.5-abs(e.x))+abs(e.y)-.13)/3.5);}
  return h+in_;}
}`;
const CUT = `uniform sampler2D tStk;uniform vec4 uA[4],uB[4];uniform vec4 uSheet; // A: x y R angle; B: type var level slot. sheet: dir.xy, front, palette base
`+SHAPE+`
void main(){vec4 s=texelFetch(tStk,ivec2(gl_FragCoord.xy),0);vec2 p=gl_FragCoord.xy/uRes.y;
 if(uSheet.x!=0.||uSheet.y!=0.){if(dot(p-vec2(uRes.x/uRes.y,1.)*.5,uSheet.xy)<uSheet.z&&s.b!=uSheet.w){s=vec4(0.,-1.,uSheet.w,1.);}}
 for(int i=0;i<4;i++){if(uA[i].z<=0.)continue;vec2 q=rot(uA[i].w)*(p-uA[i].xy)/uA[i].z;if(dot(q,q)>1.7)continue;
  if((uB[i].x>4.5||abs(s.r-uB[i].z)<.5)&&sdShape(q,uB[i].x,uB[i].y,uB[i].z)<0.){s.r+=1.;s.g=uB[i].w;}}
 O=s;}`;
const PAL = `
vec3 sheet(float i){i=mod(i,11.);
 vec3 c=i<.5?vec3(.86,.016,.05):i<1.5?vec3(1.,.27,.012):i<2.5?vec3(1.,.60,.03):i<3.5?vec3(.93,.86,.68):i<4.5?vec3(.0,.50,.46):i<5.5?vec3(.012,.13,.62):i<6.5?vec3(.20,.03,.42):i<7.5?vec3(.90,.05,.36):i<8.5?vec3(1.,.42,.40):i<9.5?vec3(.03,.42,.12):vec3(.10,.62,.88);
 return c;}
float fibre(vec2 p){return .90+.10*noise(p*vec2(260.,210.))+.09*noise(rot(.5)*p*vec2(40.,340.))+.05*noise(p*9.);}
`;
const SHOW = `uniform sampler2D tStk;uniform vec3 uLamp;uniform float uGap,uZoom;uniform vec4 uSheet;uniform float uRoll;
`+PAL+`
vec4 S(vec2 p){return texelFetch(tStk,ivec2(clamp(p*uRes.y,vec2(0.),uRes-1.)),0);}
void main(){float asp=uRes.x/uRes.y;vec2 p=gl_FragCoord.xy/uRes.y;vec2 c0=vec2(asp,1.)*.5;p=(p-c0)*uZoom+c0;
 vec4 s=S(p);vec2 L=normalize(uLamp.xy);
 float px=1./uScreen.y;
 // shadow: sheets above this point, between it and the lamp
 float sh=0.,j=hash(gl_FragCoord.xy);
 for(int i=0;i<18;i++){float t=(float(i)+j)/18.;t=t*t*.16+.0008;float up=s.r-S(p+L*t).r;
  float need=t/uGap;sh=max(sh,smoothstep(need*.55,need*1.25,up)*(1.-t*3.2));}
 float ao=0.;for(int i=0;i<8;i++){float a=(float(i)+j)*.785;for(int k=1;k<3;k++){float up=s.r-S(p+vec2(cos(a),sin(a))*.011*float(k*k)).r;ao+=clamp(up,0.,2.);}}
 vec3 col=sheet(s.r+s.b);
 col*=fibre(p+s.r*3.7);
 col*=(1.-.72*sh)*(1.-ao*.022);
 // the cut edge: thickness of the sheet catches light on the lamp side, dark on the other
 float eL=S(p+L*px*1.5).r-s.r,eD=S(p-L*px*1.5).r-s.r;
 if(eL>.5)col=mix(col,min(col*1.5+.22,1.4),.75);else if(eD>.5)col*=.80;
 vec2 d=p-c0;col*=(1.04-.34*dot(d,d)+.16*dot(d,L));
 // a new sheet rolling in: shaded tube at its leading edge
 if(uRoll>0.){float x=dot(p-c0,uSheet.xy)-uSheet.z;float R=uRoll;
  if(x>0.&&x<R*2.){float n=(x-R)/R,z=sqrt(max(1.-n*n,0.));vec3 pc=mix(sheet(uSheet.w),vec3(.95,.9,.8),.78);
   float sp=x*30.;col=pc*(.28+.85*max(dot(vec3(uSheet.xy*n,z),normalize(vec3(L,.9))),0.))*fibre(vec2(asin(clamp(n,-1.,1.))*R,dot(p,vec2(-uSheet.y,uSheet.x))));}
  else if(x>=R*2.)col*=1.-.60*exp(-(x-R*2.)*9.);}
 O=vec4(col,1);}`;
const PV = `in vec2 aPos;in vec4 aA;in vec4 aB;in vec4 aC;out vec2 vP;flat out vec4 vA;flat out vec4 vB;flat out vec4 vC;uniform float uZoom;
void main(){vP=aPos;vA=aA;vB=aB;vC=aC;vec2 c0=vec2(uScreen.x/uScreen.y,1.)*.5;gl_Position=vec4(((aPos-c0)/uZoom+c0)/vec2(uScreen.x/uScreen.y,1.)*2.-1.,0,1);}`;
const PIECE = `in vec2 vP;flat in vec4 vA;flat in vec4 vB;flat in vec4 vC; // C: peel angle, fold line, roll radius, palette base
uniform sampler2D tStk;uniform vec3 uLamp;uniform float uShadow;
`+SHAPE+PAL+`
// the piece exists where the stack map says this cut took a sheet
float piece(vec2 w){vec2 q=rot(vA.w)*(w-vA.xy)/vA.z;return dot(q,q)>1.7?1.:sdShape(q,vB.x,vB.y,vB.z)*vA.z;}
void main(){vec2 d=vec2(cos(vC.x),sin(vC.x)),n=vec2(-d.y,d.x);vec2 r=vP-vA.xy;float X=dot(r,d),Y=dot(r,n),f=vC.y,R=vC.z;
 vec2 L=normalize(uLamp.xy);float px=1.4/uRes.y;
 if(uShadow>.5){                                       // soft shadow of the lifted part, offset away from the lamp
  float H=2.*R;vec2 o=vP+L*H*.75;vec2 q=o-vA.xy;float x=dot(q,d),y=dot(q,n);float a=0.;
  float w=.006+H*.28;
  if(x<f+R){float u=f+PI*R+(f-x);a=smoothstep(w,-w,piece(vA.xy+d*u+n*y))*smoothstep(f+R,f-w,x);}
  a*=.55;if(a<.01)discard;O=vec4(0,0,0,a);return;}
 float u=-9.,face=0.;vec3 N=vec3(0,0,1);float al=0.;
 if(X<f){float v=f+PI*R+(f-X);float s=piece(vA.xy+d*v+n*Y);if(s<px){u=v;face=1.;al=smoothstep(px,-px,s);}}
 else if(X<f+R){float th=asin((X-f)/R);float v=f+R*(PI-th);float s=piece(vA.xy+d*v+n*Y);
  if(s<px){u=v;face=1.;N=vec3(d*sin(PI-th),cos(th));al=smoothstep(px,-px,s);}
  else{v=f+R*th;s=piece(vA.xy+d*v+n*Y);if(s<px){u=v;face=0.;N=vec3(d*-sin(th),cos(th));al=smoothstep(px,-px,s);}}}
 if(u<-8.&&X<f){float s=piece(vP);if(s<px){                // the part still lying flat
   u=X;face=0.;al=smoothstep(px,-px,s);}}
 if(al<=0.)discard;
 vec2 w=vA.xy+d*u+n*Y;
 vec4 st=texelFetch(tStk,ivec2(clamp(w*uRes.y,vec2(0.),uRes-1.)),0);
 if(vB.x<4.5&&abs(st.b-vC.w)<.5&&abs(st.r-1.-vB.z)>.5)discard;                    // an earlier hole goes right through the piece
 vec3 c=abs(st.b-vC.w)<.5?sheet(st.r-1.+st.b):sheet(vB.z+vC.w);   // each bit keeps the colour of the sheet it came from
 if(face>.5)c=mix(c,vec3(1.,.93,.82),.55);                                          // paler back of the sheet
 c*=fibre(w);
 vec3 LL=normalize(vec3(L,1.05));float df=max(dot(N,LL),0.);
 c*=.22+.98*df;c+=vec3(1.,.97,.9)*.10*pow(max(dot(N,normalize(LL+vec3(0,0,1))),0.),18.);
 float s=piece(w);if(s>-px*2.2)c=min(c*1.35+.10,1.3);
 O=vec4(c*al,al);}`;
const FINAL = `uniform sampler2D tScn;void main(){vec2 uv=gl_FragCoord.xy/uRes;vec3 c=texture(tScn,uv).rgb*(1.+.10*uKick);
 c=c/(1.+max(max(c.r,max(c.g,c.b))-1.,0.));float l=dot(c,vec3(.3,.59,.11));c=mix(vec3(l),c,1.08);O=vec4(pow(max(c,0.),vec3(1./2.2)),1);}`;
const viz: OriginalViz = {
  title: 'Cut Paper', keeps: ['stk'],
  setup(E) {
    const k = E.tier.name === 'mobile' ? 1 : 2; E.buffer('stk', E.W * k, E.H * k); E.buffer('scn', E.W * k, E.H * k);   // supersampled: paper needs clean edges
    E.program('cut', CUT); E.program('show', SHOW); E.program('final', FINAL);
    E.program('piece', PIECE, PV, [['aPos', 2], ['aA', 4], ['aB', 4], ['aC', 4]]);
    let s = 12; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.asp = E.W / E.H; this.pieces = []; this.queue = []; this.slot = 0; this.base = 0; this.sheet = null; this.cam = 0; this.gap = .012; this.lamp = .9; this.beat = 0;
    this.layout();
  },
  /** Places on the sheet where nested cuts are made: a jittered set that covers any aspect. */
  layout() {
    this.sites = []; const n = 9, rnd = this.rnd, asp = this.asp;
    for (let i = 0; i < n; i++) { let best, bd = -1; for (let k = 0; k < 30; k++) { const x = asp * (.04 + .92 * rnd()), y = .06 + .88 * rnd(), d = Math.min(9, ...this.sites.map(s => Math.hypot(s.x - x, s.y - y) - s.R * .6)); if (d > bd) { bd = d; best = [x, y]; } }
      this.sites.push({ x: best[0], y: best[1], R: .22 + .15 * rnd(), ty: rnd() < .6 ? 0 : 1, va: rnd(), lv: 0, rot: rnd() * 6.28, turn: (rnd() - .5) * .5 }); }
  },
  cut(x, y, R, rot, ty, va, lv, speed = 1) { this.queue.push({ x, y, R, rot, ty, va, lv, speed, base: this.base, slot: this.slot = (this.slot + 1) % 1000 }); },
  /** The next, smaller opening inside a site. */
  deepen(s, sp) { if (s.lv > 7) return; this.cut(s.x, s.y, s.R * (1 - .125 * s.lv), s.rot + s.turn * s.lv, s.ty, s.va, s.lv, sp); s.lv++; },
  frame(E, a, t, dt) {
    const rnd = this.rnd, asp = this.asp, sil = 1 - a.sil;
    if (!this.first) { this.first = 1; for (const s of this.sites) for (let k = 0, m = 2 + Math.floor(rnd() * 4); k < m; k++) this.deepen(s); while (this.queue.length) this.doCuts(E, true); }
    if (a.hit > .3 && !this.sheet) {
      this.beat++; this.cam += .35 * a.hit + 1.4 * a.slam;
      const low = this.sites.reduce((n, s) => n + s.lv, 0) / this.sites.length;
      if (a.slam > .8 || low > 6) {   // a fresh sheet whips across, then the whole of it is cut to lace
        const an = [0, 2.6, .6, 3.6][this.beat % 4]; this.base = (this.base + 3 + Math.floor(rnd() * 5)) % 11;
        this.sheet = { x: Math.cos(an), y: Math.sin(an), f: -.5 * Math.hypot(asp, 1) - .1, base: this.base }; this.lace = { va: [.8, .2, .3, .7][this.laces = ((this.laces ?? -1) + 1) % 4], lv: 0, w: .34 }; this.layout();
      } else { const open = this.sites.slice().sort((p, q) => p.lv - q.lv + (rnd() - .5) * 3); for (let i = 0; i < (a.hit > .6 ? 6 : 3); i++) this.deepen(open[i], .9 + .4 * a.hit); }
    }
    // the tune snips leaves, moons and butterflies; hats snip confetti
    this.mt = (this.mt || 0) + dt * a.mid * sil * 5.5;
    if (this.mt > 1 && !this.sheet) { this.mt -= 1; const ty = [2, 3, 4, 2][Math.floor(rnd() * 4)]; this.cut(rnd() * asp, rnd(), .055 + .055 * rnd(), rnd() * 6.28, ty, rnd(), Math.floor(rnd() * 3), 1.2); }
    if (rnd() < a.high * .8 && !this.sheet) this.cut(rnd() * asp, rnd(), .016 + .022 * rnd(), rnd() * 6.28, 1, 0, Math.floor(rnd() * 3), 1.6);
    if (this.sheet) { this.sheet.f += dt * 7.5; if (this.sheet.f > .5 * Math.hypot(asp, 1) + .15) { this.sheet = null;
      for (const q of this.sites) q.lv = 0; } }
    // the fresh sheet is cut to lace, one smaller opening after another
    if (this.lace) { this.lace.w -= dt; if (this.lace.w < 0) { this.cut(asp / 2, .5, .56 * Math.hypot(asp, 1), .1, 5, this.lace.va, this.lace.lv, .85); this.lace.w = .10; if (++this.lace.lv > 4) this.lace = null; } }
    this.doCuts(E);
    for (const p of this.pieces) { p.t += dt * p.speed; p.f = p.R * 1.25 - 1.15 * p.t * p.R * 1.6 - 3.4 * Math.max(0, p.t - .12) ** 2; }
    this.pieces = this.pieces.filter(p => !(this.sheet && (p.x - asp / 2) * this.sheet.x + (p.y - .5) * this.sheet.y < this.sheet.f) && p.f > -1.6 - p.R);
    this.cam *= Math.exp(-dt * 6); this.gap += (.0095 + .010 * a.sub + .010 * a.kick - this.gap) * .25; this.lamp += dt * (.12 + .5 * a.mid);
    const lamp = [Math.cos(this.lamp * .6 + .9), Math.sin(this.lamp * .6 + .9), 1], zoom = 1 - .02 * Math.min(this.cam, 1.6), S = this.sheet;
    const sh = S ? [S.x, S.y, S.f, S.base] : [0, 0, 0, 0];
    E.pass('show', 'scn', { tStk: 'stk' }, { uLamp: lamp, uGap: this.gap, uZoom: zoom, uSheet: sh, uRoll: S ? .055 : 0 });
    for (const shadow of [1, 0]) for (const p of this.pieces) {
      // tightest box, along the peel direction, round the flat part, the roll and the flipped part
      const e = p.R * 1.32, g = .03 + 2 * p.roll, hi = Math.min(e, p.f + p.roll) + g, lo = Math.min(2 * p.f + Math.PI * p.roll - e, p.f > -e ? -e : 9) - g, w = e + g;
      const c = Math.cos(p.dir), s = Math.sin(p.dir), A = [p.x, p.y, p.R, p.rot], B = [p.ty, p.va, p.lv, p.slot], C = [p.dir, p.f, p.roll, p.base], v = [];
      for (const [X, Y] of [[lo, -w], [hi, -w], [hi, w], [lo, -w], [hi, w], [lo, w]]) v.push(p.x + c * X - s * Y, p.y + s * X + c * Y, ...A, ...B, ...C);
      E.draw('piece', 'scn', new Float32Array(v), { tStk: 'stk' }, { uLamp: lamp, uZoom: zoom, uShadow: shadow });
    }
    E.pass('final', null, { tScn: 'scn' });
  },
  doCuts(E, quiet) {
    const now = this.queue.splice(0, 4), A = [], B = [], S = this.sheet;
    for (let i = 0; i < 4; i++) { const c = now[i]; A.push(...(c ? [c.x, c.y, c.R, c.rot] : [0, 0, 0, 0])); B.push(...(c ? [c.ty, c.va, c.lv, c.slot] : [0, 0, 0, 0])); }
    if (now.length || S) E.pass('cut', 'stk', { tStk: 'stk' }, { uA: A, uB: B, uSheet: S ? [S.x, S.y, S.f, S.base] : [0, 0, 0, 0] });
    if (!quiet) for (const c of now) this.pieces.push({ ...c, t: 0, f: 9, dir: this.rnd() * 6.28, roll: Math.min(.085, .012 + c.R * .17) });
  },
};

export default viz;

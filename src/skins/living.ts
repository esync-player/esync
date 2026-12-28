// Panels that are alive: instead of a still texture, the space around and
// under the panels is drawn by a small shader that knows where every panel
// is, hears the music and feels the pointer. It draws over the visualizer
// and under the text, and stays see-through where there's no panel.
import type { AudioFrame } from "../vis/originals/dsp";
import { contrast, look, mix, Skin } from "./skin";
import type { Surface } from "./surfaces";

export interface Rect { x: number; y: number; w: number; h: number }

/** The most panels in one window: queue, library, player and the title strip. */
const MAX = 4;

const VERT = `#version 300 es
void main(){ gl_Position=vec4(vec2((gl_VertexID<<1)&2,gl_VertexID&2)*2.-1.,0.,1.); }`;

// Everything is in page pixels, from the top left corner.
const COMMON = `#version 300 es
precision highp float;
out vec4 o;
uniform vec2 uR;      // the window
uniform float uPx;    // canvas pixels in a page pixel
uniform vec4 uP[${MAX}];   // panels: middle, half size
uniform int uN;
uniform float uRoom;  // space between panels
uniform float uT;     // seconds
uniform float uF;     // time that runs with the music
uniform vec4 uA;      // bass, mids, highs, kick
uniform vec3 uM;      // pointer, and how much it is here
uniform vec3 uBg, uSolid, uAcc, uInk;
uniform float uO;     // how solid the panels are

float h1(float n){ return fract(sin(n*127.1)*43758.5453); }
float h2(vec2 p){ vec3 q=fract(vec3(p.xyx)*.1031); q+=dot(q,q.yzx+33.33); return fract((q.x+q.y)*q.z); }
float n2(vec2 p){ vec2 i=floor(p),f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(h2(i),h2(i+vec2(1,0)),f.x),mix(h2(i+vec2(0,1)),h2(i+vec2(1,1)),f.x),f.y); }
float fbm(vec2 p){ return n2(p)*.55+n2(p*2.03+7.1)*.3+n2(p*4.1+3.3)*.15; }
float smin(float a,float b,float k){ float h=max(k-abs(a-b),0.)/k; return min(a,b)-h*h*k*.25; }
float box(vec2 p,vec4 b,float r){ vec2 q=abs(p-b.xy)-b.zw+r; return length(max(q,0.))+min(max(q.x,q.y),0.)-r; }
// (The title strip is so thin that it counts as deep inside three times sooner.)
float panels(vec2 p,float r){ float d=1e5; for(int i=0;i<uN;i++){ float e=box(p,uP[i],r); d=min(d,e<0.&&uP[i].w<24.?e*3.:e); } return d; }
vec3 hue(float t){ return .5+.5*cos(6.2832*(t+vec3(0.,.33,.67))); }
// Distance round a panel's edge (clockwise, a full turn = the last value) and away from it.
vec3 around(vec2 p,vec4 b,float r){
  vec2 q=p-b.xy, k=max(b.zw-r,vec2(1.)); float L=r*1.5708, W=2.*k.x, H=2.*k.y, s;
  vec2 c=clamp(q,-k,k), e=q-c; float d=length(e)-r;
  if(e==vec2(0.)){ vec2 g=k-abs(q); d=-r-min(g.x,g.y); if(g.x<g.y) e.x=sign(q.x); else e.y=sign(q.y); }
  if(e.y<0.&&e.x==0.) s=c.x+k.x;
  else if(e.x>0.&&e.y<0.) s=W+r*atan(e.x,-e.y);
  else if(e.x>0.&&e.y==0.) s=W+L+c.y+k.y;
  else if(e.x>0.) s=W+L+H+r*atan(e.y,e.x);
  else if(e.y>0.&&e.x==0.) s=W+2.*L+H+k.x-c.x;
  else if(e.y>0.) s=2.*W+2.*L+H+r*atan(-e.x,e.y);
  else if(e.y==0.) s=2.*W+3.*L+H+k.y-c.y;
  else s=2.*W+3.*L+2.*H+r*atan(-e.y,-e.x);
  return vec3(s,d,2.*W+2.*H+4.*L);
}
void over(inout vec4 c,vec3 rgb,float a){ a=clamp(a,0.,1.); c=vec4(mix(c.rgb,rgb,a),a+c.a*(1.-a)); }
vec4 draw(vec2 p);
void main(){ vec2 p=vec2(gl_FragCoord.x,uR.y*uPx-gl_FragCoord.y)/uPx; vec4 c=draw(p); o=vec4(clamp(c.rgb,0.,1.)*c.a,c.a); }
`;
// (over() keeps plain colours: main multiplies by the alpha once at the end.)

export const LIVING: Partial<Record<Surface, string>> = {
  // Every panel grows long fine hair, combed by the music, that parts around the pointer.
  hair: `
vec4 draw(vec2 p){
  vec4 c=vec4(uSolid,0.);
  float dn=panels(p,16.);
  over(c,uSolid,uO*smoothstep(.7,-.7,dn));
  for(int l=0;l<5;l++){
    float w=1.7+float(l)*.45, fl=float(l);
    for(int i=0;i<uN;i++){
      vec3 a=around(p,uP[i],16.);
      if(a.y>uRoom*2.3||a.y<-9.) continue;
      float other=1e5; for(int j=0;j<uN;j++) if(j!=i) other=min(other,box(p,uP[j],16.));
      float up=max(a.y+9.,0.), k=up/(uRoom*2.);
      float lean=(n2(vec2(a.x*.006+fl*3.,uF*.35+float(i)*9.))-.5)*2.4+sin(a.x*.011-uF*1.3+fl)*.45;
      vec2 m=p-uM.xy; float near=exp(-dot(m,m)/3200.)*uM.z;
      if(near>.01) lean+=near*sign(a.x-around(uM.xy,uP[i],16.).x)*2.2;
      lean+=(uA.w*.8+uA.x*.25)*sin(a.x*.045+fl*2.+uF);
      float s=a.x+lean*up*k*1.5+sin(up*.11+h1(floor(a.x/60.))*6.+uF*2.)*k*3.;
      float n=max(floor(a.z/w),1.), g=mod(s/a.z,1.)*n, id=floor(g), r=h2(vec2(id,fl*7.+float(i)*13.));
      float len=uRoom*(.55+1.35*r*r)*(1.+uA.x*.35+uA.w*.3), t=up/len;
      if(t>=1.) continue;
      float x=abs(fract(g)-.5+(r-.5)*.3)*w, th=.7*(1.-t)+.16;
      float m1=smoothstep(th+.45,th-.25,x)*(1.-t*t);
      // Into the next panel only a little, so nothing hangs over the words.
      m1*=smoothstep(-13.,-1.,other)*smoothstep(-9.,-3.,a.y);
      float sheen=pow(max(0.,1.-abs(t-.42-.25*sin(a.x*.02+uF*.6))*3.2),2.);
      float far=n2(vec2(a.x*.004+float(i)*3.,uF*.1+fl*.3));
      vec3 tip=mix(mix(vec3(.95,.2,.62),vec3(.45,.28,1.),smoothstep(.2,.5,far)),vec3(.35,.85,1.),smoothstep(.5,.85,far));
      vec3 tone=mix(uAcc,tip,smoothstep(.05,.8,t+r*.3));
      over(c,tone*(.26+.4*t+.09*fl)+(tone*.6+.25)*sheen*.75,m1);
    }
  }
  return c;
}`,

  // The panels are the tops of towers: their striped sides fall away to a point that follows the pointer.
  towers: `
vec4 draw(vec2 p){
  vec4 c=vec4(uBg,0.);
  vec2 V=uR*.5+vec2(sin(uT*.23),cos(uT*.31))*uR*.13;
  V=mix(V,uM.xy,uM.z*.55);
  float dn=panels(p,0.);
  if(dn>0.){
    float best=1e5; vec2 nrm=vec2(0.); float who=0.; vec2 at=vec2(0.);
    vec2 v=p-V;
    for(int i=0;i<uN;i++){
      // Where the line of sight, followed down, enters this tower.
      vec2 dv=sign(v)*max(abs(v),1e-3), q0=(uP[i].xy-uP[i].zw-V)/dv, q1=(uP[i].xy+uP[i].zw-V)/dv;
      vec2 lo=min(q0,q1), hi=max(q0,q1);
      float a=max(lo.x,lo.y), b=min(hi.x,hi.y);
      if(a<b&&a>=1.&&a<best){ best=a; nrm=lo.x>lo.y?vec2(-sign(v.x),0.):vec2(0.,-sign(v.y)); who=float(i); at=V+v*a; }
    }
    if(best<1e4){
      float z=(best-1.)*9.;
      float along=(abs(nrm.x)>.5?at.y:at.x);
      float g=z*1.6+uF*1.1, w=fwidth(z*1.6)+1e-4;
      float s=fract(g), st=smoothstep(0.,w,s)-smoothstep(.5,.5+w,s);
      st=mix(st,.5,smoothstep(.35,1.4,w));
      float id=floor(g), r=h2(vec2(id,who*5.+dot(nrm,vec2(2.,3.))));
      // Windows: a few cells on every floor light up on the beat.
      float col=floor(along/34.), lit=step(.86-uA.w*.25,h2(vec2(col+who*31.,id)));
      float face=abs(nrm.x)>.5?(nrm.x>0.?.95:.6):(nrm.y>0.?.78:.42);
      vec3 a=uAcc, b=mix(uBg,uInk,.06);
      vec3 pop=r<.22?hue(.47+.1*r):r<.42?vec3(1.,.82,.25):uAcc;
      vec3 t=mix(b,mix(a,pop,step(r,.42)),st)*face;
      t=mix(t,vec3(1.,.95,.78),(1.-st)*lit*smoothstep(4.,9.,mod(along,34.))*smoothstep(31.,26.,mod(along,34.))*.9*smoothstep(1.2,.3,w));
      float fog=exp(-z*.2*(1.-uA.x*.3));
      over(c,mix(uBg*.4,t,fog),smoothstep(0.,.45,fog)*.97);
    }
    // The edge of the roof catches the light.
    over(c,uInk,smoothstep(1.6,.4,dn)*.9);
  } else {
    over(c,uSolid,uO);
    float e=-dn;
    over(c,uAcc,smoothstep(5.2,4.4,e)*smoothstep(2.4,3.2,e));
    vec2 g=abs(fract((p-V)/46.)-.5)*46.;
    over(c,uInk,smoothstep(.8,.1,23.-max(g.x,g.y))*.035);
  }
  return c;
}`,

  // Every panel sends out rings; where they meet they make op art.
  waves: `
vec4 draw(vec2 p){
  vec4 c=vec4(uSolid,0.);
  float dn=panels(p,10.);
  vec2 m=p-uM.xy; float ml=length(m);
  float f=0., push=(fbm(p*.012+uF*.12)-.5)*(20.+uA.x*26.);
  for(int i=0;i<uN;i++){ float d=box(p,uP[i],10.); f+=sin((d+push)*.62-uF*2.6+float(i)*2.1)*exp(-max(d,0.)/(uRoom*2.2)); }
  f+=uM.z*sin(ml*.5-uT*5.)*exp(-ml/60.)*1.4;
  // Lines go thin toward the words, and stop.
  float in_=clamp(-dn/13.,0.,1.);
  float thick=mix(.0+uA.w*.5,-1.55,pow(in_,.8));
  float w=fwidth(f)+.02;
  float ink=smoothstep(thick+w,thick-w,-f-.05);
  ink*=1.-smoothstep(.9,1.,in_);
  over(c,uSolid,uO*smoothstep(1.,-1.,dn));
  if(dn>0.) over(c,uSolid,.62);
  over(c,uInk,ink);
  // One ring in the accent travels out on each beat.
  float ring=abs(dn-(1.-uA.w)*uRoom*1.1);
  over(c,uAcc,smoothstep(3.2,1.8,ring)*step(-1.,dn)*uA.w*ink);
  over(c,uAcc,smoothstep(1.2,.2,abs(dn+14.5)));
  return c;
}`,

  // Quicksilver: the panels' rims are one body of liquid metal that sags, drips and joins up.
  mercury: `
float body(vec2 p){
  vec2 w=vec2(n2(p*.016+uF*.22),n2(p*.016+40.-uF*.19))-.5;
  vec2 q=p+w*(11.+uA.x*13.);
  float d=1e5;
  for(int i=0;i<uN;i++){
    d=smin(d,box(q,uP[i],15.)-2.,uRoom*.9);
    // Drips along the bottom edge.
    float bottom=uP[i].y+uP[i].w, x=q.x+float(i)*37., cell=floor(x/58.), r=h1(cell+float(i)*17.);
    if(abs(q.x-uP[i].x)<uP[i].z-20.&&abs(p.y-bottom)<uRoom*2.){
      float ph=fract(uF*(.05+.07*r)+r*7.), cx=(cell+.3+.4*r)*58.-float(i)*37.;
      float len=uRoom*(.15+.85*ph)*step(.35,r)*(1.+uA.w*.2), rad=3.+4.*r*(1.-ph*.4);
      vec2 a=q-vec2(cx,bottom); a.y-=clamp(a.y,0.,len);
      d=smin(d,length(a)-rad*(.5+.5*smoothstep(0.,len+.1,q.y-bottom)),13.);
    }
  }
  float blob=length(p-uM.xy)-11.*uM.z-4.;
  if(uM.z>.02) d=mix(d,smin(d,blob,34.),uM.z*step(-14.,panels(p,0.)));
  return d;
}
vec3 room(vec3 n){
  // A studio that isn't there: a dark floor, a bright horizon, a coloured sky.
  float y=n.y+.25*sin(n.x*3.+uT*.3)+(n2(n.xy*2.5+uT*.1)-.5)*.35;
  vec3 c=mix(vec3(.03,.035,.05),vec3(.33,.36,.42),smoothstep(-.9,-.05,y));
  c=mix(c,vec3(1.),smoothstep(-.2,.04,y)*smoothstep(.36,.04,y));
  c=mix(c,vec3(.09,.1,.14),smoothstep(.2,.42,y));
  c=mix(c,vec3(.75,.8,.9),smoothstep(.62,.95,y));
  c+=(hue(n.x*.55+n.y*.3+uT*.03)-.5)*.24;
  return c+uAcc*pow(max(0.,dot(n,normalize(vec3(-.7,-.55,.35)))),9.)*.55;
}
vec4 draw(vec2 p){
  vec4 c=vec4(uSolid,0.);
  float d=body(p);
  if(d>7.) return vec4(0.,0.,0.,0.);
  over(c,vec3(0.),smoothstep(7.,0.,d)*.4);
  float e=1.6, W=17.;
  vec2 g=vec2(body(p+vec2(e,0.))-body(p-vec2(e,0.)),body(p+vec2(0.,e))-body(p-vec2(0.,e)))/(2.*e);
  float gn=panels(p,14.), k=clamp(-d/W,0.,1.);
  // A round bead at the rim; flat glass under the words.
  float slope=cos(k*3.1416);
  vec3 n=normalize(vec3(g*slope*1.15,.32+abs(k-.5)*.5));
  float in_=smoothstep(-9.,-14.,gn)*smoothstep(.86,1.,k);
  over(c,room(vec3(n.x,-n.y,n.z)),smoothstep(.8,-.6,d));
  vec3 glass=uSolid+.035*vec3(smoothstep(.5,.62,fract((p.x+p.y*.5)*.0011+.1))) ;
  c=mix(c,vec4(glass,uO),in_);
  return c;
}`,

  // The panels are pressed out of coloured powder, and the music blows it off their edges.
  powder: `
vec4 draw(vec2 p){
  vec4 c=vec4(uSolid,0.);
  float dn=panels(p,12.);
  float gust=fbm(vec2(p.x*.008-uF*.2,p.y*.008+uF*.12));
  // Under the words it's packed solid.
  over(c,uSolid,uO*smoothstep(-5.-9.*gust,-10.-9.*gust,dn));
  float reach=uRoom*(.25+1.9*smoothstep(.34,.7,gust)+uA.w*.45+uA.x*.25);
  // Each colour was poured in its own place.
  float pour=fbm(p*.0045+vec2(3.,uF*.03));
  vec3 a1=mix(uAcc,vec3(1.,.3,.08),smoothstep(.41,.53,pour)); a1=mix(a1,vec3(.4,.12,.75),smoothstep(.55,.67,pour)); a1=mix(a1,vec3(0.,.62,.66),smoothstep(.38,.28,pour));
  for(int i=0;i<uN;i++){
    float thin=uP[i].w<24.?5.:20.;
    vec3 a=around(p,uP[i],12.);
    if(a.y>reach+4.||a.y<-thin) continue;
    float other=1e5; for(int j=0;j<uN;j++) if(j!=i) other=min(other,box(p,uP[j],12.));
    float k=smoothstep(-thin,-thin*.35,a.y)*(1.-smoothstep(-2.,reach,a.y)), hold=smoothstep(-14.,-1.,other);
    // A dense cloud first, then the grains it breaks into.
    float cloud=fbm(p*.05+vec2(-uF*.9,uF*.5));
    over(c,a1*(.8+.35*cloud),smoothstep(.45,1.,k*(.55+.8*cloud))*hold*.95);
    for(int l=0;l<4;l++){
      float fl=float(l), z=1.7+fl*.75;
      vec2 q=vec2(a.x+(a.y+thin)*(gust-.45)*3.*(1.+fl*.2),a.y-uF*(7.+fl*6.));
      vec2 id=floor(q/z), f=fract(q/z)-.5; float r=h2(id+fl*37.+float(i)*91.), r2=h2(id*1.7+11.+fl);
      float on=step(r,k*k*(.95-.13*fl)+k*.06), size=.3+.28*r2;
      vec3 tone=a1*(.55+.75*r2); if(r2>.86) tone=mix(uBg,vec3(1.),.35);
      over(c,tone,on*smoothstep(size+.25,size-.15,length(f))*hold);
    }
  }
  return c;
}`,
};

const hex = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);

export interface Moment {
  t: number;
  flow: number;
  audio: Pick<AudioFrame, "sub" | "mid" | "high" | "kick">;
  pointer: { x: number; y: number; on: number };
}

/** Draws one window's living panels into a canvas. */
export class Living {
  private gl: WebGL2RenderingContext;
  private prog: WebGLProgram | null = null;
  private made = "";
  private at: Record<string, WebGLUniformLocation | null> = {};

  constructor(private canvas: HTMLCanvasElement | OffscreenCanvas) {
    const gl = canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, powerPreference: "low-power" }) as WebGL2RenderingContext | null;
    if (!gl) throw new Error("WebGL2 isn't available");
    this.gl = gl;
  }

  /** After the graphics driver restarted: everything has to be made again. */
  forget() {
    this.prog = null;
    this.made = "";
  }

  private use(tex: Surface): boolean {
    const gl = this.gl;
    if (this.made === tex) return !!this.prog;
    if (this.prog) gl.deleteProgram(this.prog);
    this.prog = null;
    this.made = tex;
    const src = LIVING[tex];
    if (!src || gl.isContextLost()) return false;
    const p = gl.createProgram()!;
    for (const [type, text] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, COMMON + src]] as const) {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, text);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) console.error(`skin ${tex}: ${gl.getShaderInfoLog(s)}`);
      gl.attachShader(p, s);
      gl.deleteShader(s);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      gl.deleteProgram(p);
      return false;
    }
    this.prog = p;
    for (const n of ["uR", "uPx", "uP", "uN", "uRoom", "uT", "uF", "uA", "uM", "uBg", "uSolid", "uAcc", "uInk", "uO"]) this.at[n] = gl.getUniformLocation(p, n);
    return true;
  }

  /** False when this skin can't be drawn here. `w` and `h` are page pixels. */
  draw(s: Skin, w: number, h: number, px: number, room: number, rects: Rect[], m: Moment): boolean {
    const gl = this.gl;
    if (!this.use(s.tex)) return false;
    const cw = Math.max(1, Math.round(w * px)), ch = Math.max(1, Math.round(h * px));
    if (this.canvas.width !== cw) this.canvas.width = cw;
    if (this.canvas.height !== ch) this.canvas.height = ch;
    const l = look(s), u = this.at;
    const boxes = new Float32Array(MAX * 4);
    rects.slice(0, MAX).forEach((r, i) => boxes.set([r.x + r.w / 2, r.y + r.h / 2, r.w / 2, r.h / 2], i * 4));
    gl.viewport(0, 0, cw, ch);
    gl.useProgram(this.prog);
    gl.uniform2f(u.uR, w, ch / px);
    gl.uniform1f(u.uPx, px);
    gl.uniform4fv(u.uP, boxes);
    gl.uniform1i(u.uN, Math.min(MAX, rects.length));
    gl.uniform1f(u.uRoom, room);
    gl.uniform1f(u.uT, m.t);
    gl.uniform1f(u.uF, m.flow);
    gl.uniform4f(u.uA, m.audio.sub, m.audio.mid, m.audio.high, m.audio.kick);
    gl.uniform3f(u.uM, m.pointer.x, m.pointer.y, m.pointer.on);
    gl.uniform3fv(u.uBg, hex(s.bg));
    gl.uniform3fv(u.uSolid, hex(l.solid));
    gl.uniform3fv(u.uAcc, hex(contrast(s.acc, l.solid) < 1.3 ? mix(s.acc, l.text, 0.3) : s.acc));
    gl.uniform3fv(u.uInk, hex(l.text));
    gl.uniform1f(u.uO, s.a / 100);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    return true;
  }
}

// ------------------------------------------------- pictures for the list

let studio: { canvas: HTMLCanvasElement; living: Living } | null | undefined;
const pictures = new Map<string, string>();

/** A still of a living skin on a small window (for the Skins list), or null when it can't be drawn. */
export function pictureOf(s: Skin): string | null {
  const w = 416, h = 260, gap = 20, pad = 13, queue = 104, player = 46;
  const left = s.queue === "left", top = s.player === "top";
  const y = 28 + gap + (top ? player + gap : 0), rest = h - 28 - gap * 2 - player - pad, wide = w - pad * 2 - gap - queue;
  const rects: Rect[] = [
    { x: 0, y: 0, w, h: 28 },
    { x: left ? pad + queue + gap : pad, y, w: wide, h: rest },
    { x: left ? pad : pad + wide + gap, y, w: queue, h: rest },
    { x: pad, y: top ? 28 + gap : h - pad - player, w: w - pad * 2, h: player },
  ];
  const key = [s.tex, s.bg, s.acc, s.a, left, top].join();
  const had = pictures.get(key);
  if (had) return had;
  if (studio === undefined) {
    try {
      const canvas = document.createElement("canvas");
      studio = { canvas, living: new Living(canvas) };
    } catch {
      studio = null;
    }
  }
  if (!studio) return null;
  const still: Moment = { t: 4, flow: 7, audio: { sub: 0.35, mid: 0.3, high: 0.3, kick: 0.25 }, pointer: { x: 0, y: 0, on: 0 } };
  if (!studio.living.draw(s, w, h, 1, gap, rects, still)) return null;
  const url = studio.canvas.toDataURL();
  if (pictures.size > 40) pictures.clear();
  pictures.set(key, url);
  return url;
}

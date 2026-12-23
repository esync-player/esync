// CALLIGRAPHY SCROLL: a brush writing on a moving roll of washi paper.
// Engine: the paper is a feedback texture that is translated every frame (the scroll),
// with a fresh blank strip entering on the leading edge. A brush tip with momentum is
// stamped as a capsule between its last and current position; bristle noise across the
// stroke gives dry-brush streaks when the brush runs fast and light. Ink feathers into
// the paper fibres while wet. Kicks drop blots with splatter, highs tap dotted strokes,
// big hits press a crimson seal. The scroll's direction turns with the bars.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { POST_FS } from "./post";
const PAPER = `uniform sampler2D tP;uniform vec2 uShift;uniform vec4 uSeg[6];uniform vec4 uWD[6];
uniform vec4 uBlot[4];uniform vec4 uDot[8];uniform vec4 uSeal;
float segd(vec2 p,vec2 a,vec2 b,out float h){vec2 pa=p-a,ba=b-a;h=clamp(dot(pa,ba)/max(dot(ba,ba),1e-8),0.,1.);return length(pa-ba*h);}
void main(){vec2 px=1./uRes,uv=gl_FragCoord.xy*px;float asp=uRes.x/uRes.y;vec2 p=uv*vec2(asp,1);
 // scroll: what was at uv-shift is now at uv; new paper enters blank
 vec2 su=uv-uShift;
 vec4 s=(su.x<0.||su.y<0.||su.x>1.||su.y>1.)?vec4(0):texture(tP,su);
 float ink=s.x,wet=s.y,red=s.z;
 // fibre bleed: wet ink creeps along fibres
 float fib=noise(p*vec2(140.,26.))*noise(p*vec2(30.,160.));
 float nb=max(max(texture(tP,su+vec2(px.x,0)).x,texture(tP,su-vec2(px.x,0)).x),max(texture(tP,su+vec2(0,px.y)).x,texture(tP,su-vec2(0,px.y)).x));
 ink=max(ink,nb*wet*smoothstep(.45,.8,fib)*.7);
 wet*=.93;
 // brush strokes (two brushes)
 for(int k=0;k<6;k++){
 float h;vec2 A=uSeg[k].xy*vec2(asp,1),B=uSeg[k].zw*vec2(asp,1);
 float d=segd(p,A,B,h),w=mix(uWD[k].x,uWD[k].y,h);
 if(w>.0005){
  vec2 dir=normalize(B-A+1e-6),nr=vec2(-dir.y,dir.x);
  float across=dot(p-A,nr)/w;
  float bristle=noise(vec2(across*9.+uWD[k].w,dot(p,dir)*3.));
  float body=smoothstep(1.,.82,d/w);
  float dry=smoothstep(uWD[k].z-.15,uWD[k].z+.15,bristle);
  float a=body*mix(1.,dry,smoothstep(.25,1.,abs(across))*.7+uWD[k].z*.3);
  ink=max(ink,a);wet=max(wet,a);}}
 // blots with splatter
 for(int i=0;i<4;i++){float r=uBlot[i].z;if(r<=0.)continue;vec2 c=uBlot[i].xy*vec2(asp,1),q=p-c;
  float an=atan(q.y,q.x),rr=r*(1.+.25*noise(vec2(an*3.,uBlot[i].w))+.15*noise(vec2(an*11.,uBlot[i].w+5.)));
  float b=smoothstep(rr,rr*.9,length(q));
  // satellite droplets thrown out along a few rays
  float ray=pow(max(cos((an+uBlot[i].w)*7.),0.),40.);
  float L=length(q)/r;
  float sat=step(.55,noise(vec2(L*6.,an*20.+uBlot[i].w)))*ray*step(1.3,L)*step(L,3.2);
  b=max(b,sat*step(fract(L*2.3+an),.5));
  ink=max(ink,b);wet=max(wet,b);}
 // dotted taps
 for(int i=0;i<8;i++){float r=uDot[i].z;if(r<=0.)continue;vec2 q=p-uDot[i].xy*vec2(asp,1);
  float rr=r*(1.+.2*noise(vec2(atan(q.y,q.x)*2.,float(i))));float b=smoothstep(rr,rr*.85,length(q));ink=max(ink,b);wet=max(wet,b);}
 // crimson seal (hanko): a square with a carved pattern
 if(uSeal.z>0.){vec2 q=(p-uSeal.xy*vec2(asp,1))/uSeal.z;
  if(max(abs(q.x),abs(q.y))<1.){vec2 g=floor((q+1.)*3.5);float carve=step(.55,hash(g+uSeal.w))*step(max(abs(q.x),abs(q.y)),.82);
   float edge=noise(q*18.+uSeal.w);red=max(red,(1.-carve*.85)*smoothstep(.2,.45,edge+.15));}}
 vec2 eg=min(uv,1.-uv);float fade=smoothstep(0.,.06,min(eg.x,eg.y));
 O=vec4(clamp(ink,0.,1.)*fade,clamp(wet,0.,1.),red*fade,1);}`;
const SHOW = `uniform sampler2D tP;uniform vec2 uOff,uJolt;uniform float uM;
void main(){vec2 uv=gl_FragCoord.xy/uRes;float asp=uRes.x/uRes.y;vec2 p=uv*vec2(asp,1)+uOff;
 uv+=uJolt;p+=uJolt*vec2(asp,1);
 vec4 s=texture(tP,.5+(uv-.5)/uM);
 // washi: warm, fibrous, uneven; the texture travels with the scroll (uOff)
 float f1=noise(p*vec2(90.,14.)),f2=noise(p*vec2(12.,110.)+3.),blot=noise(p*3.);
 vec3 paper=vec3(.93,.89,.80)*(.9+.08*blot)+(f1*f2-.25)*.07;
 vec3 inkc=mix(vec3(.14,.13,.12),vec3(.02,.02,.025),s.y);         // wet ink is darker and glossy
 vec3 c=mix(paper,inkc,s.x*(.92+.08*f1));
 c=mix(c,vec3(.78,.05,.09)*(.9+.1*f2),s.z*.95);
 vec2 d=uv-.5;c*=1.-.35*dot(d,d);
 O=vec4(pow(c,vec3(.95)),1);}`;
const viz: OriginalViz = {
  title: 'Calligraphy Scroll', light: true,
  setup(E) {
    this.M = 2; E.buffer('pap', E.W * this.M * Math.min(1, E.tier.scale + .1), E.H * this.M * Math.min(1, E.tier.scale + .1));
    E.program('pap', PAPER); E.program('show', SHOW);
    this.seed = 5; this.vel = [-.08, 0]; this.lurch = [0, 0]; this.off = [0, 0]; this.lastBeat = -1;
    this.br = [0, 1].map(i => ({ b: [.35 + .3 * i, .5], prev: [.35 + .3 * i, .5], pres: 0, pw: 0, S: null, speed: 0 }));
    this.spray = [];
  },
  // start a stroke on brush i: a quadratic Bezier from where it is to a new point
  stroke(i, len, dur, bend, kind, a, rnd) {
    const asp = this.asp, br = this.br[i], p0 = [br.b[0], br.b[1]], an = rnd() * 6.283;
    let p2 = [p0[0] + Math.cos(an) * len / asp, p0[1] + Math.sin(an) * len];
    if (p2[0] < .08 || p2[0] > .92) p2[0] = p0[0] - Math.cos(an) * len / asp;
    if (p2[1] < .1 || p2[1] > .9) p2[1] = p0[1] - Math.sin(an) * len;
    // write where fresh paper comes in (upstream of the scroll)
    const ax = .5 - this.di[0] * .26, ay = .5 - this.di[1] * .24;
    p2 = [p2[0] * .6 + ax * .4, p2[1] * .6 + ay * .4];
    p2 = [Math.min(.92, Math.max(.08, p2[0])), Math.min(.9, Math.max(.1, p2[1]))];
    const mx = (p0[0] + p2[0]) / 2, my = (p0[1] + p2[1]) / 2;
    br.S = { p0, p1: [mx - (p2[1] - p0[1]) * bend / asp, my + (p2[0] - p0[0]) * bend * asp], p2, s: 0, dur, kind };
    return br.S;
  },
  frame(E, a, t, dt) {
    const rnd = () => (this.seed = (this.seed * 16807) % 2147483647) / 2147483647;
    const asp = this.asp = E.W / E.H, live = 1 - a.sil;
    // scroll: turns every bar, rides the bass, and lurches on every kick
    // the scroll always unrolls leftward but swings up and down bar by bar, so ink that has
    // left the screen never comes back
    const dirs = [[-1, 0], [-.7, .7], [-1, 0], [-.7, -.7], [-.85, .5], [-.85, -.5]];
    const di = this.di = dirs[Math.floor(a.beats / 4) % 6], sp = (.16 + .22 * a.sub) * live;
    if (a.hit > .3) { this.lurch[0] += di[0] * a.hit * .5; this.lurch[1] += di[1] * a.hit * .5; }
    for (let k = 0; k < 2; k++) { this.vel[k] += (di[k] * sp - this.vel[k]) * Math.min(1, dt * 4); this.lurch[k] *= Math.exp(-dt * 7); }
    const bw = E.bufs.pap.w / this.M, bh = E.bufs.pap.h / this.M; this.acc = this.acc || [0, 0];
    this.acc[0] += (this.vel[0] + this.lurch[0]) * dt; this.acc[1] += (this.vel[1] + this.lurch[1]) * dt;
    const shift = [Math.round(this.acc[0] * bw) / bw, Math.round(this.acc[1] * bh) / bh];
    this.acc[0] -= shift[0]; this.acc[1] -= shift[1]; this.off[0] -= shift[0] * asp; this.off[1] -= shift[1];
    const B = [], Dt = [];
    this.shake = (this.shake || 0) * Math.exp(-dt * 9);
    // every beat: a sweeping stroke on alternating brushes
    if (Math.floor(a.beats) !== this.lastBeat) {
      this.lastBeat = Math.floor(a.beats);
      if (live > .3) this.stroke(this.lastBeat % 2, .2 + .3 * a.mid + .15 * a.sub, .22 + .2 * rnd(), (rnd() - .5) * 1.6, 'sweep', a, rnd);
    }
    // THE REALLY BIG HITS: both brushes rip a huge, fast swoosh across the scroll and land in
    // a heavy blot that bursts into splatter; the paper jolts
    if (a.slam > .45 && live > .3) {
      this.shake = .25 * a.slam;
      for (let i = 0; i < (a.slam > .75 ? 2 : 1); i++) {
        const br = this.br[i], left = rnd() < .5;
        br.b = [left ? .1 + .1 * rnd() : .8 + .1 * rnd(), .2 + .6 * rnd()]; br.prev = [br.b[0], br.b[1]]; br.pw = 0;
        const S = this.stroke(i, .7 + .25 * a.slam, .13 + .06 * rnd(), (rnd() - .5) * 1.1, 'mega', a, rnd);
        S.p2 = [left ? .62 + .25 * rnd() : .13 + .25 * rnd(), .2 + .6 * rnd()];
        S.p1 = [(S.p0[0] + S.p2[0]) / 2 + (rnd() - .5) * .2, (S.p0[1] + S.p2[1]) / 2 + (rnd() < .5 ? -1 : 1) * (.15 + .2 * rnd())];
        S.land = .07 + .07 * a.slam;
      }
    } else
    // every kick: the other brush SLASHES, fast and heavy, flicking spray off the end;
    // big kicks also slam a blot where it lands
    if (a.hit > .3 && live > .3) {
      const i = (this.lastBeat + 1) % 2;
      this.stroke(i, .3 + .35 * a.hit, .09 + .08 * rnd(), (rnd() - .5) * .5, 'slash', a, rnd);
      if (a.hit > .6 && rnd() < .7) B.push(this.br[i].b[0], this.br[i].b[1], .02 + .05 * a.hit, rnd() * 100);
    }
    const seg = [], wd = [];
    if (B.length > 16) B.length = 16;
    for (const br of this.br) {
      const S = br.S; br.speed = 0; br.sub = null;
      if (S && S.s < 1) {
        S.s = Math.min(1, S.s + dt / S.dur); const u = S.kind === 'slash' ? S.s : S.kind === 'mega' ? Math.pow(S.s, .8) : 1 - Math.pow(1 - S.s, 2), v = 1 - u;
        const ease = x => S.kind === 'slash' ? x : S.kind === 'mega' ? Math.pow(x, .8) : 1 - Math.pow(1 - x, 2);
        const at = x => { const uu = ease(x), vv = 1 - uu; return [vv * vv * S.p0[0] + 2 * vv * uu * S.p1[0] + uu * uu * S.p2[0], vv * vv * S.p0[1] + 2 * vv * uu * S.p1[1] + uu * uu * S.p2[1]]; };
        br.sub = [at(S.s - (dt / S.dur) * 2 / 3), at(S.s - (dt / S.dur) / 3)];
        const nb = [v * v * S.p0[0] + 2 * v * u * S.p1[0] + u * u * S.p2[0], v * v * S.p0[1] + 2 * v * u * S.p1[1] + u * u * S.p2[1]];
        br.speed = Math.hypot((nb[0] - br.b[0]) * asp, nb[1] - br.b[1]) / dt;
        if (S.s >= 1 && S.land) {
          B.push(nb[0], nb[1], S.land, rnd() * 100);
          for (let j = 0; j < 16; j++) { const an = rnd() * 6.283, f = S.land * (1.3 + 2.2 * rnd()); this.spray.unshift([nb[0] + Math.cos(an) * f / asp, nb[1] + Math.sin(an) * f, .004 + .012 * rnd()]); }
        }
        if (S.s >= 1 && (S.kind === 'slash' || S.kind === 'mega')) {   // flick: a spray of shrinking drops past the end
          const dx = (nb[0] - br.b[0]) * asp, dy = nb[1] - br.b[1], l = Math.hypot(dx, dy) || 1;
          for (let j = 0; j < 7; j++) { const f = .03 + j * .028 * (1 + rnd()); this.spray.push([nb[0] + dx / l * f / asp + (rnd() - .5) * .02, nb[1] + dy / l * f + (rnd() - .5) * .02, .011 * (1 - j / 8) * (.6 + .8 * rnd())]); }
        }
        br.b = nb;
      }
      const prof = S && S.s < 1 && S.kind === 'mega' ? 1.2 + 1.3 * S.s : S && S.s < 1 ? (S.kind === 'slash' ? Math.pow(Math.sin(Math.PI * Math.min(1, .15 + S.s * .85)), .4) : Math.pow(Math.sin(Math.PI * Math.min(1, S.s * 1.1)), .6)) : 0;
      const want = live * prof * (S && S.kind === 'mega' ? 1 : Math.min(1.4, (S && S.kind === 'slash' ? .8 : .45) + .9 * a.kick + .45 * a.sub + .3 * a.mid));
      br.pres += (want - br.pres) * Math.min(1, dt * (S && S.kind === 'mega' ? 60 : 24));
      const w0 = br.pw, w1 = br.pres > .04 ? .004 + .05 * br.pres : 0;
      const dry = S && S.kind === 'mega' ? .3 + .25 * S.s : Math.min(.75, .15 + br.speed * .12), sd = rnd() * 50;
      const pts = [[br.prev[0] - shift[0], br.prev[1] - shift[1]], ...(br.sub || [br.b, br.b]).map(q => [q[0], q[1]]), br.b];
      if (!br.sub) { pts[1] = pts[0]; pts[2] = pts[0]; }
      for (let j = 0; j < 3; j++) { const wa = w0 + (w1 - w0) * j / 3, wb = w0 + (w1 - w0) * (j + 1) / 3;
        seg.push(pts[j][0], pts[j][1], pts[j + 1][0], pts[j + 1][1]); wd.push(w0 > 0 || j ? wa : 0, wb, dry, sd); }
      br.prev = [br.b[0], br.b[1]]; br.pw = w1;
    }
    if (B.length > 16) B.length = 16; while (B.length < 16) B.push(0, 0, 0, 0);
    // highs: dotted taps beside a brush, and a fine mist of specks on loud hats
    if (a.high > .4 && rnd() < .5) { const br = this.br[Math.floor(rnd() * 2)], an = rnd() * 6.283, n = 3 + Math.floor(rnd() * 4);
      for (let j = 0; j < n; j++) this.spray.push([br.b[0] + Math.cos(an) * .045 * j / asp + .03, br.b[1] + Math.sin(an) * .045 * j - .03, .005 + .006 * rnd()]); }
    if (a.high > .7 && rnd() < .4) for (let j = 0; j < 6; j++) { const br = this.br[j % 2]; this.spray.push([br.b[0] + (rnd() - .5) * .25, br.b[1] + (rnd() - .5) * .25, .002 + .004 * rnd()]); }
    for (let j = 0; j < 8; j++) { const d = this.spray.shift(); Dt.push(...(d ? [d[0], d[1], d[2], 0] : [0, 0, 0, 0])); }
    if (this.spray.length > 40) this.spray.length = 40;
    const seal = a.hit > .9 && rnd() < .35 ? [.1 + .8 * rnd(), .1 + .8 * rnd(), .035, rnd() * 50] : [0, 0, 0, 0];
    const M = this.M, P = v => .5 + (v - .5) / M;
    for (let i = 0; i < seg.length; i++) seg[i] = P(seg[i]);
    for (let i = 0; i < wd.length; i += 4) { wd[i] /= M; wd[i + 1] /= M; }
    for (const arr of [B, Dt]) for (let i = 0; i < arr.length; i += 4) if (arr[i + 2] > 0) { arr[i] = P(arr[i]); arr[i + 1] = P(arr[i + 1]); arr[i + 2] /= M; }
    if (seal[2] > 0) { seal[0] = P(seal[0]); seal[1] = P(seal[1]); seal[2] /= M; }
    E.pass('pap', 'pap', { tP: 'pap' }, { uShift: [shift[0] / M, shift[1] / M], uSeg: seg, uWD: wd, uBlot: B, uDot: Dt, uSeal: seal });
    E.pass('show', null, { tP: 'pap' }, { uOff: this.off, uM: this.M, uJolt: [(rnd() - .5) * this.shake * .06, (rnd() - .5) * this.shake * .06] });
  },
};

export default viz;

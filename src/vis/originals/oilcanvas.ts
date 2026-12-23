// The painting engine behind the oil series (see oil.js for the shaders): a persistent wet
// canvas of pigment + relief, a list of strokes being laid down, and an optional live layer
// for actors whose strokes are fixed to a moving body and drawn fresh over the canvas.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import { OILKIT } from "./oil";
const K = OILKIT;
const COPY = 'uniform sampler2D tA;void main(){O=texelFetch(tA,ivec2(gl_FragCoord.xy),0);}';
export class OilCanvas {
  constructor(E, seed = 77) {
    const k = E.tier.scale; this.E = E; this.asp = E.W / E.H;
    for (const b of ['paint', 'rel', 'paint2', 'rel2']) E.buffer(b, E.W * k, E.H * k);
    E.buffer('vel', E.W / 6, E.H / 6);
    E.program('brush', K.BRUSH, K.VS, K.ATTR); E.program('relief', K.RELIEF, K.VS, K.ATTR); E.program('velp', K.VEL, K.VS, K.ATTR);
    E.program('decay', K.DECAY); E.program('drag', K.DRAG); E.program('light', K.LIGHT); E.program('copy', COPY);
    let s = seed; this.rnd = () => (s = (s * 16807) % 2147483647) / 2147483647;
    this.live = []; this.actor = []; this.zoom = 0; this.lamp = 0;
  }
  /** Lay a stroke centred on (x, y). dir(x, y) bends it along the form. */
  stroke(x, y, a, len, w, c, o = {}) {
    const n = o.n || 8, st = len / n, pts = [];
    let px = x - Math.cos(a) * len / 2, py = y - Math.sin(a) * len / 2;
    for (let i = 0; i <= n; i++) {
      pts.push([px, py, a]);
      if (o.dir) { const b = o.dir(px, py), d = Math.atan2(Math.sin(2 * (b - a)), Math.cos(2 * (b - a))) / 2; a += d * (o.bend || .35); } else a += o.curl || 0;
      px += Math.cos(a) * st; py += Math.sin(a) * st;
    }
    this.live.push({ pts, w, c, c2: o.c2 || c.map((k, i) => Math.min(1.1, k * 1.7 + [.02, .04, .07][i])), s: this.rnd(), body: o.body ?? .55, knife: o.knife || 0, i: 0, sp: o.sp || 3 });
  }
  /** Triangles for the part of a ribbon between point indices i and e. */
  ribbon(v, k, i, e) {
    const n = k.pts.length - 1;
    const vert = (f, s) => { const j = Math.min(n - 1, Math.floor(f)), g = f - j, p = k.pts[j], q = k.pts[j + 1], an = p[2] + (q[2] - p[2]) * g, cs = Math.cos(an), sn = Math.sin(an);
      v.push(p[0] + (q[0] - p[0]) * g - sn * s * k.w, p[1] + (q[1] - p[1]) * g + cs * s * k.w, f / n, s, cs, sn, ...k.c, ...k.c2, k.s, k.body, k.knife, k.w); };
    for (let f = i; f < e - 1e-3;) { const g = Math.min(e, Math.floor(f + 1 + 1e-6)); vert(f, -1); vert(g, -1); vert(g, 1); vert(f, -1); vert(g, 1); vert(f, 1); f = g; }
  }
  /** A whole stroke in the live layer this frame. s (0..1) must stay the same from frame to frame. */
  put(pts, w, c, c2, s, body = .8) { this.ribbon(this.actor, { pts, w, c, c2, s, body, knife: 0 }, 0, pts.length - 1); }
  knife(x, y, a, len, w, c, c2) { this.stroke(x, y, a, len, w, c, { c2, knife: 1, body: 1.1, sp: 1.6, curl: .012 * (this.rnd() - .5) }); }
  paint(a, dt, o = {}) {
    const E = this.E, v = [], sil = 1 - a.sil;
    for (const k of this.live) { const e = Math.min(k.pts.length - 1, k.i + k.sp); this.ribbon(v, k, k.i, e); k.i = e; }
    this.live = this.live.filter(k => k.i < k.pts.length - 1 - 1e-3);
    const data = new Float32Array(v), amt = (o.drag ?? .0035) * sil;
    E.pass('decay', 'vel', { tV: 'vel' }); E.draw('velp', 'vel', data);
    E.pass('drag', 'paint', { tP: 'paint', tV: 'vel' }, { uAmt: amt, uRel: 0 }); E.pass('drag', 'rel', { tP: 'rel', tV: 'vel' }, { uAmt: amt, uRel: 1 });
    E.draw('brush', 'paint', data); E.draw('relief', 'rel', data);
    let P = 'paint', H = 'rel';
    if (this.actor.length) {
      const ad = new Float32Array(this.actor); this.actor = [];
      E.pass('copy', 'paint2', { tA: 'paint' }); E.pass('copy', 'rel2', { tA: 'rel' });
      E.draw('brush', 'paint2', ad); E.draw('relief', 'rel2', ad); P = 'paint2'; H = 'rel2';
    }
    this.zoom = (this.zoom + .5 * a.hit + 1.2 * a.slam) * Math.exp(-dt * 5); this.lamp += dt * (.25 + 1.1 * a.kick);
    const l = this.lamp * .6 + 2.2;
    E.pass('light', null, { tP: P, tH: H }, { uLamp: [this.asp * (.5 + .75 * Math.cos(l)), .62 + .7 * Math.sin(l), .62], uZoom: .985 - .016 * Math.min(this.zoom, 1.5), uWet: .8 + .6 * a.kick });
  }
};
OilCanvas.keeps = ['paint', 'rel', 'vel'];

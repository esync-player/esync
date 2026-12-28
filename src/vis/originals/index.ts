// eSync's own visualizers: the only ones in the app.
// Each one is a separate GPU simulation (not a reskin of one engine); all of them share
// the engine in engine.ts and the audio analysis in dsp.ts.
import { Engine, OriginalViz, TIERS } from "./engine";
import { AudioFrame, LiveDsp } from "./dsp";
import { hear } from "../pulse";
import { Board } from "../keys/board";
import { KeyShow, KEY_SHOWS } from "../keys/shows";

/** Names as they appear in the preset list. The prefix sorts them together. */
export const ORIGINALS: Record<string, () => Promise<{ default: OriginalViz }>> = {
  "eSync · Ferrofluid Altar": () => import("./ferrofluid"),
  "eSync · Chladni Sand": () => import("./chladni"),
  "eSync · Ink Marbling": () => import("./marbling"),
  "eSync · Time Smear": () => import("./timesmear"),
  "eSync · Calligraphy Scroll": () => import("./calligraphy"),
  "eSync · Soap Film": () => import("./soapfilm"),
  "eSync · Pixel Sort": () => import("./pixelsort"),
  "eSync · Slime Mold": () => import("./slime"),
  "eSync · Living Cells": () => import("./lenia"),
  "eSync · Moiré Silk": () => import("./moire"),
  "eSync · Fur Without an Animal": () => import("./fur"),
  "eSync · Written by Nobody": () => import("./scripture"),
  "eSync · Déjà Vu": () => import("./dejavu"),
  "eSync · Nested Mind": () => import("./nested"),
  "eSync · Going Nowhere": () => import("./nowhere"),
  "eSync · Vanishing Act": () => import("./vanishing"),
  "eSync · Cathedral Glass": () => import("./glass"),
  "eSync · Thread Garden": () => import("./thread"),
  "eSync · Wet Oil": () => import("./oil"),
  "eSync · Cut Paper": () => import("./paper"),
  "eSync · Cuttlefish": () => import("./cuttlefish"),
  "eSync · Lion's Mane": () => import("./lionsmane"),
  "eSync · Side Step": () => import("./sidestep"),
  "eSync · House Inside a House": () => import("./house"),
  "eSync · Every Loop Is Linked": () => import("./linked"),
  "eSync · Living Loom": () => import("./loom"),
  "eSync · Flip Sequins": () => import("./sequin"),
  "eSync · Koi in Oil": () => import("./koi"),
  "eSync · Supercell": () => import("./storm"),
  "eSync · Blue Fire": () => import("./lava"),
  "eSync · The Mix That Unmixes": () => import("./unmix"),
  "eSync · Light Gets Lost": () => import("./lost"),
  "eSync · One Color": () => import("./bloom"),
  "eSync · The Folding City": () => import("./city"),
  "eSync · Every Way Is Down": () => import("./maze"),
  "eSync · Dragon Parade": () => import("./parade"),
  "eSync · Medusa": () => import("./medusa"),
  "eSync · Midnight Rain": () => import("./rain"),
  "eSync · Last Light": () => import("./lighthouse"),
  "eSync · Great Storm": () => import("./jupiter"),
  "eSync · The S": () => import("./cools"),
  "eSync · Rainbow Springs": () => import("./spring"),
  "eSync · Not Responding": () => import("./popups"),
  "eSync · Blacklight Lanes": () => import("./carpet"),
  "eSync · Summer Mix": () => import("./mixcd"),
  "eSync · Liquid Crystal": () => import("./crystal"),
  "eSync · Lightning Tree": () => import("./lightning"),
  "eSync · Chemical Spirals": () => import("./spirals"),
  "eSync · Oil Emulsion": () => import("./emulsion"),
  "eSync · Neon Tide": () => import("./tide"),
  "eSync · Canopy": () => import("./canopy"),
  "eSync · The Pour": () => import("./pour"),
  "eSync · Cloud Whales": () => import("./whales"),
  "eSync · Burrow": () => import("./burrow"),
  "eSync · Under the Canopy": () => import("./under"),
  "eSync · Spellwork": () => import("./spell"),
  "eSync · Glass Weather": () => import("./hall"),
  "eSync · Geode": () => import("./geode"),
};

export const isOriginal = (name: string) => name in ORIGINALS;

/** Draws one of the originals into its own canvas, from the player's audio bytes. */
export class OriginalRenderer {
  private gl: WebGL2RenderingContext;
  private engine: Engine | null = null;
  private viz: OriginalViz | null = null;
  private proto: OriginalViz | null = null;
  private dsp = new LiveDsp();
  private t = 0;
  /** Fixed-rate visualizers: time not yet stepped, and onsets seen since the last step. */
  private acc = 0;
  private held = { hit: 0, slam: 0 };
  private last = 0;
  private name = "";
  private loading = 0;
  /** The keyboard show that goes with this visualizer, while someone wants it. */
  private show: KeyShow | null = null;
  private board = new Board();
  private wantKeys = false;
  private w: number;
  private h: number;
  /** The graphics card was reset (driver crash, GPU process restart, too much GPU work):
   *  everything on it is gone until the browser hands the context back. */
  private lost = false;
  private listeners: [string, EventListener][] = [];
  /** Called once a visualizer is running again after a graphics reset. */
  onRestored: (() => void) | null = null;

  constructor(
    private canvas: HTMLCanvasElement,
    private mobile: boolean,
  ) {
    const gl = canvas.getContext("webgl2", { antialias: false, alpha: false, preserveDrawingBuffer: true });
    if (!gl) throw new Error("This device has no WebGL2, which eSync's own visualizers need.");
    this.gl = gl;
    this.w = canvas.width;
    this.h = canvas.height;
    // Without preventDefault the browser never gives the context back.
    const onLost: EventListener = (e) => {
      e.preventDefault();
      this.lost = true;
      this.engine = null; // its textures and programs died with the context
      this.viz = null;
    };
    const onRestored: EventListener = () => {
      this.lost = false;
      try {
        this.start(); // rebuild the current visualizer from scratch
        if (this.viz) this.onRestored?.();
      } catch {
        // lost again while rebuilding: the next restore tries again
      }
    };
    this.listeners = [["webglcontextlost", onLost], ["webglcontextrestored", onRestored]];
    for (const [k, f] of this.listeners) canvas.addEventListener(k, f);
  }

  get current() {
    return this.name;
  }

  /** Switch to `name` (loads its code the first time). */
  async select(name: string) {
    const load = ORIGINALS[name];
    if (!load) return;
    this.name = name;
    const ticket = ++this.loading;
    const mod = await load();
    await mod.default.prepare?.(); // e.g. fonts a sprite sheet is drawn with
    if (ticket !== this.loading) return; // another choice came in meanwhile
    this.proto = mod.default;
    this.start();
  }

  private start() {
    if (this.lost || this.gl.isContextLost()) {
      // Nothing can be built now; the restore event starts it.
      this.engine = null;
      this.viz = null;
      return;
    }
    this.engine?.dispose();
    this.engine = null;
    this.viz = null;
    if (!this.proto) return;
    const E = new Engine(this.gl, TIERS[this.mobile ? "mobile" : "desktop"], this.w, this.h);
    const v = Object.create(this.proto) as OriginalViz;
    v.setup(E);
    this.engine = E;
    this.viz = v;
    this.t = 0;
    this.makeShow();
  }

  private makeShow() {
    const Show = this.wantKeys && this.viz ? KEY_SHOWS[this.name] : undefined;
    this.show = Show ? new Show() : null;
  }

  private drawKeys(a: AudioFrame, dt: number) {
    if (!this.show) return;
    this.board.clear();
    this.show.frame(this.board, this.viz, a, this.t, dt, this.w / this.h);
  }

  /** The keyboard's colours to go with the frame just drawn (see Board.pack), or null when
   *  this visualizer has no keyboard show. */
  keys(tag: number): Uint8Array | null {
    if (!this.wantKeys) {
      this.wantKeys = true;
      this.makeShow();
      return null; // from the next frame on
    }
    return this.show && this.board.pack(tag);
  }

  /** New drawing size: the simulations are sized from it, so they restart. */
  resize(w: number, h: number) {
    if (w === this.w && h === this.h) return;
    this.w = w;
    this.h = h;
    this.canvas.width = w;
    this.canvas.height = h;
    this.start();
  }

  /** Low power (phone background): the lighter tier. Restarts the simulation. */
  setMobile(mobile: boolean) {
    if (mobile === this.mobile) return;
    this.mobile = mobile;
    this.start();
  }

  /** Analyse this block of audio and draw a frame. fixedDt: seconds per frame (tests). */
  render(l: Uint8Array, r: Uint8Array, fixedDt?: number) {
    const now = performance.now();
    const dt = fixedDt ?? (this.last ? Math.min((now - this.last) / 1000, 0.1) : 1 / 60);
    this.last = now;
    const a = this.dsp.feed(l, r, dt);
    hear(a);
    if (!this.engine || !this.viz) return;
    const rate = this.viz.fixedRate;
    if (!rate) {
      this.t += dt;
      this.engine.setAudio(a, this.t, dt);
      this.viz.frame(this.engine, a, this.t, dt);
      this.drawKeys(a, dt);
      return;
    }
    // Step at the rate it was tuned for, keeping any onset that falls between steps.
    this.held.hit = Math.max(this.held.hit, a.hit);
    this.held.slam = Math.max(this.held.slam, a.slam);
    this.acc = Math.min(this.acc + dt, 4 / rate);
    const step = 1 / rate;
    while (this.acc >= step) {
      this.acc -= step;
      this.t += step;
      const f = { ...a, hit: this.held.hit, slam: this.held.slam };
      this.held = { hit: 0, slam: 0 };
      this.engine.setAudio(f, this.t, step);
      this.viz.frame(this.engine, f, this.t, step);
      this.drawKeys(f, step);
    }
  }

  dispose() {
    this.loading++;
    for (const [k, f] of this.listeners) this.canvas.removeEventListener(k, f);
    if (!this.lost) this.engine?.dispose();
    this.engine = null;
    this.gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}

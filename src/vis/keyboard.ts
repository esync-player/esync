// Keyboard lighting (Logitech G HUB keyboards like the G815): each drawn
// visualizer frame, shrunk to the keyboard's 21 x 6 grid of keys, goes to
// the app about 30 times a second. Every window sends its own; the app
// keeps the busiest one (pop-out window, then the full page, then the dim
// background).
import { invoke } from "@tauri-apps/api/core";
import { isPhone } from "../platform";
import { loadVisPrefs } from "./prefs";

const W = 21;
const H = 6;
/** Sampled at 8 x 8 points per key, then averaged (one bilinear shrink to
 *  21 x 6 would only look at a few pixels and flicker). */
const S = 8;
const MIN_MS = 1000 / 30;

let work: CanvasRenderingContext2D | null = null;
let lastAt = 0;
let enabledAt = 0;
let enabled = false;
let inFlight = false;

function on(): boolean {
  const now = performance.now();
  if (now - enabledAt > 1000) {
    enabled = !isPhone && loadVisPrefs().keyboard;
    enabledAt = now;
  }
  return enabled;
}

/** Call right after a frame is drawn. `prio`: 2 pop-out, 1 full page, 0 background. */
export function keyboardFrame(canvas: HTMLCanvasElement, prio: number) {
  if (!on() || inFlight) return;
  const now = performance.now();
  if (now - lastAt < MIN_MS) return;
  lastAt = now;
  if (!work) {
    const c = document.createElement("canvas");
    c.width = W * S;
    c.height = H * S;
    work = c.getContext("2d", { willReadFrequently: true });
    if (!work) return;
  }
  // Same task as the WebGL draw, so the picture is still there to copy.
  work.drawImage(canvas, 0, 0, W * S, H * S);
  const src = work.getImageData(0, 0, W * S, H * S).data;
  const out = new Uint8Array(W * H * 4 + 1);
  for (let ky = 0; ky < H; ky++)
    for (let kx = 0; kx < W; kx++) {
      let r = 0, g = 0, b = 0;
      for (let y = 0; y < S; y++) {
        let i = ((ky * S + y) * W * S + kx * S) * 4;
        for (let x = 0; x < S; x++, i += 4) {
          r += src[i];
          g += src[i + 1];
          b += src[i + 2];
        }
      }
      const o = (ky * W + kx) * 4;
      out[o] = r / (S * S);
      out[o + 1] = g / (S * S);
      out[o + 2] = b / (S * S);
      out[o + 3] = 255;
    }
  out[W * H * 4] = prio;
  inFlight = true;
  invoke("kb_frame", out).catch(() => {}).finally(() => (inFlight = false));
}

// The keyboard as a tiny screen: where every light sits, and a frame of colours
// for them. Used by the visualizers that have a keyboard show of their own
// (shows.ts). Slots match src-tauri/src/keyboard_fx.rs: Logitech's 21 x 6
// bitmap, then G1-G5 and the logo.

export const SLOTS = 21 * 6 + 6;

export interface Key {
  slot: number;
  /** Key widths from the left edge, and rows from the top (0 .. 5.5). */
  x: number;
  y: number;
  /** The same place on the visualizer's picture: 0..1 from the left, 0..1 from the bottom. */
  u: number;
  v: number;
}

export type RGB = [number, number, number];

/** [slot of the first key, row, x positions...]; same places as key_positions() in keyboard_fx.rs. */
const run = (from: number, n: number) => Array.from({ length: n }, (_, i) => from + i);
const ROWS: [number, number, number[]][] = [
  [0, 0, [0.5, ...run(2.5, 4), ...run(7, 4), ...run(11.5, 4), ...run(15.75, 3)]],
  [21, 1.5, [...run(0.5, 13), 14, ...run(15.75, 3), ...run(19, 4)]],
  [42, 2.5, [0.75, ...run(2, 12), 14.25, ...run(15.75, 3), ...run(19, 4)]],
  [63, 3.5, [0.875, ...run(2.25, 11)]],
  [76, 3.5, [13.875]],
  [80, 3.5, run(19, 3)],
  [84, 4.5, [1.125]],
  [86, 4.5, run(2.75, 10)],
  [96, 4.5, [13.625]],
  [98, 4.5, [16.75]],
  [100, 4.5, run(19, 4)],
  [105, 5.5, [0.625, 1.875, 3.125]],
  [111, 5.5, [6.875]],
  [114, 5.5, [10.625, 11.875, 13.125, 14.375, 15.75, 16.75, 17.75, 19.5]],
  [123, 5.5, [21]],
  [126, 1.5, [-1.25]],
  [127, 2.5, [-1.25]],
  [128, 3.5, [-1.25]],
  [129, 4.5, [-1.25]],
  [130, 5.5, [-1.25]],
  [131, 0, [-1.25]],
];

export const KEYS: Key[] = ROWS.flatMap(([slot, y, xs]) => xs.map((x, i) => ({ slot: slot + i, x, y, u: (x + 1.75) / 24.25, v: 1 - (y + 0.5) / 6.5 })));

// The nearest key to each spot of the picture, looked up on a fine grid.
const GW = 194;
const GH = 26;
const nearest = Uint8Array.from({ length: GW * GH }, (_, n) => {
  const x = (((n % GW) + 0.5) / GW) * 24.25 - 1.75;
  const y = (1 - (Math.floor(n / GW) + 0.5) / GH) * 6.5 - 0.5;
  let best = 0;
  let bd = Infinity;
  KEYS.forEach((k, i) => {
    const d = (k.x - x) ** 2 + ((k.y - y) * 1.4) ** 2;
    if (d < bd) [bd, best] = [d, i];
  });
  return best;
});

/** Index in KEYS of the key at a spot of the picture, or -1 outside it. */
export function keyAt(u: number, v: number): number {
  if (!(u >= 0 && u < 1 && v >= 0 && v < 1)) return -1;
  return nearest[Math.floor(v * GH) * GW + Math.floor(u * GW)];
}

/** One frame: a colour per entry of KEYS (0..1, brighter is fine: it's squeezed at the end). */
export class Board {
  readonly rgb = new Float32Array(KEYS.length * 3);

  clear() {
    this.rgb.fill(0);
  }
  add(i: number, c: ArrayLike<number>, k = 1) {
    this.rgb[i * 3] += c[0] * k;
    this.rgb[i * 3 + 1] += c[1] * k;
    this.rgb[i * 3 + 2] += c[2] * k;
  }
  /** r, g, b bytes for every slot, after a 4-byte tag that says which window drew it. */
  pack(tag: number): Uint8Array {
    const out = new Uint8Array(4 + SLOTS * 3);
    new DataView(out.buffer).setUint32(0, tag, true);
    KEYS.forEach((key, i) => {
      const c = [0, 1, 2].map((n) => Math.max(0, this.rgb[i * 3 + n]));
      const m = Math.max(...c);
      // Squeeze on the brightest channel only, so bright keys keep their colour.
      const k = m > 1e-4 ? (1 - Math.exp(-m * 1.8)) / m : 0;
      c.forEach((v, n) => (out[4 + key.slot * 3 + n] = Math.round(Math.min(1, v * k) * 255)));
    });
    return out;
  }
}

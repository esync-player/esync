// What a skin's panels are made of: a still texture drawn over each panel's
// colour, and the edge that goes with it (stitches, a gilt frame, lead).
// The visualizer never appears in these; it only plays behind the panels.

export type Surface = "none" | "brushed" | "linen" | "denim" | "canvas" | "glass" | "paper";

const svg = (w: number, h: number, body: string) =>
  `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}">${body}</svg>`)}")`;

/** Even noise in one colour. `fx` and `fy` stretch it: low and high make strokes. */
const grain = (id: string, fx: number, fy: number, ink: 0 | 1, strength: number, cut: number, seed: number) =>
  `<filter id="${id}" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="${fx} ${fy}" numOctaves="3" seed="${seed}" stitchTiles="stitch"/>` +
  `<feColorMatrix values="0 0 0 0 ${ink} 0 0 0 0 ${ink} 0 0 0 0 ${ink} ${strength} 0 0 0 ${-cut}"/></filter><rect width="100%" height="100%" filter="url(#${id})"/>`;

const line = (d: string, ink: string, alpha: number, width: number) => `<path d="${d}" fill="none" stroke="${ink}" stroke-opacity="${alpha}" stroke-width="${width}"/>`;

interface Make {
  label: string;
  tex: string;
  /** The panel's border: pixels, and its colour (or top, right, bottom, left). */
  edge?: [number, string];
  /** A line just inside the edge (CSS outline). */
  stitch?: string;
  shadow?: string;
  /** The big accent cards are made of it too. */
  cards?: boolean;
  /** Sewn: the "e" is embroidered and the big buttons are stitched on. */
  sewn?: boolean;
}

export const SURFACES: Record<Surface, Make> = {
  none: { label: "Smooth", tex: "none" },
  brushed: { label: "Brushed metal", tex: "repeating-linear-gradient(90deg, rgba(255,255,255,.10) 0 1px, rgba(0,0,0,.035) 1px 3px)" },
  linen: {
    label: "Linen, embroidered",
    // Over and under, one thread at a time.
    tex: svg(8, 8, line("M0 1.5h4M4 5.5h4", "#fff", 0.09, 2.4) + line("M1.5 4v4M5.5 0v4", "#fff", 0.045, 2.4) + line("M0 3.4h4M4 7.4h4M3.4 4v4M7.4 0v4", "#000", 0.2, 0.9)),
    stitch: "2px dashed color-mix(in srgb, var(--acc) 85%, transparent)",
    shadow: "0 3px 10px rgba(0,0,0,.35)",
    cards: true,
    sewn: true,
  },
  denim: {
    label: "Denim, top-stitched",
    tex: `${svg(6, 6, line("M-1 7L7 -1M-1 1L1 -1M5 7L7 5", "#fff", 0.13, 1.2) + line("M1 7.6L7.6 1M-2 4.6L4.6 -2", "#000", 0.2, 1))}, ${svg(260, 260, grain("d", 0.012, 0.5, 1, 0.34, 0.15, 4))}`,
    stitch: "2px dashed color-mix(in srgb, var(--acc) 90%, transparent)",
    shadow: "0 3px 10px rgba(0,0,0,.4)",
    cards: true,
    sewn: true,
  },
  canvas: {
    label: "Painted canvas, gold frame",
    tex: `${svg(420, 420, grain("a", 0.012, 0.07, 1, 0.34, 0.15, 7) + grain("b", 0.014, 0.09, 0, 0.6, 0.27, 12))}, ${svg(4, 4, line("M0 1h4M1 0v4", "#fff", 0.05, 1))}`,
    // Gilt: light from the top left.
    edge: [4, "#e9c878 #8d6424 #6f4c18 #d9b05a"],
    shadow: "0 4px 14px rgba(0,0,0,.5)",
  },
  glass: {
    label: "Stained glass, leaded",
    // Light falling across the pane. (The leaded pieces are the visualizer's.)
    tex: "linear-gradient(115deg, transparent 18%, rgba(255,255,255,.07) 26% 34%, transparent 40% 52%, rgba(255,255,255,.045) 56% 59%, transparent 64%)",
    edge: [4, "#08080b"],
    stitch: "1px solid rgba(255,255,255,.2)",
    shadow: "0 0 0 1px rgba(255,255,255,.16)",
  },
  paper: {
    label: "Cut paper, layered",
    cards: true,
    tex: `${svg(240, 240, grain("p", 0.55, 0.55, 0, 0.2, 0.08, 3))}`,
    edge: [1, "rgba(255,255,255,.7)"],
    // Two more sheets peeking out underneath.
    shadow: "3px 4px 0 color-mix(in srgb, var(--acc) 78%, var(--bg)), 6px 8px 14px rgba(40,20,10,.38)",
  },
};

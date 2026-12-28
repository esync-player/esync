// What a skin's panels are made of: a still texture drawn over each panel's
// colour, and the edge that goes with it (stitches, a gilt frame, lead).
// The visualizer never appears in these; it only plays behind the panels.

export type Surface = "none" | "brushed" | "linen" | "denim" | "canvas" | "glass" | "paper"
  | "retro" | "notebook" | "rice" | "sequins" | "planks" | "rock" | "film" | "lacquer"
  // Alive: drawn by skins/living.ts.
  | "hair" | "towers" | "waves" | "mercury" | "powder";

const svg = (w: number, h: number, body: string) =>
  `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}">${body}</svg>`)}")`;

/** Even noise in one colour. `fx` and `fy` stretch it: low and high make strokes. */
const grain = (id: string, fx: number, fy: number, ink: 0 | 1, strength: number, cut: number, seed: number) =>
  `<filter id="${id}" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="${fx} ${fy}" numOctaves="3" seed="${seed}" stitchTiles="stitch"/>` +
  `<feColorMatrix values="0 0 0 0 ${ink} 0 0 0 0 ${ink} 0 0 0 0 ${ink} ${strength} 0 0 0 ${-cut}"/></filter><rect width="100%" height="100%" filter="url(#${id})"/>`;

const line = (d: string, ink: string, alpha: number, width: number) => `<path d="${d}" fill="none" stroke="${ink}" stroke-opacity="${alpha}" stroke-width="${width}"/>`;

/** Cracks between slabs of cooled lava; repeats every 360 by 312. */
const CRACKS =
  "M-47 -76L-36 -66L-29 -53M-29 -53L-55 -20L-90 3M-29 -53L-16 -27L-12 0M50 -68L41 -61L30 -58M30 -58L13 -26L-12 0M30 -58L58 -27L74 11M142 -94L152 -66L153 -36M153 -36L118 -6L74 11M153 -36L173 -18L186 4M212 -94L221 -82L226 -66M226 -66L212 -28L186 4M226 -66L254 -35L270 3M313 -76L324 -66L331 -53M331 -53L305 -20L270 3M331 -53L344 -27L348 0M410 -68L401 -61L390 -58M390 -58L373 -26L348 0M390 -58L418 -27L434 11M-90 3L-95 11L-102 18M-102 18L-123 51L-153 77M-102 18L-69 49L-47 90M-12 0L-3 15L1 31M1 31L-19 64L-47 90M1 31L27 54L45 84M74 11L82 14L88 19M88 19L72 55L45 84M88 19L127 52L154 95M186 4L192 18L193 34M193 34L178 67L154 95M193 34L203 54L207 77M270 3L265 11L258 18M258 18L237 51L207 77M258 18L291 49L313 90M348 0L357 15L361 31M361 31L341 64L313 90M361 31L387 54L405 84M-47 90L-49 93L-52 95M-52 95L-71 122L-98 141M-52 95L-16 119L10 153M45 84L53 91L58 101M58 101L38 130L10 153M58 101L88 130L107 168M154 95L135 98L116 95M116 95L118 132L107 168M116 95L161 118L196 155M207 77L227 86L243 101M243 101L224 132L196 155M243 101L256 120L262 141M313 90L311 93L308 95M308 95L289 122L262 141M308 95L344 119L370 153M405 84L413 91L418 101M418 101L398 130L370 153M418 101L448 130L467 168M-98 141L-98 165L-106 187M-106 187L-125 206L-148 218M-106 187L-73 207L-47 236M10 153L12 164L11 175M11 175L-13 210L-47 236M11 175L36 206L50 244M107 168L92 175L74 177M74 177L67 212L50 244M74 177L112 192L142 218M196 155L200 173L198 191M198 191L172 209L142 218M198 191L207 203L212 218M262 141L262 165L254 187M254 187L235 206L212 218M254 187L287 207L313 236M370 153L372 164L371 175M371 175L347 210L313 236M371 175L396 206L410 244M-47 236L-36 246L-29 259M-29 259L-55 292L-90 315M-29 259L-16 285L-12 312M50 244L41 251L30 254M30 254L13 286L-12 312M30 254L58 285L74 323M142 218L152 246L153 276M153 276L118 306L74 323M153 276L173 294L186 316M212 218L221 230L226 246M226 246L212 284L186 316M226 246L254 277L270 315M313 236L324 246L331 259M331 259L305 292L270 315M331 259L344 285L348 312M410 244L401 251L390 254M390 254L373 286L348 312M390 254L418 285L434 323M-90 315L-95 323L-102 330M-102 330L-123 363L-153 389M-102 330L-69 361L-47 402M-12 312L-3 327L1 343M1 343L-19 376L-47 402M1 343L27 366L45 396M74 323L82 326L88 331M88 331L72 367L45 396M88 331L127 364L154 407M186 316L192 330L193 346M193 346L178 379L154 407M193 346L203 366L207 389M270 315L265 323L258 330M258 330L237 363L207 389M258 330L291 361L313 402M348 312L357 327L361 343M361 343L341 376L313 402M361 343L387 366L405 396";

/** A round-headed brass screw near each corner. */
const SCREWS = ["9px 9px", "calc(100% - 9px) 9px", "9px calc(100% - 9px)", "calc(100% - 9px) calc(100% - 9px)"]
  .map((at) => `radial-gradient(circle at ${at}, #ffe9b8 0 1px, #c4913f 2.4px, #5b3f14 3.8px, transparent 4.4px)`).join(", ");

interface Make {
  label: string;
  tex: string;
  /** The panel's border: pixels, and its colour (or top, right, bottom, left). */
  edge?: [number, string];
  /** A line just inside the edge (CSS outline). */
  stitch?: string;
  shadow?: string;
  /** How far a light skin's panels go from its colour to white (0 to 1). */
  whiten?: number;
  /** The big accent cards are made of it too. */
  cards?: boolean;
  /** Sewn: the "e" is embroidered and the big buttons are stitched on. */
  sewn?: boolean;
  /** Alive (skins/living.ts): the space between panels, and from a panel's edge to what's in it. */
  live?: { room: number; inset: number };
}

export const SURFACES: Record<Surface, Make> = {
  none: { label: "Smooth", tex: "none" },
  brushed: { label: "Brushed metal", tex: "repeating-linear-gradient(90deg, rgba(255,255,255,.10) 0 1px, rgba(0,0,0,.035) 1px 3px)", whiten: 0.3 },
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
  retro: {
    label: "Old computer",
    tex: "none",
    whiten: 0.12,
    // Raised: lit from the top left, a black line around it.
    edge: [2, "#ffffff #74757f #74757f #ffffff"],
    shadow: "0 0 0 1px #17171c",
  },
  notebook: {
    label: "Notebook paper",
    tex: "linear-gradient(90deg, transparent 6px, rgba(222,62,78,.5) 6px 7.5px, transparent 7.5px), repeating-linear-gradient(transparent 0 25px, rgba(52,104,200,.2) 25px 26px)",
    edge: [1, "rgba(30,50,90,.22)"],
    shadow: "0 2px 0 #fff, 0 3px 0 rgba(30,50,90,.25), 0 5px 0 #fff, 0 6px 12px rgba(20,30,60,.3)",
  },
  rice: {
    label: "Rice paper scroll",
    tex: svg(320, 320, grain("f", 0.02, 0.28, 0, 0.26, 0.115, 21) + grain("g", 0.35, 0.03, 1, 0.8, 0.4, 5)),
    // The rods it hangs from.
    edge: [4, "#2b211c transparent"],
    shadow: "0 5px 12px rgba(30,20,10,.3)",
  },
  sequins: {
    label: "Sequins",
    cards: true,
    tex: svg(20, 20, [[0, 0], [20, 0], [10, 10], [0, 20], [20, 20]].map(([x, y]) =>
      `<circle cx="${x}" cy="${y}" r="9.6" fill="#fff" fill-opacity=".045" stroke="#000" stroke-opacity=".22"/><path d="M${x - 6} ${y - 3}a7 7 0 0 1 9 -3.4" fill="none" stroke="#fff" stroke-opacity=".2" stroke-width="1.4" stroke-linecap="round"/>`).join("")),
    edge: [2, "color-mix(in srgb, var(--acc) 80%, #fff) var(--acc) color-mix(in srgb, var(--acc) 60%, #000)"],
    shadow: "0 0 16px color-mix(in srgb, var(--acc) 35%, transparent)",
  },
  planks: {
    label: "Ship's planks, brass screws",
    tex: `${SCREWS}, repeating-linear-gradient(transparent 0 57px, rgba(0,0,0,.42) 57px 59px, rgba(255,255,255,.07) 59px 60px), ${svg(480, 300, grain("w", 0.006, 0.16, 0, 0.75, 0.3, 9))}`,
    edge: [3, "#e7c27a #7d5a22 #5f4216 #c79a4c"],
    shadow: "0 4px 14px rgba(0,0,0,.5)",
  },
  rock: {
    label: "Cracked rock",
    tex: svg(360, 312, grain("r", 0.09, 0.09, 0, 0.6, 0.22, 2) + line(CRACKS, "#000", 0.5, 4) + line(CRACKS, "#57a8ff", 0.13, 5) + line(CRACKS, "#8cc6ff", 0.34, 1)),
    edge: [1, "color-mix(in srgb, var(--acc) 60%, transparent)"],
    shadow: "0 0 16px color-mix(in srgb, var(--acc) 38%, transparent)",
  },
  film: {
    label: "Soap film",
    tex: "linear-gradient(118deg, rgba(255,95,210,.16), rgba(255,214,90,.10) 24%, rgba(70,235,190,.13) 46%, rgba(70,150,255,.16) 68%, rgba(200,90,255,.17))",
    edge: [1, "rgba(255,255,255,.6)"],
    shadow: "-2px -1px 0 rgba(255,95,210,.75), 2px 1px 0 rgba(60,225,255,.75), 0 6px 20px rgba(0,0,0,.35)",
  },
  lacquer: {
    label: "Lacquer and gold",
    // Waves in gold under a gloss.
    tex: `linear-gradient(168deg, rgba(255,255,255,.13), rgba(255,255,255,.02) 26%, transparent 27%), ${svg(40, 20, [[20, 20], [0, 10], [40, 10], [20, 0]].map(([x, y]) =>
      [19, 13, 7].map((r) => `<path d="M${x - r} ${y}a${r} ${r} 0 0 1 ${2 * r} 0" fill="none" stroke="#f0bf55" stroke-opacity=".1"/>`).join("")).join(""))}`,
    edge: [2, "#f3cf78 #b27d25 #8d5d16 #e0ad48"],
    stitch: "1px solid rgba(240,191,85,.5)",
    shadow: "0 4px 14px rgba(0,0,0,.5)",
  },
  hair: { label: "Living hair", tex: "none", live: { room: 34, inset: 8 } },
  towers: { label: "Bottomless towers", tex: "none", live: { room: 38, inset: 6 } },
  waves: { label: "Standing waves", tex: "none", whiten: 0.6, live: { room: 34, inset: 18 } },
  mercury: { label: "Liquid metal", tex: "none", live: { room: 34, inset: 12 } },
  powder: { label: "Blown powder", tex: "none", whiten: 0.55, live: { room: 38, inset: 19 } },
};

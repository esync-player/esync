// Lyrics painted onto the TV's picture (a canvas, so no page elements).
import { Lyrics, Shown, shownAt } from "./lyrics";

const FONT = '"Space Grotesk", "Segoe UI", system-ui, sans-serif';
const FADE_MS = 280;

interface Strip { img: HTMLCanvasElement; h: number }

/** Text drawn once, shadow and all, then only copied for each frame. */
function strip(text: string, w: number, px: number, weight: number): Strip {
  const img = document.createElement("canvas");
  let g = img.getContext("2d")!;
  const font = `${weight} ${px}px ${FONT}`;
  g.font = font;
  const rows = wrap(g, text, w * 0.86);
  const lead = Math.round(px * 1.2);
  const pad = Math.round(px * 0.5);
  img.width = w;
  img.height = rows.length * lead + pad * 2;
  g = img.getContext("2d")!;
  g.font = font;
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillStyle = "#fff";
  g.shadowColor = "rgba(0,0,0,.9)";
  g.shadowBlur = px * 0.3;
  g.shadowOffsetY = px * 0.04;
  rows.forEach((r, i) => {
    const y = pad + lead * (i + 0.5);
    // Twice, for a shadow that holds up over a bright picture.
    g.fillText(r, w / 2, y);
    g.fillText(r, w / 2, y);
  });
  return { img, h: rows.length * lead };
}

function wrap(g: CanvasRenderingContext2D, text: string, max: number): string[] {
  const fits = (s: string) => g.measureText(s).width <= max;
  if (fits(text)) return [text];
  const rows: string[] = [];
  let row = "";
  // Words, or single letters where a word alone is too wide (or there are no spaces).
  for (const word of text.split(" ")) {
    const joined = row ? `${row} ${word}` : word;
    if (fits(joined)) {
      row = joined;
      continue;
    }
    if (row) rows.push(row);
    row = "";
    for (const c of word) {
      if (row && !fits(row + c)) {
        rows.push(row);
        row = "";
      }
      row += c;
    }
  }
  if (row) rows.push(row);
  return rows;
}

/** Paints the lines for the moment onto `w` x `h` frames. */
export function tvLyrics(w: number, h: number) {
  const px = Math.round(h * 0.066);
  let strips = new Map<string, Strip>();
  let of: Lyrics | null = null;
  let shown: Shown = { now: null, next: null };
  let since = 0;
  // Known before the first line is drawn, or the canvas falls back to another font.
  document.fonts.load(`700 ${px}px ${FONT}`).then(() => strips.clear()).catch(() => {});
  document.fonts.load(`600 ${px}px ${FONT}`).then(() => strips.clear()).catch(() => {});
  const get = (i: number, big: boolean) => {
    const k = `${i}${big}`;
    let s = strips.get(k);
    if (!s) {
      if (strips.size > 8) strips = new Map();
      s = strip(of!.lines[i].text, w, big ? px : Math.round(px * 0.58), big ? 700 : 600);
      strips.set(k, s);
    }
    return s;
  };
  /** What to paint at `ms` into the song; null when there's nothing. */
  return (lyrics: Lyrics | null, ms: number): ((g: CanvasRenderingContext2D) => void) | null => {
    if (lyrics !== of) {
      of = lyrics;
      strips.clear();
      shown = { now: null, next: null };
    }
    if (!lyrics?.lines.length || lyrics.hidden) return null;
    const s = shownAt(lyrics, ms);
    if (s.now !== shown.now || s.next !== shown.next) {
      shown = s;
      since = performance.now();
    }
    if (s.now === null && s.next === null) return null;
    return (g) => {
      const k = Math.min(1, (performance.now() - since) / FADE_MS);
      const ease = 1 - (1 - k) ** 3;
      const drop = (1 - ease) * px * 0.5;
      const next = s.next !== null ? get(s.next, false) : null;
      const nextTop = h * 0.87;
      const put = (t: Strip, top: number, alpha: number) => {
        g.globalAlpha = alpha * ease;
        g.drawImage(t.img, 0, top - (t.img.height - t.h) / 2 + drop);
        g.globalAlpha = 1;
      };
      if (next) put(next, nextTop, 0.62);
      if (s.now !== null) {
        const now = get(s.now, true);
        put(now, nextTop - px * 0.3 - now.h, 1);
      }
    };
  };
}

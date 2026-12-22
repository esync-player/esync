// Desktop: eSync's visualizer running behind the whole window, like the
// phone. Behind the pages it's dimmed under a veil and drawn small and slow;
// opening the Visualizer page dissolves the veil away (a grainy wipe out from
// the middle) and the visualizer goes to full quality. Leaving the page
// brings the veil back. It stops drawing when nothing plays or the window is
// hidden.
import { useEffect, useRef, useState } from "react";
import { Box, useTheme } from "@mui/material";
import { getCurrentWindow } from "@tauri-apps/api/window";
import VisCanvas from "./VisCanvas";
import { useVisPrefs } from "./prefs";

export default function DesktopBackdrop({ full, playing, poppedOut }: {
  /** The Visualizer page is open. */
  full: boolean;
  playing: boolean;
  /** The visualizer is in its own window: here it only needs to be a backdrop. */
  poppedOut: boolean;
}) {
  const [prefs] = useVisPrefs();
  const theme = useTheme();
  const [minimized, setMinimized] = useState(false);

  useEffect(() => {
    let alive = true;
    const check = () => {
      getCurrentWindow().isMinimized().then((m) => { if (alive) setMinimized(m); }).catch(() => {});
    };
    check();
    window.addEventListener("resize", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      alive = false;
      window.removeEventListener("resize", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, []);

  return (
    <Box aria-hidden sx={{ position: "fixed", inset: 0, zIndex: 0, bgcolor: poppedOut ? "background.default" : "#000", pointerEvents: "none" }}>
      {/* While it's popped out, that window draws it (two would fight over presets). */}
      {!poppedOut && <VisCanvas showName={full} power={full ? "full" : "low"} fps={prefs.backgroundFps} paused={(!playing && !full) || minimized} />}
      {!poppedOut && <DissolveVeil key={theme.palette.mode} cleared={full} />}
    </Box>
  );
}

/** How long the veil takes to dissolve away, and to come back. */
const CLEAR_MS = 1800;
const RETURN_MS = 700;
/** One veil cell per this many CSS pixels (scaled up smoothly, so edges stay soft). */
const CELL = 6;

/**
 * The dim layer between the visualizer and the pages. Each cell has its own
 * moment to vanish: mostly by distance from the middle, roughened by noise,
 * so it clears like grain blowing outward rather than a flat fade.
 */
export function DissolveVeil({ cleared }: { cleared: boolean }) {
  const theme = useTheme();
  const ref = useRef<HTMLCanvasElement>(null);
  const progress = useRef(cleared ? 1 : 0);
  const draw = useRef<() => void>(() => {});
  const dark = theme.palette.mode === "dark";

  useEffect(() => {
    const el = ref.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx) return;
    // The page colour, mostly opaque: the visualizer shows through as a glow.
    const rgb = dark ? [10, 10, 12] : [242, 242, 244];
    const alpha = dark ? 0.78 : 0.86;
    let order = new Float32Array(0);
    let img: ImageData | null = null;
    const paint = () => {
      if (!img) return;
      const p = progress.current;
      const data = img.data;
      // Each cell fades over a short stretch around its own moment.
      const soft = 0.12;
      for (let i = 0; i < order.length; i++) {
        const k = Math.max(0, Math.min(1, (order[i] - p * (1 + soft)) / soft + 1));
        const o = i * 4;
        data[o] = rgb[0];
        data[o + 1] = rgb[1];
        data[o + 2] = rgb[2];
        data[o + 3] = Math.round(255 * alpha * k);
      }
      ctx.putImageData(img, 0, 0);
    };
    const layout = () => {
      const w = Math.max(1, Math.ceil(window.innerWidth / CELL));
      const h = Math.max(1, Math.ceil(window.innerHeight / CELL));
      el.width = w;
      el.height = h;
      img = ctx.createImageData(w, h);
      order = new Float32Array(w * h);
      const cx = w / 2, cy = h / 2, far = Math.hypot(cx, cy);
      for (let y = 0; y < h; y++) {
        for (let x = 0; x < w; x++) {
          const d = Math.hypot(x - cx, (y - cy) * 1.25) / far;
          order[y * w + x] = Math.min(1, d * 0.72 + Math.random() * 0.28);
        }
      }
      paint();
    };
    draw.current = paint;
    layout();
    window.addEventListener("resize", layout);
    return () => window.removeEventListener("resize", layout);
  }, [dark]);

  useEffect(() => {
    const target = cleared ? 1 : 0;
    const from = progress.current;
    if (from === target) return;
    const ms = (cleared ? CLEAR_MS : RETURN_MS) * Math.abs(target - from);
    const start = performance.now();
    let raf = 0;
    const step = (now: number) => {
      const t = Math.min(1, (now - start) / ms);
      const eased = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
      progress.current = from + (target - from) * eased;
      draw.current();
      if (t < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [cleared]);

  // Scaled up smoothly from the small cell grid, so the grain has soft edges.
  return <canvas ref={ref} style={{ position: "absolute", inset: 0, width: "100%", height: "100%" }} />;
}

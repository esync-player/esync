import { Box, Portal, Typography } from "@mui/material";
import StarIcon from "@mui/icons-material/Star";
import StarBorderIcon from "@mui/icons-material/StarBorder";
import { useRef, useState } from "react";

const HOLD_MS = 280;
/** Finger movement that turns a press into a slide (or, up and down, a scroll). */
const SLOP_PX = 12;

type Press = {
  x: number; y: number; timer: number; sliding: boolean; stars: number;
  /** The rating and song when the finger went down: the song can change mid-press. */
  base: number; commit: (v: number) => void;
};

/**
 * Phone stars: tap a star to give that many (tap the current rating again to
 * clear it). Hold or slide along them and the rating follows the finger, with
 * a big star in the middle of the screen showing the number; sliding off the
 * left end clears it, and letting go sets it.
 */
export default function StarSlider({ value, onChange, size = 26 }: { value: number; onChange: (v: number) => void; size?: number }) {
  const [sliding, setSliding] = useState<number | null>(null);
  const start = useRef<Press | null>(null);

  const tick = (ms = 12) => { try { navigator.vibrate?.(ms); } catch { /* no vibration */ } };

  /** The star under the finger: 1 to 5, or 0 left of the first one. */
  const starAt = (el: Element, x: number) => {
    const r = el.getBoundingClientRect();
    return Math.max(0, Math.min(5, Math.floor(((x - r.left) / r.width) * 5) + 1));
  };

  const slide = (s: Press) => {
    window.clearTimeout(s.timer);
    s.sliding = true;
    setSliding(s.stars);
    tick(30);
  };

  const down = (e: React.PointerEvent) => {
    e.stopPropagation();
    if (start.current) return; // A second finger doesn't restart it.
    e.currentTarget.setPointerCapture(e.pointerId);
    const s: Press = { x: e.clientX, y: e.clientY, timer: 0, sliding: false, stars: Math.max(1, starAt(e.currentTarget, e.clientX)), base: value, commit: onChange };
    s.timer = window.setTimeout(() => slide(s), HOLD_MS);
    start.current = s;
  };

  const move = (e: React.PointerEvent) => {
    const s = start.current;
    if (!s) return;
    if (!s.sliding) {
      if (Math.abs(e.clientY - s.y) > SLOP_PX) { cancel(); return; }
      if (Math.abs(e.clientX - s.x) <= SLOP_PX) return;
      slide(s);
    }
    const v = starAt(e.currentTarget, e.clientX);
    if (v !== s.stars) { s.stars = v; tick(); setSliding(v); }
  };

  const up = (e: React.PointerEvent) => {
    e.stopPropagation();
    const s = start.current;
    if (!s) return;
    cancel();
    if (!s.sliding) {
      s.commit(s.stars === s.base ? 0 : s.stars);
      tick();
    } else if (s.stars !== s.base) s.commit(s.stars);
  };

  const cancel = () => {
    if (start.current) window.clearTimeout(start.current.timer);
    start.current = null;
    setSliding(null);
  };

  const shown = sliding ?? value;
  return (
    <>
      <Box
        role="slider" aria-label="Stars" aria-valuemin={0} aria-valuemax={5} aria-valuenow={value}
        onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={cancel}
        onClick={(e) => e.stopPropagation()} onContextMenu={(e) => e.preventDefault()}
        sx={{ display: "inline-flex", alignItems: "center", lineHeight: 0, touchAction: "none", userSelect: "none", WebkitTouchCallout: "none", py: 0.5, cursor: "pointer" }}
      >
        {[1, 2, 3, 4, 5].map((n) => {
          const on = n <= shown;
          const Icon = on ? StarIcon : StarBorderIcon;
          return <Icon key={n} sx={{ boxSizing: "content-box", px: "5px", fontSize: size, color: on ? "#FFC107" : "text.disabled", opacity: on ? 1 : 0.6 }} />;
        })}
      </Box>
      {sliding !== null && (
        <Portal>
          <Box sx={{ position: "fixed", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", pointerEvents: "none", zIndex: 2000, bgcolor: "rgba(0,0,0,0.35)" }}>
            <Box sx={{ position: "relative", width: 220, height: 220, display: "flex", alignItems: "center", justifyContent: "center" }}>
              <StarIcon sx={{ position: "absolute", fontSize: 220, color: sliding > 0 ? "#FFC107" : "grey.600" }} />
              <Typography sx={{ position: "relative", fontSize: 64, fontWeight: 800, color: "#000", mt: 1.5 }}>{sliding}</Typography>
            </Box>
          </Box>
        </Portal>
      )}
    </>
  );
}

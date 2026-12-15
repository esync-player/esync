import { Box, Portal, Typography } from "@mui/material";
import StarIcon from "@mui/icons-material/Star";
import StarBorderIcon from "@mui/icons-material/StarBorder";
import { useRef, useState } from "react";

const HOLD_MS = 280;
const STEP_PX = 32;

/**
 * Phone stars you can use without looking: a tap gives five stars (or clears
 * them when there are five already). Hold, then slide left or right: a big
 * star in the middle of the screen shows the number, the phone ticks at each
 * step, and letting go sets it.
 */
export default function StarSlider({ value, onChange, size = 26 }: { value: number; onChange: (v: number) => void; size?: number }) {
  const [sliding, setSliding] = useState<number | null>(null);
  const start = useRef<{ x: number; timer: number; held: boolean; base: number } | null>(null);

  const tick = () => { try { navigator.vibrate?.(12); } catch { /* no vibration */ } };

  const down = (e: React.PointerEvent) => {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    const s = { x: e.clientX, held: false, base: value, timer: 0 };
    s.timer = window.setTimeout(() => {
      s.held = true;
      setSliding(value);
      try { navigator.vibrate?.(30); } catch { /* no vibration */ }
    }, HOLD_MS);
    start.current = s;
  };

  const move = (e: React.PointerEvent) => {
    const s = start.current;
    if (!s) return;
    if (!s.held) {
      // Moving before the hold is a scroll or a swipe, not a rating.
      if (Math.abs(e.clientX - s.x) > 12) { window.clearTimeout(s.timer); start.current = null; }
      return;
    }
    const v = Math.max(0, Math.min(5, s.base + Math.round((e.clientX - s.x) / STEP_PX)));
    if (v !== sliding) { tick(); setSliding(v); }
  };

  const up = (e: React.PointerEvent) => {
    e.stopPropagation();
    const s = start.current;
    start.current = null;
    if (!s) return;
    window.clearTimeout(s.timer);
    if (s.held) {
      if (sliding !== null && sliding !== value) onChange(sliding);
      setSliding(null);
    } else {
      onChange(value >= 5 ? 0 : 5);
      tick();
    }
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
          return <Icon key={n} sx={{ fontSize: size, color: on ? "#FFC107" : "text.disabled", opacity: on ? 1 : 0.6 }} />;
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

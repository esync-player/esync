// The eSync button in the main window's corner. Pointing at it grows gear
// teeth out of the "e" and slides out a tray with eSync's other windows;
// clicking the "e" opens Settings.
import { useCallback, useEffect, useRef, useState } from "react";
import { Box, ButtonBase } from "@mui/material";
import { MARK_PATH } from "../components/BrandMark";
import { byTouch } from "../platform";
import { useSkin } from "../Shell";
import { SURFACES } from "../skins/surfaces";
import { LineIcon } from "./TitleStrip";
import { useOpenWins, WinId } from "./windows";

const ITEMS: { id: WinId; label: string; icon: string }[] = [
  { id: "set", label: "Settings", icon: "M4 7h9M17 7h3M4 17h3M11 17h9M13 7a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7 17a2 2 0 1 0 4 0a2 2 0 1 0-4 0" },
  { id: "vis", label: "Visualizer", icon: "M4 10v4M8 6v12M12 3v18M16 7v10M20 10v4" },
  { id: "rip", label: "Rip CD", icon: "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0" },
  { id: "ipod", label: "iPod", icon: "M8 2.500h8a2 2 0 0 1 2 2v15a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2v-15a2 2 0 0 1 2-2zM8.500 5.500h7v4h-7zM8.800 15.500a3.200 3.200 0 1 0 6.400 0a3.200 3.200 0 1 0-6.400 0" },
  { id: "skin", label: "Skins", icon: "M12 3a9 9 0 1 0 0 18c1.500 0 2-1 1.500-2.200-.600-1.500.300-2.800 2-2.800H18a3 3 0 0 0 3-3c0-5.500-4-10-9-10zM7.500 12h.01M9.500 8h.01M14 7.500h.01M17 11h.01" },
  { id: "mini", label: "Mini", icon: "M3 5h18v14H3zM12 12h6v4h-6z" },
];

/** The badge, and the strip of the tray that runs behind it. */
const BADGE = 82;
const FIRST_W = 122;
const ITEM_W = 76;
/** The menu stays a moment after the pointer leaves, so a slip doesn't close it. */
const LINGER_MS = 280;

// The mark's outline: only the outer rim is redrawn, everything from its
// open end inward stays as in MARK_PATH.
const RIM_FROM = 11.07;
const RIM_SPAN = 347.38;
const TAIL = MARK_PATH.slice(MARK_PATH.indexOf("L350.40,336.40"));
const TEETH = 11;

function gearPath(height: number, turn: number): string {
  let d = "";
  for (let i = 0; i <= 230; i++) {
    const k = i / 230;
    const deg = RIM_FROM - RIM_SPAN * k;
    // Teeth shrink to nothing at the ends of the rim, where the e opens.
    const edge = Math.min(1, (Math.min(k, 1 - k) * RIM_SPAN) / 5);
    const tooth = Math.max(-1, Math.min(1, Math.cos(((deg * Math.PI) / 180 - turn) * TEETH) * 2.4));
    const r = 200 + height * edge * (tooth * 21 + 11);
    const a = (deg * Math.PI) / 180;
    d += `${i ? "L" : "M"}${(256 + r * Math.cos(a)).toFixed(1)},${(256 + r * Math.sin(a)).toFixed(1)}`;
  }
  return `${d}L439.13,336.40${TAIL}`;
}

/** Springs the teeth out and turns them while `on`; draws straight to the path, off React's back. */
function useGear(on: boolean) {
  const path = useRef<SVGPathElement>(null);
  const s = useRef({ h: 0, v: 0, turn: 0, speed: 0, raf: 0, on: false });
  const run = useCallback(() => {
    const g = s.current;
    if (g.raf) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      path.current?.setAttribute("d", g.on ? gearPath(1, 0) : MARK_PATH);
      return;
    }
    let last = performance.now();
    const frame = (now: number) => {
      const dt = Math.min(0.033, (now - last) / 1000);
      last = now;
      g.v += (((g.on ? 1 : 0) - g.h) * 190 - g.v * 15) * dt;
      g.h = Math.max(-0.05, g.h + g.v * dt);
      g.speed += ((g.on ? 0.9 : 0) - g.speed) * Math.min(1, dt * 4);
      g.turn += g.speed * dt;
      if (!g.on && Math.abs(g.h) < 0.004 && Math.abs(g.v) < 0.02) {
        g.h = 0;
        g.raf = 0;
        path.current?.setAttribute("d", MARK_PATH);
        return;
      }
      path.current?.setAttribute("d", gearPath(g.h, g.turn));
      g.raf = requestAnimationFrame(frame);
    };
    g.raf = requestAnimationFrame(frame);
  }, []);
  useEffect(() => {
    s.current.on = on;
    // It starts with a spin.
    if (on) s.current.speed = 6;
    if (on || s.current.raf || s.current.h) run();
  }, [on, run]);
  useEffect(() => () => {
    cancelAnimationFrame(s.current.raf);
    s.current.raf = 0;
  }, []);
  return path;
}

export default function EMenu({ hidden, onPick }: {
  /** Windows left out of the tray (the iPod, for someone without one). */
  hidden?: WinId[];
  /** Open a window, or close it when it's open. */
  onPick: (id: WinId, open: boolean) => void;
}) {
  const open = useOpenWins();
  const [out, setOut] = useState(false);
  const [over, setOver] = useState<WinId | null>(null);
  const timer = useRef(0);
  const gear = useGear(out);
  const sewn = SURFACES[useSkin().tex].sewn;
  const enter = () => {
    window.clearTimeout(timer.current);
    setOut(true);
  };
  const leave = () => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      setOut(false);
      setOver(null);
    }, LINGER_MS);
  };
  useEffect(() => () => window.clearTimeout(timer.current), []);

  // A finger can't point: tapping the "e" opens the tray (Settings is its
  // first button), and tapping it again or anywhere else closes it.
  const box = useRef<HTMLDivElement>(null);
  const touched = useRef<{ wasOut: boolean } | null>(null);
  useEffect(() => {
    if (!out) return;
    const away = (e: PointerEvent) => {
      if (!byTouch(e) || box.current?.contains(e.target as Node)) return;
      setOut(false);
      setOver(null);
    };
    document.addEventListener("pointerdown", away, true);
    return () => document.removeEventListener("pointerdown", away, true);
  }, [out]);
  const mouse = (f: () => void) => (e: React.PointerEvent) => { if (!byTouch(e)) f(); };

  const items = ITEMS.filter((i) => !hidden?.includes(i.id));
  const width = FIRST_W + (items.length - 1) * ITEM_W + 2;
  // Settings (what clicking the "e" does) is lit until another window is
  // open or under the pointer.
  const other = items.some((i) => i.id !== "set" && (open.has(i.id) || over === i.id));

  return (
    <Box ref={box} data-nodrag onPointerEnter={mouse(enter)} onPointerLeave={mouse(leave)} onFocus={enter} onBlur={leave}
      onPointerDownCapture={(e: React.PointerEvent) => { 
        // (Only the first of a tap's two events knows how the tray was.)
        if (e.pointerType === "touch") touched.current = { wasOut: out };
        else if (!byTouch(e)) touched.current = null;
      }}
      sx={{ position: "absolute", left: 0, top: 0, zIndex: 20, height: 87, width: out ? 43 + width + 10 : 87 }}>
      <Box component="nav" aria-label="eSync windows"
        sx={{ position: "absolute", left: 43, top: 3, height: BADGE, overflow: "hidden", bgcolor: "var(--solid)", backgroundImage: "var(--tex)", border: "1px solid var(--line2)", borderRadius: "0 var(--r) var(--r) 0",
          boxShadow: "0 14px 30px rgba(0,0,0,.4)", width: out ? width : 0, visibility: out ? "visible" : "hidden",
          transition: out ? "width .42s cubic-bezier(.2,1.15,.35,1)" : "width .24s ease-in, visibility 0s .24s",
          "@media (prefers-reduced-motion: reduce)": { transition: "none", "& *": { transition: "none !important" } } }}>
        <Box sx={{ display: "flex", width: "max-content", transform: out ? "none" : "translateX(-300px)", transition: out ? "transform .46s cubic-bezier(.2,1.15,.35,1)" : "transform .24s ease-in" }}>
          {items.map((it, i) => {
            const isOpen = open.has(it.id);
            const lit = isOpen || over === it.id || (it.id === "set" && !other);
            const first = it.id === "set";
            const wait = out ? 70 + i * 45 : 0;
            return (
              <ButtonBase key={it.id} aria-pressed={isOpen} onPointerEnter={mouse(() => setOver(it.id))} onPointerLeave={mouse(() => setOver(null))} onFocus={() => setOver(it.id)}
                onClick={() => {
                  onPick(it.id, isOpen);
                  if (touched.current) { setOut(false); setOver(null); }
                }}
                sx={{ position: "relative", width: first ? FIRST_W : ITEM_W, pl: first ? "42px" : 0, height: 80, flexShrink: 0, flexDirection: "column", gap: "6px", fontSize: 11.5, fontWeight: 600,
                  bgcolor: lit ? "var(--acc)" : "transparent", color: lit ? "var(--onacc)" : "text.primary",
                  opacity: first || out ? 1 : 0, transform: first || out ? "none" : "scale(.6)",
                  transition: `background-color .16s, color .16s${first ? "" : `, opacity .2s ${wait}ms, transform .32s cubic-bezier(.2,1.5,.4,1) ${wait}ms`}` }}>
                <LineIcon d={it.icon} size={23} />
                {it.label}
                {isOpen && <Box component="span" sx={{ position: "absolute", left: 0, right: 0, bottom: 0, height: 3, bgcolor: "var(--onacc)" }} />}
              </ButtonBase>
            );
          })}
        </Box>
      </Box>
      <ButtonBase aria-label="Settings" onPointerEnter={() => setOver(null)}
        onClick={() => {
          const t = touched.current;
          touched.current = null;
          if (!t) return onPick("set", false);
          window.clearTimeout(timer.current);
          setOut(!t.wasOut);
          setOver(null);
        }}
        sx={{ position: "absolute", left: "2.5px", top: "2.5px", width: BADGE, height: BADGE, borderRadius: "50%", color: "var(--mark)", "&.Mui-focusVisible": { outline: "2px solid var(--acct)", outlineOffset: 1 } }}>
        {/* The circle and the "e" are one drawing, so they can't drift apart. */}
        <svg viewBox="-4 -4 520 520" width={BADGE} height={BADGE} aria-hidden style={{ display: "block" }}>
          <circle cx="256" cy="256" r="256" fill="var(--bg)" stroke="var(--line2)" strokeWidth="6" />
          {sewn && (
            <>
              {/* Satin stitch: slanted threads, each lit along one side. */}
              <pattern id="es-satin" width="24" height="24" patternUnits="userSpaceOnUse" patternTransform="rotate(-38)">
                <rect width="24" height="24" fill="currentColor" />
                <rect width="24" height="7" fill="#fff" opacity=".3" />
                <rect y="18" width="24" height="6" fill="#000" opacity=".4" />
              </pattern>
              <circle cx="256" cy="256" r="236" fill="none" stroke="currentColor" strokeWidth="9" strokeDasharray="25 16.2" strokeLinecap="round" opacity=".75" />
            </>
          )}
          <path ref={gear} fill={sewn ? "url(#es-satin)" : "currentColor"} d={MARK_PATH} />
        </svg>
      </ButtonBase>
    </Box>
  );
}

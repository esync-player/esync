// The living panels of one window: a canvas between the visualizer and the
// words (see skins/living.ts). It finds the panels by their `data-live`
// mark, so they can be resized freely.
import { useEffect, useRef } from "react";
import { Box } from "@mui/material";
import { Living, Moment, Rect } from "../skins/living";
import { Skin } from "../skins/skin";
import { heard } from "../vis/pulse";

const FPS = 30;
/** No more canvas pixels than this, however big the screen. */
const MAX_PIXELS = 2.4e6;
/** How long it keeps moving after the pointer does, with no music. */
const SETTLE_MS = 1600;

export default function LiveFrame({ skin, room, playing, hidden = false }: { skin: Skin; /** Space between the panels. */ room: number; playing: boolean; hidden?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const live = useRef({ skin, room, playing, hidden });
  live.current = { skin, room, playing, hidden };
  const wake = useRef<() => void>(() => {});
  useEffect(() => wake.current(), [skin, room, playing, hidden]);

  useEffect(() => {
    const el = canvas.current!;
    let living: Living;
    try {
      living = new Living(el);
    } catch (e) {
      console.error(e);
      return;
    }
    const still = window.matchMedia("(prefers-reduced-motion: reduce)");
    const m: Moment = { t: 0, flow: 0, audio: { sub: 0, mid: 0, high: 0, kick: 0 }, pointer: { x: 0, y: 0, on: 0 } };
    let target = { x: 0, y: 0, on: 0 };
    let raf = 0, last = 0, until = performance.now() + SETTLE_MS;

    const frame = (now: number) => {
      raf = 0;
      const { skin: s, playing: music, hidden: away } = live.current;
      if (away || document.hidden) return;
      const moving = !still.matches && music;
      if (moving || now < until) raf = requestAnimationFrame(frame);
      if (now - last < 1000 / FPS - 4) return;
      const dt = Math.min(0.1, last ? (now - last) / 1000 : 0);
      last = now;
      const a = music ? heard() : null;
      const ease = 1 - Math.exp(-dt * 9);
      m.audio.sub += ((a?.sub ?? 0) - m.audio.sub) * ease;
      m.audio.mid += ((a?.mid ?? 0) - m.audio.mid) * ease;
      m.audio.high += ((a?.high ?? 0) - m.audio.high) * ease;
      m.audio.kick = Math.max(a?.kick ?? 0, m.audio.kick * Math.exp(-dt * 6));
      if (!still.matches) {
        m.t += dt;
        m.flow += dt * (0.55 + m.audio.sub * 1.1 + m.audio.kick * 0.9);
        const p = m.pointer, k = 1 - Math.exp(-dt * 8);
        if (p.on < 0.02) { p.x = target.x; p.y = target.y; }
        p.x += (target.x - p.x) * k;
        p.y += (target.y - p.y) * k;
        p.on += (target.on - p.on) * k;
      }
      const w = window.innerWidth, h = window.innerHeight;
      const rects: Rect[] = [...document.querySelectorAll("[data-live]")].map((e) => {
        const r = e.getBoundingClientRect();
        return { x: r.left, y: r.top, w: r.width, h: r.height };
      }).filter((r) => r.w > 0 && r.h > 0);
      const px = Math.min(window.devicePixelRatio || 1, Math.sqrt(MAX_PIXELS / (w * h)));
      living.draw(s, w, h, px, live.current.room, rects, m);
    };
    const go = () => {
      until = performance.now() + SETTLE_MS;
      if (!raf) raf = requestAnimationFrame(frame);
    };
    wake.current = go;
    go();

    const move = (e: PointerEvent) => { target = { x: e.clientX, y: e.clientY, on: 1 }; go(); };
    const leave = () => { target = { ...target, on: 0 }; go(); };
    const lost = (e: Event) => e.preventDefault();
    const restored = () => { living.forget(); go(); };
    const sizes = new ResizeObserver(go);
    sizes.observe(document.documentElement);
    document.querySelectorAll("[data-live]").forEach((e) => sizes.observe(e));
    window.addEventListener("pointermove", move);
    document.documentElement.addEventListener("pointerleave", leave);
    document.addEventListener("visibilitychange", go);
    el.addEventListener("webglcontextlost", lost);
    el.addEventListener("webglcontextrestored", restored);
    return () => {
      cancelAnimationFrame(raf);
      wake.current = () => {};
      sizes.disconnect();
      window.removeEventListener("pointermove", move);
      document.documentElement.removeEventListener("pointerleave", leave);
      document.removeEventListener("visibilitychange", go);
      el.removeEventListener("webglcontextlost", lost);
      el.removeEventListener("webglcontextrestored", restored);
    };
  }, []);

  return <Box component="canvas" ref={canvas} aria-hidden sx={{ position: "fixed", inset: 0, zIndex: 0, width: "100%", height: "100%", pointerEvents: "none" }} />;
}

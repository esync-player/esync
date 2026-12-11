// MilkDrop (via butterchurn) driven by the exact audio the player is
// sending to the device.
import { useEffect, useRef, useState } from "react";
import { Box, Typography } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { loadVisPrefs, saveVisPrefs } from "./prefs";

export type VisControl =
  | { action: "next" }
  | { action: "prev" }
  | { action: "random" }
  | { action: "select"; name: string }
  | { action: "lock"; locked: boolean }
  | { action: "toggle-lock" }
  | { action: "toggle-fav" };

export interface VisPresetInfo {
  name: string;
  locked: boolean;
  names: string[];
}

let presetCache: Record<string, object> | null = null;

/** Every preset pack butterchurn ships (about 450 presets). */
export async function loadPresets(): Promise<Record<string, object>> {
  if (presetCache) return presetCache;
  const packs = await Promise.all([
    import("butterchurn-presets"),
    import("butterchurn-presets/lib/butterchurnPresetsExtra.min.js"),
    import("butterchurn-presets/lib/butterchurnPresetsExtra2.min.js"),
    import("butterchurn-presets/lib/butterchurnPresetsMD1.min.js"),
  ]);
  const all: Record<string, object> = {};
  for (const m of packs) {
    const pack = (m as { default?: { getPresets(): Record<string, object> } }).default ?? (m as unknown as { getPresets(): Record<string, object> });
    Object.assign(all, pack.getPresets());
  }
  presetCache = all;
  return all;
}

export interface VisCanvasProps {
  showName?: boolean;
  /** "tv": the canvas streamed to the TV. While one runs it picks the
   *  presets and every other canvas follows it. */
  role?: "normal" | "tv";
  /** Fixed drawing size in pixels (else the box size). */
  fixedSize?: { w: number; h: number };
  /** Overrides the lead preference (ms). */
  leadMs?: number;
  /** Called right after each frame is drawn, with the preset label to show
   *  (or null). */
  onFrame?: (canvas: HTMLCanvasElement, label: string | null) => void;
}

export default function VisCanvas({ showName = true, role = "normal", fixedSize, leadMs, onFrame }: VisCanvasProps) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [label, setLabel] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  // Read by the render loop without restarting it.
  const live = useRef({ leadMs, onFrame, label: null as string | null });
  live.current.leadMs = leadMs;
  live.current.onFrame = onFrame;

  useEffect(() => {
    let alive = true;
    let raf = 0;
    let timer = 0;
    let labelTimer = 0;
    const unlisten: Promise<() => void>[] = [];
    const ctx = new AudioContext();
    // Reading localStorage every frame is cheap, but cache it for a second.
    let cached = loadVisPrefs();
    let cachedAt = 0;
    const loadPrefsCached = () => {
      const now = performance.now();
      if (now - cachedAt > 1000) {
        cached = loadVisPrefs();
        cachedAt = now;
      }
      return cached;
    };
    const cleanup: (() => void)[] = [];

    (async () => {
      const [{ default: butterchurn }, presets] = await Promise.all([import("butterchurn"), loadPresets()]);
      if (!alive || !canvas.current || !box.current) return;
      const names = Object.keys(presets).sort((a, b) => a.localeCompare(b));
      const el = canvas.current;
      let scale = loadVisPrefs().renderScale;
      const size = () => {
        if (fixedSize) return { w: fixedSize.w, h: fixedSize.h };
        const r = box.current!.getBoundingClientRect();
        const dpr = window.devicePixelRatio || 1;
        const w = Math.max(1, Math.round(r.width * dpr * scale));
        const h = Math.max(1, Math.round(r.height * dpr * scale));
        return { w, h };
      };
      let { w, h } = size();
      el.width = w;
      el.height = h;
      let viz;
      try {
        viz = butterchurn.createVisualizer(ctx, el, { width: w, height: h, pixelRatio: 1, textureRatio: 1 });
      } catch (e) {
        setFailed(`The visualizer couldn't start: ${e}`);
        return;
      }
      const ro = new ResizeObserver(() => {
        scale = loadVisPrefs().renderScale;
        ({ w, h } = size());
        el.width = w;
        el.height = h;
        viz.setRendererSize(w, h);
      });
      ro.observe(box.current);

      // Preset choice: history for Previous, favourites, auto-change.
      const history: string[] = [];
      let current = "";
      let locked = false;
      let changedAt = performance.now();
      // Another canvas (the TV's) is choosing presets: follow it.
      let following = false;
      if (role !== "tv") {
        const follow = (active: boolean) => {
          if (active && !following) emit("vis-hello"); // ask the TV what it shows
          following = active;
        };
        invoke<{ active: boolean }>("tv_status").then((s) => follow(s.active)).catch(() => {});
        unlisten.push(listen<{ active: boolean }>("tv-status", (e) => follow(e.payload.active)));
      }
      const pool = () => {
        const p = loadVisPrefs();
        const favs = p.favorites.filter((f) => f in presets);
        return p.favoritesOnly && favs.length ? favs : names;
      };
      const announce = () => {
        const info: VisPresetInfo = { name: current, locked, names };
        emit("vis-preset", info);
      };
      const select = (name: string, blend: number, remember = true) => {
        if (!(name in presets)) return;
        if (remember && current) history.push(current);
        if (history.length > 100) history.shift();
        current = name;
        viz.loadPreset(presets[name], blend);
        changedAt = performance.now();
        const p = loadVisPrefs();
        saveVisPrefs({ ...p, lastPreset: name });
        setLabel(name);
        live.current.label = name;
        window.clearTimeout(labelTimer);
        labelTimer = window.setTimeout(() => {
          setLabel(null);
          live.current.label = null;
        }, 4000);
        if (!following) announce();
      };
      const random = (blend: number) => {
        const p = pool();
        let n = p[Math.floor(Math.random() * p.length)];
        if (p.length > 1) while (n === current) n = p[Math.floor(Math.random() * p.length)];
        select(n, blend);
      };
      const blend = () => loadVisPrefs().blendSeconds;
      const last = loadVisPrefs().lastPreset;
      if (last && last in presets) select(last, 0, false);
      else random(0);

      unlisten.push(
        listen<VisControl>("vis-control", (e) => {
          const c = e.payload;
          if (following) return;
          if (c.action === "next" || c.action === "random") random(blend());
          else if (c.action === "prev") {
            const p = history.pop();
            if (p) select(p, blend(), false);
          } else if (c.action === "select") select(c.name, blend());
          else if (c.action === "lock" || c.action === "toggle-lock") {
            locked = c.action === "lock" ? c.locked : !locked;
            announce();
          } else if (c.action === "toggle-fav" && current) {
            const p = loadVisPrefs();
            const favorites = p.favorites.includes(current) ? p.favorites.filter((f) => f !== current) : [...p.favorites, current];
            saveVisPrefs({ ...p, favorites });
            setLabel(`${current} ${favorites.includes(current) ? "★" : "☆"}`);
            live.current.label = `${current}  ${favorites.includes(current) ? "★ favorite" : "☆ not a favorite"}`;
            window.clearTimeout(labelTimer);
            labelTimer = window.setTimeout(() => {
              setLabel(null);
              live.current.label = null;
            }, 3000);
          }
        }),
        listen("vis-hello", () => {
          if (!following) announce();
        }),
        listen<VisPresetInfo>("vis-preset", (e) => {
          // Follow the TV's choice.
          if (following && e.payload.name !== current) select(e.payload.name, blend());
        }),
      );

      // Render loop: one audio request in flight at a time.
      const L = new Uint8Array(1024);
      const R = new Uint8Array(1024);
      const M = new Uint8Array(1024);
      let pending = false;
      const fetchAudio = () => {
        if (pending) return;
        pending = true;
        invoke<ArrayBuffer>("vis_audio", { leadMs: live.current.leadMs ?? loadPrefsCached().leadMs })
          .then((buf) => {
            const b = new Uint8Array(buf);
            if (b.length >= 2048) {
              L.set(b.subarray(0, 1024));
              R.set(b.subarray(1024, 2048));
              for (let i = 0; i < 1024; i++) M[i] = (L[i] + R[i]) >> 1;
            }
          })
          .catch(() => {})
          .finally(() => {
            pending = false;
          });
      };
      const frame = () => {
        if (!alive) return;
        fetchAudio();
        const p = loadPrefsCached();
        if (!following && !locked && p.autoSeconds > 0 && performance.now() - changedAt > p.autoSeconds * 1000) random(p.blendSeconds);
        viz.render({ audioLevels: { timeByteArray: M, timeByteArrayL: L, timeByteArrayR: R } });
        live.current.onFrame?.(el, live.current.label);
        next();
      };
      // The TV renderer lives in an off-screen window, where the browser
      // pauses requestAnimationFrame: drive it with a 60 Hz timer instead.
      let due = performance.now();
      const next = () => {
        if (role === "tv") {
          due += 1000 / 60;
          const now = performance.now();
          if (due < now - 100) due = now; // fell far behind: don't burst
          timer = window.setTimeout(frame, Math.max(0, due - now));
        } else raf = requestAnimationFrame(frame);
      };
      next();
      cleanup.push(() => ro.disconnect());
    })().catch((e) => setFailed(String(e)));

    return () => {
      alive = false;
      cancelAnimationFrame(raf);
      window.clearTimeout(timer);
      window.clearTimeout(labelTimer);
      cleanup.forEach((f) => f());
      unlisten.forEach((p) => p.then((f) => f()));
      ctx.close();
    };
  }, []);

  return (
    <Box ref={box} sx={{ position: "relative", width: "100%", height: "100%", bgcolor: "#000", overflow: "hidden" }}>
      <canvas ref={canvas} style={{ width: "100%", height: "100%", display: "block" }} />
      {showName && label && (
        <Typography sx={{ position: "absolute", left: 16, bottom: 12, color: "#fff", textShadow: "0 1px 4px #000", fontSize: 14, opacity: 0.85, pointerEvents: "none" }}>
          {label}
        </Typography>
      )}
      {failed && <Typography sx={{ position: "absolute", inset: 0, display: "grid", placeItems: "center", color: "#fff" }}>{failed}</Typography>}
    </Box>
  );
}

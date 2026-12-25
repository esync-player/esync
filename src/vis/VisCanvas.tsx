// eSync's own visualizers, driven by the exact audio the player is sending
// to the device.
import { useEffect, useRef, useState } from "react";
import { Box, Typography } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { loadVisPrefs, saveVisPrefs } from "./prefs";
import { ORIGINALS, OriginalRenderer, isOriginal } from "./originals";
import { sendKeys } from "./keyboard";
import { isPhone } from "../platform";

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

export interface VisCanvasProps {
  showName?: boolean;
  /** "tv": the canvas streamed to the TV. While one runs it picks the
   *  visualizers and every other canvas follows it. "follow": a second look at
   *  the visualizer (the small preview, the mini player), which shows what
   *  the main one shows, and picks visualizers itself only when it's alone. */
  role?: "normal" | "tv" | "follow";
  /** Fixed drawing size in pixels (else the box size). */
  fixedSize?: { w: number; h: number };
  /** Overrides the lead preference (ms). */
  leadMs?: number;
  /** Called right after each frame is drawn, with the name to show
   *  (or null). */
  onFrame?: (canvas: HTMLCanvasElement, label: string | null) => void;
  /** "low": the phone's background behind the menus, drawn small (about a
   *  quarter of the pixels) and only `fps` times a second. "full": the
   *  visualizer itself. Can change while it runs. */
  power?: "full" | "low";
  /** Frames a second in "low" power. */
  fps?: number;
  /** Low power draws this fraction of the pixels each way. */
  detail?: number;
  /** Stop drawing (nothing playing); the last frame stays. */
  paused?: boolean;
  /** While paused, still move to the next visualizer when it's time (this
   *  canvas can't be seen, but others follow it). */
  changing?: boolean;
  /** Start with this one, and stay on it until another is picked (a skin's own). */
  own?: string;
}

/** How canvases in different windows find out who is choosing the visualizer. */
interface Lead {
  id: string;
  /** "normal" outranks "follow". */
  rank: number;
  drawing: boolean;
}
const LEAD_EVERY_MS = 1000;
const LEAD_GONE_MS = 2600;

export default function VisCanvas({ showName = true, role = "normal", fixedSize, leadMs, onFrame, power = "full", fps = 15, detail = 0.5, paused = false, changing = false, own }: VisCanvasProps) {
  const box = useRef<HTMLDivElement>(null);
  // The visualizers draw into this canvas (their own WebGL2 context).
  const origCanvas = useRef<HTMLCanvasElement>(null);
  const [label, setLabel] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  // Read by the render loop without restarting it.
  const live = useRef({ leadMs, onFrame, label: null as string | null, power, fps, paused, changing, own, resize: null as (() => void) | null, toOwn: null as (() => void) | null });
  live.current.leadMs = leadMs;
  live.current.onFrame = onFrame;
  live.current.fps = fps;
  live.current.paused = paused;
  live.current.changing = changing;
  live.current.own = own;
  useEffect(() => { live.current.toOwn?.(); }, [own]);
  // Power changes the drawing size: resize once it's running.
  useEffect(() => {
    live.current.power = power;
    live.current.resize?.();
  }, [power]);

  useEffect(() => {
    let alive = true;
    let raf = 0;
    let timer = 0;
    let labelTimer = 0;
    const unlisten: Promise<() => void>[] = [];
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
      if (!alive || !origCanvas.current || !box.current) return;
      // Every visualizer by name (the value is unused: kept so lookups read `name in presets`).
      const presets: Record<string, object> = {};
      for (const n of Object.keys(ORIGINALS)) presets[n] = {};
      const names = Object.keys(ORIGINALS);
      const origEl = origCanvas.current;
      let orig: OriginalRenderer | null = null;
      const lowTier = () => isPhone || live.current.power === "low";
      let scale = live.current.power === "low" ? 1 : loadVisPrefs().renderScale;
      const size = () => {
        if (fixedSize) return { w: fixedSize.w, h: fixedSize.h };
        const r = box.current!.getBoundingClientRect();
        // Low power: half the page's own size, so a quarter of the pixels
        // (it sits dimmed behind the menus, where detail doesn't show).
        const dpr = live.current.power === "low" ? detail : window.devicePixelRatio || 1;
        const w = Math.max(1, Math.round(r.width * dpr * scale));
        const h = Math.max(1, Math.round(r.height * dpr * scale));
        return { w, h };
      };
      let { w, h } = size();
      origEl.width = w;
      origEl.height = h;
      const L = new Uint8Array(1024);
      const R = new Uint8Array(1024);
      const resize = () => {
        scale = live.current.power === "low" ? 1 : loadVisPrefs().renderScale;
        const next = size();
        if (next.w === w && next.h === h) return;
        ({ w, h } = next);
        if (orig) {
          orig.setMobile(lowTier());
          orig.resize(w, h);
        } else {
          origEl.width = w;
          origEl.height = h;
        }
      };
      live.current.resize = resize;
      const ro = new ResizeObserver(resize);
      ro.observe(box.current);

      // Which one shows: history for Previous, favourites, auto-change.
      const history: string[] = [];
      let current = "";
      let locked = false;
      let changedAt = performance.now();
      // Another canvas (the TV's) is choosing: follow it.
      let following = false;
      // Another canvas on this computer is: when it was last heard from.
      const me: Lead = { id: Math.random().toString(36).slice(2), rank: role === "follow" ? 1 : 2, drawing: false };
      let tvOn = false;
      let lead: (Lead & { at: number }) | null = null;
      if (role !== "tv") {
        const settle = () => {
          if (lead && performance.now() - lead.at > LEAD_GONE_MS) lead = null;
          const was = following;
          following = tvOn || !!lead;
          if (following && !was) emit("vis-hello"); // ask what it shows
          if (!following && was) announce();
        };
        const follow = (active: boolean) => {
          tvOn = active;
          settle();
        };
        // Assume there's a main one until it has had time to speak up.
        if (role === "follow") lead = { id: "", rank: 9, drawing: true, at: performance.now() };
        following = !!lead;
        const beat = window.setInterval(() => {
          settle();
          me.drawing = !live.current.paused;
          if (!lead && !isPhone) emit("vis-lead", me);
        }, LEAD_EVERY_MS);
        cleanup.push(() => window.clearInterval(beat));
        unlisten.push(listen<Lead>("vis-lead", (e) => {
          const l = e.payload;
          if (l.id === me.id || l.rank < me.rank || (l.rank === me.rank && l.id > me.id)) return;
          lead = { ...l, at: performance.now() };
          settle();
        }));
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
      const select = (name: string, _blend: number, remember = true) => {
        if (!isOriginal(name)) return;
        if (remember && current) history.push(current);
        if (history.length > 100) history.shift();
        current = name;
        try {
          if (!orig) {
            origEl.width = w;
            origEl.height = h;
            orig = new OriginalRenderer(origEl, lowTier());
            orig.onRestored = () => setFailed(null);
          }
          orig.select(name).then(() => setFailed(null)).catch((e) => setFailed(`${name} couldn't start: ${e}`));
        } catch (e) {
          setFailed(String(e));
        }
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
      const toOwn = (b: number) => {
        const o = live.current.own;
        if (o && !following && o !== current) select(o, b);
      };
      live.current.toOwn = () => toOwn(blend());
      const staying = () => locked || (!!current && current === live.current.own);
      const last = live.current.own ?? loadVisPrefs().lastPreset;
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
          // Follow the choice made there.
          if (following && e.payload.name !== current) select(e.payload.name, blend());
        }),
      );

      // Render loop: one audio request in flight at a time.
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
            }
          })
          .catch(() => {})
          .finally(() => {
            pending = false;
          });
      };
      const frame = () => {
        if (!alive) return;
        // Nothing playing, or the screen is off: draw nothing, check back
        // now and then.
        if (live.current.paused || document.hidden) {
          const { autoSeconds } = loadPrefsCached();
          if (live.current.changing && !following && !staying() && autoSeconds > 0 && performance.now() - changedAt > autoSeconds * 1000) random(0);
          timer = window.setTimeout(frame, 300);
          return;
        }
        fetchAudio();
        const p = loadPrefsCached();
        if (!following && !staying() && p.autoSeconds > 0 && performance.now() - changedAt > p.autoSeconds * 1000) random(p.blendSeconds);
        if (orig) {
          orig.render(L, R);
          // Its own keyboard show, if it has one. (The TV's picture runs ahead of the speakers.)
          if (p.keyboard && p.keyboardMatch && role !== "tv" && !(lead?.drawing && !tvOn) && !isPhone) {
            const o = orig;
            sendKeys((tag) => o.keys(tag));
          }
          live.current.onFrame?.(origEl, live.current.label);
        }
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
        } else if (live.current.power === "low") {
          timer = window.setTimeout(frame, 1000 / Math.max(5, live.current.fps));
        } else raf = requestAnimationFrame(frame);
      };
      next();
      cleanup.push(
        () => ro.disconnect(),
        () => orig?.dispose(),
        () => { live.current.resize = null; live.current.toOwn = null; },
      );
    })().catch((e) => setFailed(String(e)));

    return () => {
      alive = false;
      cancelAnimationFrame(raf);
      window.clearTimeout(timer);
      window.clearTimeout(labelTimer);
      cleanup.forEach((f) => f());
      unlisten.forEach((p) => p.then((f) => f()));
    };
  }, []);

  return (
    <Box ref={box} sx={{ position: "relative", width: "100%", height: "100%", bgcolor: "#000", overflow: "hidden" }}>
      <canvas ref={origCanvas} style={{ width: "100%", height: "100%", display: "block" }} />
      {showName && label && (
        <Typography sx={{ position: "absolute", left: 16, bottom: 12, color: "#fff", textShadow: "0 1px 4px #000", fontSize: 14, opacity: 0.85, pointerEvents: "none" }}>
          {label}
        </Typography>
      )}
      {failed && <Typography sx={{ position: "absolute", inset: 0, display: "grid", placeItems: "center", color: "#fff" }}>{failed}</Typography>}
    </Box>
  );
}

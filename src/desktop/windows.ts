// eSync's windows, from the page's side (src-tauri/src/windows.rs does the
// moving, snapping and remembering).
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { loadLayout } from "./layout";

export type ToolId = "vis" | "rip" | "ipod" | "set" | "skin";
export type WinId = ToolId | "mini";

/** The window colour, so a new window doesn't flash white. */
const bg = () => getComputedStyle(document.documentElement).getPropertyValue("--solid").trim() || null;

export const openWin = (id: ToolId) => invoke("win_open", { id, bg: bg() });
export const closeWin = (id: WinId) => invoke("win_close", { id });
export const reopenWins = () => invoke("win_reopen", { bg: bg() });
export const rollWin = (height: number | null) => invoke("win_roll", { height });
export const fillWin = () => invoke("win_fill");
export const minimizeWin = () => invoke("win_minimize");
export const showMain = () => invoke("win_main");
export const quit = () => invoke("win_quit");
export const openMini = (size: { w: number; h: number }, alone: boolean) => invoke("win_mini", { width: size.w, height: size.h, alone });
export const sizeMini = (size: { w: number; h: number }) => invoke("win_mini_size", { width: size.w, height: size.h });

/** Which of eSync's windows are open. */
export function useOpenWins(): Set<WinId> {
  const [open, setOpen] = useState<Set<WinId>>(new Set());
  useEffect(() => {
    const take = (v: { open: WinId[] }) => setOpen(new Set(v.open));
    const un = listen<{ open: WinId[] }>("windows-open", (e) => take(e.payload));
    invoke<{ open: WinId[] }>("win_list").then(take).catch(() => {});
    return () => { un.then((f) => f()); };
  }, []);
  return open;
}

/** The main window is hidden (the mini player stands in for it). */
export function useMainHidden(): boolean {
  const [hidden, setHidden] = useState(false);
  useEffect(() => {
    const un = listen<boolean>("main-hidden", (e) => setHidden(e.payload));
    return () => { un.then((f) => f()); };
  }, []);
  return hidden;
}

/** Drag the window by an element: spread the result on it. Its buttons keep working. */
export function useWinDrag() {
  const drag = useRef<{ x: number; y: number; at: { x: number; y: number }; moving: boolean; busy: boolean; again: boolean } | null>(null);
  const step = () => {
    const d = drag.current;
    if (!d) return;
    // One move at a time; the pointer's place is read when it runs.
    if (d.busy) {
      d.again = true;
      return;
    }
    d.busy = true;
    invoke("win_drag_move").catch(() => {}).finally(() => {
      d.busy = false;
      if (d.again) {
        d.again = false;
        step();
      }
    });
  };
  const end = () => {
    if (drag.current?.moving) invoke("win_drag_end").catch(() => {});
    drag.current = null;
  };
  return {
    onPointerDown: (e: React.PointerEvent) => {
      if (e.button !== 0 || (e.target as HTMLElement).closest("button, input, [data-nodrag]")) return;
      // Where it was picked up, as a share of the window.
      const at = { x: e.clientX / window.innerWidth, y: e.clientY / window.innerHeight };
      drag.current = { x: e.screenX, y: e.screenY, at, moving: false, busy: false, again: false };
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    onPointerMove: (e: React.PointerEvent) => {
      const d = drag.current;
      if (!d) return;
      if (!d.moving) {
        // A click (or double-click) isn't a drag.
        if (Math.hypot(e.screenX - d.x, e.screenY - d.y) < 4) return;
        d.moving = true;
        d.busy = true;
        const { snap, dock } = loadLayout();
        const el = e.currentTarget;
        invoke<boolean>("win_drag", { ...d.at, snap, dock }).then((system) => {
          if (!system || drag.current !== d) return;
          // The desktop moves the window from here, and keeps the pointer.
          drag.current = null;
          if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
        }).catch(() => {}).finally(() => { d.busy = false; step(); });
        return;
      }
      step();
    },
    onPointerUp: end,
    onPointerCancel: end,
    onLostPointerCapture: end,
  };
}

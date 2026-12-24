// How the listener has arranged eSync's windows on the computer: section
// sizes and window behaviour. Shared by every window (localStorage).
import { useEffect, useState } from "react";
import type { MiniShape } from "../skins/skin";

export interface Layout {
  /** Queue width and player height in the main window, in pixels. */
  queueW: number;
  playerH: number;
  /** What the main window's side section shows. */
  side: "queue" | "lyrics";
  /** Windows stick to each other and to the screen's edges. */
  snap: boolean;
  /** Windows stuck to the main window move with it. */
  dock: boolean;
  /** How bright the visualizer is behind the main window, in percent. */
  bright: number;
  /** The main window's X leaves the mini player instead of quitting. */
  closeToMini: boolean;
  /** Mini player shape; null = the one that goes with the skin. */
  mini: MiniShape | null;
}

export const QUEUE_W = 320;
export const PLAYER_H = 104;

const KEY = "rbsync.layout";
const EVENT = "esync-layout";
const DEFAULTS: Layout = { queueW: QUEUE_W, playerH: PLAYER_H, side: "queue", snap: true, dock: true, bright: 60, closeToMini: true, mini: null };

export function loadLayout(): Layout {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) || "{}") };
  } catch {
    return DEFAULTS;
  }
}

export function useLayout(): [Layout, (patch: Partial<Layout>) => void] {
  const [v, setV] = useState(loadLayout);
  useEffect(() => {
    const again = () => setV(loadLayout());
    const onStorage = (e: StorageEvent) => { if (e.key === KEY) again(); };
    window.addEventListener("storage", onStorage);
    window.addEventListener(EVENT, again);
    return () => {
      window.removeEventListener("storage", onStorage);
      window.removeEventListener(EVENT, again);
    };
  }, []);
  const update = (patch: Partial<Layout>) => {
    const next = { ...loadLayout(), ...patch };
    setV(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
      window.dispatchEvent(new Event(EVENT));
    } catch {
      // not persisted; still applies in this window
    }
  };
  return [v, update];
}

// Visualizer preferences, shared by the main window and the pop-out window
// (same origin, so localStorage + the storage event keep them in step).
import { useEffect, useState } from "react";

export interface VisPrefs {
  /** Seconds between automatic preset changes; 0 = never. */
  autoSeconds: number;
  /** Seconds to blend from one preset into the next. */
  blendSeconds: number;
  favorites: string[];
  favoritesOnly: boolean;
  /** Draw this far ahead of what's heard (ms), for displays that lag. */
  leadMs: number;
  /** Render resolution as a fraction of the window (1, 0.75, 0.5). */
  renderScale: number;
  /** Pop-out window: monitor index (null = not the app's monitor) and fullscreen. */
  monitor: number | null;
  fullscreen: boolean;
  lastPreset: string | null;
  /** Phone: the visualizer runs dimmed behind the menus. */
  background: boolean;
  /** Phone: frames a second for that background (15, 20 or 30). */
  backgroundFps: number;
}

const KEY = "rbsync.vis";
const DEFAULTS: VisPrefs = {
  autoSeconds: 30,
  blendSeconds: 2.7,
  favorites: [],
  favoritesOnly: false,
  leadMs: 0,
  renderScale: 1,
  monitor: null,
  fullscreen: true,
  lastPreset: null,
  background: true,
  backgroundFps: 15,
};

export function loadVisPrefs(): VisPrefs {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) || "{}") };
  } catch {
    return DEFAULTS;
  }
}

export function saveVisPrefs(p: VisPrefs) {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    // not persisted
  }
}

export function useVisPrefs(): [VisPrefs, (patch: Partial<VisPrefs>) => void] {
  const [prefs, setPrefs] = useState<VisPrefs>(loadVisPrefs);
  useEffect(() => {
    const on = (e: StorageEvent) => {
      if (e.key === KEY) setPrefs(loadVisPrefs());
    };
    window.addEventListener("storage", on);
    return () => window.removeEventListener("storage", on);
  }, []);
  const update = (patch: Partial<VisPrefs>) => {
    const next = { ...loadVisPrefs(), ...patch };
    saveVisPrefs(next);
    setPrefs(next);
  };
  return [prefs, update];
}

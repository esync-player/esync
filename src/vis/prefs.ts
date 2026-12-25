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
  /** Auto-change picks only eSync's own visualizers. */
  /** Unused since only eSync originals remain; kept so old saved settings still read. */
  originalsOnly: boolean;
  /** Draw this far ahead of what's heard (ms), for displays that lag. */
  leadMs: number;
  /** Render resolution as a fraction of the window (1, 0.75, 0.5). */
  renderScale: number;
  /** Pop-out window: monitor index (null = not the app's monitor) and fullscreen. */
  monitor: number | null;
  fullscreen: boolean;
  lastPreset: string | null;
  /** Lay the song's words over the full visualizer (and the TV's). */
  lyrics: boolean;
  /** Phone: the visualizer runs dimmed behind the menus. */
  background: boolean;
  /** Phone: frames a second for that background (15, 20 or 30). */
  backgroundFps: number;
  /** Computer: Logitech keyboard light show to the music. */
  keyboard: boolean;
  /** Its look. */
  keyboardStyle: KeyboardStyle;
  /** Its colours come from the playing album's cover. */
  keyboardCover: boolean;
  /** Visualizers with a keyboard show of their own use it. */
  keyboardMatch: boolean;
}

export type KeyboardStyle = "shockwave" | "ripples" | "comets" | "fire" | "aurora" | "mix";

const KEY = "rbsync.vis";
const PREFS_EVENT = "esync-vis-prefs";
const DEFAULTS: VisPrefs = {
  autoSeconds: 30,
  blendSeconds: 2.7,
  favorites: [],
  favoritesOnly: false,
  originalsOnly: false,
  leadMs: 0,
  renderScale: 1,
  monitor: null,
  fullscreen: true,
  lastPreset: null,
  lyrics: true,
  background: true,
  backgroundFps: 15,
  keyboard: false,
  keyboardStyle: "shockwave",
  keyboardCover: true,
  keyboardMatch: true,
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
    window.dispatchEvent(new Event(PREFS_EVENT));
  } catch {
    // not persisted
  }
}

export function useVisPrefs(): [VisPrefs, (patch: Partial<VisPrefs>) => void] {
  const [prefs, setPrefs] = useState<VisPrefs>(loadVisPrefs);
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === KEY) setPrefs(loadVisPrefs());
    };
    const onLocal = () => setPrefs(loadVisPrefs());
    window.addEventListener("storage", onStorage);
    window.addEventListener(PREFS_EVENT, onLocal);
    return () => {
      window.removeEventListener("storage", onStorage);
      window.removeEventListener(PREFS_EVENT, onLocal);
    };
  }, []);
  const update = (patch: Partial<VisPrefs>) => {
    const next = { ...loadVisPrefs(), ...patch };
    saveVisPrefs(next);
    setPrefs(next);
  };
  return [prefs, update];
}

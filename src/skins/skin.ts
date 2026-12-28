// Skins for the computer: a small file of choices (two colours, corners, a
// font, where the player and queue sit) that every window draws itself from.
// What the panels are made of is in surfaces.ts. The visualizer always plays
// behind the panels: a skin may name the one that suits it, never move it.
// This file turns those choices into colours that stay readable, and keeps
// the chosen skin in step across eSync's windows (same localStorage).
import { useEffect, useState } from "react";
import { WINDOW_BG, BRAND } from "../brand";
import { Surface, SURFACES } from "./surfaces";

export type SkinFont = "space" | "barlow" | "bricolage" | "plain";
export type MiniShape = "e" | "disc" | "pill";

export interface Skin {
  id: string;
  name: string;
  /** Window colour, #rrggbb. */
  bg: string;
  /** Accent, #rrggbb. */
  acc: string;
  /** How solid the panels are over the visualizer, in percent (30 to 100). */
  a: number;
  /** Corner radius in pixels (0 to 26). */
  r: number;
  font: SkinFont;
  player: "top" | "bottom";
  queue: "left" | "right";
  /** What the panels are made of. */
  tex: Surface;
  /** The mini player shape that goes with it (the listener can change it). */
  mini: MiniShape;
  /** The eSync visualizer that stays behind the main window; none = they change as usual. */
  vis?: string;
}

export const FONTS: Record<SkinFont, { label: string; css: string }> = {
  space: { label: "Space", css: '"Space Grotesk", Inter, "Segoe UI", system-ui, sans-serif' },
  barlow: { label: "Barlow", css: '"Barlow Semi Condensed", "Segoe UI", system-ui, sans-serif' },
  bricolage: { label: "Bricolage", css: '"Bricolage Grotesque", "Segoe UI", system-ui, sans-serif' },
  plain: { label: "Plain", css: '"Segoe UI Variable Display", "Segoe UI", system-ui, -apple-system, sans-serif' },
};

const base = { a: 68, r: 0, font: "space", player: "bottom", queue: "right", tex: "none", mini: "e" } as const;

/** The first two are the standard look, dark and light. */
export const STARTERS: Skin[] = [
  { ...base, id: "std", name: "eSync Standard", bg: WINDOW_BG.dark.toLowerCase(), acc: BRAND.crimsonOled.toLowerCase() },
  { ...base, id: "light", name: "eSync Standard Light", bg: WINDOW_BG.light.toLowerCase(), acc: BRAND.crimson.toLowerCase(), a: 82 },
  { ...base, id: "deck", name: "Silver Deck", bg: "#c3c6ca", acc: "#174f8f", a: 90, r: 5, font: "barlow", player: "top", tex: "brushed", mini: "pill" },
  { ...base, id: "cabin", name: "Cabin Radio", bg: "#12241d", acc: "#f0b23c", a: 74, r: 16, font: "bricolage", player: "top", queue: "left", mini: "disc" },
  { ...base, id: "thread", name: "Thread Garden", bg: "#1b1747", acc: "#ff9a76", a: 66, r: 14, font: "bricolage", tex: "linen", mini: "pill", vis: "eSync · Thread Garden" },
  { ...base, id: "jeans", name: "Blue Jeans", bg: "#142744", acc: "#eda63a", a: 80, r: 8, font: "barlow", player: "top", tex: "denim", mini: "pill", vis: "eSync · Living Loom" },
  { ...base, id: "gallery", name: "Oil Painting", bg: "#20123a", acc: "#ffc64a", a: 76, queue: "left", tex: "canvas", mini: "pill", vis: "eSync · Wet Oil" },
  { ...base, id: "chapel", name: "Cathedral Glass", bg: "#10101c", acc: "#ffb21e", a: 66, r: 4, tex: "glass", mini: "disc", vis: "eSync · Cathedral Glass" },
  { ...base, id: "cutout", name: "Cut Paper", bg: "#f4e6cf", acc: "#d6246e", a: 88, r: 18, font: "bricolage", player: "top", queue: "left", tex: "paper", mini: "disc", vis: "eSync · Cut Paper" },
  { ...base, id: "dragon", name: "Dragon Parade", bg: "#3a0710", acc: "#f2b843", a: 78, r: 10, font: "bricolage", queue: "left", tex: "lacquer", mini: "disc", vis: "eSync · Dragon Parade" },
  { ...base, id: "sequin", name: "Flip Sequins", bg: "#2a0b45", acc: "#ff4fb4", a: 74, r: 20, font: "bricolage", tex: "sequins", mini: "disc", vis: "eSync · Flip Sequins" },
  { ...base, id: "lighthouse", name: "Last Light", bg: "#152238", acc: "#ffd07a", a: 74, r: 6, font: "barlow", tex: "planks", mini: "pill", vis: "eSync · Last Light" },
  { ...base, id: "bluefire", name: "Blue Fire", bg: "#120d10", acc: "#57a8ff", a: 72, r: 3, player: "top", tex: "rock", mini: "pill", vis: "eSync · Blue Fire" },
  { ...base, id: "soap", name: "Soap Film", bg: "#0d1433", acc: "#ff9be6", a: 60, r: 26, font: "plain", tex: "film", mini: "disc", vis: "eSync · Soap Film" },
  { ...base, id: "scroll", name: "Calligraphy Scroll", bg: "#ddd2b8", acc: "#b3261e", a: 74, player: "top", queue: "left", tex: "rice", mini: "disc", vis: "eSync · Calligraphy Scroll" },
  { ...base, id: "notebook", name: "The S", bg: "#dfe6f2", acc: "#2451c4", a: 76, r: 4, font: "bricolage", tex: "notebook", mini: "pill", vis: "eSync · The S" },
  { ...base, id: "retro", name: "Not Responding", bg: "#b9bbc4", acc: "#14148f", a: 76, font: "plain", queue: "left", tex: "retro", mini: "pill", vis: "eSync · Not Responding" },
  { ...base, id: "hackles", name: "Hackles", bg: "#160a1e", acc: "#ff7a5c", a: 84, r: 14, font: "bricolage", tex: "hair", mini: "disc" },
  { ...base, id: "nofloor", name: "No Floor", bg: "#0b1470", acc: "#ff5a1f", a: 86, queue: "left", tex: "towers", mini: "pill" },
  { ...base, id: "standing", name: "Standing Wave", bg: "#e9e7df", acc: "#e8330c", a: 90, r: 10, player: "top", tex: "waves", mini: "disc" },
  { ...base, id: "quicksilver", name: "Quicksilver", bg: "#0d1014", acc: "#c6ff3d", a: 80, r: 16, font: "plain", player: "top", queue: "left", tex: "mercury", mini: "disc" },
  { ...base, id: "comingapart", name: "Coming Apart", bg: "#ffc400", acc: "#c4126b", a: 90, r: 12, font: "bricolage", tex: "powder", mini: "pill" },
];

// ------------------------------------------------------------------ colours

const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));

function luminance(h: string): number {
  const [r, g, b] = rgb(h).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const x = luminance(a), y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

export function mix(from: string, to: string, k: number): string {
  const t = rgb(to);
  return "#" + rgb(from).map((v, i) => Math.round(v + (t[i] - v) * k).toString(16).padStart(2, "0")).join("");
}

export interface Look {
  dark: boolean;
  text: string;
  /** Second-line text. */
  dim: string;
  /** Panels and tool windows, solid. */
  solid: string;
  /** The same, see-through over the visualizer. */
  pan: string;
  line: string;
  line2: string;
  hov: string;
  /** The accent, moved toward the text colour until it reads as text. */
  acct: string;
  /** Text on the accent. */
  onacc: string;
  /** The accent where only its shape has to show (the logo, stars). */
  mark: string;
}

export function look(s: Skin): Look {
  const dark = luminance(s.bg) < 0.2;
  const end = dark ? "#ffffff" : "#0a0a0c";
  const text = dark ? "#f2f2f4" : "#0f1013";
  const solid = dark ? mix(s.bg, "#ffffff", 0.05) : mix(s.bg, "#ffffff", SURFACES[s.tex].whiten ?? 0.75);
  let acct = s.acc;
  for (let n = 0; n < 40 && contrast(acct, solid) < 4.5; n++) acct = mix(acct, end, 0.04);
  const [r, g, b] = rgb(solid);
  const ink = dark ? "255,255,255" : "10,10,12";
  return {
    dark, text, solid, acct,
    pan: `rgba(${r},${g},${b},${s.a / 100})`,
    dim: mix(text, solid, 0.27),
    line: `rgba(${ink},.13)`,
    line2: `rgba(${ink},.32)`,
    hov: `rgba(${ink},.09)`,
    onacc: contrast("#ffffff", s.acc) >= 4.3 ? "#ffffff" : "#0a0a0c",
    mark: contrast(s.acc, solid) >= 2.6 ? s.acc : acct,
  };
}

/** The skin as CSS variables, set on every window's root. */
export function skinVars(s: Skin): Record<string, string> {
  const l = look(s);
  const m = SURFACES[s.tex];
  return {
    "--bg": s.bg, "--solid": l.solid, "--pan": l.pan, "--text": l.text, "--dim": l.dim,
    "--line": l.line, "--line2": l.line2, "--hov": l.hov,
    "--acc": s.acc, "--acct": l.acct, "--onacc": l.onacc, "--mark": l.mark,
    "--r": `${s.r}px`, "--r2": `${Math.round(s.r * 0.55)}px`,
    "--font": FONTS[s.font].css, "--tex": m.tex, "--texc": m.cards ? m.tex : "none",
    "--edge": `${m.edge?.[0] ?? 1}px`, "--edgec": m.edge?.[1] ?? l.line,
    "--stitch": m.stitch ?? "none", "--shadow": m.shadow ?? "none",
    "--sewn": m.sewn ? `2px dashed color-mix(in srgb, ${l.onacc} 60%, transparent)` : "none",
  };
}

// -------------------------------------------------------------------- files

/** What a shared skin file holds, and what tells it apart from other JSON. */
export const SKIN_EXT = "esyncskin";
const KIND = "esync-skin";

export function toFile(s: Skin): string {
  const { id: _id, ...rest } = s;
  return JSON.stringify({ kind: KIND, version: 1, ...rest }, null, 2);
}

export const newId = () => `my-${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

const HEX = /^#[0-9a-f]{6}$/i;
const num = (v: unknown, lo: number, hi: number, or: number) => (typeof v === "number" && isFinite(v) ? Math.min(hi, Math.max(lo, Math.round(v))) : or);
const pick = <T extends string>(v: unknown, of: readonly T[], or: T): T => (of.includes(v as T) ? (v as T) : or);

/** A skin from anything (a file someone sent, or what was saved): every value is checked, null when it isn't a skin. */
export function cleanSkin(v: unknown): Skin | null {
  const o = v as Record<string, unknown> | null;
  if (!o || typeof o !== "object" || typeof o.bg !== "string" || typeof o.acc !== "string" || !HEX.test(o.bg) || !HEX.test(o.acc)) return null;
  const name = typeof o.name === "string" ? o.name.replace(/[\u0000-\u001f]/g, "").trim().slice(0, 40) : "";
  return {
    id: typeof o.id === "string" ? o.id.slice(0, 40) : newId(),
    name: name || "Untitled skin",
    bg: o.bg.toLowerCase(),
    acc: o.acc.toLowerCase(),
    a: num(o.a, 30, 100, base.a),
    r: num(o.r, 0, 26, base.r),
    font: pick(o.font, Object.keys(FONTS) as SkinFont[], base.font),
    player: pick(o.player, ["top", "bottom"] as const, base.player),
    queue: pick(o.queue, ["left", "right"] as const, base.queue),
    // (The first skin files said true for brushed metal.)
    tex: o.tex === true ? "brushed" : pick(o.tex, Object.keys(SURFACES) as Surface[], base.tex),
    mini: pick(o.mini, ["e", "disc", "pill"] as const, base.mini),
    ...(typeof o.vis === "string" && o.vis.startsWith("eSync · ") ? { vis: o.vis.slice(0, 60) } : {}),
  };
}

/** Read a skin file. Throws a message fit to show. */
export function fromFile(text: string): Skin {
  let v: Record<string, unknown> | null = null;
  try {
    v = JSON.parse(text);
  } catch {
    // not JSON: same answer as below
  }
  const s = v?.kind === KIND ? cleanSkin({ ...v, id: undefined }) : null;
  if (!s) throw new Error("That file isn't an eSync skin.");
  return s;
}

// ------------------------------------------------------------------ storage

const KEY = "rbsync.skin";
const EVENT = "esync-skin";

interface Stored {
  /** The skin in use; null = the standard look, light or dark as Settings says. */
  active: Skin | null;
  /** Skins made here or opened from a file. */
  mine: Skin[];
}

export function loadSkins(): Stored {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) || "{}");
    const mine = Array.isArray(v.mine) ? v.mine.map(cleanSkin).filter((s: Skin | null): s is Skin => !!s) : [];
    return { active: v.active ? cleanSkin(v.active) : null, mine };
  } catch {
    return { active: null, mine: [] };
  }
}

export function saveSkins(patch: Partial<Stored>) {
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...loadSkins(), ...patch }));
    window.dispatchEvent(new Event(EVENT));
  } catch {
    // not persisted
  }
}

/** The stored skins, following changes made in any eSync window. */
export function useSkins(): Stored {
  const [v, setV] = useState(loadSkins);
  useEffect(() => {
    const again = () => setV(loadSkins());
    const onStorage = (e: StorageEvent) => { if (e.key === KEY) again(); };
    window.addEventListener("storage", onStorage);
    window.addEventListener(EVENT, again);
    return () => {
      window.removeEventListener("storage", onStorage);
      window.removeEventListener(EVENT, again);
    };
  }, []);
  return v;
}

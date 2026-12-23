// The mini player's shapes, and the size of the see-through window each one
// needs (with room around it for its shadow).
import type { MiniShape } from "../skins/skin";

export const MINI_PAD = 20;
/** The song's name under the round shapes. */
export const MINI_TAG = 40;

export const SHAPES: Record<MiniShape, { label: string; w: number; h: number; tag: boolean }> = {
  e: { label: "The e", w: 280, h: 280, tag: true },
  disc: { label: "Disc", w: 260, h: 260, tag: true },
  pill: { label: "Pill", w: 420, h: 76, tag: false },
};

export function miniSize(shape: MiniShape): { w: number; h: number } {
  const s = SHAPES[shape];
  return { w: s.w + MINI_PAD * 2, h: s.h + MINI_PAD * 2 + (s.tag ? MINI_TAG : 0) };
}

// What the running visualizer hears, for the skins that move with the music
// (the audio is analyzed once, by the visualizer).
import type { AudioFrame } from "./originals/dsp";

let last: { frame: AudioFrame; at: number } | null = null;

export function hear(frame: AudioFrame) {
  last = { frame, at: performance.now() };
}

/** The latest analysis, or null when no visualizer is running here. */
export function heard(): AudioFrame | null {
  return last && performance.now() - last.at < 400 ? last.frame : null;
}

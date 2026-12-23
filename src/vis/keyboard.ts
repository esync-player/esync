// Keyboard lighting (Logitech G HUB keyboards like the G815): the app runs
// the light show itself from the music, so the page only tells it the
// settings (at start-up and whenever they change).
import { invoke } from "@tauri-apps/api/core";
import { isPhone } from "../platform";
import { loadVisPrefs, VisPrefs } from "./prefs";

export function setKeyboardLighting(p: Pick<VisPrefs, "keyboard" | "keyboardStyle" | "keyboardCover">) {
  if (isPhone) return;
  invoke("kb_set", { on: p.keyboard, style: p.keyboardStyle, cover: p.keyboardCover }).catch(() => {});
}

/** Which window's visualizer the keyboard frames come from. */
const tag = Math.floor(Math.random() * 2 ** 32);
let sending = false;

/** The colours a visualizer drew for the keyboard (see keys/shows.ts). One at a time. */
export function sendKeys(keys: (tag: number) => Uint8Array | null) {
  if (sending) return;
  const frame = keys(tag);
  if (!frame) return;
  sending = true;
  invoke("kb_frame", frame).catch(() => {}).finally(() => {
    sending = false;
  });
}

/** Once, when the main window starts. */
export function startKeyboardLighting() {
  setKeyboardLighting(loadVisPrefs());
}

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

/** Once, when the main window starts. */
export function startKeyboardLighting() {
  setKeyboardLighting(loadVisPrefs());
}

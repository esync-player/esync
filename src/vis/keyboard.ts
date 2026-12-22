// Keyboard lighting (Logitech G HUB keyboards like the G815): the app runs
// the light show itself from the music, so the page only tells it whether
// the setting is on (at start-up and whenever it changes).
import { invoke } from "@tauri-apps/api/core";
import { isPhone } from "../platform";
import { loadVisPrefs } from "./prefs";

export function setKeyboardLighting(on: boolean) {
  if (isPhone) return;
  invoke("kb_set", { on }).catch(() => {});
}

/** Once, when the main window starts. */
export function startKeyboardLighting() {
  setKeyboardLighting(loadVisPrefs().keyboard);
}

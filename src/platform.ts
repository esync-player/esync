// Phone or computer. The Android app adds `window.eSyncAndroid` (see
// MainActivity.kt) for the few things only the phone itself can do.

interface AndroidBridge {
  /** Music started or stopped: keeps the app alive with the screen off. */
  playing(on: boolean, title: string): void;
  hasMusicAccess(): boolean;
  askMusicAccess(): void;
  musicFolder(): string;
  openUrl(url: string): void;
  /** Google's sign-in for Google Drive (the token goes to the player by itself). */
  driveSignIn?(): void;
  driveError?(): string;
  /** Hide the phone's status and navigation bars (visualizer full screen). */
  immersive?(on: boolean): void;
  /** JSON: what works on this phone and why not (PhoneCheck.kt). */
  phoneCheck?(): string;
  phoneFix?(what: string): void;
  /** Android's file picker, to let eSync open the iPod on the USB port. */
  ipodPick?(): void;
  /** Android's storage screen, to eject the iPod. */
  ipodEject?(): void;
}

export interface PhoneCheckItem {
  id: string;
  ok: boolean;
  title: string;
  why: string;
  /** What phoneFix opens, "" when there's nothing to tap. */
  fix: string;
  fixLabel: string;
}

export interface PhoneCheck {
  phone: string;
  android: string;
  sdk: number;
  pixel: boolean;
  items: PhoneCheckItem[];
}

/** Checks the page itself can make (the visualizer's graphics). */
function pageChecks(): PhoneCheckItem[] {
  let gl2 = false;
  try { gl2 = !!document.createElement("canvas").getContext("webgl2"); } catch { /* no WebGL */ }
  return gl2 ? [] : [{
    id: "webgl", ok: false, title: "The visualizer can't run here",
    why: "The visualizer needs WebGL 2 graphics, which this phone's Android System WebView doesn't offer. Updating Android System WebView from the Play Store usually fixes it. Music plays either way.",
    fix: "webview", fixLabel: "Update",
  }];
}

/** The phone check, or null off the phone (or on an older app without it). */
export function phoneCheck(): PhoneCheck | null {
  if (!android?.phoneCheck) return null;
  try {
    const c = JSON.parse(android.phoneCheck()) as PhoneCheck;
    return { ...c, items: [...pageChecks(), ...c.items] };
  } catch {
    return null;
  }
}

export const android: AndroidBridge | undefined = (window as unknown as { eSyncAndroid?: AndroidBridge }).eSyncAndroid;

/** This phone can copy music to an iPod on its USB port. */
export const canFillIpod = !!android?.ipodPick;

/** "windows", "macos", "linux", "android" or "ios", set by the app before the page loads. */
export const os: string = (window as unknown as { eSyncPlatform?: string }).eSyncPlatform ?? "";

/** iPhone or iPad (an iPad's browser claims to be a Mac, so ask the app). */
export const isIOS = os === "ios" || /iPhone|iPad|iPod/i.test(navigator.userAgent);

/** A phone or tablet (Android, iPhone, iPad): the touch layouts. */
export const isPhone = !!android || isIOS || /Android/i.test(navigator.userAgent);

let lastTouch = -Infinity;
for (const t of ["pointerdown", "pointermove", "pointerup", "pointercancel"]) {
  window.addEventListener(t, (e) => { if ((e as PointerEvent).pointerType === "touch") lastTouch = performance.now(); }, { capture: true, passive: true });
}

/**
 * Did a finger do this? On Linux a tap arrives twice, as a touch and then
 * as a mouse click in the same place, so the mouse just after a touch counts.
 */
export const byTouch = (e: { pointerType: string }) => e.pointerType === "touch" || (e.pointerType === "mouse" && performance.now() - lastTouch < 700);

/**
 * A tablet (or a big phone unfolded): enough room for the side rail and
 * wide pages instead of the phone's bottom tabs. Follows rotation.
 */
export const TABLET_QUERY = "(min-width: 720px) and (min-height: 560px)";

import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/space-grotesk/latin-500.css";
import "@fontsource/space-grotesk/latin-600.css";
import "@fontsource/space-grotesk/latin-700.css";
import "@fontsource/barlow-semi-condensed/latin-600.css";
import "@fontsource/barlow-semi-condensed/latin-700.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
import "@fontsource/bricolage-grotesque/latin-700.css";
import { byTouch, isIOS, isPhone, os } from "./platform";
import { startLongPress } from "./phone/longPress";
import type { ToolId } from "./desktop/windows";
import { startKeyboardLighting } from "./vis/keyboard";

// iPhone and iPad: the app fills the screen, so keep it clear of the notch,
// the status bar and the home bar. #root becomes the frame that everything
// (fixed layers included) is laid out in. maximum-scale stops iOS zooming
// the page in when a text field is tapped.
if (isIOS) {
  document.querySelector('meta[name="viewport"]')?.setAttribute("content", "width=device-width, initial-scale=1.0, maximum-scale=1.0, viewport-fit=cover");
  const r = document.getElementById("root")!.style;
  r.position = "fixed";
  r.top = "env(safe-area-inset-top)";
  r.right = "env(safe-area-inset-right)";
  r.bottom = "env(safe-area-inset-bottom)";
  r.left = "env(safe-area-inset-left)";
  r.transform = "translateZ(0)";
  r.overflow = "hidden";
  startLongPress();
}

// Fingers can't hover. While the computer's touchscreen is in use, the
// buttons that show up under the mouse stay in view; the mouse hides them again.
if (!isPhone) {
  const touch = document.createElement("style");
  touch.textContent = "html.touch :is(.play, .rm, .ban, .es-close) { opacity: 1 !important; visibility: visible !important; }";
  document.head.append(touch);
  const by = (e: PointerEvent) => document.documentElement.classList.toggle("touch", byTouch(e));
  window.addEventListener("pointerdown", by, { capture: true, passive: true });
  window.addEventListener("pointermove", (e) => { if (e.pointerType === "mouse") by(e); }, { capture: true, passive: true });
}

// Linux: press and hold (or right-click) where eSync has no menu of its own
// would open the web view's Back and Reload menu. Text boxes keep theirs.
if (os === "linux") {
  window.addEventListener("contextmenu", (e) => {
    if (!(e.target as HTMLElement).closest?.("input, textarea")) e.preventDefault();
  });
}

// The visualizer (Butterchurn and its presets, a few MB) loads only when it's opened.
const App = lazy(() => import("./App"));
const MainWindow = lazy(() => import("./desktop/MainWindow"));
const ToolWindow = lazy(() => import("./desktop/ToolWindow"));
const MiniWindow = lazy(() => import("./desktop/MiniWindow"));
const VisWindow = lazy(() => import("./vis/VisWindow"));
const TvWindow = lazy(() => import("./vis/TvWindow"));

// Which of eSync's windows this is (the phone has just the one).
const hash = window.location.hash;
const win = hash.startsWith("#win=") ? hash.slice(5) : null;
const page = hash === "#vis" ? <VisWindow />
  : hash === "#tv" ? <TvWindow />
  : win === "mini" ? <MiniWindow />
  : win ? <ToolWindow id={win as ToolId} />
  : isPhone ? <App />
  : <MainWindow />;

// The main window tells the app whether to light the keyboard.
if (!hash) startKeyboardLighting();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Suspense fallback={null}>{page}</Suspense>
  </React.StrictMode>,
);

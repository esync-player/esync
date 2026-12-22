import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/space-grotesk/latin-500.css";
import "@fontsource/space-grotesk/latin-600.css";
import "@fontsource/space-grotesk/latin-700.css";
import App from "./App";
import { isIOS } from "./platform";
import { startKeyboardLighting } from "./vis/keyboard";

// iPhone and iPad: the app fills the screen, so keep it clear of the notch,
// the status bar and the home bar. #root becomes the frame that everything
// (fixed layers included) is laid out in.
if (isIOS) {
  document.querySelector('meta[name="viewport"]')?.setAttribute("content", "width=device-width, initial-scale=1.0, viewport-fit=cover");
  const r = document.getElementById("root")!.style;
  r.position = "fixed";
  r.top = "env(safe-area-inset-top)";
  r.right = "env(safe-area-inset-right)";
  r.bottom = "env(safe-area-inset-bottom)";
  r.left = "env(safe-area-inset-left)";
  r.transform = "translateZ(0)";
  r.overflow = "hidden";
}

// The visualizer (Butterchurn and its presets, a few MB) loads only when it's opened.
const VisWindow = lazy(() => import("./vis/VisWindow"));
const TvWindow = lazy(() => import("./vis/TvWindow"));

// The main window tells the app whether to light the keyboard.
if (!window.location.hash.startsWith("#vis") && window.location.hash !== "#tv") startKeyboardLighting();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {window.location.hash === "#vis" ? <Suspense fallback={null}><VisWindow /></Suspense>
      : window.location.hash === "#tv" ? <Suspense fallback={null}><TvWindow /></Suspense> : <App />}
  </React.StrictMode>,
);

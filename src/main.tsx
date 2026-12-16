import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/space-grotesk/latin-500.css";
import "@fontsource/space-grotesk/latin-600.css";
import "@fontsource/space-grotesk/latin-700.css";
import App from "./App";

// The visualizer (Butterchurn and its presets, a few MB) loads only when it's opened.
const VisWindow = lazy(() => import("./vis/VisWindow"));
const TvWindow = lazy(() => import("./vis/TvWindow"));

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {window.location.hash === "#vis" ? <Suspense fallback={null}><VisWindow /></Suspense>
      : window.location.hash === "#tv" ? <Suspense fallback={null}><TvWindow /></Suspense> : <App />}
  </React.StrictMode>,
);

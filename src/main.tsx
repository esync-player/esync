import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import VisWindow from "./vis/VisWindow";
import TvWindow from "./vis/TvWindow";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {window.location.hash === "#vis" ? <VisWindow /> : window.location.hash === "#tv" ? <TvWindow /> : <App />}
  </React.StrictMode>,
);

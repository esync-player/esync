// The pop-out visualizer window (index.html#vis).
import { useEffect } from "react";
import { CssBaseline } from "@mui/material";
import { emit } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import VisCanvas from "./VisCanvas";
import { loadVisPrefs, saveVisPrefs } from "./prefs";

export default function VisWindow() {
  useEffect(() => {
    document.body.style.background = "#000";
    document.body.style.cursor = "none";
    let hide = 0;
    const showCursor = () => {
      document.body.style.cursor = "default";
      window.clearTimeout(hide);
      hide = window.setTimeout(() => (document.body.style.cursor = "none"), 2000);
    };
    const toggleFullscreen = async () => {
      const w = getCurrentWindow();
      const fs = !(await w.isFullscreen());
      await w.setFullscreen(fs);
      saveVisPrefs({ ...loadVisPrefs(), fullscreen: fs });
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "ArrowRight" || e.key === "n") emit("vis-control", { action: "next" });
      else if (e.key === "ArrowLeft" || e.key === "p") emit("vis-control", { action: "prev" });
      else if (e.key === "r") emit("vis-control", { action: "random" });
      else if (e.key === "f" || e.key === "F11") {
        e.preventDefault();
        toggleFullscreen();
      } else if (e.key === "Escape") getCurrentWindow().setFullscreen(false);
      else if (e.key === " ") {
        e.preventDefault();
        invoke("player_command", { cmd: "toggle", arg: null });
      }
    };
    window.addEventListener("mousemove", showCursor);
    window.addEventListener("dblclick", toggleFullscreen);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousemove", showCursor);
      window.removeEventListener("dblclick", toggleFullscreen);
      window.removeEventListener("keydown", onKey);
    };
  }, []);
  return (
    <>
      <CssBaseline />
      <div style={{ position: "fixed", inset: 0 }}>
        <VisCanvas />
      </div>
    </>
  );
}

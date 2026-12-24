// The pop-out visualizer window (index.html#vis).
import { useEffect, useState } from "react";
import { Box, CssBaseline, Fade } from "@mui/material";
import { emit } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import VisCanvas from "./VisCanvas";
import { loadVisPrefs, saveVisPrefs, useVisPrefs } from "./prefs";
import LyricsOverlay from "../lyrics/LyricsOverlay";
import SongControls, { useStandalonePlayer } from "./SongControls";

export default function VisWindow() {
  const player = useStandalonePlayer();
  // The song and its controls show with the mouse pointer.
  const [controls, setControls] = useState(false);
  const [prefs] = useVisPrefs();
  useEffect(() => {
    document.body.style.background = "#000";
    document.body.style.cursor = "none";
    let hide = 0;
    const showCursor = () => {
      document.body.style.cursor = "default";
      setControls(true);
      window.clearTimeout(hide);
      hide = window.setTimeout(() => {
        document.body.style.cursor = "none";
        setControls(false);
      }, 3000);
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
      else if (e.key === "l") {
        const p = loadVisPrefs();
        saveVisPrefs({ ...p, lyrics: !p.lyrics });
      } else if (e.key === ".") invoke("player_command", { cmd: "next", arg: null });
      else if (e.key === ",") invoke("player_command", { cmd: "prev", arg: null });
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
        {/* Above the controls while they show. */}
        {prefs.lyrics && <LyricsOverlay leadMs={prefs.leadMs} bottom={controls ? 250 : "9%"} />}
      </div>
      <Fade in={controls}>
        <Box onDoubleClick={(e) => e.stopPropagation()}
          sx={{ position: "fixed", left: 0, right: 0, bottom: 0, pt: 8, pb: 4, background: "linear-gradient(transparent, rgba(0,0,0,0.75))" }}>
          <SongControls status={player.status} track={player.track} command={player.command} large />
        </Box>
      </Fade>
    </>
  );
}

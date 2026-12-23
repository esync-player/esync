// eSync's visualizer running behind the main window's sections, small and
// slow, dimmed by the window's own colour. It stops drawing when nothing
// plays or the window can't be seen, and leaves while the visualizer plays
// in a window of its own (full screen).
import { useEffect, useState } from "react";
import { Box } from "@mui/material";
import { getCurrentWindow } from "@tauri-apps/api/window";
import VisCanvas from "./VisCanvas";
import { useVisPrefs } from "./prefs";

export default function DesktopBackdrop({ playing, hidden, poppedOut, bright, own }: {
  playing: boolean;
  /** The main window is put away (the mini player stands in for it). */
  hidden: boolean;
  /** The visualizer is in its own window (two would fight over presets). */
  poppedOut: boolean;
  /** Percent. */
  bright: number;
  /** The visualizer that goes with the skin. */
  own?: string;
}) {
  const [prefs] = useVisPrefs();
  const [minimized, setMinimized] = useState(false);

  useEffect(() => {
    let alive = true;
    const check = () => {
      getCurrentWindow().isMinimized().then((m) => { if (alive) setMinimized(m); }).catch(() => {});
    };
    check();
    window.addEventListener("resize", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      alive = false;
      window.removeEventListener("resize", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, []);

  if (poppedOut) return null;
  return (
    <Box aria-hidden sx={{ position: "fixed", inset: 0, zIndex: 0, pointerEvents: "none" }}>
      <VisCanvas showName={false} power="low" fps={prefs.backgroundFps} paused={!playing || minimized || hidden} changing={playing} own={own} />
      <Box sx={{ position: "absolute", inset: 0, bgcolor: "var(--bg)", opacity: 1 - bright / 100 }} />
    </Box>
  );
}

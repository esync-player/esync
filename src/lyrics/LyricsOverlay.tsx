// The line being sung, laid over the full-screen visualizer, with the next
// one waiting under it. (The TV paints its own: see tvLyrics.ts.)
import { useEffect, useState } from "react";
import { Box } from "@mui/material";
import { DISPLAY } from "../phone/look";
import { Shown, shownAt, useLyrics, useSongClock } from "./lyrics";

const NOTHING: Shown = { now: null, next: null };

export default function LyricsOverlay({ leadMs = 0, bottom = "13%" }: {
  /** The picture is drawn this far ahead of the sound. */
  leadMs?: number;
  bottom?: number | string;
}) {
  const clock = useSongClock(leadMs);
  const lyrics = useLyrics(clock.rel);
  const [shown, setShown] = useState<Shown>(NOTHING);
  useEffect(() => {
    if (!lyrics?.lines.length || lyrics.hidden) {
      setShown(NOTHING);
      return;
    }
    const tick = () => {
      const s = shownAt(lyrics, clock.now());
      setShown((old) => (old.now === s.now && old.next === s.next ? old : s));
    };
    tick();
    const id = window.setInterval(tick, 60);
    return () => window.clearInterval(id);
  }, [lyrics, clock.now]);

  const { now, next } = shown;
  if (!lyrics || (now === null && next === null)) return null;
  // Keyed by line: the waiting line grows into place when its turn comes.
  return (
    <Box aria-hidden sx={{ position: "absolute", left: 0, right: 0, bottom, px: "6%", pointerEvents: "none", textAlign: "center", color: "#fff", fontFamily: DISPLAY, fontWeight: 700, lineHeight: 1.18,
      letterSpacing: "-.01em", fontSize: "clamp(22px, 4.4vmin + 0.8vw, 84px)", textShadow: "0 2px 6px rgba(0,0,0,.85), 0 0 28px rgba(0,0,0,.6)", overflowWrap: "anywhere",
      "@keyframes es-line": { from: { opacity: 0, transform: "translateY(.5em)" } }, "@media (prefers-reduced-motion: reduce)": { "& *": { animation: "none !important" } } }}>
      {now !== null && <Box key={`n${now}`} sx={{ animation: "es-line .28s ease-out" }}>{lyrics.lines[now].text}</Box>}
      <Box key={`x${next}`} sx={{ mt: ".4em", minHeight: "1.2em", fontSize: ".58em", fontWeight: 600, opacity: 0.62, animation: "es-line .28s ease-out" }}>{next !== null ? lyrics.lines[next].text : ""}</Box>
    </Box>
  );
}

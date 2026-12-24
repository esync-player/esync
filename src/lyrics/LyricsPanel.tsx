// The words of the playing song, scrolling along with it. Click a line to
// go there. Fills the box it's in (the main window's side section, the
// phone's full-screen player).
import { ReactNode, useEffect, useRef, useState } from "react";
import { Box, Button, ButtonBase, Stack, Typography } from "@mui/material";
import { api } from "../api";
import { DISPLAY, SMALL_R } from "../phone/look";
import { adjustLyrics, setLyricsOnline, useLine, useLyrics, useSongClock } from "./lyrics";

/** After the listener scrolls, the words wait this long before following again. */
const HANDS_OFF_MS = 4000;
const NUDGE_MS = 250;

export default function LyricsPanel({ size = 19, pad = 2 }: {
  /** Of the words, in pixels. */
  size?: number;
  /** Space left and right. */
  pad?: number;
}) {
  const clock = useSongClock();
  const { rel } = clock;
  const lyrics = useLyrics(rel);
  const line = useLine(lyrics, clock);
  const box = useRef<HTMLDivElement>(null);
  const touched = useRef(-Infinity);
  const [fixing, setFixing] = useState(false);
  useEffect(() => {
    setFixing(false);
    touched.current = -Infinity;
    box.current?.scrollTo(0, 0);
  }, [rel]);
  useEffect(() => {
    const el = box.current;
    const now = el?.querySelector<HTMLElement>(`[data-line="${Math.max(0, line)}"]`);
    if (!el || !now || performance.now() - touched.current < HANDS_OFF_MS) return;
    const top = line < 0 ? 0 : now.offsetTop + now.offsetHeight / 2 - el.clientHeight * 0.42;
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    el.scrollTo({ top, behavior: calm ? "auto" : "smooth" });
  }, [line, lyrics]);
  const touch = () => { touched.current = performance.now(); };

  const fix = (offset: number, hidden = false) => {
    if (!rel) return;
    touched.current = -Infinity;
    adjustLyrics(rel, offset, hidden).catch(() => {});
  };

  if (!rel) return <Note>Words show here while a song from your library plays.</Note>;
  if (!lyrics) return <Note>Looking for the words…</Note>;
  if (lyrics.hidden && lyrics.source) {
    return <Note action={<Button onClick={() => fix(lyrics.offset_ms)}>Show them again</Button>}>You said these words belong to another song.</Note>;
  }
  if (!lyrics.lines.length && !lyrics.plain) {
    if (lyrics.instrumental) return <Note>No words: this one is instrumental.</Note>;
    if (!lyrics.online) {
      return (
        <Note action={<Button variant="contained" onClick={() => { setLyricsOnline(true).catch(() => {}); }}>Find lyrics online</Button>}>
          {"This song's file has no words in it. eSync can look them up on LRCLIB, a free library its users write. For each song you play, that sends the artist, title, album and length, and nothing about you."}
        </Note>
      );
    }
    return <Note>{lyrics.failed ? "Couldn't reach the lyrics site just now." : "Nobody has added the words to this one yet."}</Note>;
  }

  const timed = lyrics.lines.length > 0;
  return (
    <Box sx={{ height: "100%", minHeight: 0, display: "flex", flexDirection: "column" }}>
      <Box ref={box} onWheel={touch} onTouchMove={touch} onPointerDown={touch} tabIndex={0} aria-label="Lyrics"
        sx={{ position: "relative", flex: 1, minHeight: 0, overflow: "auto", px: pad, py: 2, outline: "none", fontFamily: DISPLAY, fontWeight: 600, fontSize: size, lineHeight: 1.3, userSelect: "text" }}>
        {timed ? lyrics.lines.map((l, i) => (
          <ButtonBase key={i} data-line={i} aria-current={i === line ? "true" : undefined} disabled={!l.text}
            onClick={() => { touched.current = -Infinity; api.playerCommand("seek", Math.max(0, l.ms + lyrics.offset_ms)).catch(() => {}); }}
            sx={{ display: "block", width: "100%", textAlign: "left", font: "inherit", py: `${Math.round(size * 0.32)}px`, minHeight: size, borderRadius: SMALL_R, color: i === line ? "text.primary" : "text.secondary",
              opacity: i === line ? 1 : i < line ? 0.45 : 0.75, transition: "opacity .25s, color .25s", "&:hover, &.Mui-focusVisible": { opacity: 1 }, overflowWrap: "anywhere" }}>
            {l.text}
          </ButtonBase>
        )) : <Box sx={{ whiteSpace: "pre-wrap", fontWeight: 500, fontSize: size * 0.85, lineHeight: 1.55 }}>{lyrics.plain}</Box>}
        {/* Room for the last line to reach the reading spot. */}
        {timed && <Box sx={{ height: "50%" }} />}
      </Box>
      <Stack direction="row" alignItems="center" flexWrap="wrap" sx={{ flexShrink: 0, px: pad, py: 0.5, columnGap: 0.5, borderTop: "1px solid", borderColor: "divider" }}>
        {fixing ? (
          <>
            {timed && (
              <>
                <Button size="small" onClick={() => fix(lyrics.offset_ms - NUDGE_MS)}>Sooner</Button>
                <Typography variant="caption" sx={{ minWidth: 44, textAlign: "center", fontVariantNumeric: "tabular-nums" }}>{lyrics.offset_ms > 0 ? "+" : ""}{(lyrics.offset_ms / 1000).toFixed(2)} s</Typography>
                <Button size="small" onClick={() => fix(lyrics.offset_ms + NUDGE_MS)}>Later</Button>
              </>
            )}
            <Button size="small" onClick={() => fix(lyrics.offset_ms, true)}>Wrong words</Button>
            <Box sx={{ flex: 1 }} />
            <Button size="small" onClick={() => setFixing(false)}>Done</Button>
          </>
        ) : (
          <>
            <Typography variant="caption" color="text.secondary" sx={{ flex: 1 }}>
              {lyrics.source === "lrclib" ? "From LRCLIB" : "From the song's own files"}{timed ? "" : " · no times, so they don't scroll"}
            </Typography>
            <Button size="small" onClick={() => setFixing(true)}>Fix</Button>
          </>
        )}
      </Stack>
    </Box>
  );
}

function Note({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <Stack alignItems="center" justifyContent="center" spacing={2} sx={{ height: "100%", p: 3, textAlign: "center", overflow: "auto" }}>
      <Typography color="text.secondary" sx={{ maxWidth: 360 }}>{children}</Typography>
      {action}
    </Stack>
  );
}

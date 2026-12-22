// The song and its play controls, laid over the full-screen visualizer
// (phone full screen and the PC's pop-out window).
import { useEffect, useState } from "react";
import { Box, IconButton, LinearProgress, Stack, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import PauseIcon from "@mui/icons-material/PauseRounded";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import { api, PlayerCommand, PlayerStatus, Track } from "../api";

export interface SongControlsProps {
  status: PlayerStatus | null;
  /** The library song playing, when known. */
  track?: Track | null;
  command: (cmd: PlayerCommand) => void;
  /** Bigger buttons (a phone held at arm's length, a TV across the room). */
  large?: boolean;
  /** Where the song is, when it comes apart from `status` (the app's player
   * keeps the position separate so its ticks don't redraw everything). */
  clock?: { position_ms: number; duration_ms: number | null };
}

export default function SongControls({ status, track, command, large, clock }: SongControlsProps) {
  // Position moves between status pushes; tick it along while playing.
  const [now, setNow] = useState(() => Date.now());
  const playing = status?.state === "playing";
  useEffect(() => {
    if (!playing) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [playing]);
  const [at, setAt] = useState({ pos: 0, t: Date.now() });
  const posMs = clock ? clock.position_ms : status?.position_ms ?? 0;
  useEffect(() => setAt({ pos: posMs, t: Date.now() }), [posMs, status?.item_id]);

  if (!status) return null;
  const stopped = status.state === "stopped" && !status.path;
  const title = track?.title || status.podcast?.title || status.path?.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") || "";
  const artist = track?.artist || status.podcast?.show || "";
  const dur = (clock ? clock.duration_ms : status.duration_ms) ?? track?.duration_ms ?? 0;
  const pos = Math.min(dur, at.pos + (playing ? now - at.t : 0));
  const icon = large ? 44 : 36;
  const btn = { color: "#fff", "&:hover": { bgcolor: "rgba(255,255,255,0.12)" } };

  return (
    <Stack alignItems="center" spacing={0.5} sx={{ color: "#fff", px: 2, boxSizing: "border-box", width: "100%", maxWidth: 560, mx: "auto" }}
      onClick={(e) => e.stopPropagation()}>
      <Box sx={{ width: "100%", textAlign: "center", minWidth: 0 }}>
        <Typography variant={large ? "h6" : "subtitle1"} noWrap sx={{ fontWeight: 700, lineHeight: 1.3 }}>
          {stopped ? "Nothing playing" : title}
        </Typography>
        {!stopped && artist && <Typography variant="body2" noWrap sx={{ opacity: 0.8 }}>{artist}</Typography>}
      </Box>
      {!stopped && dur > 0 && (
        <LinearProgress variant="determinate" value={(100 * pos) / dur}
          sx={{ width: "100%", height: 3, borderRadius: 2, bgcolor: "rgba(255,255,255,0.2)" }} />
      )}
      <Stack direction="row" alignItems="center" spacing={large ? 3 : 2}>
        <IconButton aria-label="Previous song" sx={btn} onClick={() => command("prev")}><SkipPreviousIcon sx={{ fontSize: icon }} /></IconButton>
        <IconButton aria-label={playing ? "Pause" : "Play"} onClick={() => command("toggle")}
          sx={{ bgcolor: "rgba(255,255,255,0.92)", color: "#000", width: icon + 24, height: icon + 24, "&:hover": { bgcolor: "#fff" } }}>
          {playing ? <PauseIcon sx={{ fontSize: icon }} /> : <PlayArrowIcon sx={{ fontSize: icon }} />}
        </IconButton>
        <IconButton aria-label="Next song" sx={btn} onClick={() => command("next")}><SkipNextIcon sx={{ fontSize: icon }} /></IconButton>
      </Stack>
    </Stack>
  );
}

/** Player status and the playing song, for a window without the player context. */
export function useStandalonePlayer(): { status: PlayerStatus | null; track: Track | null; command: (cmd: PlayerCommand) => void } {
  const [status, setStatus] = useState<PlayerStatus | null>(null);
  const [track, setTrack] = useState<Track | null>(null);
  useEffect(() => {
    let alive = true;
    const un = api.onPlayerStatus((s) => alive && setStatus(s));
    api.playerStatus().then((s) => alive && setStatus(s)).catch(() => {});
    return () => {
      alive = false;
      un.then((f) => f());
    };
  }, []);
  const rel = status?.rel ?? null;
  useEffect(() => {
    let alive = true;
    setTrack(null);
    if (rel) api.trackInfo(rel).then((t) => alive && setTrack(t)).catch(() => {});
    return () => {
      alive = false;
    };
  }, [rel]);
  return { status, track, command: (cmd) => { api.playerCommand(cmd).catch(() => {}); } };
}

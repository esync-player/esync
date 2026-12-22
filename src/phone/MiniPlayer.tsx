// Phone: the player above the tabs. The seek bar runs along its top edge
// and the stars sit on the row below, at the far right, so a thumb going for
// one can't land on the other.
import { useEffect, useState } from "react";
import { Box, ButtonBase, IconButton, Slider, Stack, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import PauseIcon from "@mui/icons-material/PauseRounded";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import RepeatIcon from "@mui/icons-material/RepeatRounded";
import RepeatOneIcon from "@mui/icons-material/RepeatOneRounded";
import QueueMusicIcon from "@mui/icons-material/QueueMusicRounded";
import StarIcon from "@mui/icons-material/StarRounded";
import StarBorderIcon from "@mui/icons-material/StarBorderRounded";
import MusicNoteIcon from "@mui/icons-material/MusicNoteRounded";
import { api, formatTime } from "../api";
import { usePlayer, usePlayerClock } from "../player/PlayerContext";
import { MONO } from "./look";

export default function MiniPlayer({ onExpand, onQueue }: { onExpand: () => void; onQueue: () => void }) {
  const player = usePlayer();
  const clock = usePlayerClock();
  const { status } = player;
  const [seek, setSeek] = useState<number | null>(null);
  const [art, setArt] = useState<string | null>(null);
  const rel = status?.rel ?? null;
  const track = rel ? player.byRel.get(rel) : undefined;
  const podShow = status?.podcast?.show_id ?? null;

  // The position moves between status pushes: tick it along while playing.
  const playing = status?.state === "playing";
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!playing) return;
    const id = window.setInterval(() => setTick((n) => n + 1), 1000);
    return () => window.clearInterval(id);
  }, [playing]);
  const [at, setAt] = useState({ pos: 0, t: Date.now() });
  useEffect(() => setAt({ pos: clock.position_ms, t: Date.now() }), [clock.position_ms, status?.item_id]);

  useEffect(() => {
    let live = true;
    setArt(null);
    if (rel) api.trackArt(rel, 160).then((a) => live && setArt(a)).catch(() => {});
    else if (podShow) api.podcastCover(podShow).then((a) => live && setArt(a)).catch(() => {});
    return () => {
      live = false;
    };
  }, [rel, podShow]);

  if (!status) return null;
  void tick;
  const s = status.settings;
  const stopped = status.state === "stopped" && !status.path;
  const dur = clock.duration_ms ?? track?.duration_ms ?? 0;
  const pos = seek ?? Math.min(dur || Infinity, at.pos + (playing ? Date.now() - at.t : 0));
  const title = track?.title ?? status.podcast?.title ?? status.path?.split(/[\\/]/).pop() ?? "";
  const artist = track?.artist ?? status.podcast?.show ?? "";
  const nextRepeat = s.repeat === "off" ? "all" : s.repeat === "all" ? "one" : "off";
  const rating = track?.rating ?? 0;
  const dim = "text.secondary";

  let swipeY: number | null = null;
  return (
    <Box className="es-panel" sx={{ flexShrink: 0, position: "relative", borderTop: 1, borderColor: "divider" }}
      onTouchStart={(e) => { swipeY = e.touches[0].clientY; }}
      onTouchEnd={(e) => { if (swipeY !== null && swipeY - e.changedTouches[0].clientY > 50) onExpand(); swipeY = null; }}>
      {/* Seek bar along the top edge, with a taller touch strip than it looks. */}
      <Slider min={0} max={Math.max(dur, 1)} value={Math.min(pos, dur)} disabled={stopped || !dur} aria-label="Position"
        onChange={(_, v) => setSeek(v as number)}
        onChangeCommitted={(_, v) => {
          player.command("seek", v as number);
          window.setTimeout(() => setSeek(null), 400);
        }}
        sx={{ position: "absolute", left: 0, right: 0, top: -11, width: "100%", p: "9px 0 !important", height: 4, borderRadius: 0, zIndex: 1,
          "& .MuiSlider-rail": { opacity: 1, bgcolor: "rgba(242,242,244,.18)", borderRadius: 0 },
          "& .MuiSlider-track": { border: 0, borderRadius: 0 },
          "& .MuiSlider-thumb": { width: 12, height: 12, borderRadius: 0, bgcolor: "#F2F2F4", boxShadow: "none", "&:hover, &.Mui-focusVisible, &.Mui-active": { boxShadow: "0 0 0 8px rgba(225,6,44,.25)" } },
          "&.Mui-disabled .MuiSlider-thumb": { display: "none" } }} />

      <Stack direction="row" spacing={1.5} alignItems="center" sx={{ pl: 1.5, pr: 1, pt: 2, pb: 0.5 }}>
        <ButtonBase onClick={onExpand} aria-label="Open the player" sx={{ flex: 1, minWidth: 0, justifyContent: "flex-start", gap: 1.5, textAlign: "left" }}>
          <Box sx={{ width: 48, height: 48, flexShrink: 0, overflow: "hidden", bgcolor: "action.hover", display: "grid", placeItems: "center" }}>
            {art ? <img src={art} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <MusicNoteIcon color="disabled" />}
          </Box>
          <Box sx={{ minWidth: 0, flex: 1 }}>
            <Typography variant="body2" noWrap sx={{ fontWeight: 600 }}>{stopped ? "Nothing playing" : title}</Typography>
            {!stopped && (
              <Typography variant="caption" noWrap component="div" color="text.secondary">
                {artist}{artist ? " · " : ""}<Box component="span" sx={{ fontFamily: MONO, fontSize: 11 }}>{formatTime(pos)}{dur ? ` / ${formatTime(dur)}` : ""}</Box>
              </Typography>
            )}
          </Box>
        </ButtonBase>
        <IconButton onClick={() => player.command("toggle")} aria-label={playing ? "Pause" : "Play"}
          sx={{ width: 48, height: 48, borderRadius: 0, bgcolor: "#F2F2F4", color: "#0A0A0C", flexShrink: 0, "&:hover": { bgcolor: "#F2F2F4" } }}>
          {playing ? <PauseIcon /> : <PlayArrowIcon />}
        </IconButton>
        <IconButton onClick={() => player.command("next")} aria-label="Next song" sx={{ width: 44, height: 48, flexShrink: 0 }}><SkipNextIcon /></IconButton>
      </Stack>

      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ px: 0.5, pb: 0.5 }}>
        <Stack direction="row" alignItems="center">
          <IconButton aria-label="Shuffle" aria-pressed={s.shuffle} sx={{ width: 44, height: 44, color: s.shuffle ? "primary.main" : dim }}
            onClick={() => player.updateSettings({ shuffle: !s.shuffle })}><ShuffleIcon fontSize="small" /></IconButton>
          <IconButton aria-label={s.repeat === "off" ? "Repeat off" : s.repeat === "all" ? "Repeat all" : "Repeat one"} sx={{ width: 44, height: 44, color: s.repeat === "off" ? dim : "primary.main" }}
            onClick={() => player.updateSettings({ repeat: nextRepeat })}>{s.repeat === "one" ? <RepeatOneIcon fontSize="small" /> : <RepeatIcon fontSize="small" />}</IconButton>
          <ButtonBase onClick={onQueue} aria-label="Queue" sx={{ height: 44, px: 1, gap: 0.75, color: "text.secondary", fontSize: 12 }}>
            <QueueMusicIcon fontSize="small" sx={{ color: "text.primary" }} />Queue
          </ButtonBase>
        </Stack>
        {track && (
          <Stack direction="row" role="group" aria-label="Rating">
            {[1, 2, 3, 4, 5].map((n) => (
              <IconButton key={n} aria-label={`Rate ${n} ${n === 1 ? "star" : "stars"}`} sx={{ width: 40, height: 44, borderRadius: 0, p: 0, color: n <= rating ? "primary.main" : "#8A8C93" }}
                // Tapping the rating it already has clears it.
                onClick={() => player.rate([track.rel], rating === n ? 0 : n)}>
                {n <= rating ? <StarIcon sx={{ fontSize: 23 }} /> : <StarBorderIcon sx={{ fontSize: 23 }} />}
              </IconButton>
            ))}
          </Stack>
        )}
      </Stack>
    </Box>
  );
}

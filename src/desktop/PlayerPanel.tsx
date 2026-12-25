// The player section of the main window. Slim by default; made taller, it
// shows the cover and title big.
import { useEffect, useState } from "react";
import { Box, ButtonBase, IconButton, Slider, Stack, Tooltip, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import PauseIcon from "@mui/icons-material/PauseRounded";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import RepeatIcon from "@mui/icons-material/RepeatRounded";
import RepeatOneIcon from "@mui/icons-material/RepeatOneRounded";
import VolumeUpIcon from "@mui/icons-material/VolumeUpRounded";
import VolumeOffIcon from "@mui/icons-material/VolumeOffRounded";
import EqualizerIcon from "@mui/icons-material/GraphicEqRounded";
import StarIcon from "@mui/icons-material/StarRounded";
import StarBorderIcon from "@mui/icons-material/StarBorderRounded";
import MusicNoteIcon from "@mui/icons-material/MusicNoteRounded";
import { formatQuality, formatTime } from "../api";
import { MenuDots, useSongMenu } from "../components/SongMenu";
import { usePlayer } from "../player/PlayerContext";
import { DISPLAY, MONO, SMALL_R } from "../phone/look";
import { outputTip } from "../shell/PlayerBar";
import { useArt, usePosition } from "./playing";

/** From this height on it's the big layout. */
const BIG = 168;

const slider = {
  height: 4, borderRadius: 0, p: "8px 0 !important",
  "& .MuiSlider-rail": { opacity: 1, bgcolor: "var(--line2)" },
  "& .MuiSlider-track": { border: 0 },
  "& .MuiSlider-thumb": { width: 12, height: 12, borderRadius: SMALL_R, bgcolor: "text.primary", boxShadow: "none", "&::before": { boxShadow: "none" }, "&:hover, &.Mui-focusVisible, &.Mui-active": { boxShadow: "0 0 0 7px var(--hov)" } },
};

export default function PlayerPanel({ height, width, indent, onSound }: {
  height: number;
  width: number;
  /** Left padding (the eSync button can sit there). */
  indent: number;
  onSound: () => void;
}) {
  const player = usePlayer();
  const songMenu = useSongMenu();
  const { status } = player;
  const track = status?.rel ? player.byRel.get(status.rel) : undefined;
  const art = useArt(status, height >= BIG ? 500 : 200);
  const { pos, dur } = usePosition(status, track?.duration_ms);
  const [seek, setSeek] = useState<number | null>(null);
  useEffect(() => setSeek(null), [status?.item_id]);
  if (!status) return null;

  const s = status.settings;
  const playing = status.state === "playing";
  const stopped = status.state === "stopped" && !status.path;
  const title = stopped ? "Nothing playing" : track?.title ?? status.podcast?.title ?? status.path?.split(/[\\/]/).pop() ?? "";
  const by = stopped ? "" : track ? [track.artist, track.album].filter(Boolean).join(" · ") : status.podcast?.show ?? "";
  const quality = status.format && !stopped ? formatQuality(status.codec, status.format.bits, status.format.rate) : "";
  const rating = track?.rating ?? 0;
  const nextRepeat = s.repeat === "off" ? "all" : s.repeat === "all" ? "one" : "off";
  const repeatLabel = s.repeat === "off" ? "Repeat off" : s.repeat === "all" ? "Repeat all" : "Repeat one";
  const big = height >= BIG;
  const at = seek ?? pos;
  // What's left for the text and buttons, beside the cover.
  const room = width - indent - height;
  const btn = { width: 40, height: 40, borderRadius: SMALL_R };
  const time = { fontFamily: MONO, fontSize: 11.5, color: "text.secondary", flexShrink: 0, minWidth: 36 };

  return (
    <Box onContextMenu={track ? (e) => { e.preventDefault(); songMenu({ x: e.clientX, y: e.clientY, rels: [track.rel], inQueue: {} }); } : undefined}
      sx={{ height: "100%", display: "flex", alignItems: "center", gap: 2, p: 1.5, pl: `${indent}px` }}>
      <Box sx={{ width: height - 26, height: height - 26, flexShrink: 0, borderRadius: SMALL_R, overflow: "hidden", bgcolor: "action.hover", display: "grid", placeItems: "center" }}>
        {art ? <img src={art} alt="" draggable={false} style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <MusicNoteIcon color="disabled" />}
      </Box>
      <Box sx={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", justifyContent: "center", gap: big ? `${Math.max(6, Math.min(20, Math.round(height * 0.06)))}px` : 0 }}>
        {big && (
          <Box sx={{ minWidth: 0 }}>
            <Typography noWrap sx={{ fontFamily: DISPLAY, fontWeight: 700, letterSpacing: "-.02em", lineHeight: 1.15, fontSize: Math.max(26, Math.min(54, Math.round(height * 0.19))) }}>{title}</Typography>
            <Typography noWrap color="text.secondary" sx={{ fontSize: 15 }}>{by}</Typography>
          </Box>
        )}
        <Stack direction="row" alignItems="center" gap={1.5}>
          <Box sx={time}>{formatTime(at)}</Box>
          <Slider min={0} max={Math.max(dur, 1)} value={Math.min(at, dur)} disabled={stopped || !dur} aria-label="Position in the song" sx={slider}
            onChange={(_, v) => setSeek(v as number)}
            onChangeCommitted={(_, v) => {
              player.command("seek", v as number);
              window.setTimeout(() => setSeek(null), 400);
            }} />
          <Box sx={{ ...time, textAlign: "right" }}>{dur ? formatTime(dur) : ""}</Box>
        </Stack>
        <Box sx={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr) auto minmax(0, 1fr)", alignItems: "center", gap: 1.5 }}>
          <Stack direction="row" alignItems="center" gap={1.75} sx={{ minWidth: 0 }}>
            {!big && (
              <Box sx={{ minWidth: 0 }}>
                <Typography noWrap sx={{ fontWeight: 600, fontSize: 15, lineHeight: 1.3 }}>{title}</Typography>
                <Typography noWrap color="text.secondary" sx={{ fontSize: 13, lineHeight: 1.3 }}>{by}</Typography>
              </Box>
            )}
            {track && (big || room > 520) && <Box sx={{ order: 1 }}><MenuDots onOpen={(at) => songMenu({ ...at, rels: [track.rel], inQueue: {} })} /></Box>}
            {track && (big || room > 760) && (
              <Stack direction="row" role="group" aria-label="Rating" sx={{ flexShrink: 0 }}>
                {[1, 2, 3, 4, 5].map((n) => (
                  <ButtonBase key={n} aria-label={`Rate ${n} ${n === 1 ? "star" : "stars"}`} sx={{ width: 27, height: 36, borderRadius: SMALL_R, color: n <= rating ? "var(--mark)" : "var(--line2)" }}
                    // Clicking the rating it already has clears it.
                    onClick={() => player.rate([track.rel], rating === n ? 0 : n)}>
                    {n <= rating ? <StarIcon sx={{ fontSize: 21 }} /> : <StarBorderIcon sx={{ fontSize: 21 }} />}
                  </ButtonBase>
                ))}
              </Stack>
            )}
          </Stack>
          <Stack direction="row" alignItems="center" gap={0.25}>
            <Tooltip title={s.shuffle ? "Shuffle on" : "Shuffle off"}>
              <IconButton aria-label="Shuffle" aria-pressed={s.shuffle} onClick={() => player.updateSettings({ shuffle: !s.shuffle })} sx={{ ...btn, color: s.shuffle ? "var(--acct)" : "text.secondary" }}><ShuffleIcon fontSize="small" /></IconButton>
            </Tooltip>
            <IconButton aria-label="Previous song" onClick={() => player.command("prev")} sx={btn}><SkipPreviousIcon /></IconButton>
            <IconButton aria-label={playing ? "Pause" : "Play"} onClick={() => player.command("toggle")}
              sx={{ width: 48, height: 48, mx: 0.5, borderRadius: SMALL_R, bgcolor: "text.primary", color: "var(--bg)", "&:hover": { bgcolor: "text.primary", opacity: 0.9 } }}>
              {playing ? <PauseIcon sx={{ fontSize: 28 }} /> : <PlayArrowIcon sx={{ fontSize: 28 }} />}
            </IconButton>
            <IconButton aria-label="Next song" onClick={() => player.command("next")} sx={btn}><SkipNextIcon /></IconButton>
            <Tooltip title={repeatLabel}>
              <IconButton aria-label={repeatLabel} onClick={() => player.updateSettings({ repeat: nextRepeat })} sx={{ ...btn, color: s.repeat === "off" ? "text.secondary" : "var(--acct)" }}>
                {s.repeat === "one" ? <RepeatOneIcon fontSize="small" /> : <RepeatIcon fontSize="small" />}
              </IconButton>
            </Tooltip>
          </Stack>
          <Stack direction="row" alignItems="center" justifyContent="flex-end" gap={0.75} sx={{ minWidth: 0 }}>
            {quality && room > 1040 && (
              <Tooltip title={outputTip(status)}>
                <Box sx={{ flexShrink: 0, fontFamily: MONO, fontSize: 10.5, letterSpacing: ".5px", px: 0.75, py: 0.35, border: "1px solid", borderRadius: SMALL_R, whiteSpace: "nowrap",
                  borderColor: status.bit_perfect ? "var(--acct)" : "var(--line2)", color: status.bit_perfect ? "var(--acct)" : "text.secondary" }}>
                  {status.bit_perfect ? `${quality} · BIT-PERFECT` : quality}
                </Box>
              </Tooltip>
            )}
            <Tooltip title="Equalizer and sound">
              <IconButton aria-label="Equalizer and sound" onClick={onSound} sx={{ ...btn, color: s.eq.enabled || s.exclusive ? "var(--acct)" : "text.secondary" }}><EqualizerIcon fontSize="small" /></IconButton>
            </Tooltip>
            {s.exclusive ? (
              <Tooltip title="Exclusive mode: set the volume on your amp or speakers"><VolumeUpIcon fontSize="small" color="disabled" /></Tooltip>
            ) : (
              <>
                <IconButton aria-label={s.volume > 0 ? "Mute" : "Unmute"} sx={{ ...btn, width: 32 }} onClick={() => player.updateSettings({ volume: s.volume > 0 ? 0 : 0.8 })}>
                  {s.volume > 0 ? <VolumeUpIcon fontSize="small" /> : <VolumeOffIcon fontSize="small" />}
                </IconButton>
                <Slider min={0} max={1} step={0.01} value={s.volume} onChange={(_, v) => player.updateSettings({ volume: v as number })} aria-label="Volume" sx={{ ...slider, width: room > 640 ? 92 : 64, mr: 0.75, flexShrink: 0 }} />
              </>
            )}
          </Stack>
        </Box>
      </Box>
    </Box>
  );
}

// The player along the bottom on the computer and the tablet: the phone's
// mini player, stretched out. The seek bar runs along the top edge, the
// play button is a solid square in the middle, and the stars sit beside the
// song, well below the seek bar.
import { useEffect, useState } from "react";
import { Box, ButtonBase, IconButton, Slider, Stack, Tooltip, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import PauseIcon from "@mui/icons-material/PauseRounded";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import RepeatIcon from "@mui/icons-material/RepeatRounded";
import RepeatOneIcon from "@mui/icons-material/RepeatOneRounded";
import QueueMusicIcon from "@mui/icons-material/QueueMusicRounded";
import VolumeUpIcon from "@mui/icons-material/VolumeUpRounded";
import VolumeOffIcon from "@mui/icons-material/VolumeOffRounded";
import EqualizerIcon from "@mui/icons-material/GraphicEqRounded";
import StarIcon from "@mui/icons-material/StarRounded";
import StarBorderIcon from "@mui/icons-material/StarBorderRounded";
import MusicNoteIcon from "@mui/icons-material/MusicNoteRounded";
import { api, formatQuality, formatTime, PlayerStatus } from "../api";
import { usePlayer, usePlayerClock } from "../player/PlayerContext";
import { ink, MONO } from "../phone/look";

/** Too narrow for one row: a tablet held upright, or a small window. */
const NARROW = "@media (max-width: 1099px)";

export default function PlayerBar({ onQueue, onSound, onExpand, touch = false }: {
  onQueue: () => void;
  /** The equalizer and sound settings (the computer only). */
  onSound?: () => void;
  /** Open the full-screen player (the tablet). */
  onExpand?: () => void;
  /** Tablet: bigger targets, and the phone's own volume buttons instead of a slider. */
  touch?: boolean;
}) {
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
  const artist = track ? [track.artist, track.album].filter(Boolean).join(" · ") : status.podcast?.show ?? "";
  const nextRepeat = s.repeat === "off" ? "all" : s.repeat === "all" ? "one" : "off";
  const rating = track?.rating ?? 0;
  const fmt = status.format;
  const quality = fmt && !stopped ? formatQuality(status.codec, fmt.bits, fmt.rate) : "";
  const btn = touch ? 52 : 44;
  const starsW = 5 * (touch ? 40 : 30);
  const dim = "text.secondary";

  const nowPlaying = (
    <>
      <Box sx={{ width: touch ? 60 : 56, height: touch ? 60 : 56, flexShrink: 0, overflow: "hidden", bgcolor: "action.hover", display: "grid", placeItems: "center" }}>
        {art ? <img src={art} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <MusicNoteIcon color="disabled" />}
      </Box>
      <Box sx={{ minWidth: 0, flex: 1 }}>
        <Typography noWrap sx={{ fontWeight: 600, fontSize: 15 }}>{stopped ? "Nothing playing" : title}</Typography>
        {!stopped && <Typography variant="body2" noWrap color="text.secondary">{artist}</Typography>}
        {!stopped && (
          <Typography noWrap sx={{ fontFamily: MONO, fontSize: 11, color: "text.secondary", mt: 0.25 }}>
            {formatTime(pos)}{dur ? ` / ${formatTime(dur)}` : ""}
          </Typography>
        )}
      </Box>
    </>
  );

  return (
    <Box className="es-panel" sx={{ position: "relative", flexShrink: 0, borderTop: 1, borderColor: "divider" }}>
      {/* Seek bar along the top edge, with a taller grab strip than it looks. */}
      <Slider min={0} max={Math.max(dur, 1)} value={Math.min(pos, dur)} disabled={stopped || !dur} aria-label="Position"
        onChange={(_, v) => setSeek(v as number)}
        onChangeCommitted={(_, v) => {
          player.command("seek", v as number);
          window.setTimeout(() => setSeek(null), 400);
        }}
        sx={{ position: "absolute", left: 0, right: 0, top: -11, width: "100%", p: "9px 0 !important", height: 4, borderRadius: 0, zIndex: 1,
          "& .MuiSlider-rail": { opacity: 1, bgcolor: ink(0.18), borderRadius: 0 },
          "& .MuiSlider-track": { border: 0, borderRadius: 0 },
          "& .MuiSlider-thumb": { width: 12, height: 12, borderRadius: 0, bgcolor: "text.primary", boxShadow: "none", "&:hover, &.Mui-focusVisible, &.Mui-active": { boxShadow: "0 0 0 8px rgba(225,6,44,.25)" } },
          "&.Mui-disabled .MuiSlider-thumb": { display: "none" } }} />

      {/* Wide: the song and its stars, the transport in the middle, the rest on
          the right. Narrow (a tablet held upright): two rows, like the phone's
          player, with the stars on the second row. */}
      <Box sx={{ display: "grid", alignItems: "center", columnGap: 2, px: 2,
        gridTemplateColumns: "minmax(0, 1fr) auto minmax(0, 1fr)", gridTemplateAreas: '"np tr rt"', gridTemplateRows: `${touch ? 96 : 84}px`,
        [NARROW]: { gridTemplateColumns: "minmax(0, 1fr) auto", gridTemplateAreas: '"np tr" "st rt"', gridTemplateRows: `${touch ? 88 : 76}px 52px` } }}>
        {/* Now playing (on the tablet, tap it for the full-screen player) */}
        {onExpand ? (
          <ButtonBase onClick={onExpand} aria-label="Open the player" sx={{ gridArea: "np", minWidth: 0, justifyContent: "flex-start", gap: 1.5, textAlign: "left", pr: track ? `${starsW + 16}px` : 0, [NARROW]: { pr: 0 } }}>{nowPlaying}</ButtonBase>
        ) : (
          <Stack direction="row" spacing={1.5} alignItems="center" sx={{ gridArea: "np", minWidth: 0, pr: track ? `${starsW + 16}px` : 0, [NARROW]: { pr: 0 } }}>{nowPlaying}</Stack>
        )}
          {track && (
            <Stack direction="row" role="group" aria-label="Rating" sx={{ gridArea: "np", justifySelf: "end", zIndex: 1, [NARROW]: { gridArea: "st", justifySelf: "start", ml: -1 } }}>
              {[1, 2, 3, 4, 5].map((n) => (
                <IconButton key={n} aria-label={`Rate ${n} ${n === 1 ? "star" : "stars"}`}
                  sx={{ width: touch ? 40 : 30, height: touch ? 48 : 36, borderRadius: 0, p: 0, color: n <= rating ? "primary.main" : ink(0.45) }}
                  // Clicking the rating it already has clears it.
                  onClick={() => player.rate([track.rel], rating === n ? 0 : n)}>
                  {n <= rating ? <StarIcon sx={{ fontSize: touch ? 24 : 21 }} /> : <StarBorderIcon sx={{ fontSize: touch ? 24 : 21 }} />}
                </IconButton>
              ))}
            </Stack>
          )}

        {/* Transport */}
        <Stack direction="row" alignItems="center" spacing={0.5} sx={{ gridArea: "tr" }}>
          <Tooltip title={s.shuffle ? "Shuffle on" : "Shuffle off"}>
            <IconButton aria-label="Shuffle" aria-pressed={s.shuffle} sx={{ width: btn, height: btn, borderRadius: 0, color: s.shuffle ? "primary.main" : dim }}
              onClick={() => player.updateSettings({ shuffle: !s.shuffle })}><ShuffleIcon fontSize="small" /></IconButton>
          </Tooltip>
          <IconButton aria-label="Previous song" onClick={() => player.command("prev")} sx={{ width: btn, height: btn, borderRadius: 0 }}><SkipPreviousIcon /></IconButton>
          <IconButton onClick={() => player.command("toggle")} aria-label={playing ? "Pause" : "Play"}
            sx={{ width: touch ? 60 : 52, height: touch ? 60 : 52, mx: 0.5, borderRadius: 0, bgcolor: "text.primary", color: "background.default",
              "&:hover": { bgcolor: "text.primary", opacity: 0.9 } }}>
            {playing ? <PauseIcon sx={{ fontSize: 30 }} /> : <PlayArrowIcon sx={{ fontSize: 30 }} />}
          </IconButton>
          <IconButton aria-label="Next song" onClick={() => player.command("next")} sx={{ width: btn, height: btn, borderRadius: 0 }}><SkipNextIcon /></IconButton>
          <Tooltip title={s.repeat === "off" ? "Repeat off" : s.repeat === "all" ? "Repeat all" : "Repeat one"}>
            <IconButton aria-label={s.repeat === "off" ? "Repeat off" : s.repeat === "all" ? "Repeat all" : "Repeat one"}
              sx={{ width: btn, height: btn, borderRadius: 0, color: s.repeat === "off" ? dim : "primary.main" }}
              onClick={() => player.updateSettings({ repeat: nextRepeat })}>{s.repeat === "one" ? <RepeatOneIcon fontSize="small" /> : <RepeatIcon fontSize="small" />}</IconButton>
          </Tooltip>
        </Stack>

        {/* Quality, sound, queue, volume */}
        <Stack direction="row" alignItems="center" justifyContent="flex-end" spacing={1} sx={{ gridArea: "rt", minWidth: 0 }}>
          {quality && (
            <Tooltip title={outputTip(status)}>
              <Box sx={{ display: "none", "@media (min-width: 1400px)": { display: "block" }, flexShrink: 0, fontFamily: MONO, fontSize: 10.5, letterSpacing: ".5px", px: 0.75, py: 0.35, border: "1px solid",
                borderColor: status.bit_perfect ? "primary.main" : ink(0.3), color: status.bit_perfect ? "primary.main" : "text.secondary", whiteSpace: "nowrap" }}>
                {status.bit_perfect ? `${quality} · BIT-PERFECT` : quality}
              </Box>
            </Tooltip>
          )}
          {onSound && (
            <Tooltip title="Equalizer and sound">
              <IconButton aria-label="Equalizer and sound" onClick={onSound} sx={{ borderRadius: 0, color: s.eq.enabled || s.exclusive ? "primary.main" : dim }}><EqualizerIcon fontSize="small" /></IconButton>
            </Tooltip>
          )}
          <ButtonBase onClick={onQueue} aria-label="Queue" sx={{ height: btn, px: 1, gap: 0.75, color: "text.secondary", fontSize: 12, flexShrink: 0 }}>
            <QueueMusicIcon fontSize="small" sx={{ color: "text.primary" }} />Queue
          </ButtonBase>
          {!touch && (s.exclusive ? (
            <Tooltip title="Exclusive mode: set the volume on your amp or speakers">
              <VolumeUpIcon fontSize="small" color="disabled" />
            </Tooltip>
          ) : (
            <Stack direction="row" alignItems="center" spacing={0.5} sx={{ flexShrink: 0 }}>
              <IconButton aria-label={s.volume > 0 ? "Mute" : "Unmute"} sx={{ borderRadius: 0 }} onClick={() => player.updateSettings({ volume: s.volume > 0 ? 0 : 0.8 })}>
                {s.volume > 0 ? <VolumeUpIcon fontSize="small" /> : <VolumeOffIcon fontSize="small" />}
              </IconButton>
              <Slider size="small" sx={{ width: 96, "& .MuiSlider-thumb": { borderRadius: 0, width: 10, height: 10 }, "& .MuiSlider-rail, & .MuiSlider-track": { borderRadius: 0 } }}
                min={0} max={1} step={0.01} value={s.volume} onChange={(_, v) => player.updateSettings({ volume: v as number })} aria-label="Volume" />
            </Stack>
          ))}
        </Stack>
      </Box>
    </Box>
  );
}

export function outputTip(status: PlayerStatus): string {
  const o = status.output;
  if (!o) return "";
  const mode = o.exclusive ? `exclusive, ${o.valid_bits}-bit` : "shared with other apps";
  let tip = `${o.device}: ${+(o.rate / 1000).toFixed(1)} kHz, ${mode}`;
  if (status.bit_perfect) tip += ". The file's audio reaches your device unchanged.";
  if (o.note) tip += `. ${o.note}`;
  return tip;
}

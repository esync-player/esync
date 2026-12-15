import { useEffect, useState } from "react";
import { Box, Chip, IconButton, Slider, Stack, Tooltip, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import PauseIcon from "@mui/icons-material/PauseRounded";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import RepeatIcon from "@mui/icons-material/RepeatRounded";
import RepeatOneIcon from "@mui/icons-material/RepeatOneRounded";
import VolumeUpIcon from "@mui/icons-material/VolumeUpRounded";
import VolumeOffIcon from "@mui/icons-material/VolumeOffRounded";
import QueueMusicIcon from "@mui/icons-material/QueueMusicRounded";
import EqualizerIcon from "@mui/icons-material/GraphicEqRounded";
import MusicNoteIcon from "@mui/icons-material/MusicNoteRounded";
import { api, formatQuality, formatTime } from "../api";
import { usePlayer } from "../player/PlayerContext";
import Stars from "./Stars";
import StarSlider from "./StarSlider";
import { isPhone } from "../platform";

export default function NowPlayingBar({ onQueue, onSound, onExpand }: { onQueue: () => void; onSound: () => void; onExpand?: () => void }) {
  const player = usePlayer();
  const { status } = player;
  const [seek, setSeek] = useState<number | null>(null);
  const [art, setArt] = useState<string | null>(null);
  const rel = status?.rel ?? null;
  const track = rel ? player.byRel.get(rel) : undefined;

  const podShow = status?.podcast?.show_id ?? null;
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
  const s = status.settings;
  const stopped = status.state === "stopped" && !status.path;
  const dur = status.duration_ms ?? track?.duration_ms ?? 0;
  const pos = seek ?? status.position_ms;
  const pod = status.podcast;
  const title = track?.title ?? pod?.title ?? status.path?.split(/[\\/]/).pop() ?? "";
  const artist = track ? [track.artist, track.album].filter(Boolean).join(" · ") : pod?.show ?? "";
  const fmt = status.format;
  const quality = fmt ? formatQuality(status.codec, fmt.bits, fmt.rate) : "";
  const nextRepeat = s.repeat === "off" ? "all" : s.repeat === "all" ? "one" : "off";

  if (isPhone) {
    // Phone: one compact bar above the page tabs.
    return (
      <Box sx={{ flexShrink: 0, borderTop: 1, borderColor: "divider", bgcolor: "background.paper", px: 1.5, pt: 1 }}>
        <Stack direction="row" spacing={1.25} alignItems="center">
          <Box onClick={onExpand} sx={{ width: 48, height: 48, borderRadius: 1.5, flexShrink: 0, overflow: "hidden", bgcolor: "action.hover", display: "grid", placeItems: "center" }}>
            {art ? <img src={art} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <MusicNoteIcon color="disabled" />}
          </Box>
          <Box sx={{ minWidth: 0, flex: 1 }} onClick={onExpand} role="button" aria-label="Open the player">
            <Typography variant="body2" noWrap sx={{ fontWeight: 600 }}>{stopped ? "Nothing playing" : title}</Typography>
            {!stopped && <Typography variant="caption" noWrap component="div" color="text.secondary">{artist}</Typography>}
            {track && !stopped && <StarSlider value={track.rating} size={18} onChange={(v) => player.rate([track.rel], v)} />}
          </Box>
          <IconButton size="small" onClick={() => player.updateSettings({ shuffle: !s.shuffle })} color={s.shuffle ? "primary" : "default"} aria-label="Shuffle">
            <ShuffleIcon fontSize="small" />
          </IconButton>
          <IconButton onClick={() => player.command("toggle")} aria-label={status.state === "playing" ? "Pause" : "Play"}
            sx={{ bgcolor: "primary.main", color: "primary.contrastText", "&:hover": { bgcolor: "primary.main" }, width: 44, height: 44 }}>
            {status.state === "playing" ? <PauseIcon /> : <PlayArrowIcon />}
          </IconButton>
          <IconButton onClick={() => player.command("next")} aria-label="Next"><SkipNextIcon /></IconButton>
          <IconButton size="small" onClick={onQueue} aria-label="Queue"><QueueMusicIcon fontSize="small" /></IconButton>
        </Stack>
        <Slider size="small" min={0} max={Math.max(dur, 1)} value={Math.min(pos, dur)} disabled={stopped || !dur} aria-label="Position"
          sx={{ py: "10px !important", display: "block" }}
          onChange={(_, v) => setSeek(v as number)}
          onChangeCommitted={(_, v) => {
            player.command("seek", v as number);
            window.setTimeout(() => setSeek(null), 400);
          }} />
      </Box>
    );
  }

  return (
    <Box sx={{ height: 88, flexShrink: 0, borderTop: 1, borderColor: "divider", bgcolor: "background.paper", display: "grid",
      gridTemplateColumns: "minmax(220px, 1fr) minmax(360px, 2fr) minmax(220px, 1fr)", alignItems: "center", px: 2, gap: 2 }}>
      {/* Now playing */}
      <Stack direction="row" spacing={1.5} alignItems="center" sx={{ minWidth: 0 }}>
        <Box sx={{ width: 56, height: 56, borderRadius: 2, flexShrink: 0, overflow: "hidden", bgcolor: "action.hover", display: "grid", placeItems: "center" }}>
          {art ? <img src={art} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <MusicNoteIcon color="disabled" />}
        </Box>
        {!stopped && (
          <Box sx={{ minWidth: 0 }}>
            <Typography variant="body1" noWrap sx={{ fontWeight: 600 }}>{title}</Typography>
            <Typography variant="body2" noWrap color="text.secondary">{artist}</Typography>
            {track && <Stars value={track.rating} onChange={(v) => player.rate([track.rel], v)} />}
          </Box>
        )}
      </Stack>

      {/* Transport and seek bar */}
      <Stack alignItems="center" sx={{ minWidth: 0 }}>
        <Stack direction="row" alignItems="center" spacing={1}>
          <Tooltip title={s.shuffle ? "Shuffle on" : "Shuffle off"}>
            <IconButton size="small" onClick={() => player.updateSettings({ shuffle: !s.shuffle })} color={s.shuffle ? "primary" : "default"}>
              <ShuffleIcon fontSize="small" />
            </IconButton>
          </Tooltip>
          <IconButton onClick={() => player.command("prev")} aria-label="Previous"><SkipPreviousIcon /></IconButton>
          <IconButton onClick={() => player.command("toggle")} aria-label={status.state === "playing" ? "Pause" : "Play"}
            sx={{ bgcolor: "primary.main", color: "primary.contrastText", "&:hover": { bgcolor: "primary.main", opacity: 0.9 }, width: 44, height: 44 }}>
            {status.state === "playing" ? <PauseIcon /> : <PlayArrowIcon />}
          </IconButton>
          <IconButton onClick={() => player.command("next")} aria-label="Next"><SkipNextIcon /></IconButton>
          <Tooltip title={s.repeat === "off" ? "Repeat off" : s.repeat === "all" ? "Repeat all" : "Repeat one"}>
            <IconButton size="small" onClick={() => player.updateSettings({ repeat: nextRepeat })} color={s.repeat === "off" ? "default" : "primary"}>
              {s.repeat === "one" ? <RepeatOneIcon fontSize="small" /> : <RepeatIcon fontSize="small" />}
            </IconButton>
          </Tooltip>
        </Stack>
        <Stack direction="row" alignItems="center" spacing={1.5} sx={{ width: "100%", maxWidth: 640 }}>
          <Typography variant="caption" color="text.secondary" sx={{ minWidth: 40, textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
            {stopped ? "" : formatTime(pos)}
          </Typography>
          <Slider size="small" min={0} max={Math.max(dur, 1)} value={Math.min(pos, dur)} disabled={stopped || !dur}
            onChange={(_, v) => setSeek(v as number)}
            onChangeCommitted={(_, v) => {
              player.command("seek", v as number);
              window.setTimeout(() => setSeek(null), 400);
            }} />
          <Typography variant="caption" color="text.secondary" sx={{ minWidth: 40, fontVariantNumeric: "tabular-nums" }}>
            {stopped || !dur ? "" : formatTime(dur)}
          </Typography>
        </Stack>
      </Stack>

      {/* Quality, volume, queue */}
      <Stack direction="row" alignItems="center" spacing={1} justifyContent="flex-end">
        {quality && !stopped && (
          <Tooltip title={outputTip(status)}>
            <Chip size="small" label={status.bit_perfect ? `${quality} · Bit-perfect` : quality} color={status.bit_perfect ? "primary" : "default"} variant={status.bit_perfect ? "filled" : "outlined"} />
          </Tooltip>
        )}
        <Tooltip title="Equalizer and sound">
          <IconButton size="small" onClick={onSound} color={s.eq.enabled || s.exclusive ? "primary" : "default"}><EqualizerIcon fontSize="small" /></IconButton>
        </Tooltip>
        <Tooltip title="Queue">
          <IconButton size="small" onClick={onQueue}><QueueMusicIcon fontSize="small" /></IconButton>
        </Tooltip>
        {s.exclusive ? (
          <Tooltip title="Exclusive mode: set the volume on your amp or speakers">
            <VolumeUpIcon fontSize="small" color="disabled" />
          </Tooltip>
        ) : (
          <>
            <IconButton size="small" onClick={() => player.updateSettings({ volume: s.volume > 0 ? 0 : 0.8 })}>
              {s.volume > 0 ? <VolumeUpIcon fontSize="small" /> : <VolumeOffIcon fontSize="small" />}
            </IconButton>
            <Slider size="small" sx={{ width: 110 }} min={0} max={1} step={0.01} value={s.volume}
              onChange={(_, v) => player.updateSettings({ volume: v as number })} aria-label="Volume" />
          </>
        )}
      </Stack>
    </Box>
  );
}

function outputTip(status: NonNullable<ReturnType<typeof usePlayer>["status"]>): string {
  const o = status.output;
  if (!o) return "";
  const mode = o.exclusive ? `exclusive, ${o.valid_bits}-bit` : "shared with other apps";
  let tip = `${o.device}: ${+(o.rate / 1000).toFixed(1)} kHz, ${mode}`;
  if (status.bit_perfect) tip += ". The file's audio reaches your device unchanged.";
  if (o.note) tip += `. ${o.note}`;
  return tip;
}

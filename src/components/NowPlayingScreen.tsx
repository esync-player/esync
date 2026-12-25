// Phone: the full-screen player, opened by tapping the bar at the bottom.
import { useEffect, useState } from "react";
import { Box, Chip, Dialog, IconButton, ListItemText, Menu, MenuItem, Slider, Stack, Typography } from "@mui/material";
import ExpandMoreIcon from "@mui/icons-material/ExpandMoreRounded";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import PauseIcon from "@mui/icons-material/PauseRounded";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import RepeatIcon from "@mui/icons-material/RepeatRounded";
import RepeatOneIcon from "@mui/icons-material/RepeatOneRounded";
import QueueMusicIcon from "@mui/icons-material/QueueMusicRounded";
import BedtimeIcon from "@mui/icons-material/BedtimeOutlined";
import LyricsIcon from "@mui/icons-material/LyricsOutlined";
import MusicNoteIcon from "@mui/icons-material/MusicNoteRounded";
import { api, formatQuality, formatTime, SleepView } from "../api";
import { usePlayer, usePlayerClock } from "../player/PlayerContext";
import { isIOS } from "../platform";
import { MenuDots, useSongMenu } from "./SongMenu";
import StarSlider from "./StarSlider";
import LyricsPanel from "../lyrics/LyricsPanel";

/** Lyrics in place of the cover, remembered. */
const WORDS_KEY = "esync.player-lyrics";

const SLEEP_MINUTES = [15, 30, 45, 60, 90];

/** iPhone and iPad: clear of the notch, the status bar and the home bar
 * (dialogs fill the whole screen, outside the frame in main.tsx). */
const SAFE = {
  pt: "calc(12px + env(safe-area-inset-top))",
  pr: "calc(24px + env(safe-area-inset-right))",
  pb: "calc(24px + env(safe-area-inset-bottom))",
  pl: "calc(24px + env(safe-area-inset-left))",
};

export default function NowPlayingScreen({ open, onClose, onQueue }: { open: boolean; onClose: () => void; onQueue: () => void }) {
  const player = usePlayer();
  const clock = usePlayerClock();
  const songMenu = useSongMenu();
  const { status } = player;
  const [seek, setSeek] = useState<number | null>(null);
  const [art, setArt] = useState<string | null>(null);
  const [sleep, setSleep] = useState<SleepView | null>(null);
  const [sleepMenu, setSleepMenu] = useState<HTMLElement | null>(null);
  const [pathOpen, setPathOpen] = useState(false);
  const [words, setWordsState] = useState(() => localStorage.getItem(WORDS_KEY) === "1");
  const setWords = (on: boolean) => {
    setWordsState(on);
    localStorage.setItem(WORDS_KEY, on ? "1" : "0");
  };
  const rel = status?.rel ?? null;
  const track = rel ? player.byRel.get(rel) : undefined;
  const podShow = status?.podcast?.show_id ?? null;

  useEffect(() => {
    let live = true;
    setArt(null);
    if (open && rel) api.trackArt(rel, 1024).then((a) => live && setArt(a)).catch(() => {});
    else if (open && podShow) api.podcastCover(podShow).then((a) => live && setArt(a)).catch(() => {});
    return () => {
      live = false;
    };
  }, [rel, open, podShow]);

  useEffect(() => {
    if (!open) return;
    const check = () => api.playerSleepStatus().then(setSleep).catch(() => {});
    check();
    const id = window.setInterval(check, 5000);
    return () => window.clearInterval(id);
  }, [open]);

  if (!status) return null;
  const s = status.settings;
  const stopped = status.state === "stopped" && !status.path;
  const dur = clock.duration_ms ?? track?.duration_ms ?? 0;
  const pos = seek ?? clock.position_ms;
  const title = track?.title ?? status.podcast?.title ?? status.path?.split(/[\\/]/).pop() ?? "";
  const fmt = status.format;
  const quality = fmt ? formatQuality(status.codec, fmt.bits, fmt.rate) : "";
  const nextRepeat = s.repeat === "off" ? "all" : s.repeat === "all" ? "one" : "off";
  const setTimer = async (minutes: number | null, endOfSong = false) => {
    setSleepMenu(null);
    setSleep(await api.playerSleep(minutes, endOfSong).catch(() => null));
  };
  const sleepLabel = sleep ? (sleep.end_of_song ? "End of song" : `${Math.ceil((sleep.seconds ?? 0) / 60)} min`) : null;

  return (
    <Dialog fullScreen open={open} onClose={onClose}>
      <Stack sx={{ height: "100%", px: 3, pt: 1.5, pb: 3, bgcolor: "background.default", ...(isIOS && SAFE) }} spacing={1.5}>
        <Stack direction="row" alignItems="center">
          <IconButton aria-label="Close player" edge="start" onClick={onClose}><ExpandMoreIcon fontSize="large" /></IconButton>
          <Typography variant="body2" color="text.secondary" noWrap sx={{ flex: 1, textAlign: "center", px: 1 }}>{track?.album ?? ""}</Typography>
          {track && <IconButton aria-label="Lyrics" aria-pressed={words} color={words ? "primary" : "default"} onClick={() => setWords(!words)}><LyricsIcon /></IconButton>}
          <IconButton aria-label="Queue" edge={track ? false : "end"} onClick={onQueue}><QueueMusicIcon /></IconButton>
          {track && <MenuDots size={40} onOpen={(at) => songMenu({ ...at, rels: [track.rel], inQueue: {} })} />}
        </Stack>

        {words && track ? (
          <Box sx={{ flex: 1, minHeight: 0, width: "100%", maxWidth: 720, alignSelf: "center" }}>{open && <LyricsPanel size={24} pad={0} />}</Box>
        ) : <Box sx={{ flex: 1, minHeight: 0, display: "grid", placeItems: "center" }}>
          <Box sx={{ width: "100%", maxWidth: "min(100%, 48vh)", aspectRatio: "1", borderRadius: 3, overflow: "hidden", bgcolor: "action.hover", display: "grid", placeItems: "center", boxShadow: 6 }}>
            {art ? <img src={art} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <MusicNoteIcon sx={{ fontSize: 96 }} color="disabled" />}
          </Box>
        </Box>}

        {/* Stars sit under the cover, away from the seek bar: the title is
            between them, so a seek can't land on a star. */}
        <Stack direction="row" justifyContent="center" sx={{ minHeight: 44 }}>
          {track && <StarSlider value={track.rating} size={34} onChange={(v) => player.rate([track.rel], v)} />}
        </Stack>

        <Box sx={{ minWidth: 0 }}>
          <Typography variant="h6" noWrap sx={{ fontWeight: 700 }}>{stopped ? "Nothing playing" : title}</Typography>
          <Typography noWrap color="text.secondary">{track?.artist ?? status.podcast?.show ?? ""}</Typography>
        </Box>

        {/* The seek bar gets a tall touch area of its own. */}
        <Box sx={{ pt: 1 }}>
          <Slider min={0} max={Math.max(dur, 1)} value={Math.min(pos, dur)} disabled={stopped || !dur} aria-label="Position"
            sx={{ py: "18px !important", "& .MuiSlider-thumb": { width: 18, height: 18 }, "& .MuiSlider-rail, & .MuiSlider-track": { height: 5 } }}
            onChange={(_, v) => setSeek(v as number)}
            onChangeCommitted={(_, v) => {
              player.command("seek", v as number);
              window.setTimeout(() => setSeek(null), 400);
            }} />
          <Stack direction="row" justifyContent="space-between" sx={{ mt: -0.5 }}>
            <Typography variant="caption" color="text.secondary" sx={{ fontVariantNumeric: "tabular-nums" }}>{stopped ? "" : formatTime(pos)}</Typography>
            <Typography variant="caption" color="text.secondary" sx={{ fontVariantNumeric: "tabular-nums" }}>{stopped || !dur ? "" : formatTime(dur)}</Typography>
          </Stack>
        </Box>

        <Stack direction="row" alignItems="center" justifyContent="space-between">
          <IconButton aria-label="Shuffle" onClick={() => player.updateSettings({ shuffle: !s.shuffle })} color={s.shuffle ? "primary" : "default"}><ShuffleIcon /></IconButton>
          <IconButton aria-label="Previous" onClick={() => player.command("prev")}><SkipPreviousIcon sx={{ fontSize: 40 }} /></IconButton>
          <IconButton aria-label={status.state === "playing" ? "Pause" : "Play"} onClick={() => player.command("toggle")}
            sx={{ bgcolor: "primary.main", color: "primary.contrastText", "&:hover": { bgcolor: "primary.main" }, width: 72, height: 72 }}>
            {status.state === "playing" ? <PauseIcon sx={{ fontSize: 40 }} /> : <PlayArrowIcon sx={{ fontSize: 40 }} />}
          </IconButton>
          <IconButton aria-label="Next" onClick={() => player.command("next")}><SkipNextIcon sx={{ fontSize: 40 }} /></IconButton>
          <IconButton aria-label="Repeat" onClick={() => player.updateSettings({ repeat: nextRepeat })} color={s.repeat === "off" ? "default" : "primary"}>
            {s.repeat === "one" ? <RepeatOneIcon /> : <RepeatIcon />}
          </IconButton>
        </Stack>

        <Stack direction="row" justifyContent="space-between" alignItems="center" sx={{ pt: 1 }}>
          {quality && !stopped ? <Chip size="small" variant="outlined" label={quality} onClick={() => setPathOpen(true)} /> : <span />}
          <Chip size="small" icon={<BedtimeIcon />} label={sleepLabel ? `Sleep: ${sleepLabel}` : "Sleep timer"} variant={sleep ? "filled" : "outlined"}
            color={sleep ? "primary" : "default"} onClick={(e) => setSleepMenu(e.currentTarget)} />
        </Stack>
      </Stack>

      {/* Where the sound goes: the file, eSync, then the phone and Bluetooth. */}
      <Dialog open={pathOpen} onClose={() => setPathOpen(false)}>
        <Stack spacing={1.5} sx={{ p: 3 }}>
          <Typography variant="h6">Sound quality</Typography>
          <Typography variant="body2">
            <b>Song:</b> {quality || "unknown"}.<br />
            <b>eSync sends:</b> {status.output ? `${+(status.output.rate / 1000).toFixed(1)} kHz, 32-bit float, at the song's own rate` : "nothing yet"}. eSync never lowers the quality.
          </Typography>
          {isIOS ? (
            <Typography variant="body2" color="text.secondary">
              Bluetooth always compresses the sound a little (AirPods and other headphones get AAC). A wired connection or a USB DAC
              keeps the most of it.
            </Typography>
          ) : <Typography variant="body2" color="text.secondary">
            For hi-res over Bluetooth, use headphones with LDAC (or LHDC), then in Developer options set Bluetooth audio codec to LDAC,
            sample rate to 96 kHz, bits per sample to 24, and LDAC playback quality to "Optimized for audio quality". Bluetooth always
            compresses the sound a little; a USB DAC gets it exactly as recorded.
          </Typography>}
        </Stack>
      </Dialog>

      <Menu anchorEl={sleepMenu} open={!!sleepMenu} onClose={() => setSleepMenu(null)}>
        {SLEEP_MINUTES.map((m) => (
          <MenuItem key={m} onClick={() => setTimer(m)}><ListItemText>{m < 60 ? `${m} minutes` : m === 60 ? "1 hour" : "1½ hours"}</ListItemText></MenuItem>
        ))}
        <MenuItem onClick={() => setTimer(null, true)}><ListItemText>End of this song</ListItemText></MenuItem>
        {sleep && <MenuItem onClick={() => setTimer(null)}><ListItemText>Turn off</ListItemText></MenuItem>}
      </Menu>
    </Dialog>
  );
}

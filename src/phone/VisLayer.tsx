// Phone: eSync's own visualizer (MilkDrop, fed the audio the player sends
// out) behind the whole app. Behind the menus it's dimmed, drawn small and
// slow; on the Visualizer tab the panels slide away and it runs at full
// quality. It stops drawing when nothing plays or the screen is off.
import { useEffect, useState } from "react";
import { Box, ButtonBase, IconButton, Stack, Typography } from "@mui/material";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import ChevronLeftIcon from "@mui/icons-material/ChevronLeftRounded";
import ChevronRightIcon from "@mui/icons-material/ChevronRightRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import StarIcon from "@mui/icons-material/StarRounded";
import StarBorderIcon from "@mui/icons-material/StarBorderRounded";
import LockIcon from "@mui/icons-material/Lock";
import LockOpenIcon from "@mui/icons-material/LockOpen";
import LyricsIcon from "@mui/icons-material/LyricsOutlined";
import FullscreenIcon from "@mui/icons-material/Fullscreen";
import CloseFullscreenIcon from "@mui/icons-material/CloseFullscreen";
import VisCanvas, { VisControl, VisPresetInfo } from "../vis/VisCanvas";
import { useVisPrefs } from "../vis/prefs";
import LyricsOverlay from "../lyrics/LyricsOverlay";
import SongControls, { SongControlsProps } from "../vis/SongControls";
import { usePlayer, usePlayerClock } from "../player/PlayerContext";
import { android, isIOS } from "../platform";
import { DISPLAY, MONO } from "./look";

const control = (c: VisControl) => emit("vis-control", c);

export default function VisLayer({ full, playing, immersive, onImmersive, insetLeft = 0, insetBottom = 180 }: {
  /** The Visualizer tab is open. */
  full: boolean;
  playing: boolean;
  /** Full screen: the phone's own bars and eSync's tabs hidden too. */
  immersive: boolean;
  onImmersive: (on: boolean) => void;
  /** Room to leave for the tablet's side rail, and for the player and tabs below. */
  insetLeft?: number;
  insetBottom?: number;
}) {
  const player = usePlayer();
  const [prefs, setPrefs] = useVisPrefs();
  const [info, setInfo] = useState<VisPresetInfo | null>(null);
  const [showControls, setShowControls] = useState(true);
  const [touched, setTouched] = useState(0);

  useEffect(() => {
    const un = listen<VisPresetInfo>("vis-preset", (e) => setInfo(e.payload));
    emit("vis-hello");
    return () => { un.then((f) => f()); };
  }, []);

  // Full screen hides the phone's own bars and keeps the screen on.
  useEffect(() => {
    const set = (on: boolean) => {
      android?.immersive?.(on);
      if (isIOS) invoke("keep_screen_on", { on }).catch(() => {});
    };
    set(immersive);
    return () => set(false);
  }, [immersive]);
  // In full screen the controls fade after a few seconds; a tap brings them back.
  useEffect(() => {
    if (!immersive || !showControls) return;
    const t = window.setTimeout(() => setShowControls(false), 5000);
    return () => window.clearTimeout(t);
  }, [immersive, showControls, touched]);
  useEffect(() => { if (!full) setShowControls(true); }, [full]);

  const background = prefs.background;
  // With the background off, the canvas only exists while it's on screen.
  const on = full || background;
  const track = player.status?.rel ? player.byRel.get(player.status.rel) : null;
  const fav = info ? prefs.favorites.includes(info.name) : false;
  const toggleFav = () => {
    if (!info) return;
    setPrefs({ favorites: fav ? prefs.favorites.filter((f) => f !== info.name) : [...prefs.favorites, info.name] });
  };
  const press = () => setTouched((n) => n + 1);

  return (
    <>
      <Box aria-hidden={!full} onClick={() => { if (immersive) setShowControls(!showControls); }}
        sx={{ position: "absolute", inset: 0, zIndex: 0, bgcolor: "#000", transition: "opacity .5s", opacity: full ? 1 : on ? 0.5 : 0,
          // Under the menus: no touches, and a dark veil so text stays easy to read.
          pointerEvents: full ? "auto" : "none" }}>
        {on && <VisCanvas showName={false} power={full ? "full" : "low"} fps={prefs.backgroundFps} paused={!playing} />}
        {!full && <Box sx={{ position: "absolute", inset: 0, bgcolor: "rgba(10,10,12,.45)" }} />}
      </Box>

      {full && prefs.lyrics && (
        <Box sx={{ position: "absolute", left: immersive ? 0 : insetLeft, right: 0, top: 0, bottom: immersive ? 0 : insetBottom, zIndex: 2, pointerEvents: "none" }}>
          {/* Clear of the song's name and the buttons. */}
          <LyricsOverlay leadMs={prefs.leadMs} bottom={immersive ? (showControls ? "50%" : "12%") : "min(230px, 48%)"} />
        </Box>
      )}

      {/* The Visualizer tab's own controls, over the picture */}
      {full && (!immersive || showControls) && (
        <Box onClick={(e) => { e.stopPropagation(); press(); }}
          sx={{ position: "absolute", left: immersive ? 0 : insetLeft, right: 0, top: 0, bottom: immersive ? 0 : insetBottom, zIndex: 3, display: "flex", flexDirection: "column", justifyContent: "space-between",
            px: 2, pt: 2.5, pb: 2, pointerEvents: "none", "& button": { pointerEvents: "auto" }, animation: "es-rise .45s ease-out",
            "@keyframes es-rise": { from: { transform: "translateY(60px)", opacity: 0 }, to: { transform: "none", opacity: 1 } } }}>
          <Stack direction="row" justifyContent="space-between" alignItems="center">
            <Typography sx={{ fontFamily: MONO, fontSize: 11, letterSpacing: "1.5px", color: "#F2F2F4", bgcolor: "rgba(10,10,12,.55)", px: 1, py: 0.5 }}>
              VISUALIZER · FULL QUALITY
            </Typography>
            <IconButton aria-label={immersive ? "Leave full screen" : "Full screen"} onClick={() => { onImmersive(!immersive); setShowControls(true); }}
              sx={{ width: 48, height: 48, borderRadius: 0, bgcolor: "rgba(10,10,12,.55)", color: "#F2F2F4" }}>
              {immersive ? <CloseFullscreenIcon /> : <FullscreenIcon />}
            </IconButton>
          </Stack>
          <Stack spacing={1.5}>
            {!immersive && track && (
              <Box sx={{ bgcolor: "rgba(10,10,12,.5)", px: 1.75, py: 1.5, alignSelf: "flex-start", maxWidth: "100%" }}>
                <Typography sx={{ fontFamily: DISPLAY, fontWeight: 700, fontSize: 28, letterSpacing: "-.8px", lineHeight: 1.05, color: "#F2F2F4" }} noWrap>{track.title}</Typography>
                <Typography sx={{ color: "#C9CBD1", mt: 0.5 }} noWrap>{track.artist}{track.album ? ` · ${track.album}` : ""}</Typography>
              </Box>
            )}
            {immersive && (
              <Box sx={{ pointerEvents: "auto", bgcolor: "rgba(0,0,0,.45)", py: 1.5, color: "#fff" }}>
                <ClockedSongControls status={player.status} track={track} command={(c) => { player.command(c); press(); }} large />
              </Box>
            )}
            <Typography sx={{ fontFamily: MONO, fontSize: 11, color: "#C9CBD1", textShadow: "0 1px 3px #000" }} noWrap>{info?.name ?? "Starting…"}</Typography>
            <Stack direction="row" spacing={0.75} sx={{ "& button": { width: 44, height: 44, borderRadius: 0, bgcolor: "rgba(10,10,12,.55)", color: "#F2F2F4" } }}>
              <ButtonBase aria-label="Previous preset" onClick={() => { control({ action: "prev" }); press(); }}><ChevronLeftIcon /></ButtonBase>
              <ButtonBase aria-label="Random preset" onClick={() => { control({ action: "random" }); press(); }}><ShuffleIcon fontSize="small" /></ButtonBase>
              <ButtonBase aria-label="Next preset" onClick={() => { control({ action: "next" }); press(); }}><ChevronRightIcon /></ButtonBase>
              <ButtonBase aria-label={fav ? "Remove from favorites" : "Add to favorites"} onClick={() => { toggleFav(); press(); }} sx={{ color: fav ? "#E1062C !important" : undefined }}>
                {fav ? <StarIcon fontSize="small" /> : <StarBorderIcon fontSize="small" />}
              </ButtonBase>
              <ButtonBase aria-label={info?.locked ? "Unlock preset" : "Lock preset"} onClick={() => { control({ action: "lock", locked: !info?.locked }); press(); }}
                sx={{ color: info?.locked ? "#E1062C !important" : undefined }}>
                {info?.locked ? <LockIcon fontSize="small" /> : <LockOpenIcon fontSize="small" />}
              </ButtonBase>
              <ButtonBase aria-label={prefs.lyrics ? "Hide the lyrics" : "Show the lyrics"} aria-pressed={prefs.lyrics} onClick={() => { setPrefs({ lyrics: !prefs.lyrics }); press(); }}
                sx={{ color: prefs.lyrics ? "#E1062C !important" : undefined }}>
                <LyricsIcon fontSize="small" />
              </ButtonBase>
            </Stack>
          </Stack>
        </Box>
      )}
    </>
  );
}

/** The song controls with the player's live position. Kept in its own
 * component so position ticks only redraw the controls, not the visualizer. */
function ClockedSongControls(props: Omit<SongControlsProps, "clock">) {
  const clock = usePlayerClock();
  return <SongControls {...props} clock={clock} />;
}

// The mini player: a small window in an odd shape that floats over other
// apps, see-through around the shape. Drag it anywhere; double-click it (or
// use its button) for the full window.
import { useEffect, useMemo } from "react";
import { Box, ButtonBase, Tooltip } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import PauseIcon from "@mui/icons-material/PauseRounded";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import OpenInFullIcon from "@mui/icons-material/OpenInFullRounded";
import CloseIcon from "@mui/icons-material/CloseRounded";
import Shell, { useSkin } from "../Shell";
import { usePlayer } from "../player/PlayerContext";
import { MARK_PATH } from "../components/BrandMark";
import type { PlayerStatus } from "../api";
import VisCanvas from "../vis/VisCanvas";
import { useLayout } from "./layout";
import { MINI_PAD, MINI_TAG, miniSize, SHAPES } from "./mini";
import { useArt, useSong } from "./playing";
import { useLine, useLyrics, useSongClock } from "../lyrics/lyrics";
import { closeWin, showMain, sizeMini, useWinDrag } from "./windows";

export default function MiniWindow() {
  return <Shell clear>{() => <Mini />}</Shell>;
}

/** Previous, play, next, full window: where each sits on the round shapes. */
const SPOTS = {
  e: [[24, 58], [5, 118], [24, 178], [118, 5]],
  disc: [[50, 196], [108, 212], [166, 196], [108, 6]],
};
/** The close button shows with the pointer: in the opening of the "e", at the disc's edge. */
const CLOSE = { e: [244, 170], disc: [222, 26] };

function Mini() {
  const player = usePlayer();
  const { status } = player;
  const song = useSong(status);
  const art = useArt(status, 300);
  const skin = useSkin();
  const [layout] = useLayout();
  const shape = layout.mini ?? skin.mini;
  const drag = useWinDrag();
  useEffect(() => { sizeMini(miniSize(shape)).catch(() => {}); }, [shape]);

  const playing = status?.state === "playing";
  const stopped = !status || (status.state === "stopped" && !status.path);
  const title = stopped ? "Nothing playing" : song?.title ?? status.podcast?.title ?? status.path?.split(/[\\/]/).pop() ?? "";
  // The line being sung stands in for the artist.
  const clock = useSongClock();
  const lyrics = useLyrics(clock.rel);
  const line = useLine(lyrics, clock);
  const sung = playing && !lyrics?.hidden ? lyrics?.lines[line]?.text : "";
  const by = stopped ? "" : sung || (song?.artist ?? status.podcast?.show ?? "");
  const buttons = [
    { label: "Previous song", icon: <SkipPreviousIcon />, go: () => player.command("prev") },
    { label: playing ? "Pause" : "Play", icon: playing ? <PauseIcon /> : <PlayArrowIcon />, go: () => player.command("toggle") },
    { label: "Next song", icon: <SkipNextIcon />, go: () => player.command("next") },
    { label: "Open the full window", icon: <OpenInFullIcon sx={{ fontSize: 19 }} />, go: () => { showMain(); } },
  ];
  const s = SHAPES[shape];
  const shadow = "drop-shadow(0 6px 10px rgba(0,0,0,.5))";
  // (With the main window put away, closing this closes eSync: see windows.rs.)
  const close = (
    <Tooltip title="Close">
      <ButtonBase className="es-close" aria-label="Close" onClick={() => closeWin("mini")}
        sx={{ width: 28, height: 28, borderRadius: "50%", bgcolor: "rgba(10,10,12,.86)", color: "#fff", opacity: 0, transition: "opacity .15s", "&.Mui-focusVisible": { opacity: 1 } }}>
        <CloseIcon sx={{ fontSize: 17 }} />
      </ButtonBase>
    </Tooltip>
  );

  return (
    <Box {...drag} onDoubleClick={(e: React.MouseEvent) => { if (!(e.target as HTMLElement).closest("button")) showMain(); }}
      sx={{ position: "relative", height: "100%", p: `${MINI_PAD}px`, userSelect: "none", touchAction: "none", cursor: "grab", overflow: "hidden", "&:hover .es-close": { opacity: 1 } }}>
      {shape === "pill" ? (
        <Box sx={{ width: s.w, height: s.h, borderRadius: 999, bgcolor: "var(--solid)", backgroundImage: "var(--tex)", border: "1px solid var(--line2)", outline: "var(--stitch)", outlineOffset: "-5px", boxShadow: "0 6px 16px rgba(0,0,0,.45)", display: "flex", alignItems: "center", gap: 0.25, p: "8px 14px 8px 8px" }}>
          <Box sx={{ width: 58, height: 58, borderRadius: "50%", flexShrink: 0, mr: 1, bgcolor: "action.hover", background: art ? `center/cover url("${art}")` : undefined }} />
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Line sx={{ fontWeight: 600, fontSize: 14.5 }}>{title}</Line>
            <Line sx={{ fontSize: 12.5, color: "text.secondary" }}>{by}</Line>
          </Box>
          {buttons.map((b) => (
            <ButtonBase key={b.label} aria-label={b.label} onClick={b.go} sx={{ width: 40, height: 40, borderRadius: "50%", color: "text.primary", "&:hover, &.Mui-focusVisible": { bgcolor: "var(--hov)" } }}>{b.icon}</ButtonBase>
          ))}
          {close}
        </Box>
      ) : (
        <>
          <Box sx={{ position: "relative", width: s.w, height: s.h, filter: shadow }}>
            {shape === "e" ? <E status={status} accent={skin.acc} /> : <Disc art={art} spinning={playing} />}
            {buttons.map((b, i) => (
              <Tooltip key={b.label} title={b.label}>
                <ButtonBase aria-label={b.label} onClick={b.go}
                  sx={{ position: "absolute", left: SPOTS[shape][i][0], top: SPOTS[shape][i][1], width: 44, height: 44, borderRadius: "50%", bgcolor: "rgba(10,10,12,.74)", color: "#fff", "&:hover, &.Mui-focusVisible": { bgcolor: "#0a0a0c" } }}>{b.icon}</ButtonBase>
              </Tooltip>
            ))}
            <Box sx={{ position: "absolute", left: CLOSE[shape][0], top: CLOSE[shape][1] }}>{close}</Box>
          </Box>
          <Box sx={{ height: MINI_TAG, pt: 1, display: "flex", justifyContent: "center" }}>
            <Line sx={{ alignSelf: "flex-start", maxWidth: s.w, bgcolor: "#0a0a0c", color: "#f2f2f4", px: 1.5, py: 0.75, fontSize: 13, borderRadius: "var(--r2)" }}><b style={{ fontWeight: 600 }}>{title}</b>{by && ` · ${by}`}</Line>
          </Box>
        </>
      )}
    </Box>
  );
}

function Line({ sx, children }: { sx: object; children: React.ReactNode }) {
  return <Box sx={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", ...sx }}>{children}</Box>;
}

/** The eSync mark with the visualizer playing inside it. */
function E({ status, accent }: { status: PlayerStatus | null; accent: string }) {
  const playing = status?.state === "playing";
  return (
    <>
      <svg width="0" height="0" style={{ position: "absolute" }} aria-hidden>
        <clipPath id="es-mark" clipPathUnits="objectBoundingBox"><path transform="scale(0.0025) translate(-56 -56)" d={MARK_PATH} /></clipPath>
      </svg>
      <Box sx={{ position: "absolute", inset: 0, clipPath: "url(#es-mark)", bgcolor: accent }}>
        <Box sx={{ position: "absolute", inset: 0, opacity: 0.55 }}>
          <VisCanvas role="follow" showName={false} power="low" fps={30} detail={1} paused={!playing} />
        </Box>
      </Box>
    </>
  );
}

/** A record with the album cover on it. */
function Disc({ art, spinning }: { art: string | null; spinning: boolean }) {
  const grooves = "radial-gradient(circle, #0b0b0d 0 4.8%, transparent 5.2% 40%, rgba(0,0,0,.9) 40.5% 41%, transparent 41.5% 55%, rgba(0,0,0,.5) 55.5% 56%, transparent 56.5%)";
  const face = useMemo(() => (art ? `${grooves}, center/cover url("${art}")` : `${grooves}, var(--acc)`), [art]);
  return (
    <Box sx={{ position: "absolute", inset: 0, borderRadius: "50%", bgcolor: "#0b0b0d", p: 1 }}>
      <Box sx={{ width: "100%", height: "100%", borderRadius: "50%", background: face, animation: "es-spin 6s linear infinite", animationPlayState: spinning ? "running" : "paused",
        "@keyframes es-spin": { to: { transform: "rotate(360deg)" } }, "@media (prefers-reduced-motion: reduce)": { animation: "none" } }} />
    </Box>
  );
}

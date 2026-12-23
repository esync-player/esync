import { isPhone } from "../platform";
import { useEffect, useMemo, useState } from "react";
import { Autocomplete, Box, Button, FormControlLabel, IconButton, MenuItem, Slider, Stack, Switch, TextField, Tooltip, Typography } from "@mui/material";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import LockIcon from "@mui/icons-material/Lock";
import LockOpenIcon from "@mui/icons-material/LockOpen";
import StarIcon from "@mui/icons-material/Star";
import StarBorderIcon from "@mui/icons-material/StarBorder";
import OpenInNewIcon from "@mui/icons-material/OpenInNew";
import CloseFullscreenIcon from "@mui/icons-material/CloseFullscreen";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import VisCanvas, { VisControl, VisPresetInfo } from "../vis/VisCanvas";
import { useVisPrefs } from "../vis/prefs";
import TvPanel from "../vis/TvPanel";
import type { Notify } from "../App";
import { usePlayer } from "../player/PlayerContext";
import { DISPLAY, MONO } from "../phone/look";

interface Monitor {
  index: number;
  name: string;
  width: number;
  height: number;
  scale: number;
  primary: boolean;
  has_app: boolean;
}

const control = (c: VisControl) => emit("vis-control", c);

/**
 * `backdrop`: the visualizer already runs behind the whole window (desktop);
 * opening this page dissolves the veil over it, so the page only floats its
 * controls over it instead of drawing a second one.
 */
export default function VisualizerPage({ notify, backdrop = false }: { notify: Notify; backdrop?: boolean }) {
  const [prefs, setPrefs] = useVisPrefs();
  const player = usePlayer();
  const track = player.status?.rel ? player.byRel.get(player.status.rel) : undefined;
  const [info, setInfo] = useState<VisPresetInfo | null>(null);
  const [poppedOut, setPoppedOut] = useState(false);
  const [monitors, setMonitors] = useState<Monitor[]>([]);

  useEffect(() => {
    const subs = [
      listen<VisPresetInfo>("vis-preset", (e) => setInfo(e.payload)),
      listen<boolean>("vis-window", (e) => setPoppedOut(e.payload)),
    ];
    emit("vis-hello");
    invoke<Monitor[]>("vis_monitors").then(setMonitors).catch(() => {});
    return () => subs.forEach((p) => p.then((f) => f()));
  }, []);

  const popOut = async (open: boolean, patch: { monitor?: number | null; fullscreen?: boolean } = {}) => {
    const next = { ...prefs, ...patch };
    setPrefs(patch);
    try {
      await invoke("vis_window", { open, monitor: next.monitor, fullscreen: next.fullscreen });
      setPoppedOut(open);
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const fav = info ? prefs.favorites.includes(info.name) : false;
  const toggleFav = () => {
    if (!info) return;
    setPrefs({ favorites: fav ? prefs.favorites.filter((f) => f !== info.name) : [...prefs.favorites, info.name] });
  };
  const names = useMemo(() => info?.names ?? [], [info?.names]);

  // Over the live visualizer: frosted bars that rise in once the veil has gone.
  const bar = backdrop ? {
    className: "es-panel",
    sx: { px: 2, py: 1.25, borderRadius: 3, animation: "es-vis-in .7s ease-out .9s both",
      "@keyframes es-vis-in": { from: { opacity: 0, transform: "translateY(14px)" }, to: { opacity: 1, transform: "none" } } },
  } : { className: undefined, sx: {} };

  return (
    <Stack spacing={2} sx={{ height: "100%", minHeight: 0 }}>
      <Stack direction="row" alignItems="center" spacing={1} flexWrap="wrap" useFlexGap className={bar.className} sx={bar.sx}>
        {backdrop
          ? <Typography sx={{ fontFamily: MONO, fontSize: 11, letterSpacing: "1.5px", mr: 2 }}>VISUALIZER · FULL QUALITY</Typography>
          : <Typography variant="h4" sx={{ mr: 2 }}>Visualizer</Typography>}
        <Tooltip title="Previous preset"><IconButton onClick={() => control({ action: "prev" })}><SkipPreviousIcon /></IconButton></Tooltip>
        <Tooltip title="Random preset"><IconButton onClick={() => control({ action: "random" })}><ShuffleIcon /></IconButton></Tooltip>
        <Tooltip title="Next preset"><IconButton onClick={() => control({ action: "next" })}><SkipNextIcon /></IconButton></Tooltip>
        <Autocomplete size="small" sx={{ width: 380 }} options={names} value={info?.name ?? null} disableClearable={!!info}
          onChange={(_, v) => v && control({ action: "select", name: v })}
          renderInput={(p) => <TextField {...p} placeholder="Preset" />} />
        <Tooltip title={fav ? "Remove from favorites" : "Add to favorites"}>
          <IconButton onClick={toggleFav} color={fav ? "primary" : "default"}>{fav ? <StarIcon /> : <StarBorderIcon />}</IconButton>
        </Tooltip>
        <Tooltip title={info?.locked ? "Unlock (auto-change resumes)" : "Lock this preset"}>
          <IconButton onClick={() => control({ action: "lock", locked: !info?.locked })} color={info?.locked ? "primary" : "default"}>
            {info?.locked ? <LockIcon /> : <LockOpenIcon />}
          </IconButton>
        </Tooltip>
        <Box sx={{ flex: 1 }} />
        {/* A phone has no second window to pop out to. */}
        {!isPhone && (poppedOut ? (
          <Button startIcon={<CloseFullscreenIcon />} onClick={() => popOut(false)}>Bring back</Button>
        ) : (
          <Button variant="contained" startIcon={<OpenInNewIcon />} onClick={() => popOut(true)}>Pop out</Button>
        ))}
      </Stack>

      <Box sx={{ flex: 1, minHeight: 0, borderRadius: 3, overflow: "hidden", bgcolor: backdrop ? "transparent" : "#000", display: "grid", placeItems: "center", position: "relative" }}>
        {/* The song over the picture, as on the phone */}
        {backdrop && !poppedOut && track && (
          <Box sx={{ position: "absolute", left: 0, bottom: 0, maxWidth: "70%", bgcolor: "rgba(10,10,12,.5)", px: 2.25, py: 1.75, animation: "es-vis-in .7s ease-out 1.1s both" }}>
            <Typography sx={{ fontFamily: DISPLAY, fontWeight: 700, fontSize: 40, letterSpacing: "-1.2px", lineHeight: 1.05, color: "#F2F2F4" }} noWrap>{track.title}</Typography>
            <Typography sx={{ color: "#C9CBD1", mt: 0.5, fontSize: 16 }} noWrap>{track.artist}{track.album ? ` · ${track.album}` : ""}</Typography>
          </Box>
        )}
        {poppedOut ? (
          <Typography color="grey.500">
            Showing in its own window. Double-click it for fullscreen; arrow keys change presets.
          </Typography>
        ) : backdrop ? null : (
          <VisCanvas paused={player.status?.state !== "playing"} />
        )}
      </Box>

      <Stack direction="row" spacing={3} alignItems="center" flexWrap="wrap" useFlexGap className={bar.className} sx={bar.sx}>
        <TextField select label="Change preset" value={prefs.autoSeconds} sx={{ width: 170 }} onChange={(e) => setPrefs({ autoSeconds: Number(e.target.value) })}>
          {[0, 15, 30, 60, 120, 300].map((s) => <MenuItem key={s} value={s}>{s === 0 ? "Never" : s < 60 ? `Every ${s} s` : `Every ${s / 60} min`}</MenuItem>)}
        </TextField>
        <FormControlLabel control={<Switch checked={prefs.favoritesOnly} onChange={(e) => setPrefs({ favoritesOnly: e.target.checked })} />}
          label={`Favorites only (${prefs.favorites.length})`} />
        <FormControlLabel control={<Switch checked={prefs.originalsOnly} onChange={(e) => setPrefs({ originalsOnly: e.target.checked })} />}
          label="eSync originals only" />
        {!isPhone && <>
        <TextField select label="Pop-out monitor" value={prefs.monitor ?? -1} sx={{ width: 260 }}
          onChange={(e) => {
            const m = Number(e.target.value);
            const monitor = m < 0 ? null : m;
            if (poppedOut) popOut(true, { monitor });
            else setPrefs({ monitor });
          }}>
          <MenuItem value={-1}>Auto (not the app's monitor)</MenuItem>
          {monitors.map((m) => (
            <MenuItem key={m.index} value={m.index}>
              {`${m.width}×${m.height} @ ${Math.round(m.scale * 100)}%${m.has_app ? " (app is here)" : ""}`}
            </MenuItem>
          ))}
        </TextField>
        <FormControlLabel control={<Switch checked={prefs.fullscreen} onChange={(e) => (poppedOut ? popOut(true, { fullscreen: e.target.checked }) : setPrefs({ fullscreen: e.target.checked }))} />}
          label="Pop out fullscreen" />
        </>}
        <TextField select label="Render resolution" value={prefs.renderScale} sx={{ width: 170 }} onChange={(e) => setPrefs({ renderScale: Number(e.target.value) })}>
          <MenuItem value={1}>Full</MenuItem>
          <MenuItem value={0.75}>75% (faster)</MenuItem>
          <MenuItem value={0.5}>50% (fastest)</MenuItem>
        </TextField>
        <Box sx={{ width: 260 }}>
          <Typography variant="caption" color="text.secondary">Visual lead: {prefs.leadMs} ms (for a display that lags)</Typography>
          <Slider size="small" min={0} max={500} step={10} value={prefs.leadMs} onChange={(_, v) => setPrefs({ leadMs: v as number })} />
        </Box>
      </Stack>
      {backdrop ? <Box className={bar.className} sx={{ ...bar.sx, px: 0, py: 0 }}><TvPanel notify={notify} /></Box> : <TvPanel notify={notify} />}
    </Stack>
  );
}

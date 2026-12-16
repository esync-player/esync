import { android, isPhone } from "../platform";
import { useEffect, useMemo, useState } from "react";
import { Autocomplete, Box, Button, FormControlLabel, IconButton, MenuItem, Slider, Stack, Switch, TextField, Tooltip, Typography } from "@mui/material";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import ChevronLeftIcon from "@mui/icons-material/ChevronLeftRounded";
import ChevronRightIcon from "@mui/icons-material/ChevronRightRounded";
import LockIcon from "@mui/icons-material/Lock";
import LockOpenIcon from "@mui/icons-material/LockOpen";
import StarIcon from "@mui/icons-material/Star";
import StarBorderIcon from "@mui/icons-material/StarBorder";
import OpenInNewIcon from "@mui/icons-material/OpenInNew";
import CloseFullscreenIcon from "@mui/icons-material/CloseFullscreen";
import FullscreenIcon from "@mui/icons-material/Fullscreen";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import VisCanvas, { VisControl, VisPresetInfo } from "../vis/VisCanvas";
import { useVisPrefs } from "../vis/prefs";
import TvPanel from "../vis/TvPanel";
import SongControls from "../vis/SongControls";
import { usePlayer } from "../player/PlayerContext";
import type { Notify } from "../App";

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

export default function VisualizerPage({ notify }: { notify: Notify }) {
  const [prefs, setPrefs] = useVisPrefs();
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

  if (isPhone) return <PhoneVisualizer info={info} fav={fav} toggleFav={toggleFav} />;

  return (
    <Stack spacing={2} sx={{ height: "100%", minHeight: 0 }}>
      <Stack direction="row" alignItems="center" spacing={1} flexWrap="wrap" useFlexGap>
        <Typography variant="h4" sx={{ mr: 2 }}>Visualizer</Typography>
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

      <Box sx={{ flex: 1, minHeight: 0, borderRadius: 3, overflow: "hidden", bgcolor: "#000", display: "grid", placeItems: "center" }}>
        {poppedOut ? (
          <Typography color="grey.500">
            Showing in its own window. Double-click it for fullscreen; arrow keys change presets.
          </Typography>
        ) : (
          <VisCanvas />
        )}
      </Box>

      <Stack direction="row" spacing={3} alignItems="center" flexWrap="wrap" useFlexGap>
        <TextField select label="Change preset" value={prefs.autoSeconds} sx={{ width: 170 }} onChange={(e) => setPrefs({ autoSeconds: Number(e.target.value) })}>
          {[0, 15, 30, 60, 120, 300].map((s) => <MenuItem key={s} value={s}>{s === 0 ? "Never" : s < 60 ? `Every ${s} s` : `Every ${s / 60} min`}</MenuItem>)}
        </TextField>
        <FormControlLabel control={<Switch checked={prefs.favoritesOnly} onChange={(e) => setPrefs({ favoritesOnly: e.target.checked })} />}
          label={`Favorites only (${prefs.favorites.length})`} />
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
      <TvPanel notify={notify} />
    </Stack>
  );
}

/**
 * Phone: the visual fills the page, with the few controls a thumb needs
 * underneath. Full screen covers everything; a tap brings the controls back
 * (the song's play controls and the preset controls), another tap hides them.
 */
function PhoneVisualizer({ info, fav, toggleFav }: { info: VisPresetInfo | null; fav: boolean; toggleFav: () => void }) {
  const player = usePlayer();
  const [full, setFull] = useState(false);
  const [showControls, setShowControls] = useState(true);
  // Bumped by every press, so the controls stay while they're being used.
  const [touched, setTouched] = useState(0);
  useEffect(() => {
    if (!full || !showControls) return;
    const t = window.setTimeout(() => setShowControls(false), 5000);
    return () => window.clearTimeout(t);
  }, [full, showControls, touched]);
  const track = player.status?.rel ? player.byRel.get(player.status.rel) : null;
  // Full screen hides the phone's own bars and keeps the screen on.
  useEffect(() => {
    android?.immersive?.(full);
    return () => android?.immersive?.(false);
  }, [full]);
  // Back leaves full screen first.
  useEffect(() => {
    if (!full) return;
    const w = window as unknown as { esyncBack?: () => boolean };
    const before = w.esyncBack;
    w.esyncBack = () => { setFull(false); return true; };
    return () => { w.esyncBack = before; };
  }, [full]);

  const bar = (
    <Stack direction="row" alignItems="center" justifyContent="center" spacing={0.5}>
      {/* Chevrons, so they don't look like the song's previous and next. */}
      <IconButton aria-label="Previous preset" onClick={() => control({ action: "prev" })}><ChevronLeftIcon /></IconButton>
      <IconButton aria-label="Random preset" onClick={() => control({ action: "random" })}><ShuffleIcon /></IconButton>
      <IconButton aria-label="Next preset" onClick={() => control({ action: "next" })}><ChevronRightIcon /></IconButton>
      <IconButton aria-label={fav ? "Remove from favorites" : "Add to favorites"} onClick={toggleFav} color={fav ? "primary" : "default"}>{fav ? <StarIcon /> : <StarBorderIcon />}</IconButton>
      <IconButton aria-label={info?.locked ? "Unlock preset" : "Lock preset"} onClick={() => control({ action: "lock", locked: !info?.locked })} color={info?.locked ? "primary" : "default"}>
        {info?.locked ? <LockIcon /> : <LockOpenIcon />}
      </IconButton>
      <IconButton aria-label={full ? "Leave full screen" : "Full screen"} onClick={() => { setFull(!full); setShowControls(true); }}>
        {full ? <CloseFullscreenIcon /> : <FullscreenIcon />}
      </IconButton>
    </Stack>
  );

  return (
    <Box sx={full
      ? { position: "fixed", inset: 0, zIndex: 1500, bgcolor: "#000", display: "flex", flexDirection: "column" }
      : { height: "100%", minHeight: 0, display: "flex", flexDirection: "column", gap: 1 }}>
      <Box onClick={() => { if (full) setShowControls(!showControls); }}
        sx={{ flex: 1, minHeight: 240, borderRadius: full ? 0 : 3, overflow: "hidden", bgcolor: "#000", display: "grid", placeItems: "stretch", position: "relative" }}>
        <VisCanvas />
        {full && showControls && (
          <Box onClick={(e) => { e.stopPropagation(); setTouched((n) => n + 1); }}
            sx={{ position: "absolute", left: 0, right: 0, bottom: 0, pb: 2, pt: 6, background: "linear-gradient(transparent, rgba(0,0,0,0.6) 25%, rgba(0,0,0,0.8))", color: "#fff" }}>
            <SongControls status={player.status} track={track} command={(c) => { player.command(c); setTouched((n) => n + 1); }} large />
            <Typography variant="caption" component="div" align="center" noWrap sx={{ px: 2, mt: 1.5, opacity: 0.7 }}>{info?.name ?? ""}</Typography>
            {bar}
          </Box>
        )}
      </Box>
      {!full && <>
        <Typography variant="caption" align="center" noWrap color="text.secondary">{info?.name ?? "Starting…"}</Typography>
        {bar}
      </>}
    </Box>
  );
}

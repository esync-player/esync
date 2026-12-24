// The visualizer's window: a live preview, the list to pick from, and which
// screen (or TV) it plays on in full.
import { useEffect, useMemo, useRef, useState } from "react";
import { Box, Button, ButtonBase, CircularProgress, FormControlLabel, IconButton, InputBase, MenuItem, Slider, Stack, Switch, TextField, Tooltip, Typography } from "@mui/material";
import SkipNextIcon from "@mui/icons-material/SkipNextRounded";
import SkipPreviousIcon from "@mui/icons-material/SkipPreviousRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import LockIcon from "@mui/icons-material/Lock";
import LockOpenIcon from "@mui/icons-material/LockOpen";
import StarIcon from "@mui/icons-material/StarRounded";
import StarBorderIcon from "@mui/icons-material/StarBorderRounded";
import SearchIcon from "@mui/icons-material/SearchRounded";
import FullscreenIcon from "@mui/icons-material/FullscreenRounded";
import StopIcon from "@mui/icons-material/StopRounded";
import TvIcon from "@mui/icons-material/TvRounded";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import type { Notify } from "../Shell";
import { usePlayer } from "../player/PlayerContext";
import { DISPLAY, sectionTitle, SMALL_R } from "../phone/look";
import SectionChips from "../shell/SectionChips";
import VisCanvas, { VisControl, VisPresetInfo } from "../vis/VisCanvas";
import { isOriginal } from "../vis/originals";
import { setKeyboardLighting } from "../vis/keyboard";
import { useVisPrefs } from "../vis/prefs";
import { TvDelay, TvSetup, useTv } from "../vis/Tv";
import { shortName, stillOf } from "../vis/stills";

interface Monitor {
  index: number;
  name: string;
  width: number;
  height: number;
  scale: number;
  primary: boolean;
  has_app: boolean;
}

/** Where it can play: a screen by its number, a TV by its address, or every TV. */
type Target = { kind: "screen"; index: number } | { kind: "tv"; ips: string[] };
interface Spot { key: string; name: string; sub: string; target: Target; live: boolean }

const control = (c: VisControl) => emit("vis-control", c);

export default function VisTool({ notify }: { notify: Notify }) {
  const [info, setInfo] = useState<VisPresetInfo | null>(null);
  const player = usePlayer();
  useEffect(() => {
    const un = listen<VisPresetInfo>("vis-preset", (e) => setInfo(e.payload));
    un.then(() => emit("vis-hello"));
    return () => { un.then((f) => f()); };
  }, []);
  return (
    <Box sx={{ height: "100%", display: "grid", gridTemplateColumns: "minmax(0, 11fr) minmax(0, 12fr)" }}>
      <Box sx={{ minHeight: 0, display: "flex", flexDirection: "column", borderRight: "1px solid var(--line)" }}>
        <Box sx={{ aspectRatio: "16 / 9", flexShrink: 0, bgcolor: "#000" }}>
          <VisCanvas role="follow" showName={false} power="low" fps={30} detail={1} paused={player.status?.state !== "playing"} />
        </Box>
        <Picker info={info} />
      </Box>
      <Options notify={notify} />
    </Box>
  );
}

// -------------------------------------------------------------------- list

type Show = "own" | "all" | "favorites";
const ROW = 53;

function Picker({ info }: { info: VisPresetInfo | null }) {
  const [prefs, setPrefs] = useVisPrefs();
  const [show, setShow] = useState<Show>("own");
  const [q, setQ] = useState("");
  const list = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, h: 600 });

  const favorites = useMemo(() => new Set(prefs.favorites), [prefs.favorites]);
  const names = useMemo(() => {
    const want = q.trim().toLowerCase();
    // A search looks through all of them.
    return (info?.names ?? []).filter((n) => (want ? n.toLowerCase().includes(want) : show === "all" || (show === "own" ? isOriginal(n) : favorites.has(n))));
  }, [info?.names, show, q, favorites]);
  useEffect(() => { list.current?.scrollTo(0, 0); }, [show, q]);
  useEffect(() => {
    const el = list.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setView((v) => ({ ...v, h: el.clientHeight })));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const star = (n: string) => setPrefs({ favorites: favorites.has(n) ? prefs.favorites.filter((f) => f !== n) : [...prefs.favorites, n] });

  const first = Math.max(0, Math.floor(view.top / ROW) - 4);
  const last = Math.min(names.length, Math.ceil((view.top + view.h) / ROW) + 4);
  return (
    <>
      <Stack direction="row" alignItems="center" sx={{ pl: 1.75, pr: 0.75, py: 0.5, flexShrink: 0 }}>
        <Typography noWrap sx={{ flex: 1, fontFamily: DISPLAY, fontWeight: 700, fontSize: 17 }}>{info ? shortName(info.name) : ""}</Typography>
        <Tooltip title={info?.locked ? "Staying on this one. Click to let it change again." : "Stay on this one"}>
          <IconButton size="small" aria-label="Stay on this one" aria-pressed={!!info?.locked} color={info?.locked ? "primary" : "default"} onClick={() => control({ action: "lock", locked: !info?.locked })}>
            {info?.locked ? <LockIcon fontSize="small" /> : <LockOpenIcon fontSize="small" />}
          </IconButton>
        </Tooltip>
        <Tooltip title="Previous"><IconButton aria-label="Previous visualizer" onClick={() => control({ action: "prev" })}><SkipPreviousIcon /></IconButton></Tooltip>
        <Tooltip title="Surprise me"><IconButton aria-label="Random visualizer" onClick={() => control({ action: "random" })}><ShuffleIcon /></IconButton></Tooltip>
        <Tooltip title="Next"><IconButton aria-label="Next visualizer" onClick={() => control({ action: "next" })}><SkipNextIcon /></IconButton></Tooltip>
      </Stack>
      <Box sx={{ px: 1.75, flexShrink: 0, borderBottom: "1px solid var(--line)" }}>
        <Box component="label" sx={{ height: 36, px: 1.25, display: "flex", alignItems: "center", gap: 1, border: "1px solid var(--line2)", borderRadius: SMALL_R, "&:focus-within": { borderColor: "var(--acct)" } }}>
          <SearchIcon sx={{ fontSize: 18 }} />
          <InputBase type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search all of them" inputProps={{ "aria-label": "Search visualizers" }} sx={{ flex: 1, fontSize: 13.5 }} />
        </Box>
        <SectionChips<Show> items={[{ id: "own", label: "eSync originals" }, { id: "favorites", label: "Favorites" }, { id: "all", label: "All" }]} active={show} onPick={(s) => { setQ(""); setShow(s); }} px={0} wrap />
      </Box>
      <Box ref={list} onScroll={(e) => { const top = e.currentTarget.scrollTop; setView((v) => ({ ...v, top })); }} sx={{ flex: 1, minHeight: 0, overflow: "auto" }}>
        {info && !names.length && <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>{q ? "None by that name." : "Star the ones you like and they show up here."}</Typography>}
        <Box sx={{ position: "relative", height: names.length * ROW }}>
          {names.slice(first, last).map((n, k) => {
            const on = info?.name === n;
            const fav = favorites.has(n);
            return (
              <Box key={n} sx={{ position: "absolute", top: (first + k) * ROW, left: 0, right: 0, height: ROW, px: 0.75, display: "flex", alignItems: "center", bgcolor: on ? "var(--hov)" : "transparent", "&:hover": { bgcolor: "var(--hov)" } }}>
                <ButtonBase onClick={() => control({ action: "select", name: n })} aria-pressed={on} sx={{ flex: 1, minWidth: 0, height: "100%", px: 0.75, gap: 1.5, justifyContent: "flex-start", textAlign: "left" }}>
                  {isOriginal(n) && <Box sx={{ width: 72, height: 41, flexShrink: 0, borderRadius: SMALL_R, background: stillOf(n) ? `#000 center/cover url("${stillOf(n)}")` : "#000" }} />}
                  <Typography noWrap sx={{ fontWeight: 600, fontSize: 14, color: on ? "var(--acct)" : "text.primary" }}>{shortName(n)}</Typography>
                </ButtonBase>
                <IconButton aria-label={fav ? `Remove ${shortName(n)} from favorites` : `Add ${shortName(n)} to favorites`} aria-pressed={fav} onClick={() => star(n)} sx={{ color: fav ? "var(--mark)" : "text.secondary" }}>
                  {fav ? <StarIcon fontSize="small" /> : <StarBorderIcon fontSize="small" />}
                </IconButton>
              </Box>
            );
          })}
        </Box>
      </Box>
    </>
  );
}

// ------------------------------------------------------------------ screens

function Options({ notify }: { notify: Notify }) {
  const [prefs, setPrefs] = useVisPrefs();
  const [monitors, setMonitors] = useState<Monitor[]>([]);
  const [onScreen, setOnScreen] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const [setup, setSetup] = useState(false);
  const tv = useTv(notify);
  useEffect(() => {
    const look = () => invoke<Monitor[]>("vis_monitors").then(setMonitors).catch(() => {});
    look();
    // A screen may have been plugged in, or the main window moved to another.
    window.addEventListener("focus", look);
    const un = listen<boolean>("vis-window", (e) => setOnScreen(e.payload));
    invoke<{ playing: boolean }>("win_list").then((v) => setOnScreen(v.playing)).catch(() => {});
    return () => {
      window.removeEventListener("focus", look);
      un.then((f) => f());
    };
  }, []);

  // The screen it goes to unless another is picked: last time's, else one
  // the main window isn't on.
  const usual = monitors.find((m) => m.index === prefs.monitor) ?? monitors.find((m) => !m.has_app) ?? monitors[0];
  const tvs = tv.settings?.tvs ?? [];
  const spots: Spot[] = [
    ...monitors.map((m): Spot => ({
      key: `s${m.index}`, name: monitors.length === 1 ? "This screen" : m.has_app ? "The screen eSync is on" : monitors.length === 2 ? "The other screen" : `Screen ${m.index + 1}`,
      sub: `${m.width} × ${m.height}`, target: { kind: "screen", index: m.index }, live: onScreen && usual?.index === m.index,
    })),
    ...tvs.map((t): Spot => ({ key: `t${t.ip}`, name: t.name || t.ip, sub: "TV", target: { kind: "tv", ips: [t.ip] }, live: tv.status.active && t.on })),
    ...(tvs.length > 1 ? [{ key: "tall", name: "Every TV", sub: `${tvs.length} rooms in step`, target: { kind: "tv", ips: tvs.map((t) => t.ip) }, live: tv.status.active && tvs.every((t) => t.on) } as Spot] : []),
  ];
  const spot = spots.find((s) => s.key === picked) ?? spots.find((s) => s.live) ?? spots.find((s) => s.key === `s${usual?.index}`);

  const screen = async (open: boolean, patch: { monitor?: number; fullscreen?: boolean } = {}) => {
    setPrefs(patch);
    try {
      await invoke("vis_window", { open, monitor: patch.monitor ?? usual?.index ?? null, fullscreen: patch.fullscreen ?? prefs.fullscreen });
    } catch (e) {
      notify(String(e), "error");
    }
  };
  const go = () => {
    if (!spot) return;
    if (spot.target.kind === "screen") screen(!spot.live, { monitor: spot.target.index });
    else if (spot.live) tv.stop();
    else tv.send(spot.target.ips);
  };
  const where = spot ? spot.name.replace(/^(The|This|Every) /, (w) => w.toLowerCase()) : "";
  const toggle = (label: string, checked: boolean, onChange: (v: boolean) => void, disabled = false) => (
    <FormControlLabel disabled={disabled} control={<Switch checked={checked} onChange={(e) => onChange(e.target.checked)} />} label={<Typography variant="body2">{label}</Typography>} />
  );

  return (
    <Stack spacing={2} sx={{ p: 2, minHeight: 0, overflow: "auto" }}>
      <Typography component="h2" sx={sectionTitle}>Where should it play?</Typography>
      <Box role="group" aria-label="Where should it play?" sx={{ display: "grid", gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: 1.5, alignItems: "end" }}>
        {spots.map((s) => {
          const edge = s.key === spot?.key ? "var(--acc)" : "var(--dim)";
          return (
            <ButtonBase key={s.key} onClick={() => setPicked(s.key)} aria-pressed={s.key === spot?.key} sx={{ flexDirection: "column", p: 0.5, borderRadius: SMALL_R, "&:hover": { bgcolor: "var(--hov)" } }}>
              <Box sx={{ width: s.target.kind === "tv" ? "88%" : "74%", aspectRatio: "16 / 9", border: `3px solid ${edge}`, borderRadius: "3px", bgcolor: s.live ? "var(--acc)" : "#08080a", color: s.live ? "var(--onacc)" : "#f2f2f4", display: "grid", placeItems: "center", fontSize: 12, fontWeight: 600, transition: "background-color .2s" }}>
                {s.live ? "Playing" : s.target.kind === "tv" ? <TvIcon sx={{ opacity: 0.5 }} /> : null}
              </Box>
              <Box sx={{ width: "24%", height: 5, bgcolor: edge }} />
              <Typography noWrap sx={{ mt: 0.75, maxWidth: "100%", fontSize: 13, fontWeight: 600 }}>{s.name}</Typography>
              <Typography noWrap variant="caption" color="text.secondary">{s.sub}</Typography>
            </ButtonBase>
          );
        })}
      </Box>
      <Button variant="contained" size="large" disabled={!spot || tv.busy} onClick={go} sx={{ flexShrink: 0, minHeight: 46 }}
        startIcon={tv.busy ? <CircularProgress size={16} color="inherit" /> : spot?.live ? <StopIcon /> : <FullscreenIcon />}>
        {spot?.live ? `Stop on ${where}` : `${spot?.target.kind === "screen" && !prefs.fullscreen ? "Play" : "Full screen"} on ${where}`}
      </Button>
      {(tv.status.error || tv.status.message) && <Typography variant="body2" color={tv.status.error ? "error" : "text.secondary"}>{tv.status.error ?? tv.status.message}</Typography>}
      <Button onClick={() => setSetup(true)} startIcon={<TvIcon />} sx={{ alignSelf: "flex-start" }}>{tvs.length ? "TV setup" : "Set up a TV"}</Button>

      <Box sx={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 1.25 }}>
        <TextField select label="Change every" value={prefs.autoSeconds} onChange={(e) => setPrefs({ autoSeconds: Number(e.target.value) })}>
          {[15, 30, 60, 120, 300, 0].map((s) => <MenuItem key={s} value={s}>{s === 0 ? "Never" : s < 60 ? `${s} seconds` : s === 60 ? "Minute" : `${s / 60} minutes`}</MenuItem>)}
        </TextField>
        <TextField select label="Quality" value={prefs.renderScale} onChange={(e) => setPrefs({ renderScale: Number(e.target.value) })}>
          <MenuItem value={1}>Full</MenuItem>
          <MenuItem value={0.75}>Balanced</MenuItem>
          <MenuItem value={0.5}>Light</MenuItem>
        </TextField>
      </Box>
      <Stack>
        {toggle(`Change between favorites only (${prefs.favorites.length})`, prefs.favoritesOnly, (v) => setPrefs({ favoritesOnly: v }))}
        {toggle("Change between eSync originals only", prefs.originalsOnly, (v) => setPrefs({ originalsOnly: v }))}
        {toggle("Fill the whole screen (off: a window you can move)", prefs.fullscreen, (v) => (onScreen ? screen(true, { fullscreen: v }) : setPrefs({ fullscreen: v })))}
        {toggle("Show the song's lyrics over it (L in full screen)", prefs.lyrics, (v) => setPrefs({ lyrics: v }))}
        {toggle("Light up the keyboard to match", prefs.keyboard, (v) => { setPrefs({ keyboard: v }); setKeyboardLighting({ ...prefs, keyboard: v }); })}
        {tvs.length > 0 && toggle("Music on the TVs too", tv.settings?.sound ?? true, tv.setSound, tv.status.active)}
      </Stack>
      <Box>
        <Typography variant="caption" color="text.secondary">Draw {prefs.leadMs} ms early, for a screen that lags behind the sound</Typography>
        <Slider size="small" min={0} max={500} step={10} value={prefs.leadMs} aria-label="Draw early" onChange={(_, v) => setPrefs({ leadMs: v as number })} />
        {tvs.length > 0 && tv.settings && <TvDelay value={tv.settings.delay_ms} notify={notify} />}
      </Box>
      <TvSetup open={setup} settings={tv.settings} onClose={() => { setSetup(false); tv.reload(); }} notify={notify} />
    </Stack>
  );
}

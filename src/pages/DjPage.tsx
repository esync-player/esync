// The DJ: shows made of short themed sets, stations, and the songs the DJ
// is holding back because you skipped or banned them.
import { isPhone } from "../platform";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Alert, Box, Button, Chip, CircularProgress, Collapse, FormControlLabel, IconButton, MenuItem, Stack, Switch, TextField, Tooltip, Typography,
} from "@mui/material";
import BlockIcon from "@mui/icons-material/Block";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import RefreshIcon from "@mui/icons-material/Refresh";
import ReplayIcon from "@mui/icons-material/Replay";
import { api, DjHeldBack, DjPick, DjSettings, DjShow, DjStation, formatTime, Track, VoiceStatus } from "../api";
import DjVoiceCard from "../components/DjVoiceCard";
import DjNewsCard from "../components/DjNewsCard";
import DjMoodCard from "../components/DjMoodCard";
import CrossfadeSetting from "../components/CrossfadeSetting";
import { usePlayer } from "../player/PlayerContext";
import type { Notify } from "../App";

// Kept while the app is open, so leaving the page doesn't lose the show.
let lastShow: DjShow | null = null;
// When the show on screen was recorded on the PC (phone only).
let lastPcMade: number | null = null;
let lastStations: DjStation[] | null = null;

const LENGTHS = [30, 60, 90, 120, 180];

// Things to ask for, to show what works.
const IDEAS = ["Snowy outside, warm inside", "Start mellow and build up", "Favorites I haven't heard in ages", "Upbeat road trip, 2 hours"];

function SongRow({ pick, track, playing, onPlay, onBan }: {
  pick: DjPick; track: Track | undefined; playing: boolean; onPlay: () => void; onBan: () => void;
}) {
  return (
    <Stack direction="row" alignItems="center" spacing={1} sx={{ py: 0.5, px: 1, borderRadius: 2, bgcolor: playing ? "action.selected" : undefined, "&:hover": { bgcolor: "action.hover" }, "&:hover .ban": { opacity: 1 } }}>
      <IconButton size="small" aria-label="Play from here" onClick={onPlay}><PlayArrowIcon fontSize="small" /></IconButton>
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography variant="body2" noWrap sx={{ fontWeight: playing ? 700 : 500 }}>
          {track ? track.title : pick.rel}
          <Typography component="span" variant="body2" color="text.secondary"> · {track?.artist ?? ""}</Typography>
        </Typography>
        <Typography variant="caption" color="text.secondary" noWrap component="div">{pick.why}</Typography>
      </Box>
      <Typography variant="caption" color="text.secondary">{track ? formatTime(track.duration_ms) : ""}</Typography>
      <Tooltip title="Never play this in the DJ">
        <IconButton className="ban" size="small" aria-label="Ban from the DJ" onClick={onBan} sx={{ opacity: 0.35 }}><BlockIcon fontSize="small" /></IconButton>
      </Tooltip>
    </Stack>
  );
}

export default function DjPage({ notify }: { notify: Notify }) {
  const player = usePlayer();
  const { byRel, tracks, setTracks, status } = player;
  const [show, setShow] = useState<DjShow | null>(lastShow);
  const [pcMade, setPcMade] = useState<number | null>(lastPcMade);
  const [stations, setStations] = useState<DjStation[] | null>(lastStations);
  const [held, setHeld] = useState<DjHeldBack[]>([]);
  const [settings, setSettings] = useState<DjSettings | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [heldOpen, setHeldOpen] = useState(false);
  const [wish, setWish] = useState("");
  const [asking, setAsking] = useState(false);
  const voiceRef = useRef<VoiceStatus | null>(null);
  const settingsRef = useRef<DjSettings | null>(null);
  settingsRef.current = settings;

  const playingRel = status?.rel ?? null;

  /** A fresh show, or one made to a request (which then starts playing). */
  const newShow = useCallback(async (minutes?: number, request?: string) => {
    setBusy(request ? "ask" : "show");
    setAsking(!!request);
    try {
      let s = request ? await api.djAsk(request) : await api.djShow(minutes);
      lastShow = s;
      lastPcMade = null;
      setPcMade(null);
      setShow(s);
      if (voiceRef.current?.words_ready && settingsRef.current?.ai_intros) {
        setBusy("intros");
        try {
          s = await api.djWriteIntros(s);
          lastShow = s;
          setShow(s);
        } catch (e) {
          notify(`The DJ kept its own intros: ${e}`, "warning");
        }
      }
      if (request) {
        setBusy("starting");
        await api.djPlayShow(s);
      }
    } catch (e) {
      notify(String(e), "error");
    }
    setBusy(null);
  }, [notify]);

  const newStations = useCallback(async () => {
    setBusy("stations");
    try {
      const s = await api.djStations(50);
      lastStations = s;
      setStations(s);
    } catch (e) {
      notify(String(e), "error");
    }
    setBusy(null);
  }, [notify]);

  const loadHeld = useCallback(() => api.djHeldBack().then(setHeld).catch(() => {}), []);

  useEffect(() => {
    (async () => {
      try {
        if (tracks.length === 0) setTracks(await api.libraryLoad());
      } catch (e) {
        notify(String(e), "error");
        return;
      }
      const cfg = await api.djSettings().catch(() => null);
      setSettings(cfg);
      settingsRef.current = cfg;
      voiceRef.current = await api.voiceStatus().catch(() => null);
      // Phone: a show the PC recorded in the DJ's own voice comes first.
      const pc = isPhone ? await api.djPcShow().catch(() => null) : null;
      if (pc && (!lastShow || lastPcMade === null) && lastShow?.seed !== pc.show.seed) {
        lastShow = pc.show;
        lastPcMade = pc.made;
        setShow(pc.show);
        setPcMade(pc.made);
      } else if (!lastShow) await newShow(cfg?.show_minutes);
      if (!lastStations) await newStations();
      loadHeld();
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const saveSettings = async (next: DjSettings) => {
    setSettings(next);
    settingsRef.current = next;
    try {
      await api.djSaveSettings(next);
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const showRels = useMemo(() => show?.sets.flatMap((s) => s.picks.map((p) => p.rel)) ?? [], [show]);
  // The set that's playing now, when the show is what's playing.
  const currentSet = useMemo(() => show?.sets.find((s) => s.picks.some((p) => p.rel === playingRel)) ?? null, [show, playingRel]);

  const ban = async (rel: string) => {
    try {
      await api.djBan([rel], true);
      const drop = (picks: DjPick[]) => picks.filter((p) => p.rel !== rel);
      if (show) {
        const s = { ...show, sets: show.sets.map((x) => ({ ...x, picks: drop(x.picks) })).filter((x) => x.picks.length > 0) };
        lastShow = s;
        setShow(s);
      }
      if (stations) {
        const st = stations.map((x) => ({ ...x, picks: drop(x.picks) }));
        lastStations = st;
        setStations(st);
      }
      loadHeld();
      const t = byRel.get(rel);
      notify(`${t ? `"${t.title}"` : "That song"} won't be picked again.`, "success", { label: "Undo", run: () => unban(rel) });
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const unban = async (rel: string) => {
    try {
      await api.djBan([rel], false);
      loadHeld();
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const playFrom = (rels: string[], start: number) => player.play(rels, start);

  return (
    <Stack spacing={isPhone ? 2 : 3} sx={{ maxWidth: 1000 }}>
      <Box>
        <Typography variant={isPhone ? "h5" : "h4"} sx={{ fontWeight: 700 }}>DJ</Typography>
        <Typography color="text.secondary">
          Picked from your own listening and nothing else. Skip a song a few times and the DJ drops it.
        </Typography>
      </Box>

      {/* Ask for something */}
      <Box component="form" sx={{ bgcolor: "background.paper", borderRadius: 4, p: isPhone ? 2 : 3 }}
        onSubmit={(e) => { e.preventDefault(); if (wish.trim() && !busy) newShow(undefined, wish.trim()); }}>
        <Typography variant="h6" sx={{ fontWeight: 700, mb: 1.5 }}>Ask the DJ</Typography>
        <Stack direction="row" spacing={1}>
          <TextField fullWidth size="small" placeholder="What are you in the mood for?" value={wish} onChange={(e) => setWish(e.target.value)}
            slotProps={{ htmlInput: { "aria-label": "Ask the DJ", maxLength: 300, enterKeyHint: "go" } }} />
          <Button type="submit" variant="contained" disabled={!!busy || !wish.trim()} sx={{ flexShrink: 0 }}
            startIcon={busy === "ask" ? <CircularProgress size={16} color="inherit" /> : <PlayArrowIcon />}>Play</Button>
        </Stack>
        <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap sx={{ mt: 1.5 }}>
          {IDEAS.map((t) => <Chip key={t} size="small" variant="outlined" label={t} disabled={!!busy} onClick={() => { setWish(t); newShow(undefined, t); }} />)}
        </Stack>
        {asking && busy && (
          <Typography variant="body2" color="text.secondary" role="status" sx={{ mt: 1.5 }}>
            {busy === "ask" ? "Planning the sets and picking songs…" : busy === "intros" ? "Writing the intros…" : "The DJ is warming up…"}
          </Typography>
        )}
      </Box>

      {/* The show */}
      <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: isPhone ? 2 : 3 }}>
        <Stack direction="row" alignItems="center" spacing={1.5} flexWrap="wrap" useFlexGap>
          <Typography variant="h6" sx={{ fontWeight: 700, flex: 1 }}>Your show</Typography>
          {show && <Typography variant="body2" color="text.secondary">{show.sets.length} sets · {formatTime(show.duration_ms)}</Typography>}
          <TextField select size="small" label="Length" value={settings?.show_minutes ?? 90} sx={{ width: 120 }}
            onChange={(e) => { const m = Number(e.target.value); if (settings) saveSettings({ ...settings, show_minutes: m }); newShow(m); }}>
            {LENGTHS.map((m) => <MenuItem key={m} value={m}>{m < 60 ? `${m} min` : `${m / 60} hr${m > 60 ? "s" : ""}`}</MenuItem>)}
          </TextField>
          <Button startIcon={busy === "show" || busy === "intros" ? <CircularProgress size={16} /> : <RefreshIcon />} disabled={!!busy} onClick={() => newShow(settings?.show_minutes)}>
            {busy === "intros" ? "Writing intros…" : "New show"}
          </Button>
          <Button variant="contained" startIcon={busy === "starting" ? <CircularProgress size={16} color="inherit" /> : <PlayArrowIcon />} disabled={!show || showRels.length === 0 || busy === "intros" || busy === "starting"}
            onClick={() => {
              if (!show) return;
              // The DJ may need a moment to speak the first intro.
              setBusy("starting");
              api.djPlayShow(show).catch((e) => notify(String(e), "error")).finally(() => setBusy((b) => (b === "starting" ? null : b)));
            }}>{busy === "starting" ? "DJ warming up…" : "Play show"}</Button>
        </Stack>
        {show && pcMade !== null && (
          <Typography variant="body2" color="primary" sx={{ mt: 1.5, fontWeight: 600 }}>
            Recorded on your PC in the DJ's own voice, {new Date(pcMade * 1000).toLocaleDateString(undefined, { weekday: "long" })}. New show makes a fresh one here.
          </Typography>
        )}
        {show && (
          <Typography sx={{ mt: 2, fontStyle: "italic" }} color="text.secondary">"{show.opener}"</Typography>
        )}
        {show?.note && <Typography variant="body2" sx={{ mt: 1 }}>{show.note}</Typography>}
        {currentSet && (
          <Alert severity="info" icon={false} sx={{ mt: 2, borderRadius: 3 }}>
            <b>On now: {currentSet.title}.</b> "{currentSet.intro}"
          </Alert>
        )}
        {show && show.sets.length === 0 && (
          <Typography sx={{ mt: 2 }} color="text.secondary">Not enough to work with yet. Load your library on the Library page first.</Typography>
        )}
        <Stack spacing={2} sx={{ mt: 2 }}>
          {show?.sets.map((set, si) => {
            const offset = show.sets.slice(0, si).reduce((n, s) => n + s.picks.length, 0);
            return (
              <Box key={si} sx={{ borderLeft: 3, borderColor: currentSet === set ? "primary.main" : "divider", pl: 2 }}>
                <Stack direction="row" alignItems="baseline" spacing={1}>
                  <Typography sx={{ fontWeight: 700 }}>{set.title}</Typography>
                  <Typography variant="caption" color="text.secondary">{set.picks.length} songs</Typography>
                </Stack>
                <Typography variant="body2" color="text.secondary" sx={{ fontStyle: "italic", mb: 0.5 }}>"{set.intro}"</Typography>
                {set.picks.map((p, pi) => (
                  <SongRow key={p.rel} pick={p} track={byRel.get(p.rel)} playing={p.rel === playingRel}
                    onPlay={() => playFrom(showRels, offset + pi)} onBan={() => ban(p.rel)} />
                ))}
              </Box>
            );
          })}
        </Stack>
      </Box>

      {settings && <DjNewsCard settings={settings} onSettings={saveSettings} />}

      {settings && <DjMoodCard settings={settings} onSettings={saveSettings} />}

      <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: isPhone ? 2 : 3 }}>
        <Typography variant="h6" sx={{ fontWeight: 700, mb: 1.5 }}>Between songs</Typography>
        <CrossfadeSetting />
      </Box>

      {/* On the phone the DJ speaks with the phone's own voice. */}
      {settings && isPhone && (
        <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: 2 }}>
          <FormControlLabel control={<Switch checked={settings.voice_enabled} onChange={(e) => saveSettings({ ...settings, voice_enabled: e.target.checked })} />}
            label="The DJ speaks the intros" />
          <Typography variant="body2" color="text.secondary">
            On the phone the DJ uses the phone's own voice. The first intro takes a few seconds to get ready.
          </Typography>
        </Box>
      )}

      {/* The DJ's voice runs on a computer's graphics card. */}
      {settings && !isPhone && (
        <DjVoiceCard settings={settings} onSettings={saveSettings} notify={notify}
          onReady={(v) => {
            const was = voiceRef.current?.words_ready ?? true;
            voiceRef.current = v;
            // The AI just finished setting up: give the current show AI intros.
            if (!was && v.words_ready && lastShow && settingsRef.current?.ai_intros) {
              api.djWriteIntros(lastShow).then((s) => { lastShow = s; setShow(s); }).catch(() => {});
            }
          }} />
      )}

      {/* Stations */}
      <Box>
        <Stack direction="row" alignItems="center" sx={{ mb: 1 }}>
          <Typography variant="h6" sx={{ fontWeight: 700, flex: 1 }}>Stations</Typography>
          <Button startIcon={busy === "stations" ? <CircularProgress size={16} /> : <RefreshIcon />} disabled={!!busy} onClick={newStations}>New picks</Button>
        </Stack>
        <Stack spacing={1.5}>
          {stations?.map((st) => {
            const rels = st.picks.map((p) => p.rel);
            const minutes = Math.round(st.picks.reduce((n, p) => n + (byRel.get(p.rel)?.duration_ms ?? 0), 0) / 60000);
            const isOpen = open === st.id;
            return (
              <Box key={st.id} sx={{ bgcolor: "background.paper", borderRadius: 4, px: 2.5, py: 1.5 }}>
                <Stack direction="row" alignItems="center" spacing={1.5}>
                  <IconButton aria-label={`Play ${st.name}`} color="primary" disabled={rels.length === 0} onClick={() => playFrom(rels, 0)}
                    sx={{ bgcolor: "action.hover" }}><PlayArrowIcon /></IconButton>
                  <Box sx={{ flex: 1, minWidth: 0, cursor: "pointer" }} onClick={() => setOpen(isOpen ? null : st.id)}>
                    <Typography sx={{ fontWeight: 700 }}>{st.name}</Typography>
                    <Typography variant="body2" color="text.secondary">{st.blurb}</Typography>
                  </Box>
                  <Typography variant="body2" color="text.secondary">{rels.length ? `${rels.length} songs · ${minutes} min` : "Nothing yet"}</Typography>
                  <IconButton aria-label="Show songs" onClick={() => setOpen(isOpen ? null : st.id)}>
                    <ExpandMoreIcon sx={{ transform: isOpen ? "rotate(180deg)" : "none", transition: "transform .2s" }} />
                  </IconButton>
                </Stack>
                <Collapse in={isOpen} unmountOnExit>
                  <Box sx={{ mt: 1 }}>
                    {st.picks.map((p, i) => (
                      <SongRow key={p.rel} pick={p} track={byRel.get(p.rel)} playing={p.rel === playingRel}
                        onPlay={() => playFrom(rels, i)} onBan={() => ban(p.rel)} />
                    ))}
                  </Box>
                </Collapse>
              </Box>
            );
          })}
        </Stack>
      </Box>

      {/* On the iPod */}
      {settings && (
        <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: 3 }}>
          <Typography variant="h6" sx={{ fontWeight: 700 }}>On the iPod</Typography>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 1 }}>
            Each sync writes fresh picks as playlists that start with "DJ", and reads the iPod's playback log so skips there count too.
          </Typography>
          <Stack>
            <FormControlLabel control={<Switch checked={settings.sync_stations} onChange={(e) => saveSettings({ ...settings, sync_stations: e.target.checked })} />}
              label={`The five stations (${settings.station_length} songs each)`} />
            <Stack direction="row" alignItems="center" spacing={2}>
              <FormControlLabel control={<Switch checked={settings.sync_show} onChange={(e) => saveSettings({ ...settings, sync_show: e.target.checked })} />}
                label={`New shows, about ${settings.show_minutes} minutes each`} />
              <TextField select size="small" label="Shows" value={settings.ipod_shows ?? 3} sx={{ width: 90 }} disabled={!settings.sync_show}
                onChange={(e) => saveSettings({ ...settings, ipod_shows: Number(e.target.value) })}>
                {[1, 2, 3, 4, 5].map((n) => <MenuItem key={n} value={n}>{n}</MenuItem>)}
              </TextField>
            </Stack>
            {settings.sync_show && (
              <Typography variant="body2" color="text.secondary" sx={{ ml: 6 }}>
                "DJ Show", "DJ Show 2" and so on. {settings.voice_enabled ? "With the voice set up, the DJ's spoken intros go on the iPod too, right before each set (in a DJ folder the iPod's database skips). Play the show in order, not on shuffle." : "Turn on the voice to have the spoken intros on the iPod too."}
              </Typography>
            )}
          </Stack>
        </Box>
      )}

      {/* Held back */}
      <Box sx={{ bgcolor: "background.paper", borderRadius: 4, px: 3, py: 2 }}>
        <Stack direction="row" alignItems="center" sx={{ cursor: "pointer" }} onClick={() => setHeldOpen(!heldOpen)}>
          <Typography variant="h6" sx={{ fontWeight: 700, flex: 1 }}>Held back</Typography>
          <Stack direction="row" spacing={1} sx={{ mr: 1 }}>
            {(["banned", "benched", "resting"] as const).map((k) => {
              const n = held.filter((h) => h.status === k).length;
              return n > 0 ? <Chip key={k} size="small" label={`${n} ${k}`} /> : null;
            })}
          </Stack>
          <ExpandMoreIcon sx={{ transform: heldOpen ? "rotate(180deg)" : "none", transition: "transform .2s" }} />
        </Stack>
        <Collapse in={heldOpen}>
          <Typography variant="body2" color="text.secondary" sx={{ my: 1 }}>
            A song you skip rests for two weeks. Skip it three times without playing it through and it's benched until you play it yourself.
            Banned songs never come back unless you let them.
          </Typography>
          {held.length === 0 && <Typography variant="body2" color="text.secondary">Nothing held back.</Typography>}
          {held.map((h) => {
            const t = byRel.get(h.rel);
            return (
              <Stack key={h.rel} direction="row" alignItems="center" spacing={1} sx={{ py: 0.5 }}>
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography variant="body2" noWrap>{t ? `${t.title} · ${t.artist}` : h.rel}</Typography>
                  <Typography variant="caption" color="text.secondary">{h.why}</Typography>
                </Box>
                <Button size="small" startIcon={<ReplayIcon />} onClick={() => unban(h.rel)}>Let back in</Button>
              </Stack>
            );
          })}
        </Collapse>
      </Box>
    </Stack>
  );
}

import { useEffect, useRef, useState } from "react";
import { Alert, Box, Button, Card, CardContent, Checkbox, Chip, FormControlLabel, LinearProgress, List, ListItem, ListItemText, Stack, Tab, Tabs, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import SearchIcon from "@mui/icons-material/Search";
import StopIcon from "@mui/icons-material/Stop";
import EjectIcon from "@mui/icons-material/Eject";
import { Action, api, formatBytes, JobEvent, Preview, Settings } from "../api";
import type { Notify } from "../App";
import IpodCard from "../components/IpodCard";

type Kind = Action["kind"];
const LABELS: Record<Kind, string> = { copy: "New", replace: "Updated", move: "Moved", adopt: "Already on iPod", delete: "Removed" };

function describe(a: Action) {
  switch (a.kind) {
    case "move":
      return { primary: a.src, secondary: `${a.from} → ${a.to}` };
    case "replace":
      return {
        primary: a.src,
        secondary: `${a.reason === "source_changed" ? "Changed in your library" : a.reason === "format_changed" ? "Converting to a new format" : "Changed on the iPod"}${a.replaces ? ` · ${a.replaces} → ${a.dst}` : ""} · ${a.encode ? "about " : ""}${formatBytes(a.size)}`,
      };
    case "copy":
      return { primary: a.src, secondary: `${a.dst} · ${a.encode ? "about " : ""}${formatBytes(a.size)}` };
    case "delete":
      return { primary: a.src, secondary: `${a.dst} · ${formatBytes(a.size)}` };
    default:
      return { primary: a.src, secondary: a.dst };
  }
}

interface Running {
  bytesDone: number;
  bytesTotal: number;
  current: string;
  startedAt: number;
  stage: string;
  errors: string[];
  artMissing?: number;
  statsNote?: string;
  encDone?: number;
  encTotal?: number;
}

export default function SyncPage({ settings, preview, setPreview, notify }: { settings: Settings; preview: Preview | null; setPreview: (p: Preview | null) => void; notify: Notify }) {
  const [loading, setLoading] = useState(false);
  const [tab, setTab] = useState<Kind>("copy");
  const [running, setRunning] = useState<Running | null>(null);
  const [justSynced, setJustSynced] = useState(false);
  const [deletesOk, setDeletesOk] = useState(false);
  const runningRef = useRef(running);
  runningRef.current = running;

  useEffect(() => {
    const un = api.onProgress((e: JobEvent) => {
      setRunning((r) => {
        if (!r) return r;
        switch (e.stage) {
          case "files": {
            const ev = e.event;
            if (ev.event === "encoding") return { ...r, stage: `Converting files (${ev.done} of ${ev.total})`, encDone: ev.done, encTotal: ev.total };
            if (ev.event === "bytes") return { ...r, stage: "Copying files", bytesDone: ev.done, bytesTotal: ev.total, encTotal: 0 };
            if (ev.event === "action_started") return { ...r, current: describe(ev.action).primary };
            if (ev.event === "action_failed") return { ...r, errors: [...r.errors, ev.error] };
            if (ev.event === "finished") return { ...r, stage: "Syncing playlists" };
            return r;
          }
          case "playlists":
            return { ...r, stage: "Syncing ratings and play counts" };
          case "stats": {
            const st = e.report;
            const bits: string[] = [];
            if (st.ratings_to_ipod) bits.push(`${st.ratings_to_ipod} rating(s) sent to the iPod`);
            if (st.ratings_to_pc) bits.push(`${st.ratings_to_pc} rating(s) brought in from the iPod`);
            if (st.plays_shared) bits.push(`play counts shared between the iPod and the PC for ${st.plays_shared} song(s)`);
            if (st.restored) bits.push(`play counts and ratings restored for ${st.restored} song(s)`);
            const note = [bits.length ? bits.join(", ") + "." : "", ...st.notes].filter(Boolean).join(" ");
            return { ...r, stage: settings.art_enabled ? "Updating album art" : "Updating the Rockbox database", statsNote: note || undefined };
          }
          case "art":
            return { ...r, stage: "Updating the Rockbox database", artMissing: e.report.missing.length };
          case "dj":
            return {
              ...r,
              stage:
                e.step === "writing"
                  ? `Writing the DJ's shows for the iPod (show ${e.done + 1} of ${e.total})`
                  : `Recording the DJ's voice (clip ${e.done + 1} of ${e.total}). This uses the graphics card and can take a few minutes. Cancel skips the rest of this step; your music is already copied.`,
            };
          case "database_update":
            return e.note ? { ...r, statsNote: [r.statsNote, e.note].filter(Boolean).join(" ") } : r;
          default:
            return r;
        }
      });
      if (e.stage === "done") {
        const errs = runningRef.current?.errors.length ?? 0;
        const missing = runningRef.current?.artMissing ?? 0;
        const statsNote = runningRef.current?.statsNote;
        const artNote = (missing ? ` ${missing} album(s) have no cover art.` : "") + (statsNote ? ` ${statsNote.charAt(0).toUpperCase()}${statsNote.slice(1)}` : "");
        notify(errs ? `Sync finished with ${errs} error(s).${artNote}` : `Sync complete. Safe to eject your iPod.${artNote}`, errs ? "warning" : "success");
        setRunning(null);
        setPreview(null);
        setJustSynced(true);
      } else if (e.stage === "failed") {
        notify(e.error, "error");
        setRunning(null);
        setPreview(null);
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, [notify, setPreview, settings.art_enabled]);

  // Scan automatically when the page opens and everything is set up.
  useEffect(() => {
    if (!preview && !running && settings.library_root && settings.device_root) doPreview();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const doPreview = async () => {
    setLoading(true);
    setJustSynced(false);
    setDeletesOk(false);
    try {
      const p = await api.previewSync();
      setPreview(p);
      const first = (["copy", "replace", "move", "delete", "adopt"] as Kind[]).find((k) => p.plan.actions.some((a) => a.kind === k));
      if (first) setTab(first);
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setLoading(false);
    }
  };

  const doSync = async () => {
    try {
      setRunning({ bytesDone: 0, bytesTotal: preview?.plan.bytes_to_write ?? 0, current: "", startedAt: Date.now(), stage: "Copying files", errors: [] });
      await api.runSync(deletesOk ? (preview?.plan.confirm_deletes ?? null) : null);
    } catch (e) {
      setRunning(null);
      notify(String(e), "error");
      // A preview of another iPod, or an old one: show a fresh one.
      if (String(e).includes("since the preview")) doPreview();
    }
  };

  const s = preview?.summary;
  const tooBig = preview ? preview.needed_bytes > preview.free_bytes : false;
  const confirmDeletes = preview?.plan.confirm_deletes ?? null;
  const nothing = preview && preview.plan.actions.length === 0 && preview.playlists.every((p) => !p.pc_written && !p.device_written);

  return (
    // Fills the window: the list of changes takes the room that's left and is the
    // only thing that scrolls. When the cards above leave it no room (a short
    // window), the page scrolls instead of hiding the list and the warnings.
    <Stack spacing={3} sx={{ maxWidth: 1000, height: "100%", minHeight: 0, overflowY: "auto" }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" sx={{ flexShrink: 0 }}>
        <Typography variant="h4">Sync</Typography>
        <Stack direction="row" spacing={1}>
          <Button variant="outlined" startIcon={<SearchIcon />} onClick={doPreview} disabled={loading || !!running}>Preview changes</Button>
          {running ? (
            <Button variant="contained" color="error" startIcon={<StopIcon />} onClick={() => api.cancelSync()}>Cancel</Button>
          ) : (
            <Button variant="contained" startIcon={<PlayArrowIcon />} onClick={doSync} disabled={!preview || tooBig || !!nothing || (confirmDeletes !== null && !deletesOk)}>Sync now</Button>
          )}
        </Stack>
      </Stack>

      {!settings.library_root && <Alert severity="info" sx={{ flexShrink: 0 }}>Set your music library folder in Settings to get started.</Alert>}
      {settings.library_root && settings.device_root && <IpodCard key={settings.device_root} notify={notify} disabled={loading || !!running} onChanged={() => { setPreview(null); doPreview(); }} />}
      {loading && <Box sx={{ flexShrink: 0 }}><LinearProgress /><Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>Scanning your library and iPod… (if a conversion format is on and ffmpeg is missing, it's installed first)</Typography></Box>}

      {running && <Progress r={running} />}
      {justSynced && !running && (
        <Alert severity="success" sx={{ flexShrink: 0 }} action={
          <Button color="inherit" startIcon={<EjectIcon />} onClick={async () => {
            try {
              await api.ejectDevice();
              notify("It's safe to unplug your iPod.", "success");
              setJustSynced(false);
            } catch (e) {
              notify(String(e), "error");
            }
          }}>Eject</Button>
        }>Sync complete.</Alert>
      )}

      {preview && s && !running && (
        <>
          <Box sx={{ display: "grid", gridTemplateColumns: "repeat(4, minmax(0, 1fr))", gap: 2, flexShrink: 0 }}>
            <Stat label="To copy" value={formatBytes(preview.plan.bytes_to_write)} />
            <Stat label="To free" value={formatBytes(preview.plan.bytes_to_free)} />
            <Stat label="Free on iPod" value={formatBytes(preview.free_bytes)} />
            <Stat label="Up to date" value={s.unchanged.toLocaleString()} />
          </Box>
          {tooBig && <Alert severity="error" sx={{ flexShrink: 0 }}>There isn't enough free space on the iPod for this sync. It needs {formatBytes(preview.needed_bytes)} free while it runs.</Alert>}
          {confirmDeletes !== null && (
            <Alert severity="warning" sx={{ flexShrink: 0 }}>
              This sync would remove {confirmDeletes.toLocaleString()} songs from your iPod, which is more than usual. If your music drive was asleep or a folder
              was renamed or moved, check it and preview again. Otherwise, confirm to go ahead (the list is under "Removed").
              <Box>
                <FormControlLabel control={<Checkbox checked={deletesOk} onChange={(e) => setDeletesOk(e.target.checked)} />} label={`Yes, remove these ${confirmDeletes.toLocaleString()} songs from the iPod`} />
              </Box>
            </Alert>
          )}
          {nothing && <Alert severity="success" sx={{ flexShrink: 0 }}>Everything is already in sync.</Alert>}
          {preview.plan.warnings.length > 0 && (
            <Alert severity="warning" sx={{ flexShrink: 0 }}>
              {preview.plan.warnings.length} file(s) will be skipped: {preview.plan.warnings.slice(0, 3).map((w) => w.src).join(", ")}
              {preview.plan.warnings.some((w) => w.kind === "too_large") && ". Files over 4 GB can't be stored on a FAT32 iPod."}
            </Alert>
          )}
          {s.unmanaged > 0 && <Alert severity="info" sx={{ flexShrink: 0 }}>{s.unmanaged} file(s) in the iPod's Music folder aren't from your library. They'll be left alone.</Alert>}

          <Card sx={{ bgcolor: "background.paper", flex: "1 0 240px", minHeight: 0, maxHeight: "100%", display: "flex", flexDirection: "column" }}>
            <Tabs sx={{ flexShrink: 0 }} value={tab} onChange={(_, v) => setTab(v)} variant="scrollable">
              {(Object.keys(LABELS) as Kind[]).map((k) => (
                <Tab key={k} value={k} label={<Stack direction="row" spacing={1} alignItems="center"><span>{LABELS[k]}</span><Chip size="small" label={preview.plan.actions.filter((a) => a.kind === k).length} /></Stack>} />
              ))}
            </Tabs>
            <CardContent sx={{ flex: "1 1 0", minHeight: 0, overflowY: "auto" }}>
              <List dense>
                {preview.plan.actions.filter((a) => a.kind === tab).slice(0, 500).map((a, i) => (
                  <ListItem key={i} disableGutters><ListItemText {...describe(a)} /></ListItem>
                ))}
              </List>
            </CardContent>
          </Card>
        </>
      )}
    </Stack>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <Card sx={{ bgcolor: "background.paper", minWidth: 0 }}>
      <CardContent>
        <Typography variant="body2" color="text.secondary">{label}</Typography>
        <Typography variant="h5" noWrap>{value}</Typography>
      </CardContent>
    </Card>
  );
}

function Progress({ r }: { r: Running }) {
  const encoding = !!r.encTotal;
  const pct = encoding ? ((r.encDone ?? 0) / (r.encTotal ?? 1)) * 100 : r.bytesTotal ? (r.bytesDone / r.bytesTotal) * 100 : 0;
  const secs = (Date.now() - r.startedAt) / 1000;
  const speed = secs > 0 ? r.bytesDone / secs : 0;
  const eta = speed > 0 ? (r.bytesTotal - r.bytesDone) / speed : 0;
  return (
    <Card sx={{ bgcolor: "background.paper" }}>
      <CardContent>
        <Typography variant="h6">{r.stage}</Typography>
        <LinearProgress variant={encoding || r.bytesTotal ? "determinate" : "indeterminate"} value={pct} sx={{ my: 1.5 }} />
        {!encoding && <Typography variant="body2" color="text.secondary">
          {formatBytes(r.bytesDone)} of {formatBytes(r.bytesTotal)} · {formatBytes(speed)}/s
          {eta > 0 && ` · about ${eta > 90 ? `${Math.round(eta / 60)} min` : `${Math.round(eta)} s`} left`}
        </Typography>}
        {r.current && <Typography variant="body2" noWrap sx={{ mt: 1 }}>{r.current}</Typography>}
        {r.errors.length > 0 && <Alert severity="warning" sx={{ mt: 2 }}>{r.errors.length} file(s) failed. The latest: {r.errors[r.errors.length - 1]}</Alert>}
      </CardContent>
    </Card>
  );
}

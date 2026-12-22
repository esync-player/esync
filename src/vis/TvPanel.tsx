// "Send to TV": the visualizer (and the music) on the Roku TVs, one per room.
import { useEffect, useState } from "react";
import {
  Alert, Box, Button, CircularProgress, Dialog, DialogActions, DialogContent, DialogTitle, List, ListItemButton,
  ListItemIcon, ListItemText, Checkbox, FormControlLabel, Slider, Stack, Switch, TextField, Typography,
} from "@mui/material";
import TvIcon from "@mui/icons-material/TvRounded";
import StopIcon from "@mui/icons-material/StopRounded";
import SettingsIcon from "@mui/icons-material/SettingsRounded";
import SearchIcon from "@mui/icons-material/SearchRounded";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Notify } from "../App";

interface TvEntry {
  ip: string;
  name: string;
  on: boolean;
  has_password: boolean;
}
interface TvSettings {
  tvs: TvEntry[];
  sound: boolean;
  delay_ms: number;
}
interface TvStatus {
  active: boolean;
  message: string | null;
  error: string | null;
}
interface RokuDevice {
  ip: string;
  name: string;
  model: string;
  is_tv: boolean;
  developer: boolean;
  power: string;
}

export default function TvPanel({ notify }: { notify: Notify }) {
  const [settings, setSettings] = useState<TvSettings | null>(null);
  const [status, setStatus] = useState<TvStatus>({ active: false, message: null, error: null });
  const [delay, setDelay] = useState(4000);
  const [busy, setBusy] = useState(false);
  const [setup, setSetup] = useState(false);

  const reload = () =>
    invoke<TvSettings>("tv_settings").then((s) => {
      setSettings(s);
      setDelay(s.delay_ms);
    });

  useEffect(() => {
    reload();
    invoke<TvStatus>("tv_status").then(setStatus);
    const un = listen<TvStatus>("tv-status", (e) => setStatus(e.payload));
    const unDelay = listen<number>("tv-delay", (e) => setDelay(e.payload));
    return () => {
      un.then((f) => f());
      unDelay.then((f) => f());
    };
  }, []);

  const send = async () => {
    setBusy(true);
    try {
      await invoke("tv_send");
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setBusy(false);
    }
  };
  const stop = () => invoke("tv_stop").catch((e) => notify(String(e), "error"));

  const on = (settings?.tvs ?? []).filter((t) => t.on);
  const ready = on.length > 0;
  const many = on.length > 1;
  const setSound = (v: boolean) => {
    setSettings((s) => (s ? { ...s, sound: v } : s));
    invoke("tv_set_settings", { sound: v }).catch((e) => notify(String(e), "error"));
  };
  return (
    <Stack direction="row" spacing={2} alignItems="center" flexWrap="wrap" useFlexGap sx={{ p: 1.5, borderRadius: 3, bgcolor: "action.hover" }}>
      <TvIcon color={status.active ? "primary" : "action"} />
      <Typography sx={{ minWidth: 140 }}>
        {ready ? on.map((t) => t.name || t.ip).join(", ") : "No TV set up yet"}
      </Typography>
      {status.active ? (
        <Button variant="outlined" startIcon={<StopIcon />} onClick={stop}>{many ? "Stop TVs" : "Stop TV"}</Button>
      ) : (
        <Button variant="contained" startIcon={busy ? <CircularProgress size={16} color="inherit" /> : <TvIcon />} disabled={!ready || busy} onClick={send}>
          {many ? "Send to TVs" : "Send to TV"}
        </Button>
      )}
      <FormControlLabel
        control={<Switch checked={settings?.sound ?? true} onChange={(e) => setSound(e.target.checked)} disabled={status.active} />}
        label={<Typography variant="body2">Music on the TVs too</Typography>}
        title={status.active ? "Stop and send again to change this" : "The TVs play the music in step with this computer's speakers"}
      />
      <Box sx={{ width: 280 }}>
        <Typography variant="caption" color="text.secondary">
          TV delay: {(delay / 1000).toFixed(1)} s (measured automatically once the TV is playing)
        </Typography>
        <Slider size="small" min={0} max={10000} step={100} value={delay}
          onChange={(_, v) => setDelay(v as number)}
          onChangeCommitted={(_, v) => invoke("tv_set_settings", { delayMs: v as number }).catch((e) => notify(String(e), "error"))} />
      </Box>
      <Button startIcon={<SettingsIcon />} onClick={() => setSetup(true)}>TV setup</Button>
      {(status.error || status.message) && (
        <Typography variant="body2" color={status.error ? "error" : "text.secondary"} sx={{ flexBasis: "100%" }}>
          {status.error ?? status.message}
        </Typography>
      )}
      <TvSetup open={setup} settings={settings} onClose={() => { setSetup(false); reload(); }} notify={notify} />
    </Stack>
  );
}

function TvSetup({ open, settings, onClose, notify }: { open: boolean; settings: TvSettings | null; onClose: () => void; notify: Notify }) {
  const [devices, setDevices] = useState<RokuDevice[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [password, setPassword] = useState("");
  const [installing, setInstalling] = useState(false);
  // Ticked TVs, by address.
  const [picked, setPicked] = useState<string[]>([]);

  const search = async () => {
    setSearching(true);
    try {
      const d = await invoke<RokuDevice[]>("tv_discover");
      setDevices(d);
      // One TV and nothing chosen yet: choose it.
      if (!settings?.tvs.length && d.filter((x) => x.is_tv).length === 1) toggle(d.find((x) => x.is_tv)!, true);
    } finally {
      setSearching(false);
    }
  };

  useEffect(() => {
    if (open) {
      setPicked((settings?.tvs ?? []).filter((t) => t.on).map((t) => t.ip));
      setPassword("");
      if (!devices) search();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const toggle = (d: { ip: string; name: string }, want: boolean) => {
    setPicked((p) => (want ? [...p.filter((x) => x !== d.ip), d.ip] : p.filter((x) => x !== d.ip)));
    invoke("tv_set_settings", { ip: d.ip, name: d.name, on: want }).catch((e) => notify(String(e), "error"));
  };

  const install = async () => {
    setInstalling(true);
    try {
      if (password) await invoke("tv_set_settings", { password });
      const msg = await invoke<string>("tv_install", {});
      notify(`TV app: ${msg}`, "success");
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setInstalling(false);
    }
  };

  // Saved TVs that didn't answer this time still show (they may be off).
  const found = devices ?? [];
  const rows: { ip: string; name: string; secondary: string }[] = [
    ...found.map((d) => ({ ip: d.ip, name: d.name, secondary: `${d.model} · ${d.ip}${d.developer ? "" : " · developer mode is off"}` })),
    ...(settings?.tvs ?? []).filter((t) => !found.some((d) => d.ip === t.ip)).map((t) => ({ ip: t.ip, name: t.name || t.ip, secondary: `${t.ip} · not found just now` })),
  ];
  const noDev = found.filter((d) => picked.includes(d.ip) && !d.developer);
  return (
    <Dialog open={open} onClose={onClose} maxWidth="sm" fullWidth>
      <DialogTitle>TV setup</DialogTitle>
      <DialogContent>
        <Stack spacing={2}>
          <Stack direction="row" alignItems="center" justifyContent="space-between">
            <Typography variant="subtitle2">Roku TVs on your network (tick every room to play in)</Typography>
            <Button size="small" startIcon={searching ? <CircularProgress size={14} /> : <SearchIcon />} onClick={search} disabled={searching}>Search again</Button>
          </Stack>
          <List dense disablePadding>
            {rows.map((d) => {
              const checked = picked.includes(d.ip);
              return (
                <ListItemButton key={d.ip} onClick={() => toggle(d, !checked)}>
                  <ListItemIcon><Checkbox edge="start" checked={checked} tabIndex={-1} /></ListItemIcon>
                  <ListItemText primary={d.name} secondary={d.secondary} />
                </ListItemButton>
              );
            })}
            {devices && devices.length === 0 && <Typography color="text.secondary">None found. Is the TV on the same network as this PC?</Typography>}
          </List>
          {noDev.length > 0 && (
            <Alert severity="info">{noDev.map((d) => d.name).join(", ")} needs developer mode before the app can be installed.</Alert>
          )}
          <TextField label="TV developer password" type="password" value={password} onChange={(e) => setPassword(e.target.value)}
            helperText={settings?.tvs.some((t) => t.has_password) ? "Saved on this PC. Type a new one only to change it (it's used for every TV)." : "The password you chose when turning on developer mode. Kept only on this PC."} />
          <Typography variant="body2" color="text.secondary">
            "Send to TV" installs the app the first time on its own, and updates it when eSync needs a newer one. With several TVs,
            eSync measures how far behind each one is and holds the quicker ones back, so every room hears the same beat as this computer.
          </Typography>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={install} disabled={!picked.length || installing || (!password && !settings?.tvs.some((t) => t.has_password))} startIcon={installing ? <CircularProgress size={14} /> : undefined}>
          {picked.length > 1 ? "Install app on the TVs" : "Install app on TV"}
        </Button>
        <Button variant="contained" onClick={async () => { if (password) await invoke("tv_set_settings", { password }); onClose(); }}>Done</Button>
      </DialogActions>
    </Dialog>
  );
}

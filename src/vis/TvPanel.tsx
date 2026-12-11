// "Send to TV": the visualizer on the Roku TV.
import { useEffect, useState } from "react";
import {
  Alert, Box, Button, CircularProgress, Dialog, DialogActions, DialogContent, DialogTitle, List, ListItemButton,
  ListItemIcon, ListItemText, Radio, Slider, Stack, TextField, Typography,
} from "@mui/material";
import TvIcon from "@mui/icons-material/TvRounded";
import StopIcon from "@mui/icons-material/StopRounded";
import SettingsIcon from "@mui/icons-material/SettingsRounded";
import SearchIcon from "@mui/icons-material/SearchRounded";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Notify } from "../App";

interface TvSettings {
  ip: string;
  name: string;
  has_password: boolean;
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

  const ready = !!settings?.ip;
  return (
    <Stack direction="row" spacing={2} alignItems="center" flexWrap="wrap" useFlexGap sx={{ p: 1.5, borderRadius: 3, bgcolor: "action.hover" }}>
      <TvIcon color={status.active ? "primary" : "action"} />
      <Typography sx={{ minWidth: 140 }}>
        {ready ? settings!.name || settings!.ip : "No TV set up yet"}
      </Typography>
      {status.active ? (
        <Button variant="outlined" startIcon={<StopIcon />} onClick={stop}>Stop TV</Button>
      ) : (
        <Button variant="contained" startIcon={busy ? <CircularProgress size={16} color="inherit" /> : <TvIcon />} disabled={!ready || busy} onClick={send}>
          Send to TV
        </Button>
      )}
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
  const [picked, setPicked] = useState<string>("");

  const search = async () => {
    setSearching(true);
    try {
      const d = await invoke<RokuDevice[]>("tv_discover");
      setDevices(d);
      // One TV and nothing chosen yet: choose it.
      if (!settings?.ip && d.filter((x) => x.is_tv).length === 1) pick(d.find((x) => x.is_tv)!);
    } finally {
      setSearching(false);
    }
  };

  useEffect(() => {
    if (open) {
      setPicked(settings?.ip ?? "");
      setPassword("");
      if (!devices) search();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const pick = (d: RokuDevice) => {
    setPicked(d.ip);
    invoke("tv_set_settings", { ip: d.ip, name: d.name }).catch((e) => notify(String(e), "error"));
  };

  const install = async () => {
    setInstalling(true);
    try {
      if (password) await invoke("tv_set_settings", { password });
      const msg = await invoke<string>("tv_install");
      notify(`TV app: ${msg}`, "success");
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setInstalling(false);
    }
  };

  const chosen = devices?.find((d) => d.ip === picked);
  return (
    <Dialog open={open} onClose={onClose} maxWidth="sm" fullWidth>
      <DialogTitle>TV setup</DialogTitle>
      <DialogContent>
        <Stack spacing={2}>
          <Stack direction="row" alignItems="center" justifyContent="space-between">
            <Typography variant="subtitle2">Roku TVs on your network</Typography>
            <Button size="small" startIcon={searching ? <CircularProgress size={14} /> : <SearchIcon />} onClick={search} disabled={searching}>Search again</Button>
          </Stack>
          <List dense disablePadding>
            {(devices ?? []).map((d) => (
              <ListItemButton key={d.ip} selected={d.ip === picked} onClick={() => pick(d)}>
                <ListItemIcon><Radio edge="start" checked={d.ip === picked} tabIndex={-1} /></ListItemIcon>
                <ListItemText primary={d.name} secondary={`${d.model} · ${d.ip}${d.developer ? "" : " · developer mode is off"}`} />
              </ListItemButton>
            ))}
            {devices && devices.length === 0 && <Typography color="text.secondary">None found. Is the TV on the same network as this PC?</Typography>}
          </List>
          {chosen && !chosen.developer && (
            <Alert severity="info">This one needs developer mode before the app can be installed.</Alert>
          )}
          <TextField label="TV developer password" type="password" value={password} onChange={(e) => setPassword(e.target.value)}
            helperText={settings?.has_password ? "Saved on this PC. Type a new one only to change it." : "The password you chose when turning on developer mode. Kept only on this PC."} />
          <Typography variant="body2" color="text.secondary">
            "Send to TV" installs the app the first time on its own. Use this to reinstall it (for example after an app update).
          </Typography>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={install} disabled={!picked || installing || (!password && !settings?.has_password)} startIcon={installing ? <CircularProgress size={14} /> : undefined}>
          Install app on TV
        </Button>
        <Button variant="contained" onClick={async () => { if (password) await invoke("tv_set_settings", { password }); onClose(); }}>Done</Button>
      </DialogActions>
    </Dialog>
  );
}

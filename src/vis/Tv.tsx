// The visualizer (and the music) on the Roku TVs, one per room: what they're
// doing, and the dialog that finds and sets them up.
import { useEffect, useState } from "react";
import {
  Alert, Box, Button, Checkbox, CircularProgress, Dialog, DialogActions, DialogContent, DialogTitle, List, ListItemButton,
  ListItemIcon, ListItemText, Slider, Stack, TextField, Typography,
} from "@mui/material";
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

export interface Tv {
  settings: TvSettings | null;
  status: TvStatus;
  /** Starting or stopping. */
  busy: boolean;
  /** Play on these TVs (by address), and only these. */
  send: (ips: string[]) => Promise<void>;
  stop: () => Promise<void>;
  setSound: (v: boolean) => void;
  /** Look the settings up again (after the setup dialog). */
  reload: () => void;
}

/** The Roku TVs, and what's playing on them. */
export function useTv(notify: Notify): Tv {
  const [settings, setSettings] = useState<TvSettings | null>(null);
  const [status, setStatus] = useState<TvStatus>({ active: false, message: null, error: null });
  const [busy, setBusy] = useState(false);
  const reload = () => {
    invoke<TvSettings>("tv_settings").then(setSettings).catch(() => {});
  };

  useEffect(() => {
    reload();
    invoke<TvStatus>("tv_status").then(setStatus).catch(() => {});
    const subs = [
      listen<TvStatus>("tv-status", (e) => setStatus(e.payload)),
      listen<number>("tv-delay", (e) => setSettings((s) => s && { ...s, delay_ms: e.payload })),
    ];
    return () => subs.forEach((p) => p.then((f) => f()));
  }, []);

  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await f();
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setBusy(false);
    }
  };
  return {
    settings, status, busy, reload,
    send: (ips) => run(async () => {
      for (const t of settings?.tvs ?? []) {
        const on = ips.includes(t.ip);
        if (on !== t.on) await invoke("tv_set_settings", { ip: t.ip, name: t.name, on });
      }
      reload();
      await invoke("tv_send");
    }),
    stop: () => run(() => invoke("tv_stop")),
    setSound: (sound) => {
      setSettings((s) => s && { ...s, sound });
      invoke("tv_set_settings", { sound }).catch((e) => notify(String(e), "error"));
    },
  };
}

/** How far behind the music the TV's picture is, for fixing by hand. */
export function TvDelay({ value, notify }: { value: number; notify: Notify }) {
  const [delay, setDelay] = useState(value);
  useEffect(() => setDelay(value), [value]);
  return (
    <Box>
      <Typography variant="caption" color="text.secondary">TV delay: {(delay / 1000).toFixed(1)} s (measured automatically once the TV is playing)</Typography>
      <Slider size="small" min={0} max={10000} step={100} value={delay} aria-label="TV delay"
        onChange={(_, v) => setDelay(v as number)}
        onChangeCommitted={(_, v) => invoke("tv_set_settings", { delayMs: v as number }).catch((e) => notify(String(e), "error"))} />
    </Box>
  );
}

export function TvSetup({ open, settings, onClose, notify }: { open: boolean; settings: TvSettings | null; onClose: () => void; notify: Notify }) {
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
      setNames({});
      setTvPasswords({});
      if (!devices) search();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  // Names and passwords typed for one TV, by address.
  const [names, setNames] = useState<Record<string, string>>({});
  const [tvPasswords, setTvPasswords] = useState<Record<string, string>>({});
  const saved = (ip: string) => settings?.tvs.find((t) => t.ip === ip);

  const toggle = (d: { ip: string; name: string }, want: boolean) => {
    setPicked((p) => (want ? [...p.filter((x) => x !== d.ip), d.ip] : p.filter((x) => x !== d.ip)));
    // Keep a name the user gave it; a new TV starts with the Roku's own.
    const name = saved(d.ip)?.name ? undefined : d.name;
    invoke("tv_set_settings", { ip: d.ip, name, on: want }).catch((e) => notify(String(e), "error"));
  };

  const rename = (ip: string) => {
    const v = names[ip]?.trim();
    if (v) invoke("tv_set_settings", { ip, name: v }).catch((e) => notify(String(e), "error"));
  };

  const savePasswords = async () => {
    for (const [ip, pw] of Object.entries(tvPasswords)) if (pw) await invoke("tv_set_settings", { ip, password: pw });
    setTvPasswords({});
  };

  const install = async () => {
    setInstalling(true);
    try {
      if (password) await invoke("tv_set_settings", { password });
      await savePasswords();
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
    ...found.map((d) => ({ ip: d.ip, name: saved(d.ip)?.name || d.name, secondary: `${d.model} · ${d.ip}${d.developer ? "" : " · developer mode is off"}` })),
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
                <Box key={d.ip}>
                  <ListItemButton onClick={() => toggle(d, !checked)}>
                    <ListItemIcon><Checkbox edge="start" checked={checked} tabIndex={-1} /></ListItemIcon>
                    <ListItemText primary={d.name} secondary={d.secondary} />
                  </ListItemButton>
                  {checked && (
                    <Stack direction="row" spacing={1} sx={{ pl: 7, pr: 1, pb: 1 }}>
                      <TextField size="small" label="Name in eSync" value={names[d.ip] ?? d.name} sx={{ flex: 1 }}
                        onChange={(e) => setNames((n) => ({ ...n, [d.ip]: e.target.value }))} onBlur={() => rename(d.ip)} />
                      <TextField size="small" label="Its own password" type="password" value={tvPasswords[d.ip] ?? ""} sx={{ flex: 1 }}
                        placeholder="Same as below"
                        onChange={(e) => setTvPasswords((n) => ({ ...n, [d.ip]: e.target.value }))} />
                    </Stack>
                  )}
                </Box>
              );
            })}
            {devices && devices.length === 0 && <Typography color="text.secondary">None found. Is the TV on the same network as this PC?</Typography>}
          </List>
          {noDev.length > 0 && (
            <Alert severity="info">{noDev.map((d) => d.name).join(", ")} needs developer mode before the app can be installed.</Alert>
          )}
          <TextField label="TV developer password" type="password" value={password} onChange={(e) => setPassword(e.target.value)}
            helperText={settings?.tvs.some((t) => t.has_password) ? "Saved on this PC, for every TV that has no password of its own above. Type a new one only to change it." : "The password you chose when turning on developer mode. Kept only on this PC."} />
          <Typography variant="body2" color="text.secondary">
            The first time a TV plays, eSync installs its app there on its own, and updates it when eSync needs a newer one. With several TVs,
            eSync measures how far behind each one is and holds the quicker ones back, so every room hears the same beat as this computer.
          </Typography>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={install} disabled={!picked.length || installing || (!password && !settings?.tvs.some((t) => t.has_password) && !Object.values(tvPasswords).some(Boolean))} startIcon={installing ? <CircularProgress size={14} /> : undefined}>
          {picked.length > 1 ? "Install app on the TVs" : "Install app on TV"}
        </Button>
        <Button variant="contained" onClick={async () => {
          try {
            if (password) await invoke("tv_set_settings", { password });
            await savePasswords();
          } catch (e) {
            notify(String(e), "error");
          }
          onClose();
        }}>Done</Button>
      </DialogActions>
    </Dialog>
  );
}

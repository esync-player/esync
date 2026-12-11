import { useEffect, useState } from "react";
import {
  Alert, Box, Button, Card, CardContent, Chip, Dialog, DialogActions, DialogContent, DialogContentText, DialogTitle,
  LinearProgress, Stack, Typography,
} from "@mui/material";
import MemoryIcon from "@mui/icons-material/Memory";
import UsbIcon from "@mui/icons-material/Usb";
import RestoreIcon from "@mui/icons-material/Restore";
import SystemUpdateIcon from "@mui/icons-material/SystemUpdateAlt";
import { open } from "@tauri-apps/plugin-dialog";
import { api, FirmwareBackup, FirmwarePackage, FirmwareStatus, formatBytes } from "../api";
import type { Notify } from "../App";

const when = (secs: number) => new Date(secs * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

/** Firmware on the iPod: what's installed, how it shows up on USB, install and undo. */
export default function FirmwareCard({ deviceRoot, notify }: { deviceRoot: string; notify: Notify }) {
  const [status, setStatus] = useState<FirmwareStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pkg, setPkg] = useState<FirmwarePackage | null>(null);
  const [restoreFrom, setRestoreFrom] = useState<FirmwareBackup | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);

  const refresh = () => {
    setError(null);
    api.firmwareStatus().then(setStatus).catch((e) => setError(String(e)));
  };
  useEffect(refresh, [deviceRoot]);

  const pick = async () => {
    const picked = await open({ filters: [{ name: "Rockbox firmware (rockbox.zip or rockbox.ipod)", extensions: ["zip", "ipod"] }] });
    if (typeof picked !== "string") return;
    try {
      setPkg(await api.inspectFirmware(picked));
    } catch (e) {
      notify(`This file can't be installed: ${e}`, "error");
    }
  };

  const install = async () => {
    if (!pkg) return;
    setBusy(true);
    try {
      const r = await api.installFirmware(pkg.path);
      setPkg(null);
      setDone(`${r.build_name ?? "The new firmware"} is on the iPod.`);
      refresh();
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setBusy(false);
    }
  };

  const restore = async () => {
    if (!restoreFrom) return;
    setBusy(true);
    try {
      await api.restoreFirmware(restoreFrom.dir);
      setRestoreFrom(null);
      setDone("Your previous firmware is back on the iPod.");
      refresh();
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setBusy(false);
    }
  };

  const inst = status?.installed;
  const diskMode = status?.usb.some((u) => u.disk_mode);
  const latestBackup = inst?.backups[0];

  return (
    <Card sx={{ bgcolor: "background.paper" }}>
      <CardContent>
        <Stack direction="row" spacing={2} alignItems="center">
          <MemoryIcon color="primary" sx={{ fontSize: 40 }} />
          <Box sx={{ flex: 1 }}>
            <Typography variant="h6">Firmware</Typography>
            {inst && (
              <Stack direction="row" spacing={1} sx={{ mt: 0.5 }} flexWrap="wrap" useFlexGap>
                <Chip size="small" color={inst.build ? "primary" : "default"} label={inst.build_name ?? "Unrecognised Rockbox build"} />
                {inst.version && <Chip size="small" variant="outlined" label={`Version ${inst.version}`} />}
              </Stack>
            )}
          </Box>
        </Stack>

        {!status && !error && <LinearProgress sx={{ mt: 2 }} />}
        {error && <Alert severity="error" sx={{ mt: 2 }}>{error}</Alert>}

        {inst && (
          <Stack spacing={1.5} sx={{ mt: 2 }}>
            {inst.build_description && <Typography variant="body2" color="text.secondary">{inst.build_description}</Typography>}
            {status!.usb.map((u) => (
              <Stack key={u.id} direction="row" spacing={1} alignItems="center">
                <UsbIcon fontSize="small" color="action" />
                <Typography variant="body2" color="text.secondary">USB ID {u.id}: {u.description}.</Typography>
              </Stack>
            ))}
            {inst.warnings.map((w) => <Alert key={w} severity="warning">{w}</Alert>)}
            {done && (
              <Alert severity="success" onClose={() => setDone(null)}>
                {done} Eject the iPod, unplug it, then restart it by holding <b>Menu</b> and <b>Select</b> until the Apple logo shows.
                After it starts, Rockbox updates its database, which can take a few minutes. Leave it unplugged until that's finished:
                if you plug it in during the update, the computer won't see it as a drive. Restarting it fixes that.
                If it doesn't start Rockbox, start it in disk mode (hold <b>Select</b> and <b>Play</b> while it restarts), plug it in, and use Restore previous firmware.
              </Alert>
            )}
            {status!.download_error && (
              <Alert severity="info">The newest firmware builds couldn't be downloaded, so these may not be the latest. {status!.download_error}</Alert>
            )}
            {status!.available.map((a) => {
              const current = !!a.version && a.version === inst.version;
              return (
                <Stack key={a.path} direction="row" spacing={2} alignItems="center" sx={{ p: 1.5, borderRadius: 2, bgcolor: "action.hover" }}>
                  <Box sx={{ flex: 1 }}>
                    <Typography variant="body2"><b>{a.build_name ?? "Firmware build"}</b>{a.version ? `, version ${a.version}` : ""}</Typography>
                    <Typography variant="body2" color="text.secondary">
                      {current ? "This is the version on your iPod." : "Newest build from GitHub, ready to install."}
                    </Typography>
                  </Box>
                  <Button variant={current ? "text" : "contained"} onClick={() => setPkg(a)} disabled={busy}>{current ? "Reinstall" : "Install"}</Button>
                </Stack>
              );
            })}
            <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
              <Button variant="outlined" startIcon={<SystemUpdateIcon />} onClick={pick} disabled={busy}>Install from a file…</Button>
              {latestBackup && (
                <Button variant="text" startIcon={<RestoreIcon />} onClick={() => setRestoreFrom(latestBackup)} disabled={busy}>
                  Restore previous firmware
                </Button>
              )}
            </Stack>
            {latestBackup && (
              <Typography variant="body2" color="text.secondary">
                Last backup: {latestBackup.build_name ?? latestBackup.version ?? "previous firmware"}, saved {when(latestBackup.created)}.
              </Typography>
            )}
          </Stack>
        )}
      </CardContent>

      <Dialog open={!!pkg} onClose={() => !busy && setPkg(null)} maxWidth="sm" fullWidth>
        <DialogTitle>Install this firmware on the iPod?</DialogTitle>
        {pkg && (
          <DialogContent>
            <Stack spacing={1.5}>
              <Typography>
                <b>{pkg.build_name ?? "Rockbox for the iPod Classic"}</b>{pkg.version ? `, version ${pkg.version}` : ""}
              </Typography>
              <DialogContentText>
                It's built for the iPod Classic and its checksum is correct. The app saves a backup of every file it replaces ({pkg.files} files, {formatBytes(pkg.bytes)}), so you can undo this.
                Your settings, database, play counts, playlists and themes aren't touched, and nothing is written to the iPod's bootloader.
              </DialogContentText>
              {inst?.build === "custom" && pkg.build !== "custom" && (
                <Alert severity="warning">This isn't the custom Shuffle Radio build, so Shuffle Radio won't be on the iPod after installing it.</Alert>
              )}
              {diskMode && <Alert severity="info">The iPod is in disk mode. That's fine for installing: restart it afterwards to load the new firmware.</Alert>}
              {pkg.notes.map((n) => <Alert key={n} severity="info">{n}</Alert>)}
            </Stack>
          </DialogContent>
        )}
        {busy && <LinearProgress />}
        <DialogActions>
          <Button onClick={() => setPkg(null)} disabled={busy}>Cancel</Button>
          <Button variant="contained" onClick={install} disabled={busy}>Install</Button>
        </DialogActions>
      </Dialog>

      <Dialog open={!!restoreFrom} onClose={() => !busy && setRestoreFrom(null)} maxWidth="sm" fullWidth>
        <DialogTitle>Restore the previous firmware?</DialogTitle>
        {restoreFrom && (
          <DialogContent>
            <DialogContentText>
              This puts back {restoreFrom.build_name ?? "the firmware"}{restoreFrom.version ? ` (version ${restoreFrom.version})` : ""}, as it was before {when(restoreFrom.created)}.
              Your settings, database and music stay as they are.
            </DialogContentText>
          </DialogContent>
        )}
        {busy && <LinearProgress />}
        <DialogActions>
          <Button onClick={() => setRestoreFrom(null)} disabled={busy}>Cancel</Button>
          <Button variant="contained" onClick={restore} disabled={busy}>Restore</Button>
        </DialogActions>
      </Dialog>
    </Card>
  );
}

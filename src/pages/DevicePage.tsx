import { useEffect, useState } from "react";
import { Alert, Box, Button, Card, CardContent, Chip, LinearProgress, Stack, Typography } from "@mui/material";
import RefreshIcon from "@mui/icons-material/Refresh";
import StorageIcon from "@mui/icons-material/Storage";
import EjectIcon from "@mui/icons-material/Eject";
import FavoriteIcon from "@mui/icons-material/Favorite";
import { api, DeviceInfo, formatBytes, Settings } from "../api";
import type { Notify } from "../App";
import FirmwareCard from "../components/FirmwareCard";
import ShuffleCard from "../components/ShuffleCard";

/** Rockbox-only buttons apply when Rockbox is on it (older builds send no model). */
const isRockbox = (d: DeviceInfo) => !d.model || d.model.sync === "rockbox";

function title(d: DeviceInfo) {
  if (!d.model) return d.target === "ipod6g" ? "iPod Classic" : d.target ?? "Rockbox device";
  const gb = d.model.capacity_gb;
  if (gb <= 0) return d.model.name;
  return `${d.model.name}, ${gb >= 1 ? `${gb} GB` : `${Math.round(gb * 1024)} MB`}`;
}

export default function DevicePage({ settings, onChange, notify }: { settings: Settings; onChange: (s: Settings) => void; notify: Notify }) {
  const [devices, setDevices] = useState<DeviceInfo[] | null>(null);
  const [likeName, setLikeName] = useState<string | null>(null);

  const setUpLike = async () => {
    try {
      setLikeName(await api.installLikeButton());
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const refresh = async () => {
    setDevices(null);
    try {
      const found = await api.detectDevices();
      setDevices(found);
      if (found.length === 1 && settings.device_root !== found[0].root) onChange({ ...settings, device_root: found[0].root });
    } catch (e) {
      notify(String(e), "error");
      setDevices([]);
    }
  };

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const act = async (fn: () => Promise<unknown>, ok: string) => {
    try {
      await fn();
      notify(ok, "success");
      refresh();
    } catch (e) {
      notify(String(e), "error");
    }
  };

  return (
    <Stack spacing={3} sx={{ maxWidth: 880 }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <Typography variant="h4">Device</Typography>
        <Button variant="outlined" startIcon={<RefreshIcon />} onClick={refresh}>Scan for iPods</Button>
      </Stack>

      {devices === null && <LinearProgress />}
      {devices?.length === 0 && (
        <Card sx={{ bgcolor: "background.paper" }}>
          <CardContent>
            <Typography>No iPod found. Plug in your iPod and make sure it shows up as a drive, then scan again.</Typography>
          </CardContent>
        </Card>
      )}

      {devices?.map((d) => {
        const used = d.total_bytes - d.free_bytes;
        const selected = settings.device_root === d.root;
        return (
          <Card key={d.root} sx={{ bgcolor: "background.paper", outline: selected ? 2 : 0, outlineColor: "primary.main", outlineStyle: "solid" }}>
            <CardContent>
              <Stack direction="row" spacing={2} alignItems="center">
                <StorageIcon color="primary" sx={{ fontSize: 40 }} />
                <Box sx={{ flex: 1 }}>
                  <Typography variant="h6">{title(d)} <Typography component="span" color="text.secondary">({d.root})</Typography></Typography>
                  <Stack direction="row" spacing={1} sx={{ mt: 0.5 }}>
                    {d.version && <Chip size="small" label={`Rockbox ${d.version}`} />}
                    {d.model?.model_number && <Chip size="small" label={`Model ${d.model.model_number}`} />}
                    {isRockbox(d) && <Chip size="small" label={d.tagcache_files > 0 ? "Database present" : "Database will rebuild on boot"} color={d.tagcache_files > 0 ? "default" : "warning"} />}
                  </Stack>
                </Box>
                {!selected && <Button variant="contained" onClick={() => onChange({ ...settings, device_root: d.root })}>Use this iPod</Button>}
                {selected && <Button variant="contained" startIcon={<EjectIcon />} onClick={() => act(api.ejectDevice, "It's safe to unplug your iPod.")}>Eject safely</Button>}
              </Stack>
              <Box sx={{ mt: 2 }}>
                <LinearProgress variant="determinate" value={d.total_bytes ? (used / d.total_bytes) * 100 : 0} />
                <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
                  {formatBytes(used)} used of {formatBytes(d.total_bytes)} · {formatBytes(d.free_bytes)} free
                </Typography>
              </Box>
              {d.model?.note && d.model.sync !== "rockbox" && (
                <Alert severity={d.model.sync === "unsupported" ? "warning" : "info"} sx={{ mt: 2 }}>
                  {d.model.note}
                </Alert>
              )}
              {selected && isRockbox(d) && (
                <Stack direction="row" spacing={1} sx={{ mt: 2 }}>
                  <Button variant="outlined" onClick={() => act(api.rebuildDatabase, "Database moved aside. Rockbox rebuilds it the next time the iPod boots.")}>
                    Rebuild database on next boot
                  </Button>
                  <Button variant="outlined" onClick={() => act(api.applyRockboxSettings, "Rockbox settings updated. Your previous config.cfg was backed up.")}>
                    Apply large-library settings
                  </Button>
                </Stack>
              )}
              {selected && isRockbox(d) && (
                <Box sx={{ mt: 2 }}>
                  <Stack direction="row" spacing={2} alignItems="center">
                    <Button variant="outlined" startIcon={<FavoriteIcon />} onClick={setUpLike}>Set up the Like button</Button>
                    <Typography variant="body2" color="text.secondary">Adds the song that's playing to your Liked playlist with one button press.</Typography>
                  </Stack>
                  {likeName !== null && (
                    <Alert severity="info" sx={{ mt: 1.5 }}>
                      The Like button is on your iPod. One last step on the iPod itself, done once:
                      <ol style={{ margin: "8px 0 0", paddingLeft: 20 }}>
                        <li>Go to <b>Settings › General Settings › What's Playing Screen › WPS Hotkey</b> and choose <b>Open Plugin</b>.</li>
                        <li>Pick <b>Like.lua</b> from the list.</li>
                        <li>While a song plays, hold <b>Select</b> and press <b>Play/Pause</b> to add it to "{likeName}".</li>
                      </ol>
                      To rate songs, open the context menu on the Now Playing screen and choose <b>Set Rating</b> (2 points per star).
                    </Alert>
                  )}
                </Box>
              )}
            </CardContent>
          </Card>
        );
      })}

      {devices?.some((d) => d.root === settings.device_root && d.model?.sync === "shuffle") && <ShuffleCard notify={notify} />}
      {devices?.some((d) => d.root === settings.device_root && isRockbox(d)) && <FirmwareCard deviceRoot={settings.device_root} notify={notify} />}
    </Stack>
  );
}

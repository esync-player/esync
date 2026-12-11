import { useEffect, useState } from "react";
import { Alert, Box, Button, Card, CardActions, CardContent, CardMedia, Chip, Grid2 as Grid, LinearProgress, Stack, Tooltip, Typography } from "@mui/material";
import FolderZipIcon from "@mui/icons-material/FolderZipOutlined";
import FolderIcon from "@mui/icons-material/FolderOutlined";
import UndoIcon from "@mui/icons-material/Undo";
import PaletteIcon from "@mui/icons-material/PaletteOutlined";
import { open } from "@tauri-apps/plugin-dialog";
import { api, Settings, ThemeView } from "../api";
import type { Notify } from "../App";

export default function ThemesPage({ settings, notify }: { settings: Settings; notify: Notify }) {
  const [themes, setThemes] = useState<ThemeView[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const refresh = () => api.listThemes().then(setThemes).catch((e) => { notify(String(e), "error"); setThemes([]); });
  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings.device_root]);

  const run = async (key: string, fn: () => Promise<unknown>, ok: string) => {
    setBusy(key);
    try {
      await fn();
      notify(ok, "success");
      await refresh();
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setBusy(null);
    }
  };

  const importFrom = async (directory: boolean) => {
    const picked = await open(directory ? { directory: true } : { filters: [{ name: "Rockbox theme", extensions: ["zip"] }] });
    if (typeof picked !== "string") return;
    run("import", async () => api.importTheme(picked), "Theme imported.");
  };

  return (
    <Stack spacing={3} sx={{ maxWidth: 1100 }}>
      <Stack direction="row" alignItems="center" justifyContent="space-between" flexWrap="wrap" useFlexGap spacing={1}>
        <Typography variant="h4">Themes</Typography>
        <Stack direction="row" spacing={1}>
          <Button variant="outlined" startIcon={<FolderZipIcon />} onClick={() => importFrom(false)} disabled={!!busy}>Import .zip</Button>
          <Button variant="outlined" startIcon={<FolderIcon />} onClick={() => importFrom(true)} disabled={!!busy}>Import folder</Button>
          <Button variant="text" startIcon={<UndoIcon />} disabled={!!busy || !settings.device_root}
            onClick={() => run("revert", api.revertTheme, "Your previous settings are restored. Restart the iPod to see them.")}>Revert theme</Button>
        </Stack>
      </Stack>

      <Alert severity="info">
        Your own themes are built in; hover over a picture to see the theme's menu. Themes are checked against the iPod Classic's 320×240 screen and for missing fonts and images before they're installed.
        After you activate one, eject the iPod and restart it (hold Menu and Select) to load it. You can also pick any installed theme on the iPod under Settings, Theme Settings.
      </Alert>

      {busy && <LinearProgress />}
      {themes?.length === 0 && (
        <Card sx={{ bgcolor: "background.paper" }}>
          <CardContent>
            <Stack direction="row" spacing={2} alignItems="center">
              <PaletteIcon color="primary" sx={{ fontSize: 40 }} />
              <Typography>No themes yet. Import a theme .zip from themes.rockbox.org, or a folder that contains a .rockbox folder.</Typography>
            </Stack>
          </CardContent>
        </Card>
      )}

      <Grid container spacing={2}>
        {themes?.map((t) => {
          const errors = t.issues.filter((i) => i.severity === "error");
          const warnings = t.issues.filter((i) => i.severity === "warning");
          return (
            <Grid key={t.package + t.name} size={{ xs: 12, sm: 6, md: 4 }}>
              <Card sx={{ bgcolor: "background.paper", height: "100%", display: "flex", flexDirection: "column" }}>
                {t.preview ? (
                  <Box sx={{ position: "relative", "&:hover .menu": { opacity: 1 } }}>
                    <CardMedia component="img" image={t.preview} alt={`${t.name} Now Playing screen`} sx={{ aspectRatio: "4 / 3", objectFit: "contain", bgcolor: "#000" }} />
                    {t.preview_menu && (
                      <CardMedia className="menu" component="img" image={t.preview_menu} alt={`${t.name} menu`}
                        sx={{ position: "absolute", inset: 0, aspectRatio: "4 / 3", objectFit: "contain", bgcolor: "#000", opacity: 0, transition: "opacity 150ms" }} />
                    )}
                  </Box>
                ) : (
                  <Box sx={{ aspectRatio: "4 / 3", display: "grid", placeItems: "center", bgcolor: "action.hover" }}>
                    <PaletteIcon sx={{ fontSize: 48, color: "text.secondary" }} />
                  </Box>
                )}
                <CardContent sx={{ flex: 1 }}>
                  <Typography variant="h6" gutterBottom>{t.name}</Typography>
                  <Stack direction="row" spacing={1} flexWrap="wrap" useFlexGap>
                    {t.active && <Chip size="small" color="primary" label="On your iPod" />}
                    {t.builtin && <Chip size="small" variant="outlined" label="Yours" />}
                    {t.valid && warnings.length === 0 && !t.active && <Chip size="small" color="success" label="Ready" />}
                    {errors.length > 0 && <Chip size="small" color="error" label={`${errors.length} problem${errors.length > 1 ? "s" : ""}`} />}
                    {warnings.length > 0 && <Chip size="small" color="warning" label={`${warnings.length} warning${warnings.length > 1 ? "s" : ""}`} />}
                  </Stack>
                  {t.issues.slice(0, 4).map((i) => (
                    <Typography key={i.message} variant="body2" color={i.severity === "error" ? "error" : "text.secondary"} sx={{ mt: 1 }}>{i.message}</Typography>
                  ))}
                  {t.issues.length > 4 && <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>and {t.issues.length - 4} more</Typography>}
                </CardContent>
                <CardActions sx={{ px: 2, pb: 2 }}>
                  <Tooltip title={!settings.device_root ? "Connect your iPod first" : !t.valid ? "Fix the problems listed above first" : ""}>
                    <span>
                      <Button variant="contained" disabled={!!busy || !t.valid || !settings.device_root}
                        onClick={() => run(t.name, () => api.activateTheme(t.package, t.name), `${t.name} is set. Eject the iPod and restart it (hold Menu and Select) to see it. Don't change any iPod settings before restarting, or Rockbox may undo the switch.`)}>{t.active ? "Reinstall" : "Activate"}</Button>
                    </span>
                  </Tooltip>
                  {!t.builtin && (
                    <Button color="inherit" disabled={!!busy} onClick={() => run(t.name, () => api.removeTheme(t.package), `${t.name} removed from your theme library.`)}>Remove</Button>
                  )}
                </CardActions>
              </Card>
            </Grid>
          );
        })}
      </Grid>
    </Stack>
  );
}

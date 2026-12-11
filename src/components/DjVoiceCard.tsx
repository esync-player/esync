// The DJ's voice: one-click setup of the local AI and voice, and the
// choices once they're in place.
import { useEffect, useRef, useState } from "react";
import { Alert, Box, Button, FormControlLabel, LinearProgress, MenuItem, Stack, Switch, TextField, Typography } from "@mui/material";
import RecordVoiceOverIcon from "@mui/icons-material/RecordVoiceOver";
import { api, DjSettings, formatBytes, VoiceSetupEvent, VoiceStatus } from "../api";
import type { Notify } from "../App";
import DjNamesList from "./DjNamesList";

export default function DjVoiceCard({ settings, onSettings, onReady, notify }: {
  settings: DjSettings; onSettings: (s: DjSettings) => void; onReady: (s: VoiceStatus) => void; notify: Notify;
}) {
  const [status, setStatus] = useState<VoiceStatus | null>(null);
  const [progress, setProgress] = useState<VoiceSetupEvent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sampling, setSampling] = useState(false);
  const gettingStudio = useRef(false);

  const refresh = () => api.voiceStatus().then((s) => { setStatus(s); onReady(s); }).catch(() => {});

  useEffect(() => {
    refresh();
    const un = api.onVoiceSetup((e) => {
      setProgress(e);
      if (e.kind === "done") {
        setProgress(null);
        refresh();
        if (gettingStudio.current) {
          // The app switched the DJ to the studio voice: pick that up.
          gettingStudio.current = false;
          api.djSettings().then(onSettings).catch(() => {});
          notify("The studio voice is ready, and the DJ is using it now.", "success");
        } else {
          notify("The DJ's voice is ready.", "success");
        }
      } else if (e.kind === "failed") {
        setProgress(null);
        setError(e.error);
        refresh();
      }
    });
    return () => { un.then((f) => f()); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  if (!status) return null;
  const missing = status.parts.filter((p) => !p.installed);
  const missingBytes = missing.reduce((n, p) => n + p.size, 0);
  const running = status.setup_running || (progress !== null);
  const ready = status.voice_ready && status.words_ready;

  const studioMissing = status.studio_parts.filter((p) => !p.installed).reduce((n, p) => n + p.size, 0);
  const studio = settings.voice === "maya";

  const setup = async (which?: "studio") => {
    setError(null);
    gettingStudio.current = which === "studio";
    try {
      await api.voiceSetup(which);
      setStatus({ ...status, setup_running: true });
    } catch (e) {
      setError(String(e));
    }
  };

  const sample = async () => {
    setSampling(true);
    try {
      await api.voiceSample(settings.voice, settings.voice_depth ?? 0, settings.voice_accent ?? 0);
    } catch (e) {
      notify(String(e), "error");
    }
    setSampling(false);
  };

  return (
    <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: 3 }}>
      <Stack direction="row" spacing={1} alignItems="center">
        <RecordVoiceOverIcon color="primary" />
        <Typography variant="h6" sx={{ fontWeight: 700 }}>DJ voice</Typography>
      </Stack>
      {!ready && (
        <>
          <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>
            A small AI on your PC writes each intro from the songs coming up, and a natural voice reads it before the set. Both are free and
            run offline on your PC, using your graphics card. Setup downloads them once{missingBytes > 0 ? ` (about ${formatBytes(missingBytes)})` : ""}.
          </Typography>
          {running && progress?.kind === "progress" && (
            <Box sx={{ mt: 2 }}>
              <Typography variant="body2">{progress.label}: {formatBytes(progress.done)}{progress.total ? ` of ${formatBytes(progress.total)}` : ""}</Typography>
              <LinearProgress variant={progress.total ? "determinate" : "indeterminate"} value={progress.total ? (progress.done / progress.total) * 100 : undefined} sx={{ mt: 0.5, borderRadius: 1 }} />
            </Box>
          )}
          {running && progress?.kind === "unpacking" && (
            <Box sx={{ mt: 2 }}>
              <Typography variant="body2">Unpacking {progress.label}…</Typography>
              <LinearProgress sx={{ mt: 0.5, borderRadius: 1 }} />
            </Box>
          )}
          {error && <Alert severity="error" sx={{ mt: 2 }}>{error}</Alert>}
          <Stack direction="row" spacing={1} sx={{ mt: 2 }}>
            {!running && <Button variant="contained" onClick={() => setup()}>{missing.length < status.parts.length ? "Finish setup" : "Set up the DJ voice"}</Button>}
            {running && <Button onClick={() => api.voiceCancelSetup()}>Pause</Button>}
          </Stack>
        </>
      )}
      {ready && status.studio_available && !status.studio_ready && (
        <Box sx={{ mt: 1, mb: 1 }}>
          <Typography variant="body2" color="text.secondary">
            The studio voice (Maya1) is a newer, far more natural voice: a deep, husky British late-night DJ who can chuckle. It runs on your
            graphics card, takes a few seconds a line, and is free. It downloads once (about {formatBytes(studioMissing)}).
          </Typography>
          {running && progress?.kind === "progress" && (
            <Box sx={{ mt: 1 }}>
              <Typography variant="body2">{progress.label}: {formatBytes(progress.done)}{progress.total ? ` of ${formatBytes(progress.total)}` : ""}</Typography>
              <LinearProgress variant={progress.total ? "determinate" : "indeterminate"} value={progress.total ? (progress.done / progress.total) * 100 : undefined} sx={{ mt: 0.5, borderRadius: 1 }} />
            </Box>
          )}
          {error && <Alert severity="error" sx={{ mt: 1 }}>{error}</Alert>}
          <Stack direction="row" spacing={1} sx={{ mt: 1 }}>
            {!running && <Button variant="contained" onClick={() => setup("studio")}>Get the studio voice</Button>}
            {running && <Button onClick={() => api.voiceCancelSetup()}>Pause</Button>}
          </Stack>
        </Box>
      )}
      {(status.voice_ready || status.words_ready) && (
        <Stack spacing={1} sx={{ mt: 1 }}>
          <Stack direction="row" spacing={1} alignItems="center" flexWrap="wrap" useFlexGap>
            {status.voice_ready && (
              <>
                <TextField select size="small" label="Voice" value={settings.voice} sx={{ width: 220 }}
                  onChange={(e) => onSettings({ ...settings, voice: e.target.value })}>
                  {status.voices.map(([id, label]) => <MenuItem key={id} value={id}>{label}</MenuItem>)}
                </TextField>
                {!studio && <TextField select size="small" label="Depth" value={settings.voice_depth ?? 0} sx={{ width: 200 }}
                  onChange={(e) => onSettings({ ...settings, voice_depth: Number(e.target.value) })}>
                  <MenuItem value={0}>As recorded</MenuItem>
                  <MenuItem value={1}>A little deeper</MenuItem>
                  <MenuItem value={2}>Deeper and slower</MenuItem>
                </TextField>}
                {/^(a|b)[mf]_/.test(settings.voice) && (
                  <TextField select size="small" label="Accent" value={settings.voice_accent ?? 0} sx={{ width: 170 }}
                    onChange={(e) => onSettings({ ...settings, voice_accent: Number(e.target.value) })}>
                    <MenuItem value={0}>As recorded</MenuItem>
                    <MenuItem value={0.5}>A bit heavier</MenuItem>
                    <MenuItem value={1}>Heavier</MenuItem>
                    <MenuItem value={1.5}>Heaviest</MenuItem>
                  </TextField>
                )}
                <Button disabled={sampling} onClick={sample}>{sampling ? "Warming up…" : "Hear it"}</Button>
              </>
            )}
          </Stack>
          {studio && status.studio_ready && (
            <TextField size="small" label="How the studio voice sounds" multiline value={settings.studio_description ?? ""}
              helperText="Describe the voice in plain words: age, accent, pitch, style. Press Hear it to try a change."
              onChange={(e) => onSettings({ ...settings, studio_description: e.target.value })} />
          )}
          {status.voice_ready && (
            <FormControlLabel control={<Switch checked={settings.voice_enabled} onChange={(e) => onSettings({ ...settings, voice_enabled: e.target.checked })} />}
              label="Speak an intro before each set" />
          )}
          {status.voice_ready && <DjNamesList settings={settings} onSettings={onSettings} notify={notify} />}
          {status.words_ready && (
            <FormControlLabel control={<Switch checked={settings.ai_intros} onChange={(e) => onSettings({ ...settings, ai_intros: e.target.checked })} />}
              label="Let the AI write the intros (otherwise the DJ uses its own lines)" />
          )}
        </Stack>
      )}
    </Box>
  );
}

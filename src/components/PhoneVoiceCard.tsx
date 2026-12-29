// The DJ's voice on a phone: the phone's own, or on Android the classic DJ
// voice from the computer, as a one-time download.
import { useEffect, useState } from "react";
import { Alert, Box, Button, FormControlLabel, LinearProgress, Stack, Switch, Typography } from "@mui/material";
import { api, DjSettings, formatBytes, VoiceSetupEvent, VoiceStatus } from "../api";
import type { Notify } from "../App";

export default function PhoneVoiceCard({ settings, onSettings, notify }: { settings: DjSettings; onSettings: (s: DjSettings) => void; notify: Notify }) {
  const [status, setStatus] = useState<VoiceStatus | null>(null);
  const [progress, setProgress] = useState<VoiceSetupEvent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sampling, setSampling] = useState(false);

  const refresh = () => api.voiceStatus().then(setStatus).catch(() => {});

  useEffect(() => {
    refresh();
    const un = api.onVoiceSetup((e) => {
      setProgress(e.kind === "done" || e.kind === "failed" ? null : e);
      if (e.kind === "done") notify("Fenrir is ready, and he's your DJ now.", "success");
      if (e.kind === "failed") setError(e.error);
      if (e.kind === "done" || e.kind === "failed") refresh();
    });
    return () => { un.then((f) => f()); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const voice = status?.phone;
  const running = progress !== null || !!status?.setup_running;

  const setup = async () => {
    setError(null);
    try {
      await api.voiceSetup();
      if (status) setStatus({ ...status, setup_running: true });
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

  const remove = async () => {
    try {
      await api.voiceRemovePhone();
    } catch (e) {
      notify(String(e), "error");
    }
    refresh();
  };

  return (
    <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: 2 }}>
      <FormControlLabel control={<Switch checked={settings.voice_enabled} onChange={(e) => onSettings({ ...settings, voice_enabled: e.target.checked })} />}
        label="The DJ speaks the intros" />
      {!voice?.installed && (
        <Typography variant="body2" color="text.secondary">
          On the phone the DJ uses the phone's own voice. The first intro takes a few seconds to get ready.
        </Typography>
      )}
      {voice && !voice.installed && voice.cannot && (
        <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>The DJ's British voice can't run here. {voice.cannot}</Typography>
      )}
      {voice && !voice.installed && !voice.cannot && (
        <Box sx={{ mt: 1.5 }}>
          <Typography variant="body2">
            Fenrir, the DJ's deep British voice, can speak here too. It's a one-time download of {formatBytes(voice.size)}, then it's free and works offline. Wi-Fi is best, and keep eSync open until it's done.
          </Typography>
          {running && progress?.kind === "progress" && (
            <Box sx={{ mt: 1.5 }}>
              <Typography variant="body2">{formatBytes(progress.done)} of {formatBytes(progress.total || voice.size)}</Typography>
              <LinearProgress variant="determinate" value={Math.min(100, (progress.done / (progress.total || voice.size)) * 100)} sx={{ mt: 0.5 }} />
            </Box>
          )}
          {running && progress?.kind !== "progress" && (
            <Box sx={{ mt: 1.5 }}>
              <Typography variant="body2">{progress ? "Unpacking. This takes a minute or so…" : "Getting ready…"}</Typography>
              <LinearProgress sx={{ mt: 0.5 }} />
            </Box>
          )}
          {error && <Alert severity="error" sx={{ mt: 1.5 }}>{error}</Alert>}
          <Box sx={{ mt: 1.5 }}>
            {running ? progress?.kind === "progress" && <Button onClick={() => api.voiceCancelSetup()}>Pause</Button>
              : <Button variant="contained" onClick={setup}>Get Fenrir's voice</Button>}
          </Box>
        </Box>
      )}
      {voice?.installed && (
        <>
          {voice.failed && (
            <Alert severity="warning" sx={{ mt: 1 }} action={<Button size="small" color="inherit" onClick={setup}>Try again</Button>}>
              Fenrir's voice made eSync stop on this phone, so the phone's own voice took over.
            </Alert>
          )}
          <FormControlLabel control={<Switch checked={!settings.phone_own_voice} onChange={(e) => onSettings({ ...settings, phone_own_voice: !e.target.checked })} />}
            label="Use Fenrir's voice" />
          <Typography variant="body2" color="text.secondary">
            {settings.phone_own_voice ? "The phone's own voice speaks the intros." : "Your phone gets each intro ready while the music plays."}
          </Typography>
          <Stack direction="row" spacing={1} sx={{ mt: 1 }}>
            <Button disabled={sampling || !settings.voice_enabled} onClick={sample}>{sampling ? "Warming up…" : "Hear it"}</Button>
            <Button color="inherit" onClick={remove}>Remove the download</Button>
          </Stack>
        </>
      )}
    </Box>
  );
}

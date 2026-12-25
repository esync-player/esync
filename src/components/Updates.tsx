// App updates: a banner when a new version is out, and the Settings › About
// section. Only the installed app updates itself; a copy run from the code
// folder is kept current by Update and Run instead.
import { useCallback, useEffect, useState } from "react";
import { Alert, Box, Button, LinearProgress, Stack, Typography } from "@mui/material";
import { api } from "../api";
import { android, isIOS } from "../platform";
import { WhatsNewButton } from "./WhatsNew";

type Found = { version: string; notes: string | null; date: string | null; url?: string };

const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;

function useInstaller() {
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const install = useCallback(async (found?: Found | null) => {
    setError(null);
    // Phone: the browser downloads the new APK; tapping it installs over this one.
    if (found?.url) {
      if (isIOS) {
        setError(`Get eSync ${found.version} for iPhone and iPad (the .ipa file) from the shared eSync folder, and put it on with Sideloadly on your computer.`);
        return;
      }
      if (android) android.openUrl(found.url);
      setError("Your browser is downloading the update. When it finishes, tap it to install.");
      return;
    }
    setProgress(0);
    const off = await api.onUpdateProgress(({ done, total }) => setProgress(total ? Math.round((done / total) * 100) : 0));
    try {
      await api.installUpdate(); // the app closes and reopens on success
    } catch (e) {
      setError(String(e));
      setProgress(null);
    } finally {
      off();
    }
  }, []);
  return { progress, error, install };
}

/** Shown above every page when an update is ready. */
export function UpdateBanner() {
  const [found, setFound] = useState<Found | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const { progress, error, install } = useInstaller();

  useEffect(() => {
    let timer: number | undefined;
    api.appVersion().then((v) => {
      if (!v.installed) return;
      const check = () => api.checkForUpdate().then((u) => u && setFound(u)).catch(() => { /* offline; try later */ });
      check();
      timer = window.setInterval(check, CHECK_EVERY_MS);
    }).catch(() => {});
    return () => window.clearInterval(timer);
  }, []);

  if (!found || dismissed) return null;
  return (
    <Alert severity="info" sx={{ borderRadius: 0 }} onClose={progress === null ? () => setDismissed(true) : undefined}
      action={progress === null && <Button color="inherit" onClick={() => install(found)}>Update now</Button>}>
      {progress === null
        ? <>Version {found.version} of eSync is ready.{found.url ? "" : " Updating takes about a minute, and the app opens again when it's done."}</>
        : <Box sx={{ minWidth: 280 }}>Downloading the update… <LinearProgress variant={progress ? "determinate" : "indeterminate"} value={progress} sx={{ mt: 1 }} /></Box>}
      {error && <Typography variant="body2" sx={{ mt: 1 }}>{error}</Typography>}
    </Alert>
  );
}

/** Settings › About: the version, and a manual check. */
export function AboutSection() {
  const [ver, setVer] = useState<{ version: string; installed: boolean } | null>(null);
  const [state, setState] = useState<"idle" | "checking" | "none" | Found>("idle");
  const [checkError, setCheckError] = useState<string | null>(null);
  const { progress, error, install } = useInstaller();

  useEffect(() => { api.appVersion().then(setVer).catch(() => {}); }, []);

  const check = async () => {
    setState("checking");
    setCheckError(null);
    try {
      const u = await api.checkForUpdate();
      setState(u ?? "none");
    } catch (e) {
      setCheckError(String(e));
      setState("idle");
    }
  };

  if (!ver) return null;
  if (!ver.installed) {
    return <Typography variant="body2" color="text.secondary">{android ? "This is a test build, so it doesn't update itself. Install a released APK to get updates." : "Running from the code folder. Update and Run keeps this copy up to date."}</Typography>;
  }
  return (
    <Stack spacing={1.5}>
      <Typography variant="body2">eSync version {ver.version}. It checks for updates when it starts and every few hours.</Typography>
      {typeof state === "object" ? (
        <Alert severity="info" action={progress === null && <Button color="inherit" onClick={() => install(state)}>Update now</Button>}>
          Version {state.version} is ready.
          {progress !== null && <LinearProgress variant={progress ? "determinate" : "indeterminate"} value={progress} sx={{ mt: 1 }} />}
        </Alert>
      ) : (
        <Stack direction="row" spacing={1}>
          <Button variant="outlined" onClick={check} disabled={state === "checking"}>
            {state === "checking" ? "Checking…" : "Check for updates"}
          </Button>
          <WhatsNewButton />
        </Stack>
      )}
      {state === "none" && <Alert severity="success">You have the newest version.</Alert>}
      {(checkError || error) && <Alert severity="warning">{checkError || error}</Alert>}
    </Stack>
  );
}

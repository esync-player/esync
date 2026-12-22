// First run: where the music is, whether there's an iPod, and what the DJ needs.
import { useEffect, useState } from "react";
import { Button, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, Stack, Switch, Typography } from "@mui/material";
import FolderField from "./FolderField";
import BrandMark, { Wordmark } from "./BrandMark";
import { Settings } from "../api";
import { android, isIOS, isPhone } from "../platform";

export default function WelcomeDialog({ settings, onDone }: { settings: Settings; onDone: (s: Settings, goToDj: boolean) => void }) {
  const [library, setLibrary] = useState(settings.library_root);
  const [ipod, setIpod] = useState(settings.ipod);
  // Phone: whether Android lets eSync read the music folders (checked again on coming back from Settings).
  const [access, setAccess] = useState(() => android?.hasMusicAccess() ?? true);
  useEffect(() => {
    const again = () => setAccess(android?.hasMusicAccess() ?? true);
    document.addEventListener("visibilitychange", again);
    return () => document.removeEventListener("visibilitychange", again);
  }, []);
  const finish = (goToDj: boolean) => onDone({ ...settings, library_root: library, ipod, welcomed: true }, goToDj);
  return (
    <Dialog open maxWidth="sm" fullWidth>
      <DialogTitle sx={{ fontWeight: 700, display: "flex", alignItems: "center", gap: 1.5 }}>
        <BrandMark size={40} />
        <span>Welcome to <Wordmark size={22} /></span>
      </DialogTitle>
      <DialogContent>
        <Stack spacing={2.5} sx={{ mt: 0.5 }}>
          <Typography variant="body2" color="text.secondary">
            {isPhone
              ? "eSync plays the music files on this phone, with your ratings and playlists. Everything stays on your phone."
              : "eSync plays and organizes the music files on your computer, and its DJ builds shows from your own songs. Everything stays on your computer."}
          </Typography>
          {isIOS ? (
            <Typography variant="body2">{"In the Files app: On My iPhone (or iPad) › eSync › Music. Copy your songs there from a computer (Finder, or the Apple Devices app on Windows), or save them there from any app."} Or sign in to Google Drive in Settings to stream your library.</Typography>
          ) : (
            <FolderField label="Where is your music?" value={library} onChange={setLibrary}
              helperText="The folder that holds your songs (subfolders included). You can change it later in Settings." />
          )}
          {/* Same place and size either way, so nothing jumps under a finger. */}
          {isPhone && android && (access
            ? <Button variant="outlined" color="success" disabled sx={{ "&.Mui-disabled": { color: "success.main", borderColor: "success.main" } }}>✓ eSync can see your music</Button>
            : <Button variant="outlined" onClick={() => android?.askMusicAccess()}>Let eSync see the music on this phone</Button>)}
          {!isPhone && <FormControlLabel control={<Switch checked={ipod} onChange={(e) => setIpod(e.target.checked)} />}
            label="I have an iPod running Rockbox to sync" />}
          {!isPhone && <Typography variant="body2" color="text.secondary">
            The DJ talks between sets once its voice is set up: a one-time free download on the DJ page. Star ratings in the Library help it
            learn your favorites.
          </Typography>}
        </Stack>
      </DialogContent>
      <DialogActions sx={{ px: 3, pb: 2 }}>
        <Button onClick={() => finish(false)} disabled={!library.trim()}>Go to my library</Button>
        {!isPhone && <Button variant="contained" onClick={() => finish(true)} disabled={!library.trim()}>Set up the DJ</Button>}
      </DialogActions>
    </Dialog>
  );
}

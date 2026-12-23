import { useEffect, useState } from "react";
import { Alert, Box, Button, Card, CardContent, LinearProgress, MenuItem, Stack, TextField, Typography } from "@mui/material";
import ShuffleIcon from "@mui/icons-material/Shuffle";
import { api, formatBytes, PlaylistInfo, ShufflePreview, Track } from "../api";
import type { Notify } from "../App";

const TOP = "__top";

/** Best-rated first, then the rest at random, so a small shuffle gets the favourites. */
function topRated(tracks: Track[]): string[] {
  const shuffled = tracks.map((t) => ({ t, r: Math.random() }));
  shuffled.sort((a, b) => b.t.rating - a.t.rating || a.r - b.r);
  return shuffled.filter(({ t }) => t.rating === 0 || t.rating > 2).map(({ t }) => t.rel);
}

/** Fill an iPod shuffle with a playlist, or with as many favourites as fit. */
export default function ShuffleCard({ notify }: { notify: Notify }) {
  const [playlists, setPlaylists] = useState<PlaylistInfo[]>([]);
  const [source, setSource] = useState(TOP);
  const [rels, setRels] = useState<string[] | null>(null);
  const [preview, setPreview] = useState<ShufflePreview | null>(null);
  const [filled, setFilled] = useState(false);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<{ done: number; total: number; song: string } | null>(null);

  useEffect(() => {
    api.playlistsList().then(setPlaylists).catch(() => setPlaylists([]));
    const un = api.onShuffleProgress(setProgress);
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    let live = true;
    setPreview(null);
    setFilled(false);
    setRels(null);
    (async () => {
      try {
        const list =
          source === TOP
            ? topRated(await api.libraryLoad())
            : (await api.playlistItems(source)).map((i) => i.rel).filter((r): r is string => !!r);
        if (!live) return;
        setRels(list);
        const p = await api.shufflePreview(list);
        if (live) setPreview(p);
      } catch (e) {
        if (live) notify(String(e), "error");
      }
    })();
    return () => {
      live = false;
    };
  }, [source, notify]);

  const fill = async () => {
    if (!rels) return;
    setBusy(true);
    setProgress(null);
    try {
      const p = await api.shuffleFill(rels);
      setPreview(p);
      setFilled(true);
      notify(`Your shuffle has ${p.songs} songs. Eject it before you unplug it.`, "success");
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setBusy(false);
      setProgress(null);
    }
  };

  return (
    <Card sx={{ bgcolor: "background.paper" }}>
      <CardContent>
        <Stack direction="row" spacing={1} alignItems="center" sx={{ mb: 1.5 }}>
          <ShuffleIcon color="primary" />
          <Typography variant="h6">Fill your shuffle</Typography>
        </Stack>
        <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
          eSync copies as many songs as fit, in the order of the list, and converts FLAC and other formats the shuffle can't play to MP3.
          Songs put on by iTunes or another program are left alone.
        </Typography>
        <TextField select size="small" label="Songs" value={source} onChange={(e) => setSource(e.target.value)} sx={{ minWidth: 320 }} disabled={busy}>
          <MenuItem value={TOP}>My best-rated songs (as many as fit)</MenuItem>
          {playlists.map((p) => (
            <MenuItem key={p.id} value={p.id}>
              {p.name} ({p.songs} songs)
            </MenuItem>
          ))}
        </TextField>

        {!preview && !busy && <LinearProgress sx={{ mt: 2 }} />}
        {preview && !busy && (
          <Alert severity={preview.left_out > 0 ? "info" : "success"} sx={{ mt: 2 }}>
            {preview.songs} songs {filled ? "are" : "will be"} on the shuffle ({formatBytes(preview.bytes)} of {formatBytes(preview.capacity)}).{" "}
            {!filled && preview.kept > 0 && `${preview.kept} are already there. `}
            {!filled && preview.copy > 0 && `${preview.copy} to copy${preview.convert > 0 ? `, ${preview.convert} of them converted to MP3` : ""}. `}
            {!filled && preview.remove > 0 && `${preview.remove} songs eSync put on before come off. `}
            {preview.left_out > 0 && `${preview.left_out} don't fit and are left out. `}
            {preview.others > 0 && `${preview.others} songs from other programs stay.`}
          </Alert>
        )}
        {busy && (
          <Box sx={{ mt: 2 }}>
            <LinearProgress variant={progress ? "determinate" : "indeterminate"} value={progress && progress.total ? (progress.done / progress.total) * 100 : 0} />
            <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
              {progress ? `${Math.min(progress.done + 1, progress.total)} of ${progress.total}: ${progress.song}` : "Getting ready…"}
            </Typography>
          </Box>
        )}
        <Stack direction="row" spacing={1} sx={{ mt: 2 }}>
          <Button variant="contained" onClick={fill} disabled={busy || !preview || preview.songs === 0}>
            Fill the shuffle
          </Button>
          {busy && (
            <Button variant="outlined" onClick={() => api.cancelSync()}>
              Stop
            </Button>
          )}
        </Stack>
      </CardContent>
    </Card>
  );
}

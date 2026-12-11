import { useEffect, useMemo, useState } from "react";
import {
  Alert, Box, Button, Checkbox, Chip, Dialog, DialogActions, DialogContent, DialogTitle, LinearProgress, Stack, Typography,
} from "@mui/material";
import ArrowForwardIcon from "@mui/icons-material/ArrowForward";
import { api, DupeGroup, FileMove, formatQuality, formatTime, MoveResult, Track } from "../api";

/** Preview, then rename songs' files and folders from their tags. */
export function TidyDialog({ rels, onClose, onDone }: { rels: string[]; onClose: () => void; onDone: (r: MoveResult) => void }) {
  const [moves, setMoves] = useState<FileMove[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.tidyPreview(rels).then(setMoves).catch((e) => setError(String(e)));
  }, [rels]);
  const go = async () => {
    setBusy(true);
    try {
      onDone(await api.tidyApply(rels));
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  return (
    <Dialog open onClose={busy ? undefined : onClose} maxWidth="md" fullWidth>
      <DialogTitle>Tidy file names</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column" }}>
        {!moves && !error && <LinearProgress />}
        {moves && moves.length === 0 && <Alert severity="success">These songs are already filed by their tags. Nothing to change.</Alert>}
        {moves && moves.length > 0 && (
          <>
            <Typography sx={{ mb: 1.5 }}>
              {moves.length.toLocaleString()} {moves.length === 1 ? "file" : "files"} will be renamed to <b>Album artist / Album / 01 Title</b>.
              Covers and other files move with their album, playlists are updated, and the iPod copies are renamed on the next sync instead of copied again.
              Nothing is deleted, and you can undo this from Edits.
            </Typography>
            <Box sx={{ flex: "1 1 auto", minHeight: 120, overflow: "auto", bgcolor: "action.hover", borderRadius: 2, p: 1.5 }}>
              {moves.slice(0, 500).map((m) => (
                <Box key={m.from} sx={{ mb: 1 }}>
                  <Typography variant="caption" color="text.secondary" component="div" noWrap title={m.from}>{m.from}</Typography>
                  <Stack direction="row" spacing={0.5} alignItems="center">
                    <ArrowForwardIcon sx={{ fontSize: 14, color: "primary.main" }} />
                    <Typography variant="body2" noWrap title={m.to}>{m.to}</Typography>
                  </Stack>
                </Box>
              ))}
              {moves.length > 500 && <Typography variant="body2" color="text.secondary">…and {(moves.length - 500).toLocaleString()} more</Typography>}
            </Box>
          </>
        )}
        {error && <Alert severity="error" sx={{ mt: 1 }}>{error}</Alert>}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={busy}>Cancel</Button>
        <Button variant="contained" onClick={go} disabled={busy || !moves?.length}>
          {busy ? "Renaming…" : `Rename ${moves?.length ?? ""} files`}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

/** Find songs that are in the library more than once; set extras aside. */
export function DupesDialog({ byRel, onClose, onDone }: { byRel: Map<string, Track>; onClose: () => void; onDone: (r: MoveResult) => void }) {
  const [groups, setGroups] = useState<DupeGroup[] | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.dupesFind().then((g) => {
      setGroups(g);
      // Pre-tick only the clear cases: extra copies on the same album.
      setChosen(new Set(g.filter((x) => x.same_album).flatMap((x) => x.songs.slice(1))));
    }).catch((e) => setError(String(e)));
  }, []);
  const keepOf = useMemo(() => {
    const m = new Map<string, string>();
    for (const g of groups ?? []) {
      const keep = g.songs.find((s) => !chosen.has(s));
      if (keep) for (const s of g.songs) if (chosen.has(s)) m.set(s, keep);
    }
    return m;
  }, [groups, chosen]);
  // Never set aside every copy of a song.
  const allGone = (groups ?? []).some((g) => g.songs.every((s) => chosen.has(s)));
  const toggle = (rel: string) => {
    const s = new Set(chosen);
    if (s.has(rel)) s.delete(rel);
    else s.add(rel);
    setChosen(s);
  };
  const go = async () => {
    setBusy(true);
    try {
      onDone(await api.dupesSetAside([...keepOf.entries()]));
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  return (
    <Dialog open onClose={busy ? undefined : onClose} maxWidth="md" fullWidth>
      <DialogTitle>Duplicates</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column" }}>
        {!groups && !error && <LinearProgress />}
        {groups && groups.length === 0 && <Alert severity="success">No duplicates found.</Alert>}
        {groups && groups.length > 0 && (
          <>
            <Typography sx={{ mb: 1.5 }}>
              {groups.length.toLocaleString()} songs are in your library more than once (same artist and title, about the same length).
              Ticked copies are set aside: moved into a hidden "removed" folder inside your music folder, not deleted.
              Playlists switch to the copy you keep, and you can undo this from Edits.
              Copies on different albums (like a compilation) aren't ticked for you.
            </Typography>
            <Box sx={{ flex: "1 1 auto", minHeight: 120, overflow: "auto" }}>
              {groups.map((g) => (
                <Box key={g.songs[0]} sx={{ mb: 1.5, p: 1.5, borderRadius: 2, bgcolor: "action.hover" }}>
                  <Stack direction="row" spacing={1} alignItems="center" sx={{ mb: 0.5 }}>
                    <Typography sx={{ fontWeight: 600 }} noWrap>{byRel.get(g.songs[0])?.artist} – {byRel.get(g.songs[0])?.title}</Typography>
                    {g.identical && <Chip size="small" label="Identical copies" />}
                    {!g.same_album && <Chip size="small" variant="outlined" label="Different albums" />}
                  </Stack>
                  {g.songs.map((rel, i) => {
                    const t = byRel.get(rel);
                    return (
                      <Stack key={rel} direction="row" alignItems="center" spacing={1}>
                        <Checkbox size="small" checked={chosen.has(rel)} onChange={() => toggle(rel)} />
                        <Box sx={{ minWidth: 0, flex: 1 }}>
                          <Typography variant="body2" noWrap title={rel}>{rel}</Typography>
                          <Typography variant="caption" color="text.secondary">
                            {t?.album} · {t ? formatQuality(t.codec, t.bits, t.sample_rate) : ""} · {t?.duration_ms ? formatTime(t.duration_ms) : ""}
                            {i === 0 ? " · best quality" : ""}
                          </Typography>
                        </Box>
                        <Typography variant="caption" color={chosen.has(rel) ? "warning.main" : "success.main"} sx={{ width: 70, textAlign: "right" }}>
                          {chosen.has(rel) ? "Set aside" : "Keep"}
                        </Typography>
                      </Stack>
                    );
                  })}
                </Box>
              ))}
            </Box>
          </>
        )}
        {allGone && <Alert severity="warning" sx={{ mt: 1 }}>Keep at least one copy of each song.</Alert>}
        {error && <Alert severity="error" sx={{ mt: 1 }}>{error}</Alert>}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={busy}>Cancel</Button>
        <Button variant="contained" color="warning" onClick={go} disabled={busy || allGone || keepOf.size === 0}>
          {busy ? "Moving…" : `Set aside ${keepOf.size} ${keepOf.size === 1 ? "copy" : "copies"}`}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

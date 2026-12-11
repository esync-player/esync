import { useEffect, useMemo, useState } from "react";
import {
  Alert, Box, Button, Checkbox, Chip, Collapse, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, IconButton,
  LinearProgress, Stack, Switch, TextField, Typography,
} from "@mui/material";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import ExpandLessIcon from "@mui/icons-material/ExpandLess";
import { AlbumFix, api, OrderSource, StandardResult } from "../api";

const SOURCE: Record<OrderSource, string> = {
  tags: "",
  playlist: "Order from the rip's playlist",
  device: "Order from the iPod's older copies",
  file_names: "Order from the file names",
  manual: "Your numbers",
  unknown: "Needs numbering by hand",
};

const fileName = (rel: string) => rel.split("/").pop() ?? rel;

/**
 * Check album folders against the library standard:
 * every song numbered once, files named "01 - Title". Shows each album's fix
 * before anything changes; the fix is undoable from Edits.
 */
export function StandardDialog({ rels, onClose, onDone }: { rels: string[]; onClose: () => void; onDone: (r: StandardResult) => void }) {
  const [albums, setAlbums] = useState<AlbumFix[] | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [namesOnly, setNamesOnly] = useState(false);
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [overrides, setOverrides] = useState<Record<string, number>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.standardCheck(rels).then((a) => {
      setAlbums(a);
      // Pre-tick only the albums with numbering problems that can be fixed.
      setChosen(new Set(a.filter((x) => x.numbering && x.fixable).map((x) => x.folder)));
    }).catch((e) => setError(String(e)));
  }, [rels]);

  const numbering = useMemo(() => (albums ?? []).filter((a) => a.numbering || a.source === "manual" || !a.fixable), [albums]);
  const namesOnlyAlbums = useMemo(() => (albums ?? []).filter((a) => !numbering.includes(a)), [albums, numbering]);
  const shown = namesOnly ? [...numbering, ...namesOnlyAlbums] : numbering;
  const chosenAlbums = (albums ?? []).filter((a) => chosen.has(a.folder) && a.fixable);
  const songsChanged = chosenAlbums.reduce((n, a) => n + a.songs.filter((s) => s.to || s.new_track !== s.old_track).length, 0);

  const toggle = (set: Set<string>, key: string, apply: (s: Set<string>) => void) => {
    const s = new Set(set);
    if (s.has(key)) s.delete(key);
    else s.add(key);
    apply(s);
  };

  /** Re-check one album with the numbers typed in for it. */
  const applyNumbers = async (a: AlbumFix) => {
    const mine: Record<string, number> = {};
    for (const s of a.songs) {
      const v = parseInt(typed[s.rel] ?? "", 10);
      if (v > 0) mine[s.rel] = v;
    }
    const all = { ...overrides, ...mine };
    setOverrides(all);
    try {
      const [fixed] = await api.standardCheck([a.songs[0].rel], all);
      if (fixed) {
        setAlbums((list) => (list ?? []).map((x) => (x.folder === a.folder ? fixed : x)));
        if (fixed.fixable) setChosen((c) => new Set(c).add(a.folder));
      }
    } catch (e) {
      setError(String(e));
    }
  };

  const go = async () => {
    setBusy(true);
    setError(null);
    try {
      const folders = chosenAlbums.map((a) => a.folder);
      const mine = Object.fromEntries(Object.entries(overrides).filter(([rel]) => folders.some((f) => rel.startsWith(`${f}/`))));
      onDone(await api.standardApply(folders, mine));
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <Dialog open onClose={busy ? undefined : onClose} maxWidth="md" fullWidth>
      <DialogTitle>Fix to library standard</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column" }}>
        {!albums && !error && (
          <>
            <Typography color="text.secondary" sx={{ mb: 1 }}>Checking albums…</Typography>
            <LinearProgress />
          </>
        )}
        {albums && albums.length === 0 && <Alert severity="success">Every album meets the library standard. Nothing to change.</Alert>}
        {albums && albums.length > 0 && (
          <>
            <Typography sx={{ mb: 1 }}>
              {numbering.length.toLocaleString()} {numbering.length === 1 ? "album has" : "albums have"} missing or repeated track numbers
              {namesOnlyAlbums.length > 0 && <>, and {namesOnlyAlbums.length.toLocaleString()} more only need their files renamed to <b>01 - Title</b></>}.
            </Typography>
            <Typography variant="body2" color="text.secondary" sx={{ mb: 1.5 }}>
              Ticked albums get their track numbers written into the songs, then their files renamed to <b>01 - Title</b>.
              Rip logs and covers aren't touched, and the album's own playlist file is updated to the new names.
              The iPod copies are renamed on the next sync. You can undo all of it from Edits.
            </Typography>
            {namesOnlyAlbums.length > 0 && (
              <FormControlLabel sx={{ mb: 1 }} control={<Switch checked={namesOnly} onChange={(e) => setNamesOnly(e.target.checked)} />}
                label={`Also show the ${namesOnlyAlbums.length.toLocaleString()} albums that only need new file names`} />
            )}
            <Box sx={{ flex: "1 1 auto", minHeight: 120, overflow: "auto" }}>
              {shown.slice(0, 400).map((a) => {
                const isOpen = open.has(a.folder) || (!a.fixable && a.source === "unknown");
                return (
                  <Box key={a.folder} sx={{ mb: 1, p: 1.25, borderRadius: 2, bgcolor: "action.hover" }}>
                    <Stack direction="row" spacing={1} alignItems="center">
                      <Checkbox size="small" checked={chosen.has(a.folder) && a.fixable} disabled={!a.fixable}
                        onChange={() => toggle(chosen, a.folder, setChosen)} />
                      <Box sx={{ minWidth: 0, flex: 1 }}>
                        <Typography sx={{ fontWeight: 600 }} noWrap title={a.folder}>{a.artist || "Unknown"} – {a.album || fileName(a.folder)}</Typography>
                        <Typography variant="caption" color="text.secondary" component="div" noWrap>{a.problems.join(" · ")}</Typography>
                      </Box>
                      {a.source !== "tags" && (
                        <Chip size="small" color={a.fixable ? "default" : "warning"} variant={a.fixable ? "outlined" : "filled"}
                          label={SOURCE[a.source]} title={a.source_detail} />
                      )}
                      <IconButton size="small" onClick={() => toggle(open, a.folder, setOpen)}>
                        {isOpen ? <ExpandLessIcon fontSize="small" /> : <ExpandMoreIcon fontSize="small" />}
                      </IconButton>
                    </Stack>
                    <Collapse in={isOpen} unmountOnExit>
                      <Box sx={{ pl: 5, pt: 1 }}>
                        {!a.fixable && a.source === "unknown" && (
                          <Typography variant="body2" color="text.secondary" sx={{ mb: 1 }}>
                            No saved order was found for this album. Type the track numbers (from the back cover or the store page), then choose Use these numbers.
                          </Typography>
                        )}
                        {a.songs.map((s) => (
                          <Stack key={s.rel} direction="row" spacing={1} alignItems="center" sx={{ mb: 0.5 }}>
                            {!a.fixable && a.source === "unknown" ? (
                              <TextField size="small" value={typed[s.rel] ?? ""} placeholder="#" sx={{ width: 64 }}
                                inputProps={{ inputMode: "numeric", style: { padding: "4px 8px" } }}
                                onChange={(e) => setTyped({ ...typed, [s.rel]: e.target.value.replace(/\D/g, "") })} />
                            ) : (
                              <Typography variant="body2" sx={{ width: 64, color: s.new_track !== s.old_track ? "primary.main" : "text.secondary" }}>
                                {s.new_track !== s.old_track ? `${s.old_track ?? "–"} → ${s.new_track ?? "–"}` : `${s.new_track ?? "–"}`}
                              </Typography>
                            )}
                            <Box sx={{ minWidth: 0, flex: 1 }}>
                              <Typography variant="body2" noWrap title={s.rel}>{fileName(s.rel)}</Typography>
                              {s.to && <Typography variant="caption" color="primary.main" component="div" noWrap title={s.to}>→ {fileName(s.to)}</Typography>}
                            </Box>
                          </Stack>
                        ))}
                        {!a.fixable && a.source === "unknown" && (
                          <Button size="small" sx={{ mt: 0.5 }} onClick={() => applyNumbers(a)}
                            disabled={!a.songs.every((s) => parseInt(typed[s.rel] ?? "", 10) > 0)}>Use these numbers</Button>
                        )}
                        {a.playlists.length > 0 && a.fixable && (
                          <Typography variant="caption" color="text.secondary" component="div" sx={{ mt: 0.5 }}>
                            Updated to the new names: {a.playlists.join(", ")}
                          </Typography>
                        )}
                      </Box>
                    </Collapse>
                  </Box>
                );
              })}
              {shown.length > 400 && <Typography variant="body2" color="text.secondary">…and {(shown.length - 400).toLocaleString()} more. Fix these first, then check again.</Typography>}
            </Box>
          </>
        )}
        {error && <Alert severity="error" sx={{ mt: 1 }}>{error}</Alert>}
      </DialogContent>
      <DialogActions>
        {albums && albums.length > 0 && (
          <Button sx={{ mr: "auto" }} disabled={busy} onClick={() => setChosen(new Set(shown.filter((a) => a.fixable).map((a) => a.folder)))}>Tick all shown</Button>
        )}
        <Button onClick={onClose} disabled={busy}>Cancel</Button>
        <Button variant="contained" onClick={go} disabled={busy || chosenAlbums.length === 0}>
          {busy ? "Fixing…" : `Fix ${chosenAlbums.length} ${chosenAlbums.length === 1 ? "album" : "albums"} (${songsChanged} songs)`}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

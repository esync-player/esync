import { useEffect, useMemo, useState } from "react";
import {
  Alert, Autocomplete, Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, Stack, TextField, Typography,
} from "@mui/material";
import { api, EditResult, TagChange, TagEdit, TagField, Track } from "../api";

const FIELDS: { key: TagField; label: string; single?: boolean; number?: boolean; width?: number }[] = [
  { key: "title", label: "Title", single: true },
  { key: "artist", label: "Artist" },
  { key: "album", label: "Album" },
  { key: "album_artist", label: "Album artist" },
  { key: "genre", label: "Genre" },
  { key: "year", label: "Year", number: true, width: 110 },
  { key: "track", label: "Track", number: true, single: true, width: 110 },
  { key: "disc", label: "Disc", number: true, width: 110 },
];

function valueOf(t: Track, f: TagField): string {
  const v = t[f];
  return v === null || v === undefined ? "" : String(v);
}

/**
 * Edit song info for one or many songs. Only fields you touch are saved;
 * fields where the songs differ show "Mixed" until you type a value.
 */
export default function TagEditor({ tracks, suggestions, onClose, onSaved }: {
  tracks: Track[];
  suggestions: { artists: string[]; genres: string[] };
  onClose: () => void;
  onSaved: (r: EditResult) => void;
}) {
  const many = tracks.length > 1;
  const common = useMemo(() => {
    const out: Partial<Record<TagField, string | null>> = {};
    for (const f of FIELDS) {
      const vals = new Set(tracks.map((t) => valueOf(t, f.key)));
      out[f.key] = vals.size === 1 ? [...vals][0] : null;
    }
    return out;
  }, [tracks]);
  const [edit, setEdit] = useState<TagEdit>({});
  const [changes, setChanges] = useState<TagChange[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const rels = useMemo(() => tracks.map((t) => t.rel), [tracks]);

  // Preview what Save would do, as you type.
  useEffect(() => {
    if (!Object.keys(edit).length) {
      setChanges([]);
      setError(null);
      return;
    }
    const id = setTimeout(() => {
      api.tagsPreview(rels, edit).then((c) => { setChanges(c); setError(null); }).catch((e) => { setChanges(null); setError(String(e)); });
    }, 200);
    return () => clearTimeout(id);
  }, [edit, rels]);

  const set = (f: TagField, v: string) => {
    const next = { ...edit };
    // Back to the original value, or emptied while songs differ: leave as is.
    if ((common[f] !== null && v === common[f]) || (common[f] === null && v === "")) delete next[f];
    else next[f] = v;
    setEdit(next);
  };

  const files = new Set((changes ?? []).map((c) => c.rel)).size;

  const save = async () => {
    setSaving(true);
    try {
      onSaved(await api.tagsApply(rels, edit));
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  };

  return (
    <Dialog open onClose={saving ? undefined : onClose} maxWidth="sm" fullWidth>
      <DialogTitle>
        {many ? `Edit ${tracks.length.toLocaleString()} songs` : "Edit song info"}
        {!many && <Typography variant="body2" color="text.secondary" noWrap title={tracks[0]?.rel}>{tracks[0]?.rel}</Typography>}
      </DialogTitle>
      <DialogContent>
        <Stack direction="row" flexWrap="wrap" useFlexGap spacing={2} sx={{ pt: 1 }}>
          {FIELDS.filter((f) => !(many && f.single)).map((f) => {
            const mixed = common[f.key] === null && edit[f.key] === undefined;
            const value = edit[f.key] ?? common[f.key] ?? "";
            const options = f.key === "genre" ? suggestions.genres : f.key === "artist" || f.key === "album_artist" ? suggestions.artists : null;
            const common_props = {
              label: f.label,
              placeholder: mixed ? "Mixed" : undefined,
              InputLabelProps: mixed ? { shrink: true } : undefined,
              helperText: edit[f.key] !== undefined ? "Will change" : " ",
            };
            return (
              <Box key={f.key} sx={{ width: f.width ?? "calc(50% - 8px)", flexGrow: f.width ? 0 : 1, minWidth: f.width ?? 220 }}>
                {options ? (
                  <Autocomplete freeSolo options={options} value={value} inputValue={value}
                    onInputChange={(_, v, reason) => { if (reason !== "reset" || v !== value) set(f.key, v); }}
                    renderInput={(p) => <TextField {...p} {...common_props} fullWidth />} />
                ) : (
                  <TextField {...common_props} fullWidth value={value} onChange={(e) => set(f.key, e.target.value)}
                    inputProps={f.number ? { inputMode: "numeric" } : undefined} />
                )}
              </Box>
            );
          })}
        </Stack>
        {error && <Alert severity="error" sx={{ mt: 1 }}>{error}</Alert>}
        {!error && changes && changes.length > 0 && (
          <Alert severity="info" sx={{ mt: 1 }}>
            Saving writes the new info into {files === 1 ? "1 music file" : `${files.toLocaleString()} music files`}.
            Nothing else in the files changes, and you can undo it afterwards. Changed songs are copied to the iPod again on the next sync.
          </Alert>
        )}
        {!error && changes && changes.length === 0 && Object.keys(edit).length > 0 && (
          <Alert severity="success" sx={{ mt: 1 }}>The songs already have this info, so there's nothing to save.</Alert>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>Cancel</Button>
        <Button variant="contained" onClick={save} disabled={saving || !!error || !changes?.length}>
          {saving ? "Saving…" : files > 1 ? `Save ${files.toLocaleString()} songs` : "Save"}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

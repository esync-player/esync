import { useEffect, useMemo, useState } from "react";
import {
  Alert, Box, Button, Card, CardContent, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, IconButton, LinearProgress,
  MenuItem, Stack, Switch, TextField, ToggleButton, ToggleButtonGroup, Typography,
} from "@mui/material";
import ChevronRightIcon from "@mui/icons-material/ChevronRight";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import TuneIcon from "@mui/icons-material/Tune";
import { api, CopyFormat, formatBytes, IpodOptions, Track } from "../api";
import { FORMATS, estimateSize, formatInfo } from "../formats";
import { usePlayer } from "../player/PlayerContext";
import type { Notify } from "../App";

interface Folder {
  path: string;
  name: string;
  songs: number;
  tracks: Track[];
  children: Folder[];
}

/** Artist folders (top level) with their album folders, from the library's songs. */
function buildTree(tracks: Track[]): Folder[] {
  const top = new Map<string, Folder>();
  for (const t of tracks) {
    const parts = t.rel.split("/");
    const first = parts.length > 1 ? parts[0] : t.rel;
    let a = top.get(first);
    if (!a) {
      a = { path: first, name: first, songs: 0, tracks: [], children: [] };
      top.set(first, a);
    }
    a.songs++;
    a.tracks.push(t);
    // Albums, and songs that sit right in the artist's folder.
    if (parts.length > 1) {
      const path = `${parts[0]}/${parts[1]}`;
      let c = a.children.find((x) => x.path === path);
      if (!c) {
        c = { path, name: parts[1], songs: 0, tracks: [], children: [] };
        a.children.push(c);
      }
      c.songs++;
      c.tracks.push(t);
    }
  }
  const byName = (x: Folder, y: Folder) => x.name.localeCompare(y.name, undefined, { sensitivity: "base", numeric: true });
  const list = [...top.values()].sort(byName);
  for (const a of list) a.children.sort(byName);
  return list;
}

/** Whether `rel` is a ticked path or inside a ticked folder (`picked` is lower-case). */
function isPicked(rel: string, picked: Set<string>): boolean {
  const l = rel.toLowerCase();
  let i = l.indexOf("/");
  while (i !== -1) {
    if (picked.has(l.slice(0, i))) return true;
    i = l.indexOf("/", i + 1);
  }
  return picked.has(l);
}

/** This iPod's format, which songs go on it, and whose listening it is. */
export default function IpodCard({ notify, onChanged, disabled }: { notify: Notify; onChanged: () => void; disabled?: boolean }) {
  const { tracks, setTracks } = usePlayer();
  const [opts, setOpts] = useState<IpodOptions | null>(null);
  const [defaultFormat, setDefaultFormat] = useState<CopyFormat>("off");
  const [total, setTotal] = useState(0);
  const [loaded, setLoaded] = useState(tracks.length > 0);
  const [picking, setPicking] = useState(false);

  useEffect(() => {
    api.getIpodOptions().then((v) => {
      setOpts(v.options);
      setDefaultFormat(v.default_format);
      setTotal(v.total_bytes);
    }).catch(() => setOpts(null));
    if (tracks.length === 0) {
      api.libraryLoad().then(setTracks).catch(() => {}).finally(() => setLoaded(true));
    }
  }, [tracks.length, setTracks]);

  const format = opts?.format ?? defaultFormat;
  const folders = opts?.folders ?? null;
  const chosen = useMemo(() => {
    if (!loaded && tracks.length === 0) return null;
    if (!folders) return tracks;
    const picked = new Set(folders.map((f) => f.toLowerCase()));
    return tracks.filter((t) => isPicked(t.rel, picked));
  }, [tracks, loaded, folders]);
  const size = useMemo(() => (chosen ? chosen.reduce((n, t) => n + estimateSize(t, format), 0) : 0), [chosen, format]);

  if (!opts) return null;

  const save = async (next: IpodOptions) => {
    const before = opts;
    setOpts(next);
    try {
      await api.setIpodOptions(next);
      onChanged();
    } catch (e) {
      setOpts(before);
      notify(String(e), "error");
    }
  };

  const over = total > 0 && size > total * 0.97;

  return (
    <Card sx={{ bgcolor: "background.paper", flexShrink: 0 }}>
      <CardContent>
        <Stack spacing={2}>
          <Stack direction="row" spacing={1} alignItems="center">
            <TuneIcon color="primary" />
            <Typography variant="h6" sx={{ flex: 1 }}>This iPod</Typography>
            {total > 0 && <Typography variant="body2" color="text.secondary">{formatBytes(total)} iPod</Typography>}
          </Stack>
          <Stack direction={{ xs: "column", md: "row" }} spacing={2} alignItems={{ md: "flex-start" }}>
            <TextField select size="small" label="Song format" value={opts.format ?? "default"} disabled={disabled} sx={{ minWidth: 280, flex: 1 }}
              onChange={(e) => save({ ...opts, format: e.target.value === "default" ? null : (e.target.value as CopyFormat) })}
              helperText={formatInfo(format).help}>
              <MenuItem value="default">Default from Settings ({formatInfo(defaultFormat).label})</MenuItem>
              {FORMATS.map((f) => <MenuItem key={f.value} value={f.value}>{f.label}</MenuItem>)}
            </TextField>
            <Stack spacing={1} sx={{ flex: 1, minWidth: 0 }}>
              <ToggleButtonGroup size="small" exclusive value={opts.folders ? "some" : "all"} disabled={disabled}
                onChange={(_, v) => {
                  if (v === "all") save({ ...opts, folders: null });
                  else if (v === "some") setPicking(true);
                }}>
                <ToggleButton value="all">Whole library</ToggleButton>
                <ToggleButton value="some">Only what I tick</ToggleButton>
              </ToggleButtonGroup>
              <Typography variant="body2" color={over ? "error" : "text.secondary"}>
                {chosen ? `${chosen.length.toLocaleString()} songs, about ${formatBytes(size)} in this format` : "Counting songs…"}
                {opts.folders && ` · ${opts.folders.length} artist(s) or folder(s) ticked`}
                {over && " · more than fits on this iPod"}
              </Typography>
              {opts.folders && <Box><Button size="small" onClick={() => setPicking(true)} disabled={disabled}>Change what's ticked</Button></Box>}
            </Stack>
          </Stack>
          <FormControlLabel disabled={disabled}
            control={<Switch checked={opts.separate} onChange={(e) => save({ ...opts, separate: e.target.checked })} />}
            label="Someone else's iPod: keep its ratings, play counts and Liked songs on it, out of my library" />
        </Stack>
      </CardContent>
      {picking && (
        <Picker tracks={loaded || tracks.length > 0 ? tracks : null} format={format} capacity={total} initial={opts.folders ?? []}
          onClose={() => setPicking(false)}
          onSave={(folders) => {
            setPicking(false);
            save({ ...opts, folders });
          }} />
      )}
    </Card>
  );
}

function Picker({ tracks, format, capacity, initial, onClose, onSave }: {
  tracks: Track[] | null; format: CopyFormat; capacity: number; initial: string[]; onClose: () => void; onSave: (folders: string[]) => void;
}) {
  const tree = useMemo(() => (tracks ? buildTree(tracks) : []), [tracks]);
  const [sel, setSel] = useState<Set<string>>(() => {
    const byLower = new Map<string, string>();
    for (const a of tree) {
      byLower.set(a.path.toLowerCase(), a.path);
      for (const c of a.children) byLower.set(c.path.toLowerCase(), c.path);
    }
    return new Set(initial.map((p) => byLower.get(p.toLowerCase()) ?? p));
  });
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [filter, setFilter] = useState("");

  const sizeOf = useMemo(() => {
    const m = new Map<string, number>();
    for (const a of tree) {
      m.set(a.path, a.tracks.reduce((n, t) => n + estimateSize(t, format), 0));
      for (const c of a.children) m.set(c.path, c.tracks.reduce((n, t) => n + estimateSize(t, format), 0));
    }
    return m;
  }, [tree, format]);

  const total = useMemo(() => {
    let n = 0;
    for (const a of tree) {
      if (sel.has(a.path)) n += sizeOf.get(a.path) ?? 0;
      else for (const c of a.children) if (sel.has(c.path)) n += sizeOf.get(c.path) ?? 0;
    }
    return n;
  }, [tree, sel, sizeOf]);

  const toggleArtist = (a: Folder) => {
    const next = new Set(sel);
    const on = sel.has(a.path) || a.children.some((c) => sel.has(c.path));
    next.delete(a.path);
    for (const c of a.children) next.delete(c.path);
    if (!on) next.add(a.path);
    setSel(next);
  };
  const toggleAlbum = (a: Folder, c: Folder) => {
    const next = new Set(sel);
    if (next.has(a.path)) {
      // Unticking one album of a ticked artist: tick the others instead.
      next.delete(a.path);
      for (const x of a.children) if (x.path !== c.path) next.add(x.path);
    } else if (next.has(c.path)) {
      next.delete(c.path);
    } else {
      next.add(c.path);
      if (a.children.every((x) => next.has(x.path)) && a.children.reduce((n, x) => n + x.songs, 0) === a.songs) {
        for (const x of a.children) next.delete(x.path);
        next.add(a.path);
      }
    }
    setSel(next);
  };

  const f = filter.trim().toLowerCase();
  const shown = f ? tree.filter((a) => a.name.toLowerCase().includes(f) || a.children.some((c) => c.name.toLowerCase().includes(f))) : tree;
  const over = capacity > 0 && total > capacity * 0.97;

  return (
    <Dialog open fullWidth maxWidth="md" onClose={onClose} PaperProps={{ sx: { height: "85vh" } }}>
      <DialogTitle>
        Tick the artists and folders for this iPod
        <TextField size="small" fullWidth placeholder="Find an artist or album" value={filter} onChange={(e) => setFilter(e.target.value)} sx={{ mt: 1.5 }} />
      </DialogTitle>
      <DialogContent dividers sx={{ p: 0 }}>
        {!tracks && <LinearProgress />}
        {tracks && tracks.length === 0 && <Alert severity="info" sx={{ m: 2 }}>Your library is empty, or hasn't been scanned yet. Open the Library page first.</Alert>}
        {shown.map((a) => {
          const whole = sel.has(a.path);
          const some = !whole && a.children.some((c) => sel.has(c.path));
          const expanded = open.has(a.path) || (!!f && !a.name.toLowerCase().includes(f));
          return (
            <Box key={a.path}>
              <Stack direction="row" alignItems="center" sx={{ px: 1, "&:hover": { bgcolor: "action.hover" } }}>
                <IconButton size="small" sx={{ visibility: a.children.length ? "visible" : "hidden" }}
                  onClick={() => setOpen((o) => { const n = new Set(o); if (n.has(a.path)) n.delete(a.path); else n.add(a.path); return n; })}>
                  {expanded ? <ExpandMoreIcon fontSize="small" /> : <ChevronRightIcon fontSize="small" />}
                </IconButton>
                <Checkbox size="small" checked={whole} indeterminate={some} onChange={() => toggleArtist(a)} />
                <Typography variant="body2" noWrap sx={{ flex: 1, minWidth: 0 }}>{a.name}</Typography>
                <Typography variant="caption" color="text.secondary" sx={{ ml: 1, whiteSpace: "nowrap" }}>{a.songs} songs · {formatBytes(sizeOf.get(a.path) ?? 0)}</Typography>
              </Stack>
              {expanded && a.children.filter((c) => !f || a.name.toLowerCase().includes(f) || c.name.toLowerCase().includes(f)).map((c) => (
                <Stack key={c.path} direction="row" alignItems="center" sx={{ pl: 7, pr: 1, "&:hover": { bgcolor: "action.hover" } }}>
                  <Checkbox size="small" checked={whole || sel.has(c.path)} onChange={() => toggleAlbum(a, c)} />
                  <Typography variant="body2" noWrap sx={{ flex: 1, minWidth: 0 }}>{c.name}</Typography>
                  <Typography variant="caption" color="text.secondary" sx={{ ml: 1, whiteSpace: "nowrap" }}>{c.songs} songs · {formatBytes(sizeOf.get(c.path) ?? 0)}</Typography>
                </Stack>
              ))}
            </Box>
          );
        })}
      </DialogContent>
      <DialogActions sx={{ px: 3 }}>
        <Typography variant="body2" color={over ? "error" : "text.secondary"} sx={{ flex: 1 }}>
          About {formatBytes(total)}{capacity > 0 && ` of ${formatBytes(capacity)}`} in {formatInfo(format).label}{over && ", more than fits"}
        </Typography>
        <Button onClick={() => setSel(new Set())} disabled={sel.size === 0}>Clear</Button>
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="contained" disabled={sel.size === 0} onClick={() => onSave([...sel].sort())}>Use these</Button>
      </DialogActions>
    </Dialog>
  );
}

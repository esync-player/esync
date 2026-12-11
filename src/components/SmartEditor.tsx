import { useEffect, useState } from "react";
import {
  Alert, Box, Button, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, IconButton, MenuItem, Select, Stack,
  TextField, Typography,
} from "@mui/material";
import AddIcon from "@mui/icons-material/Add";
import RemoveIcon from "@mui/icons-material/RemoveCircleOutline";
import { api, LimitBy, SmartDef, SmartField, SmartOp, SmartRule } from "../api";
import Stars from "./Stars";

type Kind = "text" | "number" | "date" | "rating";

const FIELDS: { key: SmartField; label: string; kind: Kind; unit?: string }[] = [
  { key: "rating", label: "Rating", kind: "rating" },
  { key: "plays", label: "Plays", kind: "number" },
  { key: "last_played", label: "Last played", kind: "date" },
  { key: "added", label: "Date added", kind: "date" },
  { key: "artist", label: "Artist", kind: "text" },
  { key: "album_artist", label: "Album artist", kind: "text" },
  { key: "album", label: "Album", kind: "text" },
  { key: "title", label: "Title", kind: "text" },
  { key: "genre", label: "Genre", kind: "text" },
  { key: "year", label: "Year", kind: "number" },
  { key: "duration", label: "Length", kind: "number", unit: "seconds" },
  { key: "format", label: "Format", kind: "text" },
  { key: "sample_rate", label: "Sample rate", kind: "number", unit: "kHz" },
  { key: "bits", label: "Bit depth", kind: "number", unit: "bits" },
  { key: "folder", label: "Folder", kind: "text" },
];

const OPS: Record<Kind, { key: SmartOp; label: string }[]> = {
  text: [
    { key: "contains", label: "contains" },
    { key: "not_contains", label: "doesn't contain" },
    { key: "is", label: "is" },
    { key: "is_not", label: "is not" },
    { key: "starts_with", label: "starts with" },
  ],
  number: [
    { key: "is", label: "is" },
    { key: "is_not", label: "is not" },
    { key: "gt", label: "is more than" },
    { key: "lt", label: "is less than" },
    { key: "between", label: "is between" },
  ],
  rating: [
    { key: "gt", label: "is more than" },
    { key: "lt", label: "is less than" },
    { key: "is", label: "is" },
    { key: "is_not", label: "is not" },
  ],
  date: [
    { key: "in_last", label: "is in the last" },
    { key: "not_in_last", label: "is not in the last" },
    { key: "lt", label: "is before" },
    { key: "gt", label: "is after" },
    { key: "between", label: "is between" },
  ],
};

const LIMIT_BY: { key: LimitBy; label: string }[] = [
  { key: "random", label: "random" },
  { key: "most_played", label: "most played" },
  { key: "least_played", label: "least played" },
  { key: "highest_rated", label: "highest rated" },
  { key: "lowest_rated", label: "lowest rated" },
  { key: "recently_added", label: "most recently added" },
  { key: "least_recently_added", label: "least recently added" },
  { key: "recently_played", label: "most recently played" },
  { key: "least_recently_played", label: "least recently played" },
  { key: "album", label: "album" },
  { key: "artist", label: "artist" },
  { key: "title", label: "title" },
];

const kindOf = (f: SmartField) => FIELDS.find((x) => x.key === f)!.kind;

function defaultRule(field: SmartField = "rating"): SmartRule {
  const kind = kindOf(field);
  return { field, op: OPS[kind][0].key, value: kind === "rating" ? "3" : kind === "date" ? "30" : "", value2: "" };
}

/** Ready-made starting points, like iTunes' defaults. */
export const TEMPLATES: { label: string; def: Omit<SmartDef, "id"> }[] = [
  { label: "Top rated", def: { name: "Top rated", match_all: true, rules: [{ field: "rating", op: "gt", value: "3", value2: "" }], limit: null, sync: true } },
  { label: "Most played", def: { name: "Top 100 most played", match_all: true, rules: [{ field: "plays", op: "gt", value: "0", value2: "" }], limit: { count: 100, unit: "songs", by: "most_played" }, sync: true } },
  { label: "Recently added", def: { name: "Recently added", match_all: true, rules: [{ field: "added", op: "in_last", value: "30", value2: "" }], limit: null, sync: true } },
  { label: "Forgotten favorites", def: { name: "Forgotten favorites", match_all: true, rules: [{ field: "rating", op: "gt", value: "3", value2: "" }, { field: "last_played", op: "not_in_last", value: "90", value2: "" }], limit: { count: 50, unit: "songs", by: "random" }, sync: true } },
  { label: "Hi-res", def: { name: "Hi-res", match_all: true, rules: [{ field: "bits", op: "gt", value: "16", value2: "" }], limit: null, sync: true } },
];

function RuleRow({ rule, onChange, onRemove }: { rule: SmartRule; onChange: (r: SmartRule) => void; onRemove?: () => void }) {
  const kind = kindOf(rule.field);
  const unit = FIELDS.find((f) => f.key === rule.field)?.unit;
  const dateText = kind === "date" && !["in_last", "not_in_last"].includes(rule.op);
  const valueInput = (v: string, set: (v: string) => void, label?: string) =>
    kind === "rating" ? (
      <Box sx={{ px: 1 }}><Stars value={+v || 0} size={22} onChange={(n) => set(String(n))} /></Box>
    ) : (
      <TextField size="small" value={v} onChange={(e) => set(e.target.value)} placeholder={dateText ? "YYYY-MM-DD" : label}
        sx={{ width: kind === "text" ? 220 : dateText ? 140 : 100 }} inputProps={kind !== "text" && !dateText ? { inputMode: "numeric" } : undefined} />
    );
  return (
    <Stack direction="row" spacing={1} alignItems="center" flexWrap="wrap" useFlexGap>
      <Select size="small" value={rule.field} onChange={(e) => {
        const f = e.target.value as SmartField;
        onChange(kindOf(f) === kind ? { ...rule, field: f } : defaultRule(f));
      }} sx={{ minWidth: 150 }}>
        {FIELDS.map((f) => <MenuItem key={f.key} value={f.key}>{f.label}</MenuItem>)}
      </Select>
      <Select size="small" value={rule.op} onChange={(e) => onChange({ ...rule, op: e.target.value as SmartOp })} sx={{ minWidth: 160 }}>
        {OPS[kind].map((o) => <MenuItem key={o.key} value={o.key}>{o.label}</MenuItem>)}
      </Select>
      {valueInput(rule.value, (v) => onChange({ ...rule, value: v }))}
      {rule.op === "between" && (
        <>
          <Typography variant="body2">and</Typography>
          {valueInput(rule.value2, (v) => onChange({ ...rule, value2: v }))}
        </>
      )}
      {kind === "date" && !dateText && <Typography variant="body2">days</Typography>}
      {unit && <Typography variant="body2" color="text.secondary">{unit}</Typography>}
      <Box sx={{ flex: 1 }} />
      {onRemove && <IconButton size="small" aria-label="Remove rule" onClick={onRemove}><RemoveIcon fontSize="small" /></IconButton>}
    </Stack>
  );
}

export default function SmartEditor({ initial, onClose, onSaved }: { initial: SmartDef; onClose: () => void; onSaved: (d: SmartDef) => void }) {
  const [def, setDef] = useState<SmartDef>(initial);
  const [count, setCount] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const id = setTimeout(() => {
      api.smartSongs(def).then((r) => setCount(r.length)).catch(() => setCount(null));
    }, 250);
    return () => clearTimeout(id);
  }, [def]);

  const setRule = (i: number, r: SmartRule) => setDef({ ...def, rules: def.rules.map((x, k) => (k === i ? r : x)) });

  const save = async () => {
    setSaving(true);
    try {
      onSaved(await api.smartSave(def));
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  };

  return (
    <Dialog open onClose={saving ? undefined : onClose} maxWidth="md" fullWidth>
      <DialogTitle>{initial.id ? "Edit smart playlist" : "New smart playlist"}</DialogTitle>
      <DialogContent>
        <Stack spacing={2} sx={{ pt: 1 }}>
          <TextField label="Name" value={def.name} onChange={(e) => { setDef({ ...def, name: e.target.value }); setError(null); }} sx={{ maxWidth: 420 }} autoFocus={!initial.id} />
          <Stack direction="row" alignItems="center" spacing={1}>
            <Typography>Match</Typography>
            <Select size="small" value={def.match_all ? "all" : "any"} onChange={(e) => setDef({ ...def, match_all: e.target.value === "all" })}>
              <MenuItem value="all">all</MenuItem>
              <MenuItem value="any">any</MenuItem>
            </Select>
            <Typography>of these rules:</Typography>
          </Stack>
          <Stack spacing={1.5} sx={{ pl: 1 }}>
            {def.rules.map((r, i) => (
              <RuleRow key={i} rule={r} onChange={(nr) => setRule(i, nr)} onRemove={() => setDef({ ...def, rules: def.rules.filter((_, k) => k !== i) })} />
            ))}
            <Box><Button startIcon={<AddIcon />} onClick={() => setDef({ ...def, rules: [...def.rules, defaultRule()] })}>Add rule</Button></Box>
          </Stack>
          <Stack direction="row" alignItems="center" spacing={1} flexWrap="wrap" useFlexGap>
            <FormControlLabel sx={{ mr: 0 }} label="Limit to" control={
              <Checkbox checked={!!def.limit} onChange={(e) => setDef({ ...def, limit: e.target.checked ? { count: 50, unit: "songs", by: "random" } : null })} />
            } />
            {def.limit && (
              <>
                <TextField size="small" value={def.limit.count || ""} sx={{ width: 90 }} inputProps={{ inputMode: "numeric" }}
                  onChange={(e) => setDef({ ...def, limit: { ...def.limit!, count: Math.max(0, parseInt(e.target.value) || 0) } })} />
                <Select size="small" value={def.limit.unit} onChange={(e) => setDef({ ...def, limit: { ...def.limit!, unit: e.target.value as "songs" } })}>
                  <MenuItem value="songs">songs</MenuItem>
                  <MenuItem value="minutes">minutes</MenuItem>
                  <MenuItem value="hours">hours</MenuItem>
                  <MenuItem value="gb">GB</MenuItem>
                </Select>
                <Typography>picked by</Typography>
                <Select size="small" value={def.limit.by} onChange={(e) => setDef({ ...def, limit: { ...def.limit!, by: e.target.value as LimitBy } })}>
                  {LIMIT_BY.map((b) => <MenuItem key={b.key} value={b.key}>{b.label}</MenuItem>)}
                </Select>
              </>
            )}
          </Stack>
          <FormControlLabel label="Put it on the iPod at each sync" control={<Checkbox checked={def.sync} onChange={(e) => setDef({ ...def, sync: e.target.checked })} />} />
          <Typography variant="body2" color="text.secondary">
            {count === null ? " " : `Right now this matches ${count.toLocaleString()} ${count === 1 ? "song" : "songs"}. It updates by itself as your library, ratings and plays change.`}
          </Typography>
          {error && <Alert severity="error">{error}</Alert>}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>Cancel</Button>
        <Button variant="contained" onClick={save} disabled={saving || !def.name.trim()}>Save</Button>
      </DialogActions>
    </Dialog>
  );
}

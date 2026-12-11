// How the DJ says names: the built-in list plus the listener's own entries, each
// with a "sounds like" he can try out loud.
import { useEffect, useState } from "react";
import { Box, Button, IconButton, Stack, TextField, Tooltip, Typography } from "@mui/material";
import DeleteOutlineIcon from "@mui/icons-material/DeleteOutline";
import VolumeUpIcon from "@mui/icons-material/VolumeUp";
import { api, DjSettings } from "../api";
import type { Notify } from "../App";

type Row = { name: string; sounds: string; builtin: boolean };

/** The list shown: built-in names (unless replaced or removed), then the person's own. */
function rows(builtin: [string, string][], own: [string, string][]): Row[] {
  const ownKey = (n: string) => own.find(([o]) => o.trim().toLowerCase() === n.trim().toLowerCase());
  const out: Row[] = [];
  for (const [n, s] of builtin) {
    const o = ownKey(n);
    if (!o) out.push({ name: n, sounds: s, builtin: true });
    else if (o[1].trim()) out.push({ name: o[0], sounds: o[1], builtin: true });
  }
  for (const [n, s] of own) {
    if (!builtin.some(([b]) => b.toLowerCase() === n.trim().toLowerCase())) out.push({ name: n, sounds: s, builtin: false });
  }
  return out;
}

export default function DjNamesList({ settings, onSettings, notify }: { settings: DjSettings; onSettings: (s: DjSettings) => void; notify: Notify }) {
  const [builtin, setBuiltin] = useState<[string, string][]>([]);
  const [name, setName] = useState("");
  const [sounds, setSounds] = useState("");
  const [trying, setTrying] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const own = settings.names ?? [];
  useEffect(() => { api.voiceBuiltinNames().then(setBuiltin).catch(() => {}); }, []);

  const save = (n: string, s: string) => {
    const rest = own.filter(([o]) => o.trim().toLowerCase() !== n.trim().toLowerCase());
    onSettings({ ...settings, names: [...rest, [n.trim(), s.trim()]] });
  };
  const remove = (r: Row) => {
    const rest = own.filter(([o]) => o.trim().toLowerCase() !== r.name.trim().toLowerCase());
    // A built-in name is removed by an entry with nothing to say.
    onSettings({ ...settings, names: r.builtin ? [...rest, [r.name, ""]] : rest });
  };
  const tryIt = async (n: string, s: string) => {
    setTrying(n);
    try {
      await api.voiceTryName(n, s);
    } catch (e) {
      notify(String(e), "error");
    }
    setTrying(null);
  };

  return (
    <Box>
      <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>How the DJ says names</Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 1 }}>
        Spell a name the way it sounds, using everyday words or single sounds like b, k, sh or y, and put the loud part in capitals.
        For example, Sade sounds like "shah DAY". Tap the speaker to hear it.
      </Typography>
      <Stack spacing={0.5}>
        {rows(builtin, own).map((r) => (
          <Stack key={r.name} direction="row" spacing={1} alignItems="center">
            <Typography sx={{ width: 160 }} noWrap title={r.name}>{r.name}</Typography>
            <TextField size="small" value={drafts[r.name] ?? r.sounds} sx={{ flex: 1, maxWidth: 260 }}
              onChange={(e) => setDrafts({ ...drafts, [r.name]: e.target.value })}
              onBlur={(e) => { if (e.target.value.trim() && e.target.value.trim() !== r.sounds) save(r.name, e.target.value); }} />
            <Tooltip title="Hear it"><span>
              <IconButton size="small" disabled={trying !== null} onClick={() => tryIt(r.name, drafts[r.name] ?? r.sounds)}><VolumeUpIcon fontSize="small" /></IconButton>
            </span></Tooltip>
            <Tooltip title="Remove"><IconButton size="small" onClick={() => remove(r)}><DeleteOutlineIcon fontSize="small" /></IconButton></Tooltip>
          </Stack>
        ))}
      </Stack>
      <Stack direction="row" spacing={1} alignItems="center" sx={{ mt: 1 }} flexWrap="wrap" useFlexGap>
        <TextField size="small" label="Name" value={name} onChange={(e) => setName(e.target.value)} sx={{ width: 160 }} />
        <TextField size="small" label="Sounds like" value={sounds} onChange={(e) => setSounds(e.target.value)} sx={{ width: 220 }} />
        <Button disabled={!name.trim() || !sounds.trim() || trying !== null} onClick={() => tryIt(name, sounds)}>Hear it</Button>
        <Button variant="outlined" disabled={!name.trim() || !sounds.trim()} onClick={() => { save(name, sounds); setName(""); setSounds(""); }}>Add</Button>
      </Stack>
    </Box>
  );
}

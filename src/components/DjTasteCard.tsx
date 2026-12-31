// What the listener tells the DJ about their taste: lanes of their own, each
// shown by a few artists, and kinds of music to go easy on.
import { useEffect, useState } from "react";
import { Box, Button, Chip, IconButton, Stack, TextField, Typography } from "@mui/material";
import RouteIcon from "@mui/icons-material/Route";
import EditIcon from "@mui/icons-material/Edit";
import { api, Lane, Taste } from "../api";

interface Draft { at: number | null; name: string; artists: string; say: string }

export default function DjTasteCard() {
  const [taste, setTaste] = useState<Taste | null>(null);
  const [avoidable, setAvoidable] = useState<[string, string][]>([]);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [error, setError] = useState("");
  useEffect(() => { api.djTaste().then((t) => { setTaste(t.taste); setAvoidable(t.avoidable); }).catch(() => {}); }, []);
  if (!taste) return null;

  const save = (t: Taste) => api.djSetTaste(t).then((x) => { setTaste(x); setError(""); }).catch((e) => setError(String(e)));
  const saveDraft = () => {
    if (!draft) return;
    const lane: Lane = { name: draft.name, artists: draft.artists.split(",").map((a) => a.trim()).filter(Boolean), say: draft.say };
    const lanes = draft.at === null ? [...taste.lanes, lane] : taste.lanes.map((l, i) => (i === draft.at ? lane : l));
    save({ ...taste, lanes }).then(() => setDraft(null));
  };
  const toggle = (id: string) => save({ ...taste, avoid: taste.avoid.includes(id) ? taste.avoid.filter((a) => a !== id) : [...taste.avoid, id] });

  return (
    <Box sx={{ bgcolor: "background.paper", borderRadius: 4, p: 3 }}>
      <Stack direction="row" spacing={1} alignItems="center">
        <RouteIcon color="primary" />
        <Typography variant="h6" sx={{ fontWeight: 700 }}>Your lanes</Typography>
      </Stack>
      <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>
        A lane is a kind of music that's yours. Name it, add a few artists that show what it sounds like, and the DJ finds songs all over
        your library that belong there.
      </Typography>
      <Stack spacing={1} sx={{ mt: 1.5 }}>
        {taste.lanes.map((l, i) => draft?.at === i ? null : (
          <Stack key={`${l.name}-${i}`} direction="row" alignItems="flex-start" spacing={1}>
            <Box sx={{ flex: 1, minWidth: 0 }}>
              <Typography sx={{ fontWeight: 600 }}>{l.name}</Typography>
              <Typography variant="body2" color="text.secondary">{l.artists.join(", ")}</Typography>
            </Box>
            <IconButton aria-label={`Change ${l.name}`} onClick={() => setDraft({ at: i, name: l.name, artists: l.artists.join(", "), say: l.say })}><EditIcon /></IconButton>
          </Stack>
        ))}
      </Stack>
      {draft ? (
        <Stack spacing={1.5} sx={{ mt: 2 }}>
          <TextField size="small" label="Name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          <TextField size="small" label="Artists, with commas between them" value={draft.artists} multiline onChange={(e) => setDraft({ ...draft, artists: e.target.value })} />
          <TextField size="small" label="What the DJ says about it (if you like)" value={draft.say} multiline onChange={(e) => setDraft({ ...draft, say: e.target.value })} />
          <Stack direction="row" spacing={1}>
            <Button variant="contained" disabled={!draft.name.trim() || !draft.artists.trim()} onClick={saveDraft}>Save</Button>
            <Button onClick={() => setDraft(null)}>Cancel</Button>
            {draft.at !== null && <Button color="error" onClick={() => save({ ...taste, lanes: taste.lanes.filter((_, i) => i !== draft.at) }).then(() => setDraft(null))}>Remove</Button>}
          </Stack>
        </Stack>
      ) : <Button sx={{ mt: 1 }} onClick={() => setDraft({ at: null, name: "", artists: "", say: "" })}>Add a lane</Button>}
      <Typography sx={{ mt: 2, fontWeight: 600 }}>Go easy on</Typography>
      <Stack direction="row" flexWrap="wrap" useFlexGap spacing={1} sx={{ mt: 1 }}>
        {avoidable.map(([id, label]) => (
          <Chip key={id} label={label} color={taste.avoid.includes(id) ? "primary" : "default"} variant={taste.avoid.includes(id) ? "filled" : "outlined"} aria-pressed={taste.avoid.includes(id)} onClick={() => toggle(id)} />
        ))}
      </Stack>
      {error && <Typography variant="body2" color="error" sx={{ mt: 1 }}>{error}</Typography>}
    </Box>
  );
}

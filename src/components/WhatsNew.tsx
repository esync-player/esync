// What changed in eSync: shown once when it starts after an update, and
// again from Settings › About. The notes themselves are in src/notes.
import { useCallback, useEffect, useState } from "react";
import { Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, Stack, Typography } from "@mui/material";
import BrandMark from "./BrandMark";
import { Settings } from "../api";
import { markNotesSeen, Note, NOTES, unseenNotes } from "../notes/notes";
import { kicker } from "../phone/look";

/** After a long time away, start with the newest few. */
const FIRST = 6;

function NoteList({ title, notes }: { title: string; notes: Note[] }) {
  if (notes.length === 0) return null;
  return (
    <Box component="section">
      <Typography component="h3" sx={{ ...kicker, mb: 1 }}>{title}</Typography>
      <Stack spacing={1.75}>
        {notes.map((n) => (
          <Box key={n.id}>
            <Typography sx={{ fontWeight: 600 }}>{n.title}</Typography>
            <Typography variant="body2" color="text.secondary">{n.text}</Typography>
          </Box>
        ))}
      </Stack>
    </Box>
  );
}

export function WhatsNewDialog({ notes, onClose }: { notes: Note[]; onClose: () => void }) {
  const [all, setAll] = useState(false);
  // One more than fits isn't worth a button.
  const shown = all || notes.length <= FIRST + 1 ? notes : notes.slice(0, FIRST);
  // The phone's Back button closes this first (see PhoneApp).
  useEffect(() => {
    const w = window as unknown as { esyncBack?: () => boolean };
    const before = w.esyncBack;
    if (!before) return;
    w.esyncBack = () => { onClose(); return true; };
    return () => { w.esyncBack = before; };
  }, [onClose]);
  return (
    <Dialog open onClose={onClose} maxWidth="sm" fullWidth aria-labelledby="whats-new-title">
      <DialogTitle id="whats-new-title" sx={{ fontWeight: 700, display: "flex", alignItems: "center", gap: 1.5 }}>
        <BrandMark size={36} />
        What's new in eSync
      </DialogTitle>
      <DialogContent>
        <Stack spacing={3}>
          <NoteList title="New" notes={shown.filter((n) => n.kind === "new")} />
          <NoteList title="Fixed" notes={shown.filter((n) => n.kind === "fixed")} />
        </Stack>
      </DialogContent>
      <DialogActions sx={{ px: 3, pb: 2 }}>
        {shown.length < notes.length && <Button onClick={() => setAll(true)}>Show {notes.length - shown.length} more</Button>}
        <Button variant="contained" onClick={onClose}>Got it</Button>
      </DialogActions>
    </Dialog>
  );
}

/** At startup: the notes this device hasn't shown yet, once. */
export default function WhatsNew({ settings }: { settings: Settings | null }) {
  const [notes, setNotes] = useState<Note[]>([]);
  const welcomed = settings?.welcomed;
  useEffect(() => {
    if (welcomed === undefined) return;
    // Someone new to eSync has the welcome instead: nothing is news to them.
    if (!welcomed) markNotesSeen();
    else setNotes(unseenNotes());
  }, [welcomed]);
  const close = useCallback(() => { markNotesSeen(); setNotes([]); }, []);
  return notes.length > 0 ? <WhatsNewDialog notes={notes} onClose={close} /> : null;
}

/** Settings › About: read them again. */
export function WhatsNewButton() {
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  return (
    <>
      <Button onClick={() => setOpen(true)}>What's new</Button>
      {open && <WhatsNewDialog notes={NOTES} onClose={close} />}
    </>
  );
}

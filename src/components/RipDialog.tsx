import { useEffect, useState } from "react";
import { Alert, Box, Button, Chip, Dialog, DialogActions, DialogContent, DialogTitle, LinearProgress, Stack, Typography } from "@mui/material";
import { api, HealPlan, HealResult, RipVerdict } from "../api";

const fileName = (rel: string) => rel.split("/").pop() ?? rel;

const VERDICT: Record<RipVerdict, { label: string; severity: "success" | "info" | "warning" }> = {
  verified: { label: "Perfect rip", severity: "success" },
  clean: { label: "No read errors", severity: "info" },
  problems: { label: "Rip had errors", severity: "warning" },
  incomplete: { label: "Rip not finished", severity: "warning" },
};

/**
 * Review and apply the fix for an album after a new CD rip: the CD tracks
 * first, download-only bonus tracks after them, older copies of CD songs set
 * aside, file names, tags, cover and playlist made to the library standard.
 * Nothing changes until "Fix album" is pressed.
 */
export function RipDialog({ folder, onClose, onDone, onDismiss }: {
  folder: string;
  onClose: () => void;
  onDone: (r: HealResult, plan: HealPlan) => void;
  onDismiss?: () => void;
}) {
  const [plan, setPlan] = useState<HealPlan | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.ripCheck(folder).then(setPlan).catch((e) => setError(String(e)));
  }, [folder]);

  const go = async () => {
    if (!plan) return;
    setBusy(true);
    setError(null);
    try {
      onDone(await api.ripApply(plan.folder, plan.fingerprint), plan);
    } catch (e) {
      setError(String(e));
      setBusy(false);
      // The folder may have changed: show the fix as it is now.
      api.ripCheck(folder).then(setPlan).catch(() => {});
    }
  };

  const fixes = plan ? Object.values(plan.file_fixes) : [];
  const id3 = fixes.filter((f) => f.strip_id3).length;
  const embed = fixes.filter((f) => f.embed_cover).length;
  const renames = plan ? plan.songs.filter((s) => s.to).length : 0;
  const retags = plan ? new Set([...plan.tag_changes.map((c) => c.rel), ...Object.keys(plan.file_fixes)]).size : 0;
  const work = !!plan && (plan.set_aside.length + plan.tag_changes.length + fixes.length + renames + plan.playlists.length + plan.carry.length > 0 || !!plan.cover);
  const canFix = !!plan && plan.blockers.length === 0 && plan.songs.length > 0 && work;

  return (
    <Dialog open onClose={busy ? undefined : onClose} maxWidth="md" fullWidth>
      <DialogTitle>Fix album after a CD rip</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column", minHeight: 0 }}>
        {!plan && !error && (
          <>
            <Typography color="text.secondary" sx={{ mb: 1 }}>Checking the rip…</Typography>
            <LinearProgress />
          </>
        )}
        {plan && (
          <>
            <Typography sx={{ fontWeight: 600 }}>{plan.artist || "Unknown"} – {plan.album || fileName(plan.folder)}</Typography>
            <Typography variant="caption" color="text.secondary" sx={{ mb: 1.5 }}>{plan.folder}</Typography>

            {plan.logs.map((l) => (
              <Alert key={l.name} severity={VERDICT[l.verdict].severity} sx={{ mb: 1 }}>
                <b>{VERDICT[l.verdict].label}.</b> {l.summary}
              </Alert>
            ))}
            {plan.blockers.map((b) => <Alert key={b} severity="info" sx={{ mb: 1 }}>{b}</Alert>)}
            {plan.warnings.map((w) => <Alert key={w} severity="warning" sx={{ mb: 1 }}>{w}</Alert>)}

            {canFix && (
              <>
                <Typography variant="body2" sx={{ mb: 0.5 }}>
                  {plan.bonus_tracks > 0
                    ? <>The {plan.cd_tracks} CD tracks come first, then the {plan.bonus_tracks} {plan.bonus_tracks === 1 ? "song" : "songs"} only on the other copy, as one album of {plan.songs.length} songs.</>
                    : <>The album becomes the {plan.cd_tracks} CD tracks.</>}
                </Typography>
                <Box component="ul" sx={{ m: 0, mb: 1, pl: 3, "& li": { typography: "body2", color: "text.secondary" } }}>
                  {plan.set_aside.length > 0 && (
                    <li>
                      {plan.set_aside.length} older {plan.set_aside.length === 1 ? "copy is" : "copies are"} replaced by the CD and set aside (moved out of the library, not deleted):{" "}
                      {plan.set_aside.map((s) => s.title).join(", ")}
                    </li>
                  )}
                  {renames > 0 && <li>{renames} {renames === 1 ? "file is" : "files are"} renamed to <b>01 - Title</b>, numbered straight through.</li>}
                  {retags > 0 && <li>Tags are made the same across the album in {retags} {retags === 1 ? "song" : "songs"} (album, year, genre, track and disc numbers).</li>}
                  {id3 > 0 && <li>The ripper's extra ID3 block is taken out of {id3} {id3 === 1 ? "file" : "files"}.</li>}
                  {embed > 0 && <li>The cover is embedded in {embed} {embed === 1 ? "song" : "songs"}.</li>}
                  {plan.cover && (
                    <li>
                      A 1000×1000 cover.jpg is made from {plan.cover.from ? `${plan.cover.from} (${plan.cover.width}×${plan.cover.height})` : "a song's embedded picture"}. The original is kept.
                    </li>
                  )}
                  {plan.playlists.length > 0 && <li>{plan.playlists.join(", ")} is rebuilt to list the whole album (the old one is kept with the set-aside songs).</li>}
                  {plan.carry.length > 0 && <li>Ratings and play counts of {plan.carry.length} replaced {plan.carry.length === 1 ? "copy move" : "copies move"} to the CD copy.</li>}
                  <li>Cloud backup apps that are running (Google Drive, OneDrive, Dropbox) are closed during the fix and started again afterwards, unless that's turned off in Settings.</li>
                  <li>Rip logs aren't touched. Renames and tag edits can be undone from Edits.</li>
                </Box>

                <Box sx={{ flex: "1 1 auto", minHeight: 120, overflow: "auto", borderRadius: 2, bgcolor: "action.hover", p: 1 }}>
                  {plan.songs.map((s) => (
                    <Stack key={s.rel} direction="row" spacing={1} alignItems="flex-start" sx={{ py: 0.5 }}>
                      <Typography variant="body2" sx={{ width: 28, textAlign: "right", fontWeight: 600, pt: 0.1 }}>{s.new_track}</Typography>
                      <Box sx={{ minWidth: 0, flex: 1 }}>
                        <Stack direction="row" spacing={1} alignItems="center">
                          <Typography variant="body2" noWrap title={s.rel}>{s.to ? fileName(s.to) : fileName(s.rel)}</Typography>
                          <Chip size="small" variant="outlined" label={s.from_cd ? "CD" : "Other copy"} color={s.from_cd ? "success" : "default"} sx={{ height: 20 }} />
                        </Stack>
                        {s.to && <Typography variant="caption" color="text.secondary" component="div" noWrap title={s.rel}>was {fileName(s.rel)}</Typography>}
                        {s.changes.length > 0 && (
                          <Typography variant="caption" color="primary.main" component="div">{s.changes.join(" · ")}</Typography>
                        )}
                      </Box>
                    </Stack>
                  ))}
                </Box>
              </>
            )}
            {plan.blockers.length === 0 && plan.songs.length > 0 && !canFix && <Alert severity="success">This album already looks right. Nothing to change.</Alert>}
          </>
        )}
        {error && <Alert severity="error" sx={{ mt: 1 }}>{error}</Alert>}
      </DialogContent>
      <DialogActions>
        {onDismiss && <Button sx={{ mr: "auto" }} disabled={busy} onClick={onDismiss}>Leave it as it is</Button>}
        <Button onClick={onClose} disabled={busy}>{onDismiss ? "Not now" : "Cancel"}</Button>
        <Button variant="contained" onClick={go} disabled={busy || !canFix}>{busy ? "Fixing…" : "Fix album"}</Button>
      </DialogActions>
    </Dialog>
  );
}

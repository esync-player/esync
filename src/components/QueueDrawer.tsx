import { Box, Button, Drawer, IconButton, Stack, Typography } from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import VolumeUpIcon from "@mui/icons-material/VolumeUp";
import { useEffect, useRef } from "react";
import { usePlayer } from "../player/PlayerContext";

/** The play queue: what's playing and what's next. */
export default function QueueDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const player = usePlayer();
  const { queue, status } = player;
  const currentRef = useRef<HTMLDivElement>(null);
  const playingIdx = status?.item_id != null ? queue.items.findIndex((q) => q.id === status.item_id) : queue.current ?? -1;

  useEffect(() => {
    if (open) window.setTimeout(() => currentRef.current?.scrollIntoView({ block: "center" }), 50);
  }, [open]);

  // Long queues: show from a little before the current song.
  const start = Math.max(0, playingIdx - 20);
  const shown = queue.items.slice(start, start + 500);

  return (
    <Drawer anchor="right" open={open} onClose={onClose} PaperProps={{ sx: { width: 380, bgcolor: "background.default" } }}>
      <Stack direction="row" alignItems="center" sx={{ p: 2, pb: 1 }}>
        <Typography variant="h6" sx={{ flex: 1 }}>Queue</Typography>
        <Button size="small" onClick={() => player.command("clear")} disabled={!queue.items.length}>Clear</Button>
        <IconButton onClick={onClose} aria-label="Close"><CloseIcon /></IconButton>
      </Stack>
      <Typography variant="caption" color="text.secondary" sx={{ px: 2, pb: 1 }}>
        {queue.items.length.toLocaleString()} songs{status?.settings.shuffle ? " · shuffled (each plays once before any repeats)" : ""}
      </Typography>
      <Box sx={{ overflow: "auto", flex: 1 }}>
        {shown.map((q, k) => {
          const i = start + k;
          const t = q.rel ? player.byRel.get(q.rel) : undefined;
          const current = i === playingIdx;
          return (
            <Stack key={q.id} ref={current ? currentRef : undefined} direction="row" alignItems="center" spacing={1}
              onDoubleClick={() => player.command("jump", i)}
              sx={{ px: 2, py: 0.75, cursor: "default", opacity: i < playingIdx ? 0.5 : 1, bgcolor: current ? "action.selected" : "transparent",
                "&:hover": { bgcolor: "action.hover" }, "&:hover .rm": { visibility: "visible" } }}>
              <Box sx={{ width: 20, color: "primary.main", lineHeight: 0 }}>{current && <VolumeUpIcon sx={{ fontSize: 18 }} />}</Box>
              <Box sx={{ minWidth: 0, flex: 1 }}>
                <Typography variant="body2" noWrap sx={{ fontWeight: current ? 600 : 400, color: current ? "primary.main" : "text.primary" }}>
                  {t?.title ?? q.podcast?.title ?? q.path.split(/[\\/]/).pop()}
                </Typography>
                <Typography variant="caption" noWrap color="text.secondary" component="div">{t?.artist ?? q.podcast?.show ?? ""}</Typography>
              </Box>
              <IconButton className="rm" size="small" sx={{ visibility: "hidden" }} onClick={() => player.command("remove", i)} aria-label="Remove">
                <CloseIcon fontSize="small" />
              </IconButton>
            </Stack>
          );
        })}
        {!queue.items.length && <Typography color="text.secondary" sx={{ p: 2 }}>Double-click a song in the Library to start playing.</Typography>}
      </Box>
    </Drawer>
  );
}

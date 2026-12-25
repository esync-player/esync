import {
  Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, Drawer, IconButton, Stack, TextField, Tooltip, Typography,
} from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import ArrowBackIcon from "@mui/icons-material/ArrowBack";
import DragIndicatorIcon from "@mui/icons-material/DragIndicator";
import PlaylistAddIcon from "@mui/icons-material/PlaylistAdd";
import VolumeUpIcon from "@mui/icons-material/VolumeUp";
import { ReactNode, useEffect, useRef, useState } from "react";
import { api } from "../api";
import { usePlayer } from "../player/PlayerContext";
import { Cover } from "./Browse";
import { MenuDots, useSongMenu } from "./SongMenu";
import { isIOS, isPhone } from "../platform";
import type { Notify } from "../App";

/** Every row is the same height, so a drag can tell where it is. */
const ROW = 52;

interface Drag {
  /** Play position being moved. */
  from: number;
  /** Pointer and scroll position when the drag began. */
  y0: number;
  top0: number;
  /** How far it has moved, in pixels (pointer plus scrolling). */
  dy: number;
}

/**
 * The play queue: what's playing and what's next. Drag the handle (press and
 * hold it on the phone) to change the order; double-click or tap a song to
 * play it. On the phone and tablet it fills the screen.
 */
export default function QueueDrawer({ open, onClose, notify }: { open: boolean; onClose: () => void; notify: Notify }) {
  return (
    <Drawer anchor="bottom" open={open} onClose={onClose} PaperProps={{ sx: { height: "100%", bgcolor: "background.default" } }}>
      <QueueList open={open} onClose={onClose} notify={notify} />
    </Drawer>
  );
}

/** The queue itself: in the drawer on the phone and tablet, always there in the computer's main window. */
export function QueueList({ open = true, onClose, notify, indent = 2, heading }: {
  open?: boolean;
  /** Leaves the drawer (the phone and tablet). */
  onClose?: () => void;
  notify: Notify;
  /** Space left of the heading (the computer's eSync button can sit there). */
  indent?: number | string;
  /** Instead of the word "Queue". */
  heading?: ReactNode;
}) {
  const player = usePlayer();
  const { queue, status } = player;
  const listRef = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [naming, setNaming] = useState<string | null>(null);
  const playingIdx = status?.item_id != null ? queue.items.findIndex((q) => q.id === status.item_id) : queue.current ?? -1;

  useEffect(() => {
    if (!open) return;
    // On the computer the queue stays up: follow the music from song to
    // song, unless the listener is in the middle of something in the list.
    if (!isPhone && (drag || listRef.current?.matches(":hover"))) return;
    // Open with the current song near the top, so what's next shows.
    window.setTimeout(() => {
      const el = listRef.current;
      if (el) el.scrollTop = Math.max(0, (playingIdx - start) * ROW - ROW);
    }, 50);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, isPhone ? null : status?.item_id, isPhone || queue.items.length > 0]);

  // The queue as it is now: a song may end while the menu is open.
  const live = useRef({ queue, playingIdx });
  live.current = { queue, playingIdx };
  const songMenu = useSongMenu();
  const openMenu = (at: { x: number; y: number }, i: number) => {
    const { id, rel } = queue.items[i];
    const now = () => live.current.queue.items.findIndex((q) => q.id === id);
    const jump = () => { const k = now(); if (k >= 0) player.command("jump", k); };
    // Taking it out from before the current song moves that one up a place.
    const next = () => { const k = now(), p = live.current.playingIdx; if (k >= 0 && k !== p) player.move(k, k < p ? p : p + 1); };
    songMenu({
      ...at, rels: rel ? [rel] : [], title: rel && player.byRel.has(rel) ? undefined : queue.items[i].podcast?.title ?? queue.items[i].path.split(/[\\/]/).pop(),
      inQueue: i === playingIdx ? {} : { play: jump, next },
      extra: [{ icon: <CloseIcon fontSize="small" />, label: "Remove from queue", run: () => { const k = now(); if (k >= 0) player.command("remove", k); } }],
    });
  };

  // Long queues: show from a little before the current song.
  const start = Math.max(0, playingIdx - 20);
  const shown = queue.items.slice(start, start + 500);
  const upNext = playingIdx >= 0 ? queue.items.length - playingIdx - 1 : queue.items.length;
  const savable = queue.items.map((q) => q.rel).filter((r): r is string => !!r);

  // Where the dragged row would land.
  const target = drag ? Math.max(start, Math.min(start + shown.length - 1, drag.from + Math.round(drag.dy / ROW))) : -1;

  const beginDrag = (e: React.PointerEvent, i: number) => {
    e.preventDefault();
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDrag({ from: i, y0: e.clientY, top0: listRef.current?.scrollTop ?? 0, dy: 0 });
  };

  const moveDrag = (e: React.PointerEvent) => {
    if (!drag) return;
    const el = listRef.current;
    if (el) {
      // Near the top or bottom edge, scroll so far-away places can be reached.
      const r = el.getBoundingClientRect();
      if (e.clientY < r.top + ROW) el.scrollTop -= 12;
      else if (e.clientY > r.bottom - ROW) el.scrollTop += 12;
    }
    setDrag({ ...drag, dy: e.clientY - drag.y0 + ((el?.scrollTop ?? 0) - drag.top0) });
  };

  const endDrag = () => {
    if (!drag) return;
    if (target !== drag.from) player.move(drag.from, target);
    setDrag(null);
  };

  // Rows between the dragged one and where it would land step aside.
  const shift = (i: number) => {
    if (!drag || i === drag.from) return 0;
    if (drag.from < target && i > drag.from && i <= target) return -ROW;
    if (drag.from > target && i < drag.from && i >= target) return ROW;
    return 0;
  };

  const save = async (name: string) => {
    try {
      const p = await api.playlistCreate(name, savable);
      notify(`Saved the queue as "${p.name}" (${savable.length.toLocaleString()} songs).`, "success");
      setNaming(null);
    } catch (e) {
      notify(String(e), "error");
    }
  };

  return (
    <>
      <Stack sx={{ height: "100%", minHeight: 0, pt: isPhone ? "env(safe-area-inset-top)" : 0, ...(isIOS && { pr: "env(safe-area-inset-right)", pb: "env(safe-area-inset-bottom)", pl: "env(safe-area-inset-left)" }) }}>
        <Stack direction="row" alignItems="center" spacing={0.5} sx={isPhone ? { p: 1 } : { p: 1, pb: 0, pl: indent, flexWrap: "wrap" }}>
          {isPhone && <IconButton onClick={onClose} aria-label="Back"><ArrowBackIcon /></IconButton>}
          {heading ?? <Typography variant="h6" sx={{ flex: 1 }}>Queue</Typography>}
          <Tooltip title={savable.length ? "Save as playlist" : "Only songs from your library can go in a playlist"}>
            <span>
              <IconButton aria-label="Save as playlist" disabled={!savable.length} onClick={() => setNaming(defaultName())}><PlaylistAddIcon /></IconButton>
            </span>
          </Tooltip>
          <Button size="small" onClick={() => player.command("clear")} disabled={!queue.items.length}>Clear</Button>
        </Stack>
        <Typography variant="caption" color="text.secondary" sx={{ px: 2, pb: 1, pl: indent }}>
          {queue.items.length
            ? `${upNext.toLocaleString()} up next${status?.settings.shuffle ? " · shuffled (each plays once before any repeats)" : ""} · drag ⋮⋮ to reorder`
            : ""}
        </Typography>
        <Box ref={listRef} sx={{ overflow: "auto", flex: 1, minHeight: 0, position: "relative" }}>
          {shown.map((q, k) => {
            const i = start + k;
            const t = q.rel ? player.byRel.get(q.rel) : undefined;
            const current = i === playingIdx;
            const dragging = drag?.from === i;
            const dy = dragging ? drag.dy : shift(i);
            return (
              <Stack key={q.id} direction="row" alignItems="center" spacing={1}
                onDoubleClick={isPhone ? undefined : () => player.command("jump", i)}
                onClick={isPhone ? () => player.command("jump", i) : undefined}
                onContextMenu={(e) => { e.preventDefault(); openMenu({ x: e.clientX, y: e.clientY }, i); }}
                sx={{
                  height: ROW, pl: 1, pr: isPhone ? 0 : 0.5, cursor: "default", opacity: i < playingIdx && !dragging ? 0.5 : 1,
                  bgcolor: dragging ? "background.paper" : current ? "action.selected" : "transparent",
                  boxShadow: dragging ? 6 : 0, position: "relative", zIndex: dragging ? 2 : 1,
                  transform: dy ? `translateY(${dy}px)` : undefined,
                  transition: dragging ? "none" : drag ? "transform .12s" : undefined,
                  "&:hover": { bgcolor: dragging ? "background.paper" : "action.hover" }, "&:hover .rm": { visibility: "visible" },
                }}>
                <Box onPointerDown={(e) => beginDrag(e, i)} onPointerMove={moveDrag} onPointerUp={endDrag} onPointerCancel={() => setDrag(null)}
                  onClick={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}
                  aria-label="Drag to reorder"
                  sx={{ display: "grid", placeItems: "center", width: 32, height: ROW, color: "text.disabled", cursor: drag ? "grabbing" : "grab", touchAction: "none" }}>
                  <DragIndicatorIcon fontSize="small" />
                </Box>
                {isPhone || !q.rel
                  ? <Box sx={{ width: isPhone ? 20 : 38, color: "primary.main", lineHeight: 0 }}>{current && <VolumeUpIcon sx={{ fontSize: 18 }} />}</Box>
                  : <Cover rel={q.rel} size={96} px={38} />}
                <Box sx={{ minWidth: 0, flex: 1 }}>
                  <Typography variant="body2" noWrap sx={{ fontWeight: current ? 600 : 400, color: current ? "primary.main" : "text.primary" }}>
                    {t?.title ?? q.podcast?.title ?? q.path.split(/[\\/]/).pop()}
                  </Typography>
                  <Typography variant="caption" noWrap color="text.secondary" component="div">{t?.artist ?? q.podcast?.show ?? ""}</Typography>
                </Box>
                <IconButton className="rm" size="small" sx={{ visibility: isPhone ? "visible" : "hidden" }}
                  onClick={(e) => { e.stopPropagation(); player.command("remove", i); }} aria-label="Remove">
                  <CloseIcon fontSize="small" />
                </IconButton>
                <MenuDots size={isPhone ? 40 : 28} onOpen={(at) => openMenu(at, i)} />
              </Stack>
            );
          })}
          {!queue.items.length && (
            <Typography color="text.secondary" sx={{ p: 2 }}>
              {isPhone ? "Tap a song to start playing." : "Double-click a song in the Library to start playing."} Pick Play next or Add to queue from the three dots on a song, album or podcast episode to line it up here.
            </Typography>
          )}
        </Box>
      </Stack>

      <Dialog open={naming !== null} onClose={() => setNaming(null)} fullWidth maxWidth="xs">
        <DialogTitle>Save the queue as a playlist</DialogTitle>
        <DialogContent>
          <TextField autoFocus fullWidth margin="dense" label="Playlist name" value={naming ?? ""} onChange={(e) => setNaming(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter" && naming?.trim()) save(naming.trim()); }} />
          {savable.length < queue.items.length && (
            <Typography variant="caption" color="text.secondary">Podcast episodes and files outside your library are left out.</Typography>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setNaming(null)}>Cancel</Button>
          <Button variant="contained" disabled={!naming?.trim()} onClick={() => naming && save(naming.trim())}>Save</Button>
        </DialogActions>
      </Dialog>
    </>
  );
}

function defaultName(): string {
  return `Queue ${new Date().toLocaleDateString(undefined, { month: "short", day: "numeric" })}`;
}

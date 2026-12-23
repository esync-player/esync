import { isPhone } from "../platform";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Alert, Box, Button, Chip, Collapse, Dialog, DialogActions, DialogContent, DialogTitle, IconButton, ListItemIcon, Menu, MenuItem, Stack,
  TextField, Tooltip, Typography,
} from "@mui/material";
import AddIcon from "@mui/icons-material/Add";
import ArrowDownwardIcon from "@mui/icons-material/ArrowDownward";
import ArrowUpwardIcon from "@mui/icons-material/ArrowUpward";
import DeleteIcon from "@mui/icons-material/DeleteOutline";
import DragIndicatorIcon from "@mui/icons-material/DragIndicator";
import EditIcon from "@mui/icons-material/Edit";
import ArrowBackIcon from "@mui/icons-material/ArrowBack";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import QueueMusicIcon from "@mui/icons-material/QueueMusic";
import QueuePlayNextIcon from "@mui/icons-material/QueuePlayNext";
import AddToQueueIcon from "@mui/icons-material/AddToQueue";
import RemoveCircleOutlineIcon from "@mui/icons-material/RemoveCircleOutline";
import ShuffleIcon from "@mui/icons-material/Shuffle";
import { api, formatTime, PlaylistInfo, PlaylistItem, Preview, Settings, SmartDef, SmartView, Track } from "../api";
import AutoAwesomeIcon from "@mui/icons-material/AutoAwesome";
import TuneIcon from "@mui/icons-material/Tune";
import SmartEditor, { TEMPLATES } from "../components/SmartEditor";
import { usePlayer } from "../player/PlayerContext";
import { useOffline } from "../player/offline";
import DownloadIcon from "@mui/icons-material/DownloadForOffline";
import DownloadDoneIcon from "@mui/icons-material/OfflinePin";
import type { Notify } from "../App";

const ROW = isPhone ? 56 : 40;

/** Name prompt for new and renamed playlists. */
export function NameDialog({ title, initial, onClose, onSubmit }: {
  title: string; initial: string; onClose: () => void; onSubmit: (name: string) => Promise<void>;
}) {
  const [name, setName] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async () => {
    setBusy(true);
    try {
      await onSubmit(name.trim());
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };
  return (
    <Dialog open onClose={busy ? undefined : onClose} maxWidth="xs" fullWidth>
      <DialogTitle>{title}</DialogTitle>
      <DialogContent>
        <TextField autoFocus fullWidth label="Name" value={name} sx={{ mt: 1 }} error={!!error} helperText={error ?? " "}
          onChange={(e) => { setName(e.target.value); setError(null); }}
          onKeyDown={(e) => { if (e.key === "Enter" && name.trim()) submit(); }} />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={busy}>Cancel</Button>
        <Button variant="contained" onClick={submit} disabled={busy || !name.trim()}>Save</Button>
      </DialogActions>
    </Dialog>
  );
}

function SyncStatus({ preview, goToSync }: { preview: Pick<Preview, "playlists"> | null; goToSync: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <Box sx={{ bgcolor: "background.paper", borderRadius: 3, px: 2, py: 1 }}>
      <Stack direction="row" alignItems="center" sx={{ cursor: "pointer" }} onClick={() => setOpen(!open)}>
        <Typography sx={{ flex: 1, fontWeight: 600 }}>iPod sync</Typography>
        <Typography variant="body2" color="text.secondary" sx={{ mr: 1 }}>
          {preview ? `${preview.playlists.filter((p) => p.added_to_pc.length + p.added_to_device.length + p.removed_from_device.length > 0).length} playlists will change` : "Run a preview on the Sync page to see changes"}
        </Typography>
        <ExpandMoreIcon sx={{ transform: open ? "rotate(180deg)" : "none", transition: "transform .2s" }} />
      </Stack>
      <Collapse in={open}>
        <Typography variant="body2" color="text.secondary" sx={{ my: 1 }}>
          Playlists sync both ways. Songs you add on the iPod, such as to <b>Liked Songs</b>, are added here too. Your PC decides removals:
          removing a song here removes it on the iPod, but removing it on the iPod doesn't change it here. Renamed and deleted playlists follow on the next sync.
        </Typography>
        {!preview && <Button size="small" onClick={goToSync} sx={{ mb: 1 }}>Go to Sync</Button>}
        {preview?.playlists.map((p) => {
          const changed = p.added_to_pc.length + p.removed_from_pc.length + p.added_to_device.length + p.removed_from_device.length;
          return (
            <Stack key={p.name} direction="row" alignItems="center" spacing={1} flexWrap="wrap" useFlexGap sx={{ py: 0.75 }}>
              <Typography variant="body2" sx={{ minWidth: 160 }}>{p.name}</Typography>
              {changed === 0 && <Chip label="In sync" size="small" />}
              {p.added_to_pc.length > 0 && <Chip size="small" icon={<ArrowDownwardIcon />} color="primary" label={`${p.added_to_pc.length} from iPod`} />}
              {p.added_to_device.length > 0 && <Chip size="small" icon={<ArrowUpwardIcon />} label={`${p.added_to_device.length} added to iPod`} />}
              {p.removed_from_device.length > 0 && <Chip size="small" label={`${p.removed_from_device.length} removed from iPod`} />}
              {p.missing_on_device.length > 0 && <Chip size="small" color="warning" label={`${p.missing_on_device.length} not on iPod yet`} />}
              {p.unmatched_on_device.length > 0 && <Chip size="small" color="warning" label={`${p.unmatched_on_device.length} not matched`} />}
            </Stack>
          );
        })}
      </Collapse>
    </Box>
  );
}

export default function PlaylistsPage({ preview, goToSync, notify, active = true }: {
  settings: Settings; preview: Pick<Preview, "playlists"> | null; goToSync: () => void; notify: Notify; active?: boolean;
}) {
  const player = usePlayer();
  const offline = useOffline();
  const byRel = useMemo(() => new Map(player.tracks.map((t) => [t.rel.toLowerCase(), t] as const)), [player.tracks]);
  const [lists, setLists] = useState<PlaylistInfo[]>([]);
  const [smarts, setSmarts] = useState<SmartView[]>([]);
  const [smartEdit, setSmartEdit] = useState<SmartDef | null>(null);
  const [newMenu, setNewMenu] = useState<HTMLElement | null>(null);
  const [current, setCurrent] = useState<string | null>(null);
  const [items, setItems] = useState<PlaylistItem[]>([]);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [naming, setNaming] = useState<null | "new" | "rename">(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [drag, setDrag] = useState<{ from: number[]; over: number | null } | null>(null);
  const anchor = useRef<number | null>(null);
  // Phone: the list of playlists, or one playlist's songs (with a back button).
  const [phoneOpen, setPhoneOpen] = useState(false);

  const refresh = useCallback(async (select?: string) => {
    try {
      const [l, sm] = await Promise.all([api.playlistsList(), api.smartList()]);
      setLists(l);
      setSmarts(sm);
      const ids = [...l.map((p) => p.id), ...sm.map((x) => `smart:${x.id}`)];
      setCurrent((c) => select ?? (c && ids.includes(c) ? c : ids[0] ?? null));
    } catch (e) {
      notify(String(e), "error");
    }
  }, [notify]);

  useEffect(() => { refresh(); }, [refresh]);

  useEffect(() => {
    setSelected(new Set());
    setDirty(false);
    if (!current) {
      setItems([]);
      return;
    }
    if (current.startsWith("smart:")) {
      const def = smarts.find((x) => `smart:${x.id}` === current);
      if (def) api.smartSongs(def).then((rels) => setItems(rels.map((rel) => ({ path: rel, rel })))).catch((e) => notify(String(e), "error"));
      return;
    }
    api.playlistItems(current).then(setItems).catch((e) => notify(String(e), "error"));
  }, [current, notify, smarts]);

  const save = useCallback(async (next: PlaylistItem[]) => {
    if (!current) return;
    setSaving(true);
    try {
      await api.playlistSave(current, next.map((i) => i.path));
      setDirty(false);
      setLists((l) => l.map((p) => (p.id === current ? { ...p, songs: next.length } : p)));
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setSaving(false);
    }
  }, [current, notify]);

  // Save a moment after the last change.
  useEffect(() => {
    if (!dirty) return;
    const id = setTimeout(() => save(items), 800);
    return () => clearTimeout(id);
  }, [dirty, items, save]);

  const isSmart = !!current?.startsWith("smart:");
  const change = (next: PlaylistItem[]) => {
    if (isSmart) return;
    setItems(next);
    setDirty(true);
  };

  const removeSelected = () => {
    if (!selected.size) return;
    change(items.filter((_, i) => !selected.has(i)));
    setSelected(new Set());
  };

  const moveTo = (from: number[], to: number) => {
    const set = new Set(from);
    const moving = from.map((i) => items[i]);
    const before = items.slice(0, to).filter((_, i) => !set.has(i));
    const after = items.slice(to).filter((_, i) => !set.has(i + to));
    const next = [...before, ...moving, ...after];
    change(next);
    setSelected(new Set(moving.map((_, k) => before.length + k)));
  };

  const info = (it: PlaylistItem): Track | undefined => (it.rel ? byRel.get(it.rel.toLowerCase()) : undefined);
  const playable = (idx: number[]) => idx.map((i) => items[i].rel).filter((r): r is string => !!r && byRel.has(r.toLowerCase()));
  const all = items.map((_, i) => i);
  const totalMs = items.reduce((n, it) => n + (info(it)?.duration_ms ?? 0), 0);

  // Windowed list.
  const scroller = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(600);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => { if (el.clientHeight) setHeight(el.clientHeight); });
    ro.observe(el);
    return () => ro.disconnect();
  }, [current]);
  const first = Math.max(0, Math.floor(top / ROW) - 10);
  const last = Math.min(items.length, Math.ceil((top + height) / ROW) + 10);

  const click = (e: React.MouseEvent, i: number) => {
    if (e.shiftKey && anchor.current !== null) {
      const [a, b] = [Math.min(anchor.current, i), Math.max(anchor.current, i)];
      setSelected(new Set(all.slice(a, b + 1)));
    } else if (e.ctrlKey || e.metaKey) {
      const s = new Set(selected);
      if (s.has(i)) s.delete(i);
      else s.add(i);
      setSelected(s);
      anchor.current = i;
    } else {
      setSelected(new Set([i]));
      anchor.current = i;
    }
  };

  const keyState = useRef({ selected, isSmart, items, all, removeSelected });
  keyState.current = { selected, isSmart, items, all, removeSelected };
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable)) return;
      if (document.querySelector('[role="dialog"]')) return;
      const { selected: curSel, isSmart: curSmart, items: curItems, all: curAll, removeSelected: curRemove } = keyState.current;
      if (e.key === "Delete" && curSel.size && !curSmart) {
        e.preventDefault();
        curRemove();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a" && curItems.length) {
        e.preventDefault();
        setSelected(new Set(curAll));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  const curSmart = smarts.find((x) => `smart:${x.id}` === current);
  const cur = lists.find((p) => p.id === current) ?? (curSmart ? { id: current!, name: curSmart.name, songs: curSmart.songs } : undefined);
  const sel = [...selected].sort((a, b) => a - b);

  return (
    <Stack spacing={2} sx={{ height: "100%", minHeight: 0 }}>
      {(!isPhone || !phoneOpen) && <Stack direction="row" alignItems="center" spacing={isPhone ? 1 : 2}>
        <Typography variant={isPhone ? "h5" : "h4"} sx={{ flex: 1 }}>Playlists</Typography>
        {isPhone ? <>
          <IconButton aria-label="New smart playlist" onClick={(e) => setNewMenu(e.currentTarget)}><AutoAwesomeIcon /></IconButton>
          <IconButton aria-label="New playlist" color="primary" onClick={() => setNaming("new")}><AddIcon /></IconButton>
        </> : <>
          <Button startIcon={<AutoAwesomeIcon />} onClick={(e) => setNewMenu(e.currentTarget)}>New smart playlist</Button>
          <Button variant="contained" startIcon={<AddIcon />} onClick={() => setNaming("new")}>New playlist</Button>
        </>}
      </Stack>}
      {!isPhone && <SyncStatus preview={preview} goToSync={goToSync} />}

      <Stack direction="row" spacing={2} sx={{ flex: 1, minHeight: 0 }}>
        {(!isPhone || !phoneOpen) && <Box className="quiet-scroll" sx={{ width: isPhone ? "100%" : 260, flexShrink: 0, overflow: "auto", bgcolor: "background.paper", borderRadius: 3, py: 1 }}>
          {lists.length === 0 && (
            <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>
              {isPhone ? "No playlists yet. Make one with +, or press and hold a song in the Library and choose Add to playlist." : "No playlists yet. Make one with New playlist, or right-click songs in the Library and choose Add to playlist."}
            </Typography>
          )}
          {lists.map((p) => (
            <Stack key={p.id} direction="row" alignItems="center" spacing={1.5} onClick={async () => { if (dirty) await save(items); setCurrent(p.id); setPhoneOpen(true); }}
              sx={{ px: 2, py: 1, cursor: "pointer", bgcolor: p.id === current ? "action.selected" : "transparent", "&:hover": { bgcolor: p.id === current ? "action.selected" : "action.hover" } }}>
              <QueueMusicIcon fontSize="small" sx={{ color: p.id === current ? "primary.main" : "text.secondary" }} />
              <Typography noWrap sx={{ flex: 1 }}>{p.name}</Typography>
              <Typography variant="caption" color="text.secondary">{p.songs.toLocaleString()}</Typography>
            </Stack>
          ))}
          {smarts.length > 0 && <Typography variant="overline" color="text.secondary" sx={{ px: 2, pt: 1.5, display: "block" }}>Smart playlists</Typography>}
          {smarts.map((x) => {
            const id = `smart:${x.id}`;
            return (
              <Stack key={id} direction="row" alignItems="center" spacing={1.5} onClick={async () => { if (dirty) await save(items); setCurrent(id); setPhoneOpen(true); }}
                sx={{ px: 2, py: 1, cursor: "pointer", bgcolor: id === current ? "action.selected" : "transparent", "&:hover": { bgcolor: id === current ? "action.selected" : "action.hover" } }}>
                <AutoAwesomeIcon fontSize="small" sx={{ color: id === current ? "primary.main" : "text.secondary" }} />
                <Typography noWrap sx={{ flex: 1 }}>{x.name}</Typography>
                <Typography variant="caption" color="text.secondary">{x.songs.toLocaleString()}</Typography>
              </Stack>
            );
          })}
        </Box>}

        {cur && (!isPhone || phoneOpen) && (
          <Stack sx={{ flex: 1, minWidth: 0 }} spacing={1.5}>
            <Stack direction="row" alignItems="center" spacing={isPhone ? 0.5 : 1}>
              {isPhone && <IconButton aria-label="Back to playlists" edge="start" onClick={async () => { if (dirty) await save(items); setPhoneOpen(false); }}><ArrowBackIcon /></IconButton>}
              <Box sx={{ flex: 1, minWidth: 0 }}>
                <Typography variant={isPhone ? "h6" : "h5"} noWrap>{cur.name}</Typography>
                <Typography variant="body2" color="text.secondary">
                  {isSmart ? "Smart playlist · " : ""}{items.length.toLocaleString()} {items.length === 1 ? "song" : "songs"}{totalMs ? ` · ${formatTime(totalMs)}` : ""}
                  {isSmart && (curSmart?.sync ? " · On the iPod" : " · Not on the iPod")}
                  {saving ? " · Saving…" : dirty ? " · Unsaved changes" : ""}
                </Typography>
              </Box>
              {isPhone ? (
                <IconButton aria-label="Play" color="primary" disabled={!playable(all).length} onClick={() => player.play(playable(all), 0)}><PlayArrowIcon /></IconButton>
              ) : (
                <Button startIcon={<PlayArrowIcon />} variant="contained" disabled={!playable(all).length}
                  onClick={() => player.play(playable(all), 0)}>Play</Button>
              )}
              <IconButton aria-label="Shuffle" disabled={!playable(all).length}
                onClick={() => player.play(playable(all), null)}><ShuffleIcon /></IconButton>
              <Tooltip title="Add to queue">
                <span>
                  <IconButton aria-label="Add to queue" disabled={!playable(all).length}
                    onClick={() => { const r = playable(all); player.enqueue(r, "end").then(() => notify(`Added ${r.length.toLocaleString()} ${r.length === 1 ? "song" : "songs"} to the queue`, "success")); }}><AddToQueueIcon /></IconButton>
                </span>
              </Tooltip>
              {offline.enabled && (() => {
                const rels = playable(all);
                const kept = rels.length > 0 && rels.every((r) => offline.kept.has(r));
                return <IconButton aria-label={kept ? "Remove download" : "Download"} color={kept ? "primary" : "default"} disabled={!rels.length}
                  onClick={() => offline.keep(rels, !kept).catch((e) => notify(String(e), "error"))}>{kept ? <DownloadDoneIcon /> : <DownloadIcon />}</IconButton>;
              })()}
              {isSmart ? (isPhone
                ? <IconButton aria-label="Edit rules" onClick={() => curSmart && setSmartEdit(curSmart)}><TuneIcon /></IconButton>
                : <Button startIcon={<TuneIcon />} onClick={() => curSmart && setSmartEdit(curSmart)}>Edit rules</Button>
              ) : (
                <IconButton aria-label="Rename" onClick={() => setNaming("rename")}><EditIcon /></IconButton>
              )}
              <IconButton aria-label="Delete playlist" onClick={() => setConfirmDelete(true)}><DeleteIcon /></IconButton>
            </Stack>

            <Box ref={scroller} onScroll={(e) => setTop(e.currentTarget.scrollTop)}
              sx={{ flex: 1, minHeight: 0, overflow: "auto", bgcolor: "background.paper", borderRadius: 3, position: "relative" }}>
              {items.length === 0 && (
                <Typography color="text.secondary" sx={{ p: 3 }}>This playlist is empty. {isPhone ? "Press and hold" : "Right-click"} songs in the Library and choose Add to playlist.</Typography>
              )}
              <Box sx={{ height: items.length * ROW, position: "relative" }}>
                {items.slice(first, last).map((it, k) => {
                  const i = first + k;
                  const t = info(it);
                  const isSel = selected.has(i);
                  const playing = !!it.rel && player.status?.rel === it.rel && player.status.state !== "stopped";
                  if (isPhone) return (
                    // Phone: tap plays from here, a long press opens the menu.
                    <Box key={`${i}:${it.path}`}
                      onClick={() => { const r = playable(all.slice(i)); if (r.length) player.play(r, 0); }}
                      onContextMenu={(e) => { e.preventDefault(); setSelected(new Set([i])); setMenu({ x: e.clientX, y: e.clientY }); }}
                      sx={{ position: "absolute", top: i * ROW, left: 0, right: 0, height: ROW, px: 1.5, display: "flex", flexDirection: "column", justifyContent: "center",
                        userSelect: "none", WebkitTouchCallout: "none", bgcolor: isSel ? "action.selected" : "transparent",
                        color: playing ? "primary.main" : t || !it.rel ? "text.primary" : "text.disabled" }}>
                      <Typography variant="body2" noWrap sx={{ fontWeight: playing ? 700 : 500 }}>{t?.title ?? it.path.split(/[\\/]/).pop()}</Typography>
                      <Typography variant="caption" noWrap color={playing ? "inherit" : "text.secondary"}>
                        {t ? [t.artist, t.album].filter(Boolean).join(" · ") : it.rel ? "Not on this phone" : "Outside your library"}
                      </Typography>
                    </Box>
                  );
                  return (
                    <Box key={`${i}:${it.path}`} draggable={!isSmart}
                      onDragStart={(e) => {
                        if (isSmart) return;
                        const from = isSel ? sel : [i];
                        if (!isSel) setSelected(new Set([i]));
                        setDrag({ from, over: null });
                        e.dataTransfer.effectAllowed = "move";
                      }}
                      onDragOver={(e) => {
                        if (!drag) return;
                        e.preventDefault();
                        const r = e.currentTarget.getBoundingClientRect();
                        const over = e.clientY < r.top + r.height / 2 ? i : i + 1;
                        if (drag.over !== over) setDrag({ ...drag, over });
                      }}
                      onDrop={(e) => { e.preventDefault(); if (drag?.over != null) moveTo(drag.from, drag.over); setDrag(null); }}
                      onDragEnd={() => setDrag(null)}
                      onClick={(e) => click(e, i)}
                      onDoubleClick={() => { const r = playable(all.slice(i)); if (r.length) player.play(r, 0); }}
                      onContextMenu={(e) => { e.preventDefault(); if (!isSel) setSelected(new Set([i])); setMenu({ x: e.clientX, y: e.clientY }); }}
                      sx={{
                        position: "absolute", top: i * ROW, left: 0, right: 0, height: ROW, px: 1, display: "flex", alignItems: "center", gap: 1,
                        cursor: "default", userSelect: "none",
                        bgcolor: isSel ? "action.selected" : "transparent", "&:hover": { bgcolor: isSel ? "action.selected" : "action.hover" },
                        boxShadow: drag?.over === i ? (th) => `inset 0 2px 0 ${th.palette.primary.main}` : drag?.over === i + 1 && i === items.length - 1 ? (th) => `inset 0 -2px 0 ${th.palette.primary.main}` : "none",
                        color: playing ? "primary.main" : t || !it.rel ? "text.primary" : "text.disabled",
                      }}>
                      <DragIndicatorIcon fontSize="small" sx={{ color: "text.disabled", cursor: "grab", visibility: isSmart ? "hidden" : "visible" }} />
                      <Typography variant="body2" color="text.secondary" sx={{ width: 40, textAlign: "right", fontVariantNumeric: "tabular-nums" }}>{i + 1}</Typography>
                      <Typography variant="body2" noWrap sx={{ flex: 3, minWidth: 0, fontWeight: playing ? 600 : 400 }} title={it.path}>
                        {t?.title ?? it.path.split(/[\\/]/).pop()}
                      </Typography>
                      <Typography variant="body2" noWrap color="text.secondary" sx={{ flex: 2, minWidth: 0 }}>
                        {t ? t.artist : it.rel ? "Not found in the library" : "Outside your library (PC only)"}
                      </Typography>
                      <Typography variant="body2" noWrap color="text.secondary" sx={{ flex: 2, minWidth: 0 }}>{t?.album}</Typography>
                      <Typography variant="body2" color="text.secondary" sx={{ width: 56, textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
                        {t?.duration_ms ? formatTime(t.duration_ms) : ""}
                      </Typography>
                    </Box>
                  );
                })}
              </Box>
            </Box>
          </Stack>
        )}
      </Stack>

      <Menu open={!!menu} onClose={() => setMenu(null)} anchorReference="anchorPosition" anchorPosition={menu ? { top: menu.y, left: menu.x } : undefined}>
        <MenuItem onClick={() => { player.play(playable(sel), 0); setMenu(null); }} disabled={!playable(sel).length}>
          <ListItemIcon><PlayArrowIcon fontSize="small" /></ListItemIcon>Play
        </MenuItem>
        <MenuItem onClick={() => { player.enqueue(playable(sel), "next"); setMenu(null); }} disabled={!playable(sel).length}>
          <ListItemIcon><QueuePlayNextIcon fontSize="small" /></ListItemIcon>Play next
        </MenuItem>
        <MenuItem onClick={() => { player.enqueue(playable(sel), "end"); setMenu(null); }} disabled={!playable(sel).length}>
          <ListItemIcon><AddToQueueIcon fontSize="small" /></ListItemIcon>Add to queue
        </MenuItem>
        {!isSmart && <MenuItem onClick={() => { moveTo(sel, 0); setMenu(null); }}>
          <ListItemIcon><ArrowUpwardIcon fontSize="small" /></ListItemIcon>Move to top
        </MenuItem>}
        {!isSmart && <MenuItem onClick={() => { moveTo(sel, items.length); setMenu(null); }}>
          <ListItemIcon><ArrowDownwardIcon fontSize="small" /></ListItemIcon>Move to bottom
        </MenuItem>}
        {!isSmart && <MenuItem onClick={() => { removeSelected(); setMenu(null); }}>
          <ListItemIcon><RemoveCircleOutlineIcon fontSize="small" /></ListItemIcon>Remove from playlist{sel.length > 1 ? ` (${sel.length})` : ""}
        </MenuItem>}
      </Menu>

      {naming && (
        <NameDialog title={naming === "new" ? "New playlist" : "Rename playlist"} initial={naming === "rename" ? cur?.name ?? "" : ""}
          onClose={() => setNaming(null)}
          onSubmit={async (name) => {
            if (naming === "new") {
              const p = await api.playlistCreate(name, []);
              await refresh(p.id);
            } else if (current) {
              const id = await api.playlistRename(current, name);
              await refresh(id);
            }
            setNaming(null);
          }} />
      )}

      <Menu anchorEl={newMenu} open={!!newMenu} onClose={() => setNewMenu(null)}>
        <MenuItem onClick={() => { setNewMenu(null); setSmartEdit({ id: "", name: "", match_all: true, rules: [{ field: "rating", op: "gt", value: "3", value2: "" }], limit: null, sync: true }); }}>
          Start from scratch
        </MenuItem>
        {TEMPLATES.map((t) => (
          <MenuItem key={t.label} onClick={() => { setNewMenu(null); setSmartEdit({ id: "", ...t.def }); }}>{t.label}</MenuItem>
        ))}
      </Menu>

      {smartEdit && (
        <SmartEditor initial={smartEdit} onClose={() => setSmartEdit(null)} onSaved={async (d) => {
          setSmartEdit(null);
          await refresh(`smart:${d.id}`);
        }} />
      )}

      <Dialog open={confirmDelete} onClose={() => setConfirmDelete(false)}>
        <DialogTitle>Delete "{cur?.name}"?</DialogTitle>
        <DialogContent>
          <Alert severity="info">The songs stay in your library. The {isSmart ? "smart playlist" : "playlist"} is also removed from the iPod on the next sync.</Alert>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setConfirmDelete(false)}>Cancel</Button>
          <Button color="error" variant="contained" onClick={async () => {
            setConfirmDelete(false);
            if (!current) return;
            try {
              if (isSmart && curSmart) await api.smartDelete(curSmart.id);
              else await api.playlistDelete(current);
              notify(`Deleted "${cur?.name}".`, "success");
              await refresh();
            } catch (e) {
              notify(String(e), "error");
            }
          }}>Delete</Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
}

// One menu for a song (or an album, a folder, a selection) wherever it's
// listed: the three dots on its row, a right-click, or a long press.
import { createContext, MouseEvent, MutableRefObject, ReactNode, useCallback, useContext, useMemo, useState } from "react";
import { Box, Divider, IconButton, ListItemIcon, Menu, MenuItem, Typography } from "@mui/material";
import AlbumIcon from "@mui/icons-material/Album";
import AddToQueueIcon from "@mui/icons-material/AddToQueue";
import DownloadDoneIcon from "@mui/icons-material/OfflinePin";
import DownloadIcon from "@mui/icons-material/DownloadForOffline";
import FolderIcon from "@mui/icons-material/FolderRounded";
import MoreVertIcon from "@mui/icons-material/MoreVert";
import PersonIcon from "@mui/icons-material/Person";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import PlaylistAddIcon from "@mui/icons-material/PlaylistAdd";
import QueuePlayNextIcon from "@mui/icons-material/QueuePlayNext";
import { api, PlaylistInfo, Track } from "../api";
import { isPhone } from "../platform";
import { usePlayer } from "../player/PlayerContext";
import { useOffline } from "../player/offline";
import { albumKey, artistOf, Filter, fold, folderOf, View } from "../pages/LibraryPage";
import type { Notify } from "../App";
import NameDialog from "./NameDialog";
import Stars from "./Stars";

/** Sent to the window after songs were added to a playlist from the menu. */
export const PLAYLISTS_CHANGED = "esync-playlists";

/** Where a "Go to" leads in the Library. */
export interface LibraryPlace {
  view: View;
  filter: Filter;
  /** Folders view: the folder to open. */
  folder?: string;
  /** The song it's about, kept in view. */
  rel?: string;
}

export interface MenuExtra { icon: ReactNode; label: string; run: () => void }

export interface SongMenuRequest {
  x: number;
  y: number;
  /** Library songs it's about. */
  rels: string[];
  /** Heading, when it isn't the song's title or a count. */
  title?: string;
  /** The page is already here, so there's no way there in the menu. */
  here?: "album" | "folder";
  /** The song is in the queue: these stand in for playing it from the library. */
  inQueue?: { play?: () => void; next?: () => void };
  /** The page's own entries. */
  extra?: MenuExtra[];
}

const Ctx = createContext<(r: SongMenuRequest) => void>(() => {});

/** Opens the song menu. */
export const useSongMenu = () => useContext(Ctx);

/** The three dots. Presses stay with them, so the row doesn't play or get dragged. */
export function MenuDots({ onOpen, className, label = "More for this song", size = isPhone ? 44 : 28 }: {
  onOpen: (at: { x: number; y: number }) => void; className?: string; label?: string; size?: number;
}) {
  return (
    <IconButton className={className} aria-label={label} aria-haspopup="menu"
      onClick={(e: MouseEvent<HTMLElement>) => {
        e.stopPropagation();
        const r = e.currentTarget.getBoundingClientRect();
        onOpen({ x: r.right, y: r.bottom });
      }}
      onDoubleClick={(e) => e.stopPropagation()}
      sx={{ width: size, height: size, p: 0, flexShrink: 0, color: "text.secondary" }}>
      <MoreVertIcon sx={{ fontSize: 20 }} />
    </IconButton>
  );
}

/** What all of `list` share, or null. */
function shared<T>(list: Track[], of: (t: Track) => T): T | null {
  if (!list.length) return null;
  const v = of(list[0]);
  return list.every((t) => of(t) === v) ? v : null;
}

export function SongMenuProvider({ goTo, notify, back, children }: {
  goTo: (to: LibraryPlace) => void;
  notify: Notify;
  /** Phone Back: set to close whatever is open here (false when nothing is). */
  back?: MutableRefObject<() => boolean>;
  children: ReactNode;
}) {
  const player = usePlayer();
  const offline = useOffline();
  const [menu, setMenu] = useState<SongMenuRequest | null>(null);
  const [lists, setLists] = useState<{ x: number; y: number; rels: string[]; lists: PlaylistInfo[] } | null>(null);
  const [newList, setNewList] = useState<string[] | null>(null);
  const open = useCallback((r: SongMenuRequest) => setMenu(r), []);

  if (back) back.current = () => {
    if (!menu && !lists && !newList) return false;
    setMenu(null);
    setLists(null);
    setNewList(null);
    return true;
  };

  const songs = useMemo(() => (menu?.rels ?? []).map((r) => player.byRel.get(r)).filter((t): t is Track => !!t), [menu, player.byRel]);
  const n = menu?.rels.length ?? 0;
  const one = n === 1 ? songs[0] : undefined;
  const what = one ? `"${one.title}"` : n === 1 ? "The song" : `${n.toLocaleString()} songs`;
  const album = useMemo(() => shared(songs, albumKey), [songs]);
  const artist = useMemo(() => shared(songs, (t) => fold(artistOf(t))), [songs]);
  const folder = useMemo(() => shared(songs, (t) => folderOf(t.rel)), [songs]);

  const run = (f: () => void) => () => { setMenu(null); f(); };
  const enqueue = (place: "next" | "end") => run(async () => {
    if (!menu || !(await player.enqueue(menu.rels, place))) return;
    notify(place === "end" ? `${what} added to the queue.` : `${what} ${n === 1 ? "plays" : "play"} next.`, "success");
  });
  const item = (key: string, icon: ReactNode, label: string, onClick: () => void) => (
    <MenuItem key={key} onClick={onClick}><ListItemIcon>{icon}</ListItemIcon>{label}</MenuItem>
  );
  const added = (name: string, count: number) => {
    window.dispatchEvent(new Event(PLAYLISTS_CHANGED));
    notify(count === 0 ? `Already in "${name}".` : `Added ${count === 1 ? "1 song" : `${count.toLocaleString()} songs`} to "${name}".`, "success");
  };

  const queue = menu && n > 0 ? [
    (!menu.inQueue || menu.inQueue.play) && item("play", <PlayArrowIcon fontSize="small" />, n > 1 ? `Play ${n.toLocaleString()} songs` : "Play",
      run(menu.inQueue?.play ?? (() => player.play(menu.rels, 0)))),
    (!menu.inQueue || menu.inQueue.next) && item("next", <QueuePlayNextIcon fontSize="small" />, "Play next", menu.inQueue?.next ? run(menu.inQueue.next) : enqueue("next")),
    !menu.inQueue && item("end", <AddToQueueIcon fontSize="small" />, "Add to queue", enqueue("end")),
    item("list", <PlaylistAddIcon fontSize="small" />, "Add to playlist…", run(async () => {
      try {
        setLists({ x: menu.x, y: menu.y, rels: menu.rels, lists: await api.playlistsList() });
      } catch (e) {
        notify(String(e), "error");
      }
    })),
    offline.enabled && (() => {
      const kept = menu.rels.every((r) => offline.kept.has(r));
      return item("keep", kept ? <DownloadDoneIcon fontSize="small" /> : <DownloadIcon fontSize="small" />, kept ? "Remove download" : "Download",
        run(() => { offline.keep(menu.rels, !kept).catch((e) => notify(String(e), "error")); }));
    })(),
  ].filter(Boolean) : [];
  const first = songs[0];
  const places = menu && first ? [
    album !== null && first.album && menu.here !== "album" && item("album", <AlbumIcon fontSize="small" />, "Go to album",
      run(() => goTo({ view: "songs", filter: { kind: "album", value: album, label: `Album: ${first.album}` }, rel: first.rel }))),
    artist && item("artist", <PersonIcon fontSize="small" />, "Go to artist",
      run(() => goTo({ view: "albums", filter: { kind: "artist", value: artist, label: `Artist: ${artistOf(first)}` }, rel: first.rel }))),
    folder !== null && menu.here !== "folder" && item("folder", <FolderIcon fontSize="small" />, "Go to folder",
      run(() => goTo({ view: "folders", filter: null, folder, rel: first.rel }))),
  ].filter(Boolean) : [];
  const extra = (menu?.extra ?? []).map((x) => item(x.label, x.icon, x.label, run(x.run)));
  // Groups with a line between them.
  const groups = [queue, places, extra].filter((g) => g.length > 0);

  return (
    <Ctx.Provider value={open}>
      {children}
      <Menu open={!!menu} onClose={() => setMenu(null)} anchorReference="anchorPosition" anchorPosition={menu ? { top: menu.y, left: menu.x } : undefined}
        // Closing it on the way to another page must not scroll back to the row.
        disableRestoreFocus slotProps={{ paper: { sx: { maxWidth: 320 } } }} MenuListProps={{ dense: !isPhone }}>
        <Box component="li" role="presentation" sx={{ px: 2, pt: 0.5, pb: 1, minWidth: 0 }}>
          <Typography variant="body2" noWrap sx={{ fontWeight: 700 }}>{menu?.title ?? one?.title ?? `${n.toLocaleString()} ${n === 1 ? "song" : "songs"}`}</Typography>
          {one && <Typography variant="caption" noWrap component="div" color="text.secondary">{one.artist}</Typography>}
        </Box>
        {groups.flatMap((g, i) => [<Divider key={`line${i}`} />, ...g])}
        {songs.length > 0 && <Divider />}
        {songs.length > 0 && (
          <Box component="li" sx={{ px: 2, py: 1, display: "flex", alignItems: "center" }}>
            <Typography variant="body2" sx={{ mr: 1.5 }}>Rate</Typography>
            <Stars value={one?.rating ?? 0} size={isPhone ? 28 : 20} onChange={(v) => { if (menu) player.rate(menu.rels, v); setMenu(null); }} />
          </Box>
        )}
      </Menu>

      <Menu open={!!lists} onClose={() => setLists(null)} anchorReference="anchorPosition" anchorPosition={lists ? { top: lists.y, left: lists.x } : undefined}
        disableRestoreFocus slotProps={{ paper: { sx: { maxHeight: 420 } } }}>
        <MenuItem onClick={() => { if (lists) setNewList(lists.rels); setLists(null); }}>
          <ListItemIcon><PlaylistAddIcon fontSize="small" /></ListItemIcon>New playlist…
        </MenuItem>
        {lists && lists.lists.length > 0 && <Divider />}
        {lists?.lists.map((p) => (
          <MenuItem key={p.id} onClick={async () => {
            const { rels } = lists;
            setLists(null);
            try {
              added(p.name, await api.playlistAdd(p.id, rels));
            } catch (e) {
              notify(String(e), "error");
            }
          }}>{p.name}</MenuItem>
        ))}
      </Menu>

      {newList && (
        <NameDialog title="New playlist" initial="" onClose={() => setNewList(null)} onSubmit={async (name) => {
          const p = await api.playlistCreate(name, newList);
          setNewList(null);
          added(p.name, p.songs);
        }} />
      )}
    </Ctx.Provider>
  );
}

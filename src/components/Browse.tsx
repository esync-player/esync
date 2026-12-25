import { isPhone } from "../platform";
import { useEffect, useMemo, useRef, useState } from "react";
import { Box, IconButton, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import AlbumIcon from "@mui/icons-material/Album";
import FolderIcon from "@mui/icons-material/FolderRounded";
import MusicNoteIcon from "@mui/icons-material/MusicNoteRounded";
import ShuffleIcon from "@mui/icons-material/ShuffleRounded";
import BedtimeIcon from "@mui/icons-material/BedtimeRounded";
import ArrowUpwardIcon from "@mui/icons-material/ArrowUpwardRounded";
import { api, formatTime } from "../api";
import { MenuDots } from "./SongMenu";
import { SMALL_R } from "../phone/look";

export interface Album {
  key: string;
  title: string;
  artist: string;
  year: number | null;
  rels: string[];
}

export interface Group {
  name: string;
  albums: number;
  songs: number;
}

const artCache = new Map<string, string | null>();
const pending = new Map<string, Promise<string | null>>();

function loadArt(rel: string, size: number): Promise<string | null> {
  const k = `${size}:${rel}`;
  if (artCache.has(k)) return Promise.resolve(artCache.get(k) ?? null);
  let p = pending.get(k);
  if (!p) {
    p = api.trackArt(rel, size).catch(() => null).then((v) => {
      artCache.set(k, v);
      pending.delete(k);
      return v;
    });
    pending.set(k, p);
  }
  return p;
}

/** Forget cached covers (after a rescan, covers may have been added). */
export function clearArtCache() {
  artCache.clear();
}

export function Cover({ rel, size, px }: { rel: string; size: number; px: number | string }) {
  const k = `${size}:${rel}`;
  const [url, setUrl] = useState<string | null | undefined>(artCache.has(k) ? artCache.get(k) : undefined);
  useEffect(() => {
    let live = true;
    if (artCache.has(k)) setUrl(artCache.get(k));
    else {
      setUrl(undefined);
      // Wait a moment so fast scrolling doesn't load every cover it passes.
      const id = setTimeout(() => loadArt(rel, size).then((v) => live && setUrl(v)), 120);
      return () => {
        live = false;
        clearTimeout(id);
      };
    }
    return () => {
      live = false;
    };
  }, [k, rel, size]);
  return (
    <Box sx={{ width: px, height: typeof px === "number" ? px : undefined, aspectRatio: "1", borderRadius: isPhone ? 2 : SMALL_R, overflow: "hidden", bgcolor: "action.hover", display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
      {url ? <img src={url} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <AlbumIcon sx={{ fontSize: typeof px === "number" ? px / 2.5 : 40, color: "text.disabled" }} />}
    </Box>
  );
}

function useSize(ref: React.RefObject<HTMLElement>) {
  const [size, setSize] = useState({ w: 800, h: 600 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => { if (el.clientHeight) setSize({ w: el.clientWidth, h: el.clientHeight }); });
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);
  return size;
}

const CARD = 176;
const GAP = 20;

/** Album covers in a grid. Only the rows on screen are drawn. */
export function AlbumGrid({ albums, onOpen, onPlay, onMenu }: {
  albums: Album[]; onOpen: (a: Album) => void; onPlay: (a: Album) => void;
  /** Right-click (or press and hold on the phone): Play next, Add to queue… */
  onMenu?: (a: Album, x: number, y: number) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const { w, h } = useSize(ref);
  const [top, setTop] = useState(0);
  // A phone fits two (or three) covers across, sized to fill the width.
  const cols = isPhone ? Math.max(2, Math.floor((w - 16 + GAP) / (150 + GAP))) : Math.max(1, Math.floor((w - 16 + GAP) / (CARD + GAP)));
  const card = isPhone ? Math.max(100, Math.floor((w - 16 - GAP * (cols - 1)) / cols)) : CARD;
  const CARD_H = card + 56;
  const rows = Math.ceil(albums.length / cols);
  const rowH = CARD_H + GAP;
  const first = Math.max(0, Math.floor(top / rowH) - 2);
  const last = Math.min(rows, Math.ceil((top + h) / rowH) + 2);
  const shown: { a: Album; r: number; c: number }[] = [];
  for (let r = first; r < last; r++) {
    for (let c = 0; c < cols; c++) {
      const a = albums[r * cols + c];
      if (a) shown.push({ a, r, c });
    }
  }
  return (
    <Box ref={ref} onScroll={(e) => setTop(e.currentTarget.scrollTop)} sx={{ flex: 1, minHeight: 0, overflow: "auto" }}>
      <Box sx={{ position: "relative", height: rows * rowH, mx: 1 }}>
        {shown.map(({ a, r, c }) => (
          <Box key={a.key} onClick={() => onOpen(a)} onDoubleClick={() => onPlay(a)}
            onContextMenu={onMenu ? (e) => { e.preventDefault(); onMenu(a, e.clientX, e.clientY); } : undefined}
            sx={{
              position: "absolute", top: r * rowH + 8, left: c * (card + GAP), width: card, cursor: "pointer",
              "&:hover .play": { opacity: 1 },
            }}>
            <Box sx={{ position: "relative" }}>
              <Cover rel={a.rels[0]} size={256} px={card} />
              <IconButton className="play" aria-label={`Play ${a.title}`} onClick={(e) => { e.stopPropagation(); onPlay(a); }}
                sx={{ position: "absolute", right: 8, bottom: 8, opacity: isPhone ? 1 : 0, transition: "opacity .15s", bgcolor: "primary.main", color: "primary.contrastText", "&:hover": { bgcolor: "primary.dark" } }}>
                <PlayArrowIcon />
              </IconButton>
            </Box>
            <Box sx={{ display: "flex", alignItems: "center", mt: 0.75 }}>
              <Box sx={{ flex: 1, minWidth: 0 }}>
                <Typography variant="body2" noWrap sx={{ fontWeight: 600 }} title={a.title}>{a.title || "Unknown album"}</Typography>
                <Typography variant="caption" noWrap component="div" color="text.secondary" title={a.artist}>
                  {a.artist || "Unknown artist"}{a.year ? ` · ${a.year}` : ""}
                </Typography>
              </Box>
              {onMenu && <MenuDots label="More for this album" size={isPhone ? 40 : 28} onOpen={({ x, y }) => onMenu(a, x, y)} />}
            </Box>
          </Box>
        ))}
      </Box>
    </Box>
  );
}

const ROW = 44;

/** Artists or genres, with album and song counts. */
export function GroupList({ groups, onOpen }: { groups: Group[]; onOpen: (g: Group) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const { h } = useSize(ref);
  const [top, setTop] = useState(0);
  const first = Math.max(0, Math.floor(top / ROW) - 10);
  const last = Math.min(groups.length, Math.ceil((top + h) / ROW) + 10);
  return (
    <Box ref={ref} onScroll={(e) => setTop(e.currentTarget.scrollTop)} sx={{ flex: 1, minHeight: 0, overflow: "auto", bgcolor: "background.paper", borderRadius: 3 }}>
      <Box sx={{ position: "relative", height: groups.length * ROW }}>
        {groups.slice(first, last).map((g, k) => (
          <Box key={g.name} onClick={() => onOpen(g)}
            sx={{ position: "absolute", top: (first + k) * ROW, left: 0, right: 0, height: ROW, px: 2, display: "flex", alignItems: "center", gap: 2, cursor: "pointer", "&:hover": { bgcolor: "action.hover" } }}>
            <Typography noWrap sx={{ flex: 1 }}>{g.name || "Unknown"}</Typography>
            <Typography variant="body2" color="text.secondary" sx={{ flexShrink: 0 }}>
              {g.albums.toLocaleString()} {g.albums === 1 ? "album" : "albums"} · {g.songs.toLocaleString()} {g.songs === 1 ? "song" : "songs"}
            </Typography>
          </Box>
        ))}
      </Box>
    </Box>
  );
}

const natural = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

export interface FolderSong {
  rel: string;
  title: string;
  artist: string;
  duration_ms: number;
}

/**
 * The music folder as it is on the drive: folders first, then the songs in
 * this folder in file-name order (which is track order for a tidy library).
 * `folder` is a path like "Artist/Album" ("" is the top).
 */
export function FolderBrowser({ songs, folder, onFolder, onPlay, onMenu, playingRel, sleepFolders, found }: {
  songs: FolderSong[];
  folder: string;
  onFolder: (f: string) => void;
  /** Play `rels` from `start` (null shuffles). */
  onPlay: (rels: string[], start: number | null) => void;
  /** `folder` is set when the menu is for a folder, not a song. */
  onMenu?: (rels: string[], x: number, y: number, folder?: string) => void;
  playingRel?: string | null;
  /** Folders of sleep sounds, marked with a moon. */
  sleepFolders?: string[];
  /** The song someone came here for: scrolled to and marked. */
  found?: string | null;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const { h } = useSize(ref);
  const [top, setTop] = useState(0);
  useEffect(() => {
    setTop(0);
    if (ref.current) ref.current.scrollTop = 0;
  }, [folder]);

  const { subfolders, here, all } = useMemo(() => {
    const prefix = folder ? `${folder}/` : "";
    const lower = prefix.toLowerCase();
    const subs = new Map<string, { name: string; songs: number }>();
    const here: FolderSong[] = [];
    const all: FolderSong[] = [];
    for (const s of songs) {
      if (prefix && s.rel.slice(0, prefix.length).toLowerCase() !== lower) continue;
      all.push(s);
      const rest = s.rel.slice(prefix.length);
      const slash = rest.indexOf("/");
      if (slash < 0) here.push(s);
      else {
        const name = rest.slice(0, slash);
        const k = name.toLowerCase();
        const g = subs.get(k);
        if (g) g.songs++;
        else subs.set(k, { name, songs: 1 });
      }
    }
    const byFile = (a: FolderSong, b: FolderSong) => natural.compare(a.rel, b.rel);
    here.sort(byFile);
    all.sort(byFile);
    return { subfolders: [...subs.values()].sort((a, b) => natural.compare(a.name, b.name)), here, all };
  }, [songs, folder]);

  const rows = subfolders.length + here.length;
  const foundAt = found ? here.findIndex((s) => s.rel === found) : -1;
  useEffect(() => {
    // Below the list's own "back to the top" for a new folder.
    if (foundAt >= 0 && ref.current) ref.current.scrollTop = Math.max(0, (subfolders.length + foundAt) * FROW - ref.current.clientHeight / 3);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [found, foundAt, folder]);
  const first = Math.max(0, Math.floor(top / FROW) - 10);
  const last = Math.min(rows, Math.ceil((top + h) / FROW) + 10);
  const parts = folder ? folder.split("/") : [];

  return (
    <Box sx={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column", gap: 1 }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 0.5, minWidth: 0 }}>
        <IconButton aria-label="Up a folder" disabled={!folder} onClick={() => onFolder(parts.slice(0, -1).join("/"))}><ArrowUpwardIcon /></IconButton>
        <Typography noWrap sx={{ flex: 1, minWidth: 0, direction: "rtl", textAlign: "left" }} title={folder || "Music"}>
          {/* rtl keeps the end of a long path in view */}
          <bdi>{["Music", ...parts].join(" › ")}</bdi>
        </Typography>
        <IconButton aria-label="Shuffle this folder" disabled={!all.length} onClick={() => onPlay(all.map((s) => s.rel), null)}><ShuffleIcon /></IconButton>
        <IconButton aria-label="Play this folder" disabled={!all.length} color="primary" onClick={() => onPlay(all.map((s) => s.rel), 0)}><PlayArrowIcon /></IconButton>
      </Box>
      <Box ref={ref} onScroll={(e) => setTop(e.currentTarget.scrollTop)} sx={{ flex: 1, minHeight: 0, overflow: "auto", bgcolor: "background.paper", borderRadius: 3 }}>
        {!rows && <Typography color="text.secondary" sx={{ p: 2 }}>Nothing here.</Typography>}
        <Box sx={{ position: "relative", height: rows * FROW }}>
          {Array.from({ length: Math.max(0, last - first) }, (_, k) => first + k).map((i) => {
            if (i < subfolders.length) {
              const f = subfolders[i];
              const path = folder ? `${folder}/${f.name}` : f.name;
              const rels = () => all.filter((s) => s.rel.toLowerCase().startsWith(`${path.toLowerCase()}/`)).map((s) => s.rel);
              return (
                <Box key={`d:${f.name}`} onClick={() => onFolder(path)}
                  onContextMenu={onMenu ? (e) => { e.preventDefault(); onMenu(rels(), e.clientX, e.clientY, path); } : undefined}
                  sx={{ position: "absolute", top: i * FROW, left: 0, right: 0, height: FROW, pl: 2, pr: 0.5, display: "flex", alignItems: "center", gap: isPhone ? 1 : 2, cursor: "pointer", userSelect: "none", WebkitTouchCallout: "none", "&:hover": { bgcolor: "action.hover" } }}>
                  <FolderIcon sx={{ color: "text.secondary" }} />
                  <Typography noWrap sx={{ flex: 1 }}>{f.name}</Typography>
                  {sleepFolders?.some((x) => x.toLowerCase() === path.toLowerCase()) && <BedtimeIcon titleAccess="Sleep sounds: plays aren't counted" fontSize="small" sx={{ color: "text.secondary" }} />}
                  <Typography variant="body2" color="text.secondary" sx={{ flexShrink: 0 }}>{f.songs.toLocaleString()}</Typography>
                  {onMenu && <MenuDots label="More for this folder" onOpen={({ x, y }) => onMenu(rels(), x, y, path)} />}
                </Box>
              );
            }
            const k = i - subfolders.length;
            const s = here[k];
            const playing = playingRel === s.rel;
            const file = s.rel.slice(s.rel.lastIndexOf("/") + 1);
            return (
              <Box key={s.rel} onClick={() => onPlay(here.map((x) => x.rel), k)}
                onContextMenu={onMenu ? (e) => { e.preventDefault(); onMenu([s.rel], e.clientX, e.clientY); } : undefined}
                sx={{ position: "absolute", top: i * FROW, left: 0, right: 0, height: FROW, pl: 2, pr: 0.5, display: "flex", alignItems: "center", gap: isPhone ? 1 : 2, cursor: "pointer", userSelect: "none", WebkitTouchCallout: "none", color: playing ? "primary.main" : "text.primary", bgcolor: found === s.rel ? "action.selected" : undefined, "&:hover": { bgcolor: "action.hover" } }}>
                <MusicNoteIcon sx={{ color: playing ? "primary.main" : "text.disabled" }} />
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography variant="body2" noWrap sx={{ fontWeight: playing ? 700 : 500 }}>{s.title || file}</Typography>
                  <Typography variant="caption" noWrap component="div" color={playing ? "inherit" : "text.secondary"}>{file}</Typography>
                </Box>
                <Typography variant="body2" color="text.secondary" sx={{ flexShrink: 0, fontVariantNumeric: "tabular-nums" }}>
                  {s.duration_ms ? formatTime(s.duration_ms) : ""}
                </Typography>
                {onMenu && <MenuDots onOpen={({ x, y }) => onMenu([s.rel], x, y)} />}
              </Box>
            );
          })}
        </Box>
      </Box>
    </Box>
  );
}

const FROW = isPhone ? 60 : 44;

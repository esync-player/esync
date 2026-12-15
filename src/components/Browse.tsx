import { isPhone } from "../platform";
import { useEffect, useRef, useState } from "react";
import { Box, IconButton, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import AlbumIcon from "@mui/icons-material/Album";
import { api } from "../api";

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

export function Cover({ rel, size, px }: { rel: string; size: number; px: number }) {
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
    <Box sx={{ width: px, height: px, borderRadius: 2, overflow: "hidden", bgcolor: "action.hover", display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
      {url ? <img src={url} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <AlbumIcon sx={{ fontSize: px / 2.5, color: "text.disabled" }} />}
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
export function AlbumGrid({ albums, onOpen, onPlay }: { albums: Album[]; onOpen: (a: Album) => void; onPlay: (a: Album) => void }) {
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
            <Typography variant="body2" noWrap sx={{ mt: 1, fontWeight: 600 }} title={a.title}>{a.title || "Unknown album"}</Typography>
            <Typography variant="caption" noWrap component="div" color="text.secondary" title={a.artist}>
              {a.artist || "Unknown artist"}{a.year ? ` · ${a.year}` : ""}
            </Typography>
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

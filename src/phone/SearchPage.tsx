// Search, a page of its own (no search bar across every page). Wider grids on a tablet or the computer.
import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { Box, ButtonBase, InputBase, Stack, Typography } from "@mui/material";
import SearchIcon from "@mui/icons-material/SearchRounded";
import CloseIcon from "@mui/icons-material/CloseRounded";
import PersonIcon from "@mui/icons-material/PersonRounded";
import { Track } from "../api";
import { MenuDots, useSongMenu } from "../components/SongMenu";
import { usePlayer } from "../player/PlayerContext";
import { Cover } from "../components/Browse";
import { albumKey, artistOf, Filter, fold, View } from "../pages/LibraryPage";
import { DISPLAY, ink, kicker, pageTitle, scrim, sectionTitle } from "./look";
import { useWide } from "./wide";
import { canFillIpod } from "../platform";

const RECENT_KEY = "esync.phone.searches";

function loadRecent(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT_KEY) || "[]");
    return Array.isArray(v) ? v.filter((x) => typeof x === "string").slice(0, 8) : [];
  } catch {
    return [];
  }
}

export type LibrarySection = View | "playlists" | "dj" | "podcasts" | "ipod";

const BROWSE: { label: string; sub: string; to: LibrarySection }[] = [
  { label: "Folders", sub: "Your drive, as it is on disk", to: "folders" },
  { label: "Albums", sub: "Every album, by artist", to: "albums" },
  { label: "Artists", sub: "A to Z", to: "artists" },
  { label: "Genres", sub: "From your tags", to: "genres" },
  { label: "Playlists", sub: "Yours and the smart ones", to: "playlists" },
  { label: "DJ", sub: "Shows and stations", to: "dj" },
  { label: "Podcasts", sub: "NPR, BBC and more", to: "podcasts" },
  { label: "Songs", sub: "Everything, with Play all", to: "songs" },
  ...(canFillIpod ? [{ label: "iPod", sub: "Copy music to it by USB", to: "ipod" as const }] : []),
];

export default function SearchPage({ active, openLibrary }: {
  active: boolean;
  /** Show a Library section, optionally narrowed to an artist or album. */
  openLibrary: (section: LibrarySection, filter?: Filter) => void;
}) {
  const player = usePlayer();
  const { tracks, tracksVersion } = player;
  const songMenu = useSongMenu();
  const [q, setQ] = useState("");
  const deferredQ = useDeferredValue(q);
  const [recent, setRecent] = useState<string[]>(loadRecent);
  const input = useRef<HTMLInputElement>(null);

  // The keyboard comes up when the tab is opened.
  useEffect(() => {
    if (active) window.setTimeout(() => input.current?.focus(), 150);
  }, [active]);

  const folded = useMemo(
    () =>
      tracks.map((t) => {
        const artist = artistOf(t);
        const artistFold = fold(artist);
        return {
          haystack: fold(`${t.title} ${t.artist} ${t.album_artist} ${t.album} ${t.genre} ${t.year ?? ""}`),
          artist,
          artistFold,
          artistAndAlbumFold: fold(`${artist} ${t.album}`),
          albumKey: albumKey(t),
        };
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [tracksVersion]
  );

  const results = useMemo(() => {
    const words = fold(deferredQ).split(/\s+/).filter(Boolean);
    if (!words.length) return null;
    const songs: Track[] = [];
    const artists = new Map<string, string>();
    const albums = new Map<string, Track>();
    for (let i = 0; i < tracks.length; i++) {
      const f = folded[i];
      if (!f || !words.every((w) => f.haystack.includes(w))) continue;
      if (songs.length < 60) songs.push(tracks[i]);
      if (f.artist && artists.size < 5 && !artists.has(f.artistFold) && words.every((w) => f.artistFold.includes(w))) {
        artists.set(f.artistFold, f.artist);
      }
      if (tracks[i].album && albums.size < 6 && !albums.has(f.albumKey) && words.every((w) => f.artistAndAlbumFold.includes(w))) {
        albums.set(f.albumKey, tracks[i]);
      }
      if (songs.length >= 60 && artists.size >= 5 && albums.size >= 6) break;
    }
    return { songs, artists: [...artists.entries()], albums: [...albums.entries()] };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [deferredQ, tracksVersion, folded]);

  const remember = () => {
    const v = q.trim();
    if (!v) return;
    const next = [v, ...recent.filter((r) => r.toLowerCase() !== v.toLowerCase())].slice(0, 8);
    setRecent(next);
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    } catch {
      // not kept
    }
  };

  const wide = useWide();

  return (
    <Stack spacing={2} sx={wide ? { px: 4, pt: 4, pb: 5, maxWidth: 1200 } : { px: 2, pt: 2.5, pb: 3 }}>
      <Typography component="h1" sx={{ ...pageTitle, ...(wide ? { fontSize: 44, letterSpacing: "-1.4px" } : {}) }}>Search</Typography>
      <Stack direction="row" alignItems="center" spacing={1.25} sx={{ height: wide ? 56 : 48, px: 1.5, border: "1px solid", borderColor: ink(0.35), bgcolor: scrim(0.55), maxWidth: wide ? 720 : undefined,
        "&:focus-within": { borderColor: "primary.main" } }}>
        <SearchIcon sx={{ color: "primary.main" }} />
        <InputBase inputRef={input} value={q} onChange={(e) => setQ(e.target.value)} placeholder="Songs, artists, albums"
          inputProps={{ "aria-label": "Search your library", enterKeyHint: "search" }}
          onKeyDown={(e) => { if (e.key === "Enter") { remember(); (e.target as HTMLInputElement).blur(); } }}
          sx={{ flex: 1, fontSize: wide ? 17 : 15 }} />
        {q && <ButtonBase aria-label="Clear" onClick={() => { setQ(""); input.current?.focus(); }} sx={{ width: 40, height: 40 }}><CloseIcon fontSize="small" /></ButtonBase>}
      </Stack>

      {!results && (
        <>
          {recent.length > 0 && (
            <Stack spacing={1}>
              <Typography sx={kicker}>Recent</Typography>
              <Stack direction="row" flexWrap="wrap" useFlexGap gap={0.75}>
                {recent.map((r) => (
                  <ButtonBase key={r} onClick={() => setQ(r)} sx={{ height: 36, px: 1.5, bgcolor: ink(0.08), fontSize: 13 }}>{r}</ButtonBase>
                ))}
              </Stack>
            </Stack>
          )}
          <Stack spacing={1}>
            <Typography sx={kicker}>Browse</Typography>
            <Box sx={{ display: "grid", gridTemplateColumns: wide ? "repeat(4, minmax(0, 1fr))" : "repeat(2, minmax(0, 1fr))", gap: 1 }}>
              {BROWSE.map((b, i) => (
                <ButtonBase key={b.label} onClick={() => openLibrary(b.to)}
                  sx={{ height: wide ? 84 : 64, px: wide ? 2 : 1.5, display: "flex", flexDirection: "column", alignItems: "flex-start", justifyContent: "center", gap: 0.25, textAlign: "left",
                    bgcolor: "background.paper", borderLeft: "3px solid", borderColor: i % 3 === 0 ? "primary.main" : i % 3 === 1 ? "text.primary" : "#9A9CA3" }}>
                  <Typography sx={{ fontFamily: DISPLAY, fontWeight: 600, fontSize: 16 }}>{b.label}</Typography>
                  <Typography variant="caption" color="text.secondary">{b.sub}</Typography>
                </ButtonBase>
              ))}
            </Box>
          </Stack>
        </>
      )}

      {results && (
        <>
          {results.artists.length > 0 && (
            <Stack spacing={0.5}>
              <Typography component="h2" sx={sectionTitle}>Artists</Typography>
              {results.artists.map(([k, name]) => (
                <ButtonBase key={k} onClick={() => { remember(); openLibrary("albums", { kind: "artist", value: k, label: `Artist: ${name}` }); }}
                  sx={{ height: 52, gap: 1.5, px: 1, justifyContent: "flex-start", bgcolor: "background.paper" }}>
                  <Box sx={{ width: 36, height: 36, borderRadius: "50%", bgcolor: "action.hover", display: "grid", placeItems: "center" }}><PersonIcon fontSize="small" /></Box>
                  <Typography sx={{ fontWeight: 600 }} noWrap>{name}</Typography>
                </ButtonBase>
              ))}
            </Stack>
          )}
          {results.albums.length > 0 && (
            <Stack spacing={1}>
              <Typography component="h2" sx={sectionTitle}>Albums</Typography>
              <Box sx={{ display: "grid", gridTemplateColumns: wide ? "repeat(6, minmax(0, 1fr))" : "repeat(3, minmax(0, 1fr))", gap: wide ? 2 : 1 }}>
                {results.albums.map(([k, t]) => (
                  <ButtonBase key={k} onClick={() => { remember(); openLibrary("songs", { kind: "album", value: k, label: `Album: ${t.album}` }); }}
                    sx={{ display: "flex", flexDirection: "column", alignItems: "stretch", gap: 0.5, textAlign: "left" }}>
                    <Cover rel={t.rel} size={256} px="100%" />
                    <Typography sx={{ fontSize: 12.5, fontWeight: 600 }} noWrap>{t.album}</Typography>
                    <Typography variant="caption" color="text.secondary" noWrap component="div">{artistOf(t)}</Typography>
                  </ButtonBase>
                ))}
              </Box>
            </Stack>
          )}
          <Stack spacing={0.5}>
            <Typography component="h2" sx={sectionTitle}>Songs</Typography>
            {results.songs.length === 0 && <Typography color="text.secondary">Nothing in your library matches "{q}".</Typography>}
            <Box sx={{ bgcolor: "background.paper" }}>
              {results.songs.map((t, i) => (
                <Box key={t.rel} onContextMenu={(e) => { e.preventDefault(); remember(); songMenu({ x: e.clientX, y: e.clientY, rels: [t.rel] }); }}
                  sx={{ display: "flex", alignItems: "center", userSelect: "none", WebkitTouchCallout: "none", borderBottom: 1, borderColor: "divider" }}>
                  <ButtonBase onClick={() => { remember(); player.play(results.songs.map((s) => s.rel), i); }}
                    sx={{ flex: 1, minWidth: 0, display: "flex", alignItems: "center", gap: 1.5, pl: 1.5, py: 1, justifyContent: "flex-start", textAlign: "left" }}>
                    <Cover rel={t.rel} size={160} px={44} />
                    <Box sx={{ flex: 1, minWidth: 0 }}>
                      <Typography variant="body2" noWrap sx={{ fontWeight: 600, color: t.rel === player.status?.rel ? "primary.main" : "text.primary" }}>{t.title}</Typography>
                      <Typography variant="caption" noWrap component="div" color="text.secondary">{t.artist} · {t.album}</Typography>
                    </Box>
                  </ButtonBase>
                  <MenuDots onOpen={(at) => { remember(); songMenu({ ...at, rels: [t.rel] }); }} />
                </Box>
              ))}
            </Box>
          </Stack>
        </>
      )}
    </Stack>
  );
}

// Home: what you've been into lately, the news, and the DJ. One column on
// the phone; on a tablet or the computer the cards pair up side by side and
// the album shelves widen.
import { useEffect, useMemo, useState } from "react";
import { Box, Button, ButtonBase, CircularProgress, Stack, Typography } from "@mui/material";
import PlayArrowIcon from "@mui/icons-material/PlayArrowRounded";
import StarIcon from "@mui/icons-material/StarRounded";
import { api, formatTime, PodcastsView, Track } from "../api";
import { MenuDots, useSongMenu } from "../components/SongMenu";
import { usePlayer, usePlayerClock } from "../player/PlayerContext";
import { Cover } from "../components/Browse";
import { albumKey, artistOf } from "../pages/LibraryPage";
import type { Notify } from "../App";
import { startDj } from "./dj";
import { PhoneCheckNotice } from "./PhoneCheck";
import { isPhone } from "../platform";
import { CARD_R, DISPLAY, ink, kicker, MONO, pageTitle, sectionTitle, SMALL_R } from "./look";
import { useWide } from "./wide";

interface AlbumTile {
  key: string;
  title: string;
  artist: string;
  rels: string[];
}

function partOfDay(d: Date): string {
  const h = d.getHours();
  return h < 5 ? "late night" : h < 12 ? "morning" : h < 17 ? "afternoon" : h < 22 ? "evening" : "late night";
}

/** The albums (in order of first appearance) the given songs belong to. */
function albumsOf(rels: string[], byLower: Map<string, Track>, albumSongs: Map<string, string[]>, max: number): AlbumTile[] {
  const out: AlbumTile[] = [];
  const seen = new Set<string>();
  for (const r of rels) {
    const t = byLower.get(r.toLowerCase());
    if (!t || !t.album) continue;
    const k = albumKey(t);
    if (seen.has(k)) continue;
    seen.add(k);
    out.push({ key: k, title: t.album, artist: artistOf(t), rels: albumSongs.get(k) ?? [t.rel] });
    if (out.length >= max) break;
  }
  return out;
}

export default function HomePage({ active, djOn, notify, openDj, openSettings }: { active: boolean; djOn: boolean; notify: Notify; openDj: () => void; openSettings: () => void }) {
  const player = usePlayer();
  const { tracks, tracksVersion, status } = player;
  const songMenu = useSongMenu();
  const [feed, setFeed] = useState<{ recent: [string, number][]; rated: [string, number, number][] } | null>(null);
  const [pods, setPods] = useState<PodcastsView | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  // Fresh each time Home comes back into view.
  useEffect(() => {
    if (!active) return;
    api.homeFeed().then(setFeed).catch(() => {});
    api.podcasts(false).then(setPods).catch(() => {});
  }, [active]);
  useEffect(() => {
    const un = api.onPodcasts(() => api.podcasts(false).then(setPods).catch(() => {}));
    return () => { un.then((f) => f()); };
  }, []);

  const byLower = useMemo(() => new Map(tracks.map((t) => [t.rel.toLowerCase(), t])),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [tracksVersion]);
  // Every album's songs, in shelf order.
  const albumSongs = useMemo(() => {
    const m = new Map<string, string[]>();
    for (const t of tracks) {
      if (!t.album) continue;
      const k = albumKey(t);
      const a = m.get(k);
      if (a) a.push(t.rel);
      else m.set(k, [t.rel]);
    }
    return m;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tracksVersion]);

  const recentAlbums = useMemo(() => albumsOf(feed?.recent.map(([r]) => r) ?? [], byLower, albumSongs, 6), [feed, byLower, albumSongs]);
  const freshAlbums = useMemo(() => {
    const newest = [...tracks].sort((a, b) => b.added - a.added).slice(0, 400).map((t) => t.rel);
    return albumsOf(newest, byLower, albumSongs, 6);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tracksVersion, byLower, albumSongs]);
  const rated = useMemo(() => (feed?.rated ?? []).map(([r]) => byLower.get(r.toLowerCase())).filter((t): t is Track => !!t).slice(0, 5), [feed, byLower]);

  const run = async (key: string, f: () => Promise<unknown>) => {
    setBusy(key);
    try {
      await f();
    } catch (e) {
      notify(String(e instanceof Error ? e.message : e), "error");
    } finally {
      setBusy(null);
    }
  };

  // Continue listening: the paused song, then podcast episodes part-way through.
  const cur = status?.rel ? player.byRel.get(status.rel) : undefined;
  const paused = status?.state === "paused" && !!status.path;
  const halfHeard = (pods?.shows ?? []).flatMap((s) => s.episodes.filter((e) => e.pos_ms > 0 && !e.played && e.downloaded).slice(0, 1).map((e) => ({ show: s, ep: e }))).slice(0, 2);
  const now = new Date();
  const wide = useWide();
  // Wide: two columns. Headings and shelves span both; the cards pair up
  // DJ beside the news, then continue listening beside your top rated.
  const span = { gridColumn: "1 / -1" };
  const at = (n: number) => (wide ? { order: n } : {});

  return (
    <Box sx={wide
      ? { display: "grid", gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: 3, alignItems: "start", px: 4, pt: 4, pb: 5, maxWidth: 1360 }
      : { display: "flex", flexDirection: "column", gap: 2.75, px: 2, pt: 2.5, pb: 3 }}>
      <Box sx={{ ...span, order: 0 }}>
        <Typography sx={kicker}>{now.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })} · {partOfDay(now)}</Typography>
        <Typography component="h1" sx={{ ...pageTitle, mt: 0.75, ...(wide ? { fontSize: 44, letterSpacing: "-1.4px" } : {}) }}>Your rotation</Typography>
      </Box>

      <Box sx={{ ...span, order: 0, "&:empty": { display: "none" } }}><PhoneCheckNotice openSettings={openSettings} /></Box>

      {/* Start the DJ */}
      <ButtonBase onClick={() => (djOn ? openDj() : run("dj", () => startDj()))} disabled={busy === "dj"}
        sx={{ position: "relative", overflow: "hidden", display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 0.75, p: wide ? 3.5 : 2.5, textAlign: "left", bgcolor: "var(--acc, #D90429)", color: "var(--onacc, #fff)", borderRadius: CARD_R, backgroundImage: "var(--texc, none)", outline: "var(--sewn, none)", outlineOffset: "-9px",
          ...at(1), ...(wide && !(pods && pods.shows.length > 0) ? span : {}), ...(wide ? { minHeight: 268, justifyContent: "flex-end" } : {}) }}>
        <Box aria-hidden sx={{ position: "absolute", right: -20, top: wide ? -50 : -34, fontFamily: DISPLAY, fontWeight: 700, fontSize: wide ? 230 : 150, lineHeight: 1, color: "rgba(10,10,12,.18)" }}>DJ</Box>
        <Typography sx={{ fontFamily: MONO, fontSize: 11, letterSpacing: "1.5px" }}>AI DJ · YOUR LIBRARY ONLY</Typography>
        <Typography sx={{ fontFamily: DISPLAY, fontWeight: 700, fontSize: wide ? 38 : 30, letterSpacing: "-.8px", lineHeight: 1.05 }}>{djOn ? "The DJ is on" : "Start the DJ"}</Typography>
        <Typography sx={{ fontSize: 13, lineHeight: 1.4, maxWidth: wide ? 360 : 260 }}>
          {djOn ? "Tap to see the show and what's coming up." : `${/^[aeiou]/.test(partOfDay(now)) ? "An" : "A"} ${partOfDay(now)} set picked from your own listening, with spoken intros. Shuffle and repeat stay off while it plays.`}
        </Typography>
        <Box sx={{ mt: 1, display: "flex", alignItems: "center", gap: 1, bgcolor: "#0A0A0C", color: "#fff", borderRadius: SMALL_R, px: 1.75, py: 1.25, fontWeight: 600, fontSize: 13 }}>
          {busy === "dj" ? <CircularProgress size={14} color="inherit" /> : <PlayArrowIcon sx={{ fontSize: 16 }} />}
          {busy === "dj" ? "DJ warming up…" : djOn ? "Open the DJ" : "Start DJ"}
        </Box>
      </ButtonBase>

      {(paused && (cur || status?.podcast)) || halfHeard.length > 0 ? (
        <Stack spacing={1.25} component="section" sx={at(3)}>
          <Typography component="h2" sx={sectionTitle}>Continue listening</Typography>
          <Box sx={{ bgcolor: "background.paper", borderRadius: CARD_R, overflow: "hidden" }}>
            {paused && (cur || status?.podcast) && (
              <PausedRow rel={cur?.rel} title={cur?.title ?? status?.podcast?.title ?? ""} artist={cur?.artist} show={status?.podcast?.show} onPlay={() => player.command("play")} />
            )}
            {halfHeard.map(({ show, ep }) => (
              <ContinueRow key={show.id + ep.guid} title={ep.title} sub={`${show.title} · ${formatTime(Math.max(0, ep.dur_ms - ep.pos_ms))} left`}
                pct={ep.dur_ms ? ep.pos_ms / ep.dur_ms : 0} onPlay={() => run("pod", () => api.podcastPlay(show.id, ep.guid))} />
            ))}
          </Box>
        </Stack>
      ) : null}

      {/* The news */}
      {pods && pods.shows.length > 0 && (
        <Stack component="section" spacing={1.5} sx={{ p: 1.75, bgcolor: "background.paper", borderRadius: CARD_R, borderTop: "3px solid", borderColor: "primary.main", ...at(2), ...(wide ? { alignSelf: "stretch", justifyContent: "space-between" } : {}) }}>
          <Stack direction="row" justifyContent="space-between" alignItems="baseline">
            <Typography component="h2" sx={sectionTitle}>News</Typography>
            <Typography sx={kicker}>{pods.shows.length} {pods.shows.length === 1 ? "show" : "shows"}</Typography>
          </Stack>
          <Box sx={{ display: "grid", gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: 1 }}>
            {pods.shows.slice(0, 4).map((s) => {
              const ep = s.episodes[0];
              return (
                <ButtonBase key={s.id} disabled={!ep} onClick={() => ep && run("pod", () => api.podcastPlay(s.id, ep.guid))}
                  sx={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 0.5, p: 1.25, minHeight: 72, textAlign: "left", bgcolor: ink(0.06), borderRadius: SMALL_R }}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>{s.title}</Typography>
                  <Typography variant="caption" color="text.secondary">
                    {ep ? `${new Date(ep.at * 1000).toLocaleDateString(undefined, { weekday: "short" })}${ep.secs ? ` · ${Math.round(ep.secs / 60)} min` : ""}${ep.played ? " · heard" : ""}` : "No episodes yet"}
                  </Typography>
                </ButtonBase>
              );
            })}
          </Box>
          <Button variant="outlined" color="inherit" disabled={busy === "news"} sx={{ borderRadius: SMALL_R, minHeight: 44, borderColor: ink(0.3) }}
            startIcon={busy === "news" ? <CircularProgress size={16} color="inherit" /> : undefined}
            onClick={() => run("news", async () => {
              const n = await api.podcastPlayLatest("now");
              if (!n) notify("You're all caught up: no new episodes.", "info");
            })}>
            {status?.state === "playing" ? "Play the news, then back to my music" : "Play the news"}
          </Button>
        </Stack>
      )}

      {recentAlbums.length > 0 && <AlbumShelf title="Recently in rotation" albums={recentAlbums} wide={wide} onPlay={(a) => player.play(a.rels, 0)} />}

      {rated.length > 0 && (
        <Stack spacing={1.25} component="section" sx={at(4)}>
          <Typography component="h2" sx={sectionTitle}>You rated these highly lately</Typography>
          <Box sx={{ bgcolor: "background.paper", borderRadius: CARD_R, overflow: "hidden" }}>
            {rated.map((t, i) => (
              <Box key={t.rel} onContextMenu={(e) => { e.preventDefault(); songMenu({ x: e.clientX, y: e.clientY, rels: [t.rel] }); }}
                sx={{ display: "flex", alignItems: "center", userSelect: "none", WebkitTouchCallout: "none", borderBottom: 1, borderColor: "divider" }}>
                <ButtonBase onClick={() => player.play(rated.map((x) => x.rel), i)}
                  sx={{ flex: 1, minWidth: 0, display: "flex", alignItems: "center", gap: 1.5, pl: 1.5, height: 56, justifyContent: "flex-start", textAlign: "left" }}>
                  <Typography sx={{ fontFamily: MONO, fontSize: 12, color: "text.secondary", width: 20 }}>{String(i + 1).padStart(2, "0")}</Typography>
                  <Box sx={{ flex: 1, minWidth: 0 }}>
                    <Typography variant="body2" noWrap sx={{ fontWeight: 600 }}>{t.title}</Typography>
                    <Typography variant="caption" noWrap component="div" color="text.secondary">{t.artist}</Typography>
                  </Box>
                  <Stack direction="row" sx={{ color: "primary.main" }} aria-label={`${t.rating} stars`}>
                    {Array.from({ length: t.rating }, (_, k) => <StarIcon key={k} sx={{ fontSize: 15 }} />)}
                  </Stack>
                </ButtonBase>
                <MenuDots onOpen={(at) => songMenu({ ...at, rels: [t.rel] })} />
              </Box>
            ))}
          </Box>
        </Stack>
      )}

      {freshAlbums.length > 0 && <AlbumShelf title="Fresh in your library" albums={freshAlbums} wide={wide} onPlay={(a) => player.play(a.rels, 0)} />}

      {tracks.length === 0 && (
        <Typography color="text.secondary" sx={{ ...span, order: 9 }}>Your music shows up here once the library has loaded. Pick a music folder{isPhone ? " or sign in to Google Drive" : ""} in Settings (the gear{isPhone && !wide ? ", top right" : ""}).</Typography>
      )}
    </Box>
  );
}

/** The paused song, with where it stopped (read from the player's clock,
 * which moves on its own, so this row alone redraws when it does). */
function PausedRow({ rel, title, artist, show, onPlay }: { rel?: string; title: string; artist?: string; show?: string; onPlay: () => void }) {
  const clock = usePlayerClock();
  const sub = rel ? `${artist ?? ""} · paused at ${formatTime(clock.position_ms)}` : `${show ?? ""} · paused`;
  return <ContinueRow rel={rel} title={title} sub={sub} pct={clock.duration_ms ? clock.position_ms / clock.duration_ms : 0} onPlay={onPlay} />;
}

function ContinueRow({ rel, title, sub, pct, onPlay }: { rel?: string; title: string; sub: string; pct: number; onPlay: () => void }) {
  return (
    <ButtonBase onClick={onPlay} sx={{ width: "100%", display: "flex", alignItems: "center", gap: 1.5, px: 1.5, py: 1.25, justifyContent: "flex-start", textAlign: "left", borderBottom: 1, borderColor: "divider" }}>
      {rel ? <Cover rel={rel} size={160} px={48} /> : <Box sx={{ width: 48, height: 48, bgcolor: "action.hover", display: "grid", placeItems: "center", flexShrink: 0 }}><PlayArrowIcon color="disabled" /></Box>}
      <Box sx={{ flex: 1, minWidth: 0 }}>
        <Typography variant="body2" noWrap sx={{ fontWeight: 600 }}>{title}</Typography>
        <Typography variant="caption" noWrap component="div" color="text.secondary">{sub}</Typography>
        <Box sx={{ height: 3, bgcolor: ink(0.12), mt: 0.75 }}>
          <Box sx={{ height: 3, width: `${Math.round(Math.min(1, Math.max(0, pct)) * 100)}%`, bgcolor: "primary.main" }} />
        </Box>
      </Box>
    </ButtonBase>
  );
}

function AlbumShelf({ title, albums, wide, onPlay }: { title: string; albums: AlbumTile[]; wide: boolean; onPlay: (a: AlbumTile) => void }) {
  const songMenu = useSongMenu();
  return (
    <Stack spacing={1.25} component="section" sx={wide ? { gridColumn: "1 / -1", order: title.startsWith("Fresh") ? 6 : 5 } : undefined}>
      <Typography component="h2" sx={sectionTitle}>{title}</Typography>
      <Box sx={{ display: "grid", gridTemplateColumns: wide ? "repeat(6, minmax(0, 1fr))" : "repeat(3, minmax(0, 1fr))", gap: wide ? 2 : 1 }}>
        {albums.map((a) => (
          <ButtonBase key={a.key} onClick={() => onPlay(a)} aria-label={`Play ${a.title}`}
            onContextMenu={(e) => { e.preventDefault(); songMenu({ x: e.clientX, y: e.clientY, rels: a.rels, title: a.title }); }}
            sx={{ display: "flex", flexDirection: "column", alignItems: "stretch", gap: 0.75, textAlign: "left" }}>
            <Cover rel={a.rels[0]} size={256} px="100%" />
            <Box sx={{ minWidth: 0 }}>
              <Typography sx={{ fontSize: 12.5, fontWeight: 600, lineHeight: 1.25 }} noWrap>{a.title}</Typography>
              <Typography variant="caption" color="text.secondary" noWrap component="div">{a.artist}</Typography>
            </Box>
          </ButtonBase>
        ))}
      </Box>
    </Stack>
  );
}

// Library > iPod (Android): put music on a Rockbox iPod plugged into the
// phone. The phone only adds songs; the computer's sync stays in charge.
import { useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import { Alert, Box, Button, ButtonBase, Checkbox, CircularProgress, InputBase, LinearProgress, Stack, Typography } from "@mui/material";
import SearchIcon from "@mui/icons-material/SearchRounded";
import CableIcon from "@mui/icons-material/CableRounded";
import { api, formatBytes, PhoneIpodDone, PhoneIpodPhase, PhoneIpodState, Track } from "../api";
import { usePlayer } from "../player/PlayerContext";
import { albumKey, artistOf, fold } from "../pages/LibraryPage";
import SectionChips from "../shell/SectionChips";
import type { Notify } from "../App";
import { android } from "../platform";
import { CARD_R, ink, kicker, scrim, sectionTitle } from "./look";

type Kind = "playlists" | "albums" | "artists" | "songs";
interface Row { id: string; title: string; sub: string; rels: string[] }

const KINDS: { id: Kind; label: string }[] = [
  { id: "playlists", label: "Playlists" },
  { id: "albums", label: "Albums" },
  { id: "artists", label: "Artists" },
  { id: "songs", label: "Songs" },
];
/** Rows drawn at once; searching finds the rest. */
const SHOWN = 60;

const MODELS: Record<string, string> = { ipod6g: "iPod Classic", ipodvideo: "iPod Video", ipodcolor: "iPod Photo", ipod4g: "iPod (4th generation)", ipodnano1g: "iPod nano", ipodnano2g: "iPod nano (2nd generation)", ipodmini1g: "iPod mini", ipodmini2g: "iPod mini" };

const count = (n: number, one: string) => `${n.toLocaleString()} ${one}${n === 1 ? "" : "s"}`;

/** What's happening on the cable, in words, and what to do about it. */
const HELP: Record<Exclude<PhoneIpodPhase, "ready">, { title: string; lines: string[] }> = {
  unplugged: {
    title: "Plug in your iPod",
    lines: [
      "Use the iPod's cable with a USB-C adapter. The iPod needs Rockbox, turned on and past its start-up screen.",
      "Keep the phone unlocked: some phones block USB while they're locked.",
    ],
  },
  checking: {
    title: "Android is checking the iPod",
    lines: ["This can take a minute on a big iPod. Leave it plugged in; unplugging now could damage what's on it."],
  },
  allow: {
    title: "Let eSync open the iPod",
    lines: ["Android asks once for each iPod. On the next screen, tap \"Use this folder\", then \"Allow\". If it shows the phone's own files, pick the iPod in the menu at the top left first."],
  },
  unreadable: {
    title: "Android couldn't open the iPod",
    lines: [
      "Its disk check failed or took too long. Don't try again and again: each try can change the disk.",
      "Plug the iPod into a computer, check its disk for errors there, and use the computer to sync if this keeps happening.",
    ],
  },
  stuck: {
    title: "The iPod's disk hasn't shown up",
    lines: [
      "If the iPod says it's updating its database, unplug it, let it finish, and plug it in again.",
      "If it shows the USB screen, Android may have given up checking a disk this big. Check the iPod for errors on a computer, and sync there if this keeps happening.",
    ],
  },
};

export default function IpodPage({ active, notify }: { active: boolean; notify: Notify }) {
  const { tracks, tracksVersion } = usePlayer();
  const [state, setState] = useState<PhoneIpodState | null>(null);
  const [kind, setKind] = useState<Kind>("playlists");
  const [q, setQ] = useState("");
  const query = useDeferredValue(q);
  const [lists, setLists] = useState<Row[]>([]);
  // What's ticked, by kind and id.
  const [picked, setPicked] = useState<Map<string, Row & { kind: Kind }>>(new Map());
  const [stopping, setStopping] = useState(false);

  const refresh = useCallback(() => api.phoneIpodState().then(setState).catch((e) => notify(String(e), "error")), [notify]);
  useEffect(() => {
    if (!active) return;
    // One question at a time: the iPod can be slow to answer.
    let on = true;
    let timer = 0;
    const loop = async () => {
      if (!document.hidden) await refresh();
      if (on) timer = window.setTimeout(loop, 2000);
    };
    loop();
    return () => { on = false; window.clearTimeout(timer); };
  }, [active, refresh]);
  useEffect(() => {
    const un = [
      api.onPhoneIpodProgress((p) => setState((s) => (s ? { ...s, running: true, progress: p } : s))),
      api.onPhoneIpodDone((d) => {
        setStopping(false);
        setState((s) => (s ? { ...s, running: false, progress: null, last: d } : s));
        if (!d.report.stopped && !d.report.cancelled) setPicked(new Map());
      }),
    ];
    return () => { un.forEach((u) => u.then((f) => f())); };
  }, []);

  // Playlists: the listener's own, then the smart ones.
  useEffect(() => {
    if (!active) return;
    (async () => {
      const own = await Promise.all((await api.playlistsList()).map(async (p) => {
        const rels = (await api.playlistItems(p.id)).map((i) => i.rel).filter((r): r is string => !!r);
        return { id: `own:${p.id}`, title: p.name, sub: count(rels.length, "song"), rels };
      }));
      const smart = await Promise.all((await api.smartList()).map(async (s) => {
        const rels = await api.smartSongs(s);
        return { id: `smart:${s.id}`, title: s.name, sub: `${count(rels.length, "song")} · smart playlist`, rels };
      }));
      setLists([...own, ...smart].filter((p) => p.rels.length > 0));
    })().catch((e) => notify(String(e), "error"));
  }, [active, tracksVersion, notify]);

  const byRel = useMemo(() => new Map(tracks.map((t) => [t.rel.toLowerCase(), t])),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [tracksVersion]);

  const rows = useMemo<Row[]>(() => {
    if (kind === "playlists") return lists;
    if (kind === "songs") return tracks.map((t) => ({ id: t.rel, title: t.title, sub: `${t.artist} · ${t.album}`, rels: [t.rel] }));
    const groups = new Map<string, Track[]>();
    for (const t of tracks) {
      const name = kind === "albums" ? t.album : artistOf(t);
      if (!name) continue;
      const k = kind === "albums" ? albumKey(t) : fold(name);
      const g = groups.get(k);
      if (g) g.push(t);
      else groups.set(k, [t]);
    }
    return [...groups].map(([id, g]) => ({
      id,
      title: kind === "albums" ? g[0].album : artistOf(g[0]),
      sub: `${kind === "albums" ? `${artistOf(g[0])} · ` : ""}${count(g.length, "song")}`,
      rels: g.map((t) => t.rel),
    })).sort((a, b) => fold(a.title).localeCompare(fold(b.title)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [kind, lists, tracksVersion]);
  const found = useMemo(() => {
    const words = fold(query).split(/\s+/).filter(Boolean);
    return words.length ? rows.filter((r) => { const h = fold(`${r.title} ${r.sub}`); return words.every((w) => h.includes(w)); }) : rows;
  }, [rows, query]);

  const chosen = useMemo(() => {
    const rels = new Map<string, string>();
    for (const r of picked.values()) for (const rel of r.rels) rels.set(rel.toLowerCase(), rel);
    let bytes = 0;
    for (const k of rels.keys()) bytes += byRel.get(k)?.size ?? 0;
    return { songs: rels.size, bytes };
  }, [picked, byRel]);

  const toggle = (r: Row) => setPicked((m) => {
    const next = new Map(m);
    const k = `${kind}:${r.id}`;
    if (!next.delete(k)) next.set(k, { ...r, kind });
    return next;
  });

  const copy = async () => {
    const all = [...picked.values()];
    try {
      await api.phoneIpodCopy(
        [...new Set(all.filter((r) => r.kind !== "playlists").flatMap((r) => r.rels))],
        all.filter((r) => r.kind === "playlists").map((r) => ({ name: r.title, rels: r.rels })),
      );
      setState((s) => (s ? { ...s, running: true, progress: null, last: null } : s));
    } catch (e) {
      notify(String(e), "error");
    }
  };

  if (!state) return <Box sx={{ display: "grid", placeItems: "center", py: 8 }}><CircularProgress size={28} /></Box>;
  const card = { p: 2, bgcolor: "background.paper", borderRadius: CARD_R };

  if (state.running) {
    const p = state.progress;
    return (
      <Stack spacing={1.5} sx={card}>
        <Typography component="h2" sx={sectionTitle}>Copying to your iPod</Typography>
        <LinearProgress variant={p ? "determinate" : "indeterminate"} value={p ? (100 * p.done) / Math.max(1, p.total) : undefined} />
        <Typography variant="body2" noWrap>{p ? p.current : "Looking at what's already there…"}</Typography>
        {p && <Typography variant="body2" color="text.secondary">Song {Math.min(p.done + 1, p.total).toLocaleString()} of {p.total.toLocaleString()} · {formatBytes(p.bytes)} copied</Typography>}
        <Typography variant="body2" color="text.secondary">Don't unplug the iPod. You can switch the screen off or use other apps.</Typography>
        <Button variant="outlined" disabled={stopping} onClick={() => { setStopping(true); api.phoneIpodCancel(); }}>{stopping ? "Stopping…" : "Stop"}</Button>
      </Stack>
    );
  }

  const ready = state.phase === "ready";
  const tooBig = state.free_bytes != null && chosen.bytes > state.free_bytes;
  return (
    <Stack spacing={2}>
      {state.last && <Result done={state.last} />}

      {state.phase !== "ready" ? (
        <Stack spacing={1.25} sx={card}>
          <Stack direction="row" spacing={1.25} alignItems="center">
            {state.phase === "checking" ? <CircularProgress size={20} /> : <CableIcon color="primary" />}
            <Typography component="h2" sx={sectionTitle}>{HELP[state.phase].title}</Typography>
          </Stack>
          {state.error && <Alert severity="warning" variant="outlined">{state.error}</Alert>}
          {HELP[state.phase].lines.map((l) => <Typography key={l} variant="body2" color="text.secondary">{l}</Typography>)}
          {(state.phase === "allow" || state.phase === "stuck") && (
            <Button variant={state.phase === "allow" ? "contained" : "outlined"} onClick={() => android?.ipodPick?.()}>
              {state.phase === "allow" ? "Choose the iPod" : "Look for it myself"}
            </Button>
          )}
          <Alert severity="warning" variant="outlined">
            {state.phase === "unplugged" ? "Before the first time, check the iPod's disk for errors on a computer: Android repairs what it finds. " : ""}
            If Android offers to format or set up the drive, say no. That erases the iPod.
          </Alert>
        </Stack>
      ) : (
        <Stack direction="row" alignItems="center" sx={card}>
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Typography component="h2" sx={sectionTitle}>{(state.target && MODELS[state.target]) || "Your iPod"}</Typography>
            <Typography variant="body2" color="text.secondary">
              Connected{state.free_bytes != null ? ` · ${formatBytes(state.free_bytes)} free` : ""}. Eject it before you unplug it.
            </Typography>
          </Box>
          <Button variant="outlined" onClick={() => android?.ipodEject?.()}>Eject</Button>
        </Stack>
      )}

      <Box>
        <Typography component="h2" sx={sectionTitle}>What to copy</Typography>
        <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
          This only adds music. Songs already on the iPod are skipped, and nothing is removed.
        </Typography>
      </Box>
      <SectionChips items={KINDS} active={kind} onPick={(k) => { setKind(k); setQ(""); }} px={0} wrap />
      <Stack direction="row" alignItems="center" spacing={1.25} sx={{ height: 48, px: 1.5, border: "1px solid", borderColor: ink(0.35), bgcolor: scrim(0.55), "&:focus-within": { borderColor: "primary.main" } }}>
        <SearchIcon sx={{ color: "primary.main" }} />
        <InputBase value={q} onChange={(e) => setQ(e.target.value)} placeholder={`Find ${kind}`} inputProps={{ "aria-label": `Find ${kind}`, enterKeyHint: "search" }} sx={{ flex: 1, fontSize: 15 }} />
      </Stack>
      <Box sx={{ bgcolor: "background.paper", borderRadius: CARD_R }}>
        {found.length === 0 && (
          <Typography variant="body2" color="text.secondary" sx={{ p: 2 }}>
            {q ? `Nothing here matches "${q}".` : kind === "playlists" ? "No playlists on this phone yet. Pick albums, artists or songs instead." : "No music in eSync yet."}
          </Typography>
        )}
        {found.slice(0, SHOWN).map((r) => {
          const on = picked.has(`${kind}:${r.id}`);
          return (
            <ButtonBase key={r.id} role="checkbox" aria-checked={on} onClick={() => toggle(r)}
              sx={{ width: "100%", display: "flex", alignItems: "center", gap: 1, pl: 0.5, pr: 1.5, minHeight: 56, textAlign: "left", borderBottom: 1, borderColor: "divider" }}>
              <Checkbox checked={on} tabIndex={-1} disableRipple component="span" sx={{ pointerEvents: "none" }} />
              <Box sx={{ flex: 1, minWidth: 0 }}>
                <Typography variant="body2" noWrap sx={{ fontWeight: 600 }}>{r.title}</Typography>
                <Typography variant="caption" noWrap component="div" color="text.secondary">{r.sub}</Typography>
              </Box>
            </ButtonBase>
          );
        })}
        {found.length > SHOWN && <Typography sx={{ ...kicker, p: 1.5 }}>{(found.length - SHOWN).toLocaleString()} more. Search to find them.</Typography>}
      </Box>

      {/* Reaches over the page's bottom padding, so the list doesn't peek out below it. */}
      {picked.size > 0 && <Box sx={{ position: "sticky", bottom: "-16px", zIndex: 1, py: 1.25, bgcolor: "background.default" }}>
        {tooBig && <Typography variant="body2" color="error" sx={{ mb: 1 }}>That may not all fit on the iPod.</Typography>}
        <Stack direction="row" alignItems="center" spacing={1.5}>
          <Typography variant="body2" sx={{ flex: 1 }}>{count(chosen.songs, "song")} · {formatBytes(chosen.bytes)}</Typography>
          <Button onClick={() => setPicked(new Map())}>Clear</Button>
          <Button variant="contained" disabled={!ready || !chosen.songs} onClick={copy}>Copy to iPod</Button>
        </Stack>
      </Box>}
    </Stack>
  );
}

function Result({ done }: { done: PhoneIpodDone }) {
  const r = done.report;
  const parts = [`${count(r.copied, "song")} copied`];
  if (r.already) parts.push(`${r.already.toLocaleString()} already there`);
  if (r.playlists) parts.push(`${count(r.playlists, "playlist")} updated`);
  if (r.failed.length) parts.push(`${r.failed.length.toLocaleString()} didn't copy`);
  return (
    <Alert severity={r.stopped ? "error" : r.failed.length || r.cancelled ? "warning" : "success"} variant="outlined">
      <Typography variant="body2" sx={{ fontWeight: 600 }}>{r.stopped ?? (r.cancelled ? "Stopped." : "Done.")} {parts.join(", ")}.</Typography>
      {(r.stopped || r.cancelled) && <Typography variant="body2">What was copied is safe. Copy again to carry on; songs already there are skipped.</Typography>}
      {r.copied > 0 && (
        <Typography variant="body2">
          Eject the iPod, then unplug it. {done.auto_database
            ? "Rockbox adds the new songs to its database when it restarts."
            : "Then on the iPod, choose Database > Update Now, or find the songs under Files."}
        </Typography>
      )}
      {r.failed.slice(0, 5).map(([what, why]) => <Typography key={what} variant="caption" component="div" sx={{ overflowWrap: "anywhere" }}>{what.split("/").pop()}: {why}</Typography>)}
      {r.failed.length > 5 && <Typography variant="caption" component="div">and {r.failed.length - 5} more</Typography>}
    </Alert>
  );
}

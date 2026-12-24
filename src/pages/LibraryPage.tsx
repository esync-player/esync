import { useContext, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Alert, Box, Button, Chip, Dialog, DialogActions, DialogContent, DialogTitle, Divider, InputAdornment, LinearProgress, List, ListItem, ListItemIcon,
  ListItemText, IconButton, Menu, MenuItem, Stack, Tab, Tabs, TextField, Typography,
} from "@mui/material";
import EditIcon from "@mui/icons-material/Edit";
import HistoryIcon from "@mui/icons-material/History";
import AlbumIcon from "@mui/icons-material/Album";
import PersonIcon from "@mui/icons-material/Person";
import SearchIcon from "@mui/icons-material/Search";
import RefreshIcon from "@mui/icons-material/Refresh";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import QueuePlayNextIcon from "@mui/icons-material/QueuePlayNext";
import AddToQueueIcon from "@mui/icons-material/AddToQueue";
import VolumeUpIcon from "@mui/icons-material/VolumeUp";
import { android, isPhone } from "../platform";
import { api, EditBatch, EditResult, formatQuality, formatTime, PlaylistInfo, Settings, Track } from "../api";
import PlaylistAddIcon from "@mui/icons-material/PlaylistAdd";
import { NameDialog } from "./PlaylistsPage";
import { DupesDialog, TidyDialog } from "../components/OrganizeDialogs";
import { StandardDialog } from "../components/StandardDialog";
import { RipDialog } from "../components/RipDialog";
import AlbumOutlinedIcon from "@mui/icons-material/AlbumOutlined";
import DriveFileMoveIcon from "@mui/icons-material/DriveFileMove";
import RuleIcon from "@mui/icons-material/Rule";
import type { HealPlan, HealResult, MoveResult, PendingRip, StandardResult } from "../api";
import { usePlayer } from "../player/PlayerContext";
import { useOffline } from "../player/offline";
import BedtimeIcon from "@mui/icons-material/BedtimeRounded";
import DownloadIcon from "@mui/icons-material/DownloadForOffline";
import DownloadDoneIcon from "@mui/icons-material/OfflinePin";
import Stars from "../components/Stars";
import TagEditor from "../components/TagEditor";
import { Album, AlbumGrid, clearArtCache, Cover, FolderBrowser, Group, GroupList } from "../components/Browse";
import type { Notify } from "../App";
import { PaneWidth } from "../phone/wide";

const ROW = isPhone ? 60 : 36;

type SortKey = "default" | "title" | "artist" | "album" | "duration_ms" | "rating" | "added" | "quality";

export function fold(s: string): string {
  return s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

export function artistOf(t: Track) {
  return t.album_artist || t.artist;
}

export function albumKey(t: Track) {
  return `${fold(artistOf(t))}\u0001${fold(t.album)}`;
}

function folderOf(rel: string) {
  const i = rel.lastIndexOf("/");
  return i < 0 ? "" : rel.slice(0, i);
}

function stemOf(rel: string) {
  const name = rel.slice(rel.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

export type View = "songs" | "albums" | "artists" | "genres" | "folders" | "fix";
export type Filter = { kind: "album" | "artist" | "genre" | "fix"; value: string; label: string } | null;

type FixId = "no_genre" | "no_year" | "no_track" | "filename_title" | "mixed_artists" | "no_cover";
const FIXES: { id: FixId; label: string; help: string }[] = [
  { id: "no_cover", label: "No cover art", help: "Albums with no cover image in the folder or in the songs." },
  { id: "no_genre", label: "No genre", help: "Genre is used by smart playlists and the iPod's genre menu." },
  { id: "no_year", label: "No year", help: "Year sorts albums and is used by smart playlists." },
  { id: "no_track", label: "No track number", help: "Without track numbers, albums play in file-name order." },
  { id: "filename_title", label: "Title is just the file name", help: "These songs probably have no tags at all." },
  { id: "mixed_artists", label: "Albums split by artist", help: "Albums with several artists and no album artist show up as many albums. Set the album artist (for example \"Various Artists\")." },
];

function fixMatcher(id: FixId, tracks: Track[], missingArt: Set<string> | null): (t: Track) => boolean {
  switch (id) {
    case "no_genre": return (t) => !t.genre;
    case "no_year": return (t) => !t.year;
    case "no_track": return (t) => t.track === null;
    case "filename_title": return (t) => t.title === stemOf(t.rel);
    case "no_cover": return (t) => !!missingArt?.has(folderOf(t.rel));
    case "mixed_artists": {
      const artists = new Map<string, Set<string>>();
      const noAA = new Set<string>();
      for (const t of tracks) {
        const f = folderOf(t.rel);
        if (!artists.has(f)) artists.set(f, new Set());
        artists.get(f)!.add(fold(t.artist));
        if (!t.album_artist) noAA.add(f);
      }
      return (t) => {
        const f = folderOf(t.rel);
        return noAA.has(f) && (artists.get(f)?.size ?? 0) > 1;
      };
    }
  }
}

const COLS: { key: SortKey; label: string; width: string; align?: "right" }[] = [
  { key: "title", label: "Title", width: "minmax(140px, 3fr)" },
  { key: "artist", label: "Artist", width: "minmax(90px, 2fr)" },
  { key: "album", label: "Album", width: "minmax(90px, 2fr)" },
  { key: "duration_ms", label: "Time", width: "64px", align: "right" },
  { key: "rating", label: "Rating", width: "100px" },
  { key: "quality", label: "Quality", width: "110px" },
];
/** The columns there's room for: the quality goes first, then the album. */
function columns(width: number | null) {
  const cols = COLS.filter((c) => width === null || !((c.key === "quality" && width < 760) || (c.key === "album" && width < 600)));
  return { cols, grid: `40px ${cols.map((c) => c.width).join(" ")}` };
}

/** The phone's Library tab picks the view (its chips stand in for the tabs)
 *  and Search jumps to an artist or album. Search lives on its own tab there. */
/** Library sections picked from outside the page (the chips over it on the phone, tablet and computer). */
export interface PhoneNav {
  view: View;
  setView: (v: View) => void;
  /** Open this view and filter (a new `seq` each time). */
  jump: { seq: number; view: View; filter: Filter } | null;
  /** The computer: the search box is over the page, next to the chips. */
  search?: { query: string; set: (q: string) => void };
}

export default function LibraryPage({ settings, notify, phoneNav, active = true }: { settings: Settings; notify: Notify; phoneNav?: PhoneNav; active?: boolean }) {
  const player = usePlayer();
  const { tracks, tracksVersion, setTracks, patchTracks, status } = player;
  const { cols, grid } = columns(useContext(PaneWidth));
  const [ownQuery, setOwnQuery] = useState("");
  const query = phoneNav?.search?.query ?? ownQuery;
  const setQuery = phoneNav?.search?.set ?? setOwnQuery;
  const [sort, setSort] = useState<{ key: SortKey; desc: boolean }>({ key: "default", desc: false });
  const [scan, setScan] = useState<{ done: number; total: number } | null>(null);
  const [loaded, setLoaded] = useState(tracks.length > 0);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [menu, setMenu] = useState<{ x: number; y: number; rels: string[]; folder?: string } | null>(null);
  const [sleepFolders, setSleepFolders] = useState<string[]>([]);
  const anchor = useRef<number | null>(null);
  const [ownView, setOwnView] = useState<View>("songs");
  const view = phoneNav?.view ?? ownView;
  const setView = phoneNav?.setView ?? setOwnView;
  // Folders view: the folder being shown ("" is the top of the music folder).
  const [folder, setFolder] = useState("");
  const [filter, setFilter] = useState<Filter>(null);
  const jumpSeq = phoneNav?.jump?.seq;
  useEffect(() => {
    const j = phoneNav?.jump;
    if (!j) return;
    setQuery("");
    setFilter(j.filter);
    setView(j.view);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jumpSeq]);
  const [editing, setEditing] = useState<Track[] | null>(null);
  const [history, setHistory] = useState<(EditBatch & { kind: "tags" | "moves" })[] | null>(null);
  const [tidy, setTidy] = useState<string[] | null>(null);
  const [dupes, setDupes] = useState(false);
  const [standard, setStandard] = useState<string[] | null>(null);
  // New CD rips waiting for review, and the album folder being reviewed.
  const [rips, setRips] = useState<PendingRip[]>([]);
  const [ripFolder, setRipFolder] = useState<{ folder: string; pending: boolean } | null>(null);
  const [missingArt, setMissingArt] = useState<Set<string> | null>(null);
  const [checkingArt, setCheckingArt] = useState(false);
  const [addMenu, setAddMenu] = useState<{ x: number; y: number; rels: string[]; lists: PlaylistInfo[] } | null>(null);
  const [newList, setNewList] = useState<string[] | null>(null);
  const offline = useOffline();
  const [offlineOnly, setOfflineOnly] = useState(false);
  const haystackCache = useRef<
    Map<string, { title: string; artist: string; album_artist: string; album: string; genre: string; year: number | null; folded: string }>
  >(new Map());

  const rescan = useCallback(async () => {
    setScan({ done: 0, total: 0 });
    const un = await api.onLibraryProgress(setScan);
    try {
      const r = await api.libraryRefresh();
      setTracks(r.tracks);
      clearArtCache();
      setMissingArt(null);
      const { added, updated, removed } = r.report;
      if (added + updated + removed > 0) {
        notify(`Library updated: ${added} added, ${updated} changed, ${removed} removed.`, "success");
      }
    } catch (e) {
      notify(String(e), "error");
    } finally {
      un();
      setScan(null);
    }
  }, [notify, setTracks]);

  // Phone: the first look at the folder happens before Android allows it,
  // so look again as soon as access is given (on coming back from Settings).
  useEffect(() => {
    if (!android) return;
    let had = android.hasMusicAccess();
    const again = () => {
      const now = android?.hasMusicAccess() ?? true;
      if (now && !had) rescan();
      had = now;
    };
    document.addEventListener("visibilitychange", again);
    return () => document.removeEventListener("visibilitychange", again);
  }, [rescan]);

  // Show the saved index at once, then check the folder for changes.
  useEffect(() => {
    if (!settings.library_root) return;
    let cancelled = false;
    (async () => {
      try {
        const t = await api.libraryLoad();
        if (cancelled) return;
        setTracks(t);
        setLoaded(true);
        rescan();
      } catch (e) {
        notify(String(e), "error");
      }
    })();
    return () => {
      cancelled = true;
    };
    // Only when the library folder changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings.library_root]);

  // Keyed on tracksVersion (not tracks) so rating clicks never rebuild search strings,
  // and cached per track so editing one song's tags only normalizes that one song.
  const haystack = useMemo(() => {
    const prev = haystackCache.current;
    const next = new Map<string, { title: string; artist: string; album_artist: string; album: string; genre: string; year: number | null; folded: string }>();
    const out = tracks.map((t) => {
      const hit = prev.get(t.rel);
      if (
        hit &&
        hit.title === t.title &&
        hit.artist === t.artist &&
        hit.album_artist === t.album_artist &&
        hit.album === t.album &&
        hit.genre === t.genre &&
        hit.year === t.year
      ) {
        next.set(t.rel, hit);
        return hit.folded;
      }
      const folded = fold(`${t.title} ${t.artist} ${t.album_artist} ${t.album} ${t.genre} ${t.year ?? ""}`);
      next.set(t.rel, {
        title: t.title,
        artist: t.artist,
        album_artist: t.album_artist,
        album: t.album,
        genre: t.genre,
        year: t.year,
        folded,
      });
      return folded;
    });
    haystackCache.current = next;
    return out;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tracksVersion]);

  const matcher = useMemo((): ((t: Track) => boolean) | null => {
    if (!filter) return null;
    if (filter.kind === "album") return (t) => albumKey(t) === filter.value;
    if (filter.kind === "artist") return (t) => fold(artistOf(t)) === filter.value || fold(t.artist) === filter.value;
    if (filter.kind === "genre") return (t) => fold(t.genre) === filter.value;
    return fixMatcher(filter.value as FixId, tracks, missingArt);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filter, tracksVersion, missingArt]);

  // Indexes of the tracks that pass the filter and the search.
  const base = useMemo(() => {
    const words = fold(query).split(/\s+/).filter(Boolean);
    let idx = tracks.map((_, i) => i);
    if (matcher) idx = idx.filter((i) => matcher(tracks[i]));
    if (offlineOnly && offline.enabled) idx = idx.filter((i) => offline.onPhone.has(tracks[i].rel));
    if (words.length) idx = idx.filter((i) => words.every((w) => haystack[i].includes(w)));
    return idx;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tracksVersion, haystack, query, matcher, offlineOnly, offline.enabled, offline.onPhone]);

  const albums = useMemo((): Album[] => {
    const m = new Map<string, Album>();
    for (const i of base) {
      const t = tracks[i];
      const k = albumKey(t);
      let a = m.get(k);
      if (!a) {
        a = { key: k, title: t.album, artist: artistOf(t), year: t.year, rels: [] };
        m.set(k, a);
      }
      a.rels.push(t.rel);
      if (t.year && (!a.year || t.year > a.year)) a.year = t.year;
    }
    return [...m.values()];
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [base, tracksVersion]);

  const groups = useCallback((by: "artist" | "genre"): Group[] => {
    const m = new Map<string, { name: string; albums: Set<string>; songs: number }>();
    for (const i of base) {
      const t = tracks[i];
      const name = by === "artist" ? artistOf(t) : t.genre;
      const k = fold(name);
      let g = m.get(k);
      if (!g) {
        g = { name, albums: new Set(), songs: 0 };
        m.set(k, g);
      }
      g.albums.add(albumKey(t));
      g.songs++;
    }
    return [...m.entries()]
      .sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
      .map(([, g]) => ({ name: g.name, albums: g.albums.size, songs: g.songs }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [base, tracksVersion]);
  const artists = useMemo(() => (view === "artists" ? groups("artist") : []), [view, groups]);
  // Read again after a sync too: the choice may have come from another device.
  useEffect(() => {
    if (view === "folders") api.sleepFolders().then(setSleepFolders).catch(() => {});
  }, [view, tracksVersion]);
  const folderSongs = useMemo(() => (view === "folders" ? base.map((i) => tracks[i]) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [view, base, tracksVersion]);
  // Phone Back goes up a folder first.
  useEffect(() => {
    const w = window as unknown as { esyncPageBack?: () => boolean };
    w.esyncPageBack = view === "folders" && folder ? () => { setFolder(folder.split("/").slice(0, -1).join("/")); return true; }
      // Phone: Back closes an open album or artist.
      : phoneNav && filter ? () => { setFilter(null); return true; } : undefined;
    return () => { w.esyncPageBack = undefined; };
  }, [view, folder, filter, !!phoneNav]);
  const genres = useMemo(() => (view === "genres" ? groups("genre") : []), [view, groups]);

  const fixCounts = useMemo(() => {
    if (view !== "fix") return null;
    const out = {} as Record<FixId, number>;
    for (const f of FIXES) {
      const m = fixMatcher(f.id, tracks, missingArt);
      out[f.id] = f.id === "no_cover" ? (missingArt?.size ?? 0) : tracks.reduce((n, t) => n + (m(t) ? 1 : 0), 0);
    }
    return out;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view, tracksVersion, missingArt]);

  const visible = useMemo(() => {
    let idx = base;
    if (sort.key !== "default") {
      const k = sort.key;
      const val = (t: Track): string | number =>
        k === "artist" ? fold(artistOf(t)) : k === "album" ? fold(t.album) : k === "title" ? fold(t.title)
        : k === "quality" ? t.bits * 1e6 + t.sample_rate : (t[k] as number);
      const keyed = idx.map((i) => [val(tracks[i]), i] as const);
      keyed.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : a[1] - b[1]));
      idx = keyed.map((x) => x[1]);
      if (sort.desc) idx.reverse();
    }
    return idx.map((i) => tracks[i]);
  }, [tracks, base, sort]);

  // Windowed list: only the rows on screen are rendered.
  const scroller = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(600);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => { if (el.clientHeight) setHeight(el.clientHeight); });
    ro.observe(el);
    return () => ro.disconnect();
  }, [loaded, view]);
  const first = Math.max(0, Math.floor(scrollTop / ROW) - 10);
  const last = Math.min(visible.length, Math.ceil((scrollTop + height) / ROW) + 10);

  const playFrom = (i: number) => player.play(visible.map((t) => t.rel), i);

  const click = (e: React.MouseEvent, i: number) => {
    const rel = visible[i].rel;
    if (e.shiftKey && anchor.current !== null) {
      const [a, b] = [Math.min(anchor.current, i), Math.max(anchor.current, i)];
      setSelected(new Set(visible.slice(a, b + 1).map((t) => t.rel)));
    } else if (e.ctrlKey || e.metaKey) {
      const s = new Set(selected);
      if (s.has(rel)) s.delete(rel);
      else s.add(rel);
      setSelected(s);
      anchor.current = i;
    } else {
      setSelected(new Set([rel]));
      anchor.current = i;
    }
  };

  const contextMenu = (e: React.MouseEvent, i: number) => {
    e.preventDefault();
    const rel = visible[i].rel;
    let rels = [rel];
    if (selected.has(rel)) rels = visible.filter((t) => selected.has(t.rel)).map((t) => t.rel);
    else setSelected(new Set([rel]));
    setMenu({ x: e.clientX, y: e.clientY, rels });
  };

  const openFilter = (f: Filter, v: View = "songs") => {
    setFilter(f);
    setQuery("");
    setSelected(new Set());
    setView(v);
    setScrollTop(0);
    if (scroller.current) scroller.current.scrollTop = 0;
  };

  const editRels = (rels: string[]) => {
    const set = new Set(rels);
    setEditing(tracks.filter((t) => set.has(t.rel)));
  };

  const suggestions = useMemo(() => {
    if (!editing) return { artists: [], genres: [] };
    const a = new Set<string>();
    const g = new Set<string>();
    for (const t of tracks) {
      if (t.artist) a.add(t.artist);
      if (t.album_artist) a.add(t.album_artist);
      if (t.genre) g.add(t.genre);
    }
    return { artists: [...a].sort(), genres: [...g].sort() };
  }, [editing, tracks]);

  const saved = (r: EditResult) => {
    setEditing(null);
    patchTracks(r.changed);
    showResult(r, "Saved");
  };

  const showResult = (r: EditResult, verb: string) => {
    const songs = r.written === 1 ? "1 song" : `${r.written.toLocaleString()} songs`;
    if (r.skipped.length) {
      const [rel, why] = r.skipped[0];
      notify(`${verb} ${songs}. ${r.skipped.length} couldn't be changed: ${rel.split("/").pop()} (${why})${r.skipped.length > 1 ? " and others" : ""}.`, "warning");
    } else if (r.batch !== null) {
      const batch = r.batch;
      notify(`${verb} ${songs}.`, "success", { label: "Undo", run: () => undo(batch) });
    } else {
      notify(`${verb} ${songs}.`, "success");
    }
  };

  const loadHistory = async () => {
    const [t, m] = await Promise.all([api.tagsHistory(), api.movesHistory()]);
    return [...t.map((b) => ({ ...b, kind: "tags" as const })), ...m.map((b) => ({ ...b, kind: "moves" as const }))].sort((a, b) => b.at - a.at);
  };

  const undo = async (batch: number) => {
    try {
      const r = await api.tagsUndo(batch);
      patchTracks(r.changed);
      showResult({ ...r, batch: null }, "Undone for");
      if (history) setHistory(await loadHistory());
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const undoMoves = async (batch: number) => {
    try {
      const r = await api.movesUndo(batch);
      setTracks(r.tracks);
      notify(`Moved ${r.moved === 1 ? "1 song" : `${r.moved.toLocaleString()} songs`} back.${r.skipped.length ? ` ${r.skipped.length} couldn't be moved.` : ""}`, r.skipped.length ? "warning" : "success");
      if (history) setHistory(await loadHistory());
    } catch (e) {
      notify(String(e), "error");
    }
  };

  const movedDone = (r: MoveResult, verb: string) => {
    setTidy(null);
    setDupes(false);
    setTracks(r.tracks);
    setSelected(new Set());
    const n = r.moved === 1 ? "1 song" : `${r.moved.toLocaleString()} songs`;
    if (r.skipped.length) {
      notify(`${verb} ${n}. ${r.skipped.length} couldn't be moved: ${r.skipped[0][0].split("/").pop()} (${r.skipped[0][1]}).`, "warning");
    } else if (r.batch !== null) {
      const b = r.batch;
      notify(`${verb} ${n}.`, "success", { label: "Undo", run: () => undoMoves(b) });
    }
  };

  useEffect(() => {
    api.ripsPending().then(setRips).catch(() => {});
    const un = api.onRipsPending(setRips);
    // A rip fixed on its own renamed files: show the new names.
    const un2 = api.onRipFixed(() => {
      api.libraryLoad().then((t) => {
        setTracks(t);
        clearArtCache();
      }).catch(() => {});
    });
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, [setTracks]);

  const ripDone = (r: HealResult, plan: HealPlan) => {
    setRipFolder(null);
    setTracks(r.tracks);
    clearArtCache();
    setSelected(new Set());
    setRips((list) => list.filter((x) => x.folder !== plan.folder));
    const parts = [`Fixed ${plan.album || "the album"}`];
    if (r.set_aside) parts.push(`set aside ${r.set_aside} older ${r.set_aside === 1 ? "copy" : "copies"} in ${r.set_aside_dir}`);
    if (r.renamed) parts.push(`renamed ${r.renamed} ${r.renamed === 1 ? "file" : "files"}`);
    if (r.retagged) parts.push(`fixed tags in ${r.retagged} ${r.retagged === 1 ? "song" : "songs"}`);
    if (r.cover) parts.push("made cover.jpg");
    const paused = r.paused.length ? ` ${r.paused.join(" and ")} paused during the fix and started again.` : "";
    const msg = `${parts.join(", ")}.${paused}`;
    if (r.skipped.length) {
      notify(`${msg} ${r.skipped.length} couldn't be changed: ${r.skipped[0][0].split("/").pop()} (${r.skipped[0][1]}).`, "warning");
    } else {
      notify(msg, "success");
    }
  };

  const ripFolderOf = (rel: string) => rel.split("/").slice(0, -1).join("/");

  const standardDone = (r: StandardResult) => {
    setStandard(null);
    setTracks(r.tracks);
    setSelected(new Set());
    const parts = [`Fixed ${r.albums === 1 ? "1 album" : `${r.albums} albums`}`];
    if (r.retagged) parts.push(`renumbered ${r.retagged} ${r.retagged === 1 ? "song" : "songs"}`);
    if (r.renamed) parts.push(`renamed ${r.renamed} ${r.renamed === 1 ? "file" : "files"}`);
    const msg = `${parts.join(", ")}.`;
    if (r.skipped.length) {
      notify(`${msg} ${r.skipped.length} couldn't be changed: ${r.skipped[0][0].split("/").pop()} (${r.skipped[0][1]}).`, "warning");
    } else {
      const { move_batch, tag_batch } = r;
      notify(msg, "success", move_batch === null && tag_batch === null ? undefined : {
        label: "Undo",
        run: async () => {
          // Names back first: the number edits were recorded under the old names.
          if (move_batch !== null) await undoMoves(move_batch);
          if (tag_batch !== null) await undo(tag_batch);
        },
      });
    }
  };

  const checkArt = async () => {
    setCheckingArt(true);
    try {
      setMissingArt(new Set(await api.libraryMissingArt()));
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setCheckingArt(false);
    }
  };

  // Ctrl+A selects every song in the list; Ctrl+I edits the selection.
  const keyState = useRef({ view, editing, visible, selected, editRels });
  keyState.current = { view, editing, visible, selected, editRels };
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      const typing = el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
      const { view: curView, editing: curEditing, visible: curVisible, selected: curSelected, editRels: curEdit } = keyState.current;
      if (!(e.ctrlKey || e.metaKey) || typing || curView !== "songs" || curEditing || document.querySelector('[role="dialog"]')) return;
      const k = e.key.toLowerCase();
      if (k === "a") {
        e.preventDefault();
        setSelected(new Set(curVisible.map((t) => t.rel)));
      } else if (k === "i" && curSelected.size) {
        e.preventDefault();
        curEdit([...curSelected]);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  const header = (key: SortKey) =>
    setSort((s) => (s.key !== key ? { key, desc: false } : s.desc ? { key: "default", desc: false } : { key, desc: true }));

  if (!settings.library_root) {
    return <Typography color="text.secondary">Choose your music library folder in Settings to see your music here.</Typography>;
  }

  return (
    <Stack sx={{ height: "100%", minHeight: 0 }} spacing={2}>
      <Stack direction="row" spacing={isPhone ? 1 : 2} alignItems="center" useFlexGap flexWrap={isPhone ? "wrap" : "nowrap"}>
        {!isPhone && !phoneNav && <Typography variant="h4" sx={{ flexShrink: 0 }}>Library</Typography>}
        {!isPhone && !phoneNav?.search && <TextField
          placeholder="Search songs, artists, albums"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          InputProps={{ startAdornment: <InputAdornment position="start"><SearchIcon /></InputAdornment> }}
          size={isPhone ? "small" : "medium"}
          sx={isPhone ? { flex: "1 1 100%" } : { maxWidth: 420, minWidth: 160 }}
        />}
        <Typography variant="body2" color="text.secondary" sx={{ flexShrink: 0 }}>
          {query || filter ? `${visible.length.toLocaleString()} of ` : ""}{tracks.length.toLocaleString()} songs
        </Typography>
        <Box sx={{ flex: 1 }} />
        <Button sx={{ flexShrink: 0, whiteSpace: "nowrap" }} startIcon={<PlayArrowIcon />} variant="contained" disabled={!visible.length}
          onClick={() => player.play(visible.map((t) => t.rel), status?.settings.shuffle ? null : 0)}>
          Play all
        </Button>
        {!isPhone && <Button sx={{ flexShrink: 0, whiteSpace: "nowrap" }} startIcon={<HistoryIcon />} onClick={async () => { try { setHistory(await loadHistory()); } catch (e) { notify(String(e), "error"); } }}>Edits</Button>}
        <Button sx={{ flexShrink: 0, whiteSpace: "nowrap" }} startIcon={<RefreshIcon />} onClick={rescan} disabled={!!scan}>Rescan</Button>
      </Stack>
      <Stack direction="row" alignItems="center" spacing={2} sx={{ mt: "8px !important", minWidth: 0 }}>
        {!phoneNav && <Tabs variant={isPhone ? "scrollable" : "standard"} scrollButtons={false} sx={{ minWidth: 0 }} value={view} onChange={(_, v: View) => { setView(v); if (v === "fix" || (filter?.kind === "fix" && v !== "songs")) setFilter(null); }}>
          <Tab value="songs" label="Songs" />
          <Tab value="albums" label="Albums" />
          <Tab value="artists" label="Artists" />
          <Tab value="genres" label="Genres" />
          <Tab value="folders" label="Folders" />
          {!isPhone && <Tab value="fix" label="Needs attention" />}
        </Tabs>}
        {offline.enabled && <Chip size="small" icon={<DownloadDoneIcon />} label="On this phone" color={offlineOnly ? "primary" : "default"}
          variant={offlineOnly ? "filled" : "outlined"} onClick={() => setOfflineOnly(!offlineOnly)} sx={{ flexShrink: 0 }} />}
        {filter && view !== "fix" && !isPhone && <Chip label={filter.label} onDelete={() => setFilter(null)} color="primary" variant="outlined" />}
        <Box sx={{ flex: 1 }} />
        {view === "songs" && selected.size > 0 && (
          <Button startIcon={<EditIcon />} onClick={() => editRels([...selected])}>
            Edit info{selected.size > 1 ? ` (${selected.size.toLocaleString()} songs)` : ""}
          </Button>
        )}
      </Stack>
      {filter && view !== "fix" && isPhone && (
        <Box><Chip label={filter.label} onDelete={() => setFilter(null)} color="primary" variant="outlined" sx={{ maxWidth: "100%" }} /></Box>
      )}
      {scan && (
        <Box>
          <LinearProgress variant={scan.total ? "determinate" : "indeterminate"} value={scan.total ? (100 * scan.done) / scan.total : 0} />
          <Typography variant="caption" color="text.secondary">
            {scan.total ? `Reading tags: ${scan.done.toLocaleString()} of ${scan.total.toLocaleString()} new or changed files` : "Checking your music folder for changes…"}
          </Typography>
        </Box>
      )}

      {rips.length > 0 && !isPhone && (
        <Alert severity="info" icon={<AlbumOutlinedIcon />} sx={{ alignItems: "center", flexShrink: 0 }}
          action={<Button color="inherit" size="small" onClick={() => setRipFolder({ folder: rips[0].folder, pending: true })}>Review</Button>}>
          New CD rip: <b>{rips[0].artist ? `${rips[0].artist} – ` : ""}{rips[0].album || rips[0].folder}</b>.
          {rips[0].verdict === "problems" ? " The rip log reports errors." : ""} eSync can fit it into the album and fix names, tags and cover.
          {rips.length > 1 ? ` (${rips.length - 1} more after this one.)` : ""}
        </Alert>
      )}

      {view === "songs" && filter?.kind === "album" && visible.length > 0 && (
        <Stack direction="row" spacing={isPhone ? 2 : 3} alignItems="flex-end">
          <Cover rel={visible[0].rel} size={256} px={isPhone ? 96 : 140} />
          <Box sx={{ minWidth: 0 }}>
            <Typography variant="h5" noWrap>{visible[0].album || "Unknown album"}</Typography>
            <Typography color="text.secondary" noWrap>
              {artistOf(visible[0]) || "Unknown artist"}{visible[0].year ? ` · ${visible[0].year}` : ""} · {visible.length} {visible.length === 1 ? "song" : "songs"}
            </Typography>
            <Stack direction="row" spacing={1} sx={{ mt: 1.5 }}>
              <Button variant="contained" startIcon={<PlayArrowIcon />} onClick={() => player.play(visible.map((t) => t.rel), 0)}>Play</Button>
              {isPhone
                ? <IconButton aria-label="Add to queue" onClick={() => player.enqueue(visible.map((t) => t.rel), "end").then(() => notify("Album added to the queue", "success"))}><AddToQueueIcon /></IconButton>
                : <Button startIcon={<AddToQueueIcon />} onClick={() => player.enqueue(visible.map((t) => t.rel), "end").then(() => notify("Album added to the queue", "success"))}>Add to queue</Button>}
              {!isPhone && <Button startIcon={<EditIcon />} onClick={() => editRels(visible.map((t) => t.rel))}>Edit album info</Button>}
              {offline.enabled && (() => {
                const rels = visible.map((t) => t.rel);
                const kept = rels.every((r) => offline.kept.has(r));
                return <Button startIcon={kept ? <DownloadDoneIcon /> : <DownloadIcon />} onClick={() => offline.keep(rels, !kept).catch((e) => notify(String(e), "error"))}>
                  {kept ? "Downloaded" : "Download"}
                </Button>;
              })()}
            </Stack>
          </Box>
        </Stack>
      )}

      {view === "albums" && (
        albums.length ? (
          <AlbumGrid albums={albums}
            onOpen={(a) => openFilter({ kind: "album", value: a.key, label: `Album: ${a.title || "Unknown"}` })}
            onPlay={(a) => player.play(a.rels, 0)}
            onMenu={(a, x, y) => setMenu({ x, y, rels: a.rels })} />
        ) : <Typography color="text.secondary">No albums match.</Typography>
      )}
      {view === "artists" && (
        <GroupList groups={artists} onOpen={(g) => openFilter({ kind: "artist", value: fold(g.name), label: `Artist: ${g.name || "Unknown"}` }, "albums")} />
      )}
      {view === "genres" && (
        <GroupList groups={genres} onOpen={(g) => openFilter({ kind: "genre", value: fold(g.name), label: `Genre: ${g.name || "None"}` }, "albums")} />
      )}
      {view === "folders" && (
        <FolderBrowser songs={folderSongs} folder={folder} onFolder={setFolder} playingRel={status?.rel ?? null}
          onPlay={(rels, start) => player.play(rels, start)}
          onMenu={(rels, x, y, f) => setMenu({ x, y, rels, folder: f })} sleepFolders={sleepFolders} />
      )}
      {view === "fix" && fixCounts && (
        <Box sx={{ flex: 1, minHeight: 0, overflow: "auto" }}>
          <Typography color="text.secondary" sx={{ mb: 2, maxWidth: 760 }}>
            Songs with missing or messy info. Open a list, select songs (Ctrl+A selects all), and choose Edit info. Every change can be undone from Edits.
          </Typography>
          <Stack spacing={1.5} sx={{ maxWidth: 760 }}>
            <Box sx={{ p: 2, borderRadius: 3, bgcolor: "background.paper", display: "flex", alignItems: "center", gap: 2 }}>
              <Box sx={{ flex: 1 }}>
                <Typography sx={{ fontWeight: 600 }}>Duplicates</Typography>
                <Typography variant="body2" color="text.secondary">Songs that are in your library more than once. Extra copies can be set aside (moved, not deleted).</Typography>
              </Box>
              <Button onClick={() => setDupes(true)}>Find</Button>
            </Box>
            <Box sx={{ p: 2, borderRadius: 3, bgcolor: "background.paper", display: "flex", alignItems: "center", gap: 2 }}>
              <Box sx={{ flex: 1 }}>
                <Typography sx={{ fontWeight: 600 }}>Library standard</Typography>
                <Typography variant="body2" color="text.secondary">Albums with missing or repeated track numbers (like every song numbered 01), and files not named 01 - Title. The right order comes from the rip's playlist or the iPod's older copies. You see every change first.</Typography>
              </Box>
              <Button onClick={() => setStandard([])}>Check</Button>
            </Box>
            <Box sx={{ p: 2, borderRadius: 3, bgcolor: "background.paper", display: "flex", alignItems: "center", gap: 2 }}>
              <Box sx={{ flex: 1 }}>
                <Typography sx={{ fontWeight: 600 }}>File names</Typography>
                <Typography variant="body2" color="text.secondary">Rename files and folders to Album artist / Album / 01 - Title from their tags. You see every change first.</Typography>
              </Box>
              <Button onClick={() => setTidy(tracks.map((t) => t.rel))}>Check</Button>
            </Box>
            {FIXES.map((f) => {
              const n = fixCounts[f.id];
              const isArt = f.id === "no_cover";
              return (
                <Box key={f.id} sx={{ p: 2, borderRadius: 3, bgcolor: "background.paper", display: "flex", alignItems: "center", gap: 2 }}>
                  <Box sx={{ flex: 1 }}>
                    <Typography sx={{ fontWeight: 600 }}>{f.label}</Typography>
                    <Typography variant="body2" color="text.secondary">{f.help}</Typography>
                  </Box>
                  {isArt && missingArt === null ? (
                    <Button onClick={checkArt} disabled={checkingArt}>{checkingArt ? "Checking…" : "Check"}</Button>
                  ) : (
                    <Button disabled={!n} onClick={() => openFilter({ kind: "fix", value: f.id, label: f.label })}>
                      {n ? `${n.toLocaleString()} ${isArt ? (n === 1 ? "album" : "albums") : n === 1 ? "song" : "songs"}` : "All good"}
                    </Button>
                  )}
                </Box>
              );
            })}
          </Stack>
        </Box>
      )}

      {view === "songs" && <Box sx={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column", bgcolor: "background.paper", borderRadius: 3, overflow: "hidden" }}>
        {!isPhone && <Box sx={{ display: "grid", gridTemplateColumns: grid, alignItems: "center", px: 1, height: 40, borderBottom: 1, borderColor: "divider", flexShrink: 0 }}>
          <span />
          {cols.map((c) => (
            <Typography key={c.key} variant="caption" onClick={() => header(c.key)}
              sx={{ cursor: "pointer", fontWeight: 600, color: sort.key === c.key ? "primary.main" : "text.secondary", textAlign: c.align, px: 1, userSelect: "none" }}>
              {c.label}{sort.key === c.key ? (sort.desc ? " ↓" : " ↑") : ""}
            </Typography>
          ))}
        </Box>}
        <Box ref={scroller} onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)} sx={{ flex: 1, overflow: "auto", position: "relative" }}>
          {loaded && !tracks.length && !scan && (
            <Typography color="text.secondary" sx={{ p: 3 }}>No music found in {settings.library_root}.</Typography>
          )}
          <Box sx={{ height: visible.length * ROW, position: "relative" }}>
            {visible.slice(first, last).map((t, k) => {
              const i = first + k;
              const playing = status?.rel === t.rel && status.state !== "stopped";
              const sel = selected.has(t.rel);
              if (isPhone) return (
                // Phone: tap plays from here, a long press opens the menu.
                <Box key={t.rel} onClick={() => playFrom(i)} onContextMenu={(e) => contextMenu(e, i)}
                  sx={{
                    position: "absolute", top: i * ROW, left: 0, right: 0, height: ROW, px: 1.5,
                    display: "grid", gridTemplateColumns: "minmax(0, 1fr) auto", columnGap: 1, alignItems: "center", userSelect: "none",
                    WebkitTouchCallout: "none", bgcolor: sel ? "action.selected" : "transparent",
                    color: playing ? "primary.main" : "text.primary",
                  }}>
                  <Box sx={{ minWidth: 0 }}>
                    <Typography variant="body2" noWrap sx={{ fontWeight: playing ? 700 : 500 }}>
                      {offline.enabled && offline.onPhone.has(t.rel) && <DownloadDoneIcon sx={{ fontSize: 14, mr: 0.5, verticalAlign: "-2px", color: offline.kept.has(t.rel) ? "primary.main" : "text.disabled" }} />}
                      {t.title}
                    </Typography>
                    <Typography variant="caption" noWrap component="div" color={playing ? "inherit" : "text.secondary"}>
                      {[t.artist, t.album].filter(Boolean).join(" · ")}
                    </Typography>
                  </Box>
                  <Box onClick={(e) => e.stopPropagation()}>
                    <Stars value={t.rating} onChange={(v) => rateSongs([t.rel], v)} />
                  </Box>
                </Box>
              );
              return (
                <Box key={t.rel} onClick={(e) => click(e, i)} onDoubleClick={() => playFrom(i)} onContextMenu={(e) => contextMenu(e, i)}
                  sx={{
                    position: "absolute", top: i * ROW, left: 0, right: 0, height: ROW, px: 1,
                    display: "grid", gridTemplateColumns: grid, alignItems: "center", cursor: "default", userSelect: "none",
                    bgcolor: sel ? "action.selected" : "transparent", "&:hover": { bgcolor: sel ? "action.selected" : "action.hover" },
                    color: playing ? "primary.main" : "text.primary",
                  }}>
                  <Box sx={{ textAlign: "center", lineHeight: 0, color: "primary.main" }}>{playing && <VolumeUpIcon sx={{ fontSize: 18 }} />}</Box>
                  <Typography variant="body2" noWrap sx={{ px: 1, fontWeight: playing ? 600 : 400 }}>{t.title}</Typography>
                  <Typography variant="body2" noWrap sx={{ px: 1 }} color={playing ? "inherit" : "text.secondary"}>{t.artist}</Typography>
                  {cols.some((c) => c.key === "album") && <Typography variant="body2" noWrap sx={{ px: 1 }} color={playing ? "inherit" : "text.secondary"}>{t.album}</Typography>}
                  <Typography variant="body2" noWrap sx={{ px: 1, textAlign: "right", fontVariantNumeric: "tabular-nums" }} color="text.secondary">
                    {t.duration_ms ? formatTime(t.duration_ms) : ""}
                  </Typography>
                  <Box sx={{ px: 1 }}>
                    <Stars value={t.rating} onChange={(v) => rateSongs([t.rel], v)} />
                  </Box>
                  {cols.some((c) => c.key === "quality") && <Typography variant="caption" noWrap sx={{ px: 1 }} color="text.secondary">{formatQuality(t.codec, t.bits, t.sample_rate)}</Typography>}
                </Box>
              );
            })}
          </Box>
        </Box>
      </Box>}

      <Menu open={!!menu} onClose={() => setMenu(null)} anchorReference="anchorPosition" anchorPosition={menu ? { top: menu.y, left: menu.x } : undefined}>
        <MenuItem onClick={() => { if (menu) player.play(menu.rels, 0); setMenu(null); }}>
          <ListItemIcon><PlayArrowIcon fontSize="small" /></ListItemIcon>Play{menu && menu.rels.length > 1 ? ` ${menu.rels.length} songs` : ""}
        </MenuItem>
        <MenuItem onClick={() => { if (menu) player.enqueue(menu.rels, "next"); setMenu(null); }}>
          <ListItemIcon><QueuePlayNextIcon fontSize="small" /></ListItemIcon>Play next
        </MenuItem>
        <MenuItem onClick={() => { if (menu) player.enqueue(menu.rels, "end"); setMenu(null); }}>
          <ListItemIcon><AddToQueueIcon fontSize="small" /></ListItemIcon>Add to queue
        </MenuItem>
        <MenuItem onClick={async () => {
          if (!menu) return;
          const m = menu;
          setMenu(null);
          try {
            setAddMenu({ x: m.x, y: m.y, rels: m.rels, lists: await api.playlistsList() });
          } catch (e) {
            notify(String(e), "error");
          }
        }}>
          <ListItemIcon><PlaylistAddIcon fontSize="small" /></ListItemIcon>Add to playlist…
        </MenuItem>
        {offline.enabled && menu && (() => {
          const kept = menu.rels.every((r) => offline.kept.has(r));
          return <MenuItem onClick={() => { offline.keep(menu.rels, !kept).catch((e) => notify(String(e), "error")); setMenu(null); }}>
            <ListItemIcon>{kept ? <DownloadDoneIcon fontSize="small" /> : <DownloadIcon fontSize="small" />}</ListItemIcon>{kept ? "Remove download" : "Download"}
          </MenuItem>;
        })()}
        {menu?.folder && (() => {
          const f = menu.folder;
          const on = sleepFolders.some((x) => x.toLowerCase() === f.toLowerCase());
          return <MenuItem onClick={() => {
            api.setSleepFolder(f, !on).then((l) => {
              setSleepFolders(l);
              notify(on ? `Plays in ${f} count again.` : `Plays in ${f} no longer count, and tidying leaves it alone.`);
            }).catch((e) => notify(String(e), "error"));
            setMenu(null);
          }}>
            <ListItemIcon><BedtimeIcon fontSize="small" /></ListItemIcon>{on ? "Count plays again" : "Sleep sounds: don't count plays"}
          </MenuItem>;
        })()}
        {!isPhone && <Divider />}
        {!isPhone && <MenuItem onClick={() => { if (menu) editRels(menu.rels); setMenu(null); }}>
          <ListItemIcon><EditIcon fontSize="small" /></ListItemIcon>Edit info{menu && menu.rels.length > 1 ? ` (${menu.rels.length} songs)` : ""}…
        </MenuItem>}
        {!isPhone && <MenuItem onClick={() => { if (menu) setStandard(menu.rels); setMenu(null); }}>
          <ListItemIcon><RuleIcon fontSize="small" /></ListItemIcon>Fix to library standard…
        </MenuItem>}
        {!isPhone && <MenuItem onClick={() => { if (menu) setRipFolder({ folder: ripFolderOf(menu.rels[0]), pending: false }); setMenu(null); }}>
          <ListItemIcon><AlbumOutlinedIcon fontSize="small" /></ListItemIcon>Fix album after a CD rip…
        </MenuItem>}
        {!isPhone && <MenuItem onClick={() => { if (menu) setTidy(menu.rels); setMenu(null); }}>
          <ListItemIcon><DriveFileMoveIcon fontSize="small" /></ListItemIcon>Tidy file names…
        </MenuItem>}
        {menu && menu.rels.length === 1 && (() => {
          const t = tracks.find((x) => x.rel === menu.rels[0]);
          if (!t) return null;
          return [
            <MenuItem key="album" onClick={() => { openFilter({ kind: "album", value: albumKey(t), label: `Album: ${t.album || "Unknown"}` }); setMenu(null); }}>
              <ListItemIcon><AlbumIcon fontSize="small" /></ListItemIcon>Go to album
            </MenuItem>,
            <MenuItem key="artist" onClick={() => { openFilter({ kind: "artist", value: fold(artistOf(t)), label: `Artist: ${artistOf(t) || "Unknown"}` }, "albums"); setMenu(null); }}>
              <ListItemIcon><PersonIcon fontSize="small" /></ListItemIcon>Go to artist
            </MenuItem>,
          ];
        })()}
        <Divider />
        <MenuItem disableRipple sx={{ "&:hover": { bgcolor: "transparent" } }}>
          <Typography variant="body2" sx={{ mr: 1.5 }}>Rate</Typography>
          <Stars value={0} size={20} onChange={(v) => { if (menu) rateSongs(menu.rels, v); setMenu(null); }} />
        </MenuItem>
      </Menu>

      <Menu open={!!addMenu} onClose={() => setAddMenu(null)} anchorReference="anchorPosition" anchorPosition={addMenu ? { top: addMenu.y, left: addMenu.x } : undefined}
        slotProps={{ paper: { sx: { maxHeight: 420 } } }}>
        <MenuItem onClick={() => { if (addMenu) setNewList(addMenu.rels); setAddMenu(null); }}>
          <ListItemIcon><PlaylistAddIcon fontSize="small" /></ListItemIcon>New playlist…
        </MenuItem>
        {addMenu && addMenu.lists.length > 0 && <Divider />}
        {addMenu?.lists.map((p) => (
          <MenuItem key={p.id} onClick={async () => {
            const rels = addMenu.rels;
            setAddMenu(null);
            try {
              const n = await api.playlistAdd(p.id, rels);
              notify(n === 0 ? `Already in "${p.name}".` : `Added ${n === 1 ? "1 song" : `${n} songs`} to "${p.name}".`, "success");
            } catch (e) {
              notify(String(e), "error");
            }
          }}>{p.name}</MenuItem>
        ))}
      </Menu>

      {newList && (
        <NameDialog title="New playlist" initial="" onClose={() => setNewList(null)} onSubmit={async (name) => {
          const p = await api.playlistCreate(name, newList);
          notify(`Made "${p.name}" with ${p.songs === 1 ? "1 song" : `${p.songs} songs`}.`, "success");
          setNewList(null);
        }} />
      )}

      {tidy && <TidyDialog rels={tidy} onClose={() => setTidy(null)} onDone={(r) => movedDone(r, "Renamed")} />}
      {ripFolder && (
        <RipDialog folder={ripFolder.folder} onClose={() => setRipFolder(null)} onDone={ripDone}
          onDismiss={ripFolder.pending ? async () => {
            try {
              setRips(await api.ripDismiss(ripFolder.folder));
            } catch (e) {
              notify(String(e), "error");
            }
            setRipFolder(null);
          } : undefined} />
      )}
      {standard && <StandardDialog rels={standard} onClose={() => setStandard(null)} onDone={standardDone} />}
      {dupes && <DupesDialog byRel={player.byRel} onClose={() => setDupes(false)} onDone={(r) => movedDone(r, "Set aside")} />}

      {editing && <TagEditor tracks={editing} suggestions={suggestions} onClose={() => setEditing(null)} onSaved={saved} />}

      <Dialog open={!!history} onClose={() => setHistory(null)} maxWidth="sm" fullWidth>
        <DialogTitle>Edits</DialogTitle>
        <DialogContent>
          {history?.length === 0 && <Typography color="text.secondary">No edits yet. Edits you make in the app show up here so you can undo them.</Typography>}
          <List dense>
            {history?.map((b) => (
              <ListItem key={`${b.kind}${b.id}`} secondaryAction={b.undone ? <Typography variant="caption" color="text.secondary">Undone</Typography> : <Button size="small" onClick={() => (b.kind === "tags" ? undo(b.id) : undoMoves(b.id))}>Undo</Button>}>
                <ListItemText primary={b.label} secondary={`${new Date(b.at * 1000).toLocaleString()} · ${b.files} ${b.files === 1 ? "file" : "files"}`} />
              </ListItem>
            ))}
          </List>
        </DialogContent>
        <DialogActions><Button onClick={() => setHistory(null)}>Close</Button></DialogActions>
      </Dialog>
    </Stack>
  );

  async function rateSongs(rels: string[], stars: number) {
    await player.rate(rels, stars);
  }
}

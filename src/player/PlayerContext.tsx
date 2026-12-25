// Player state shared by the now-playing bar, the library and the queue.
import { createContext, ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { android } from "../platform";
import { api, PlayerCommand, QueuePlace, PlayerSettings, PlayerStatus, QueueView, Track } from "../api";

export interface PlayerClock {
  position_ms: number;
  duration_ms: number | null;
}

interface PlayerApi {
  status: PlayerStatus | null;
  queue: QueueView;
  /** Library tracks by relative path (for titles, art, ratings). */
  byRel: Map<string, Track>;
  tracks: Track[];
  /** Increments only when track metadata or list membership changes (not on rating clicks). */
  tracksVersion: number;
  setTracks: (t: Track[]) => void;
  patchTracks: (changed: Track[]) => void;
  /** `start` null shuffles the songs, leaving out intros, outros, skits and silence. */
  play: (rels: string[], start: number | null) => Promise<void>;
  /** True once they're in the queue (a failure has been shown already). */
  enqueue: (rels: string[], place: QueuePlace) => Promise<boolean>;
  /** Move a queue entry from one play position to another. */
  move: (from: number, to: number) => Promise<void>;
  command: (cmd: PlayerCommand, arg?: number) => Promise<void>;
  updateSettings: (patch: Partial<PlayerSettings>) => Promise<void>;
  rate: (rels: string[], stars: number) => Promise<boolean>;
}

const Ctx = createContext<PlayerApi | null>(null);
const ClockCtx = createContext<PlayerClock>({ position_ms: 0, duration_ms: null });

function sameStatusMeta(a: PlayerStatus | null, b: PlayerStatus): boolean {
  if (!a) return false;
  return (
    a.state === b.state &&
    a.item_id === b.item_id &&
    a.path === b.path &&
    a.rel === b.rel &&
    a.codec === b.codec &&
    a.bit_perfect === b.bit_perfect &&
    a.queue_version === b.queue_version &&
    a.error === b.error &&
    a.os_media === b.os_media &&
    a.format?.rate === b.format?.rate &&
    a.format?.channels === b.format?.channels &&
    a.format?.bits === b.format?.bits &&
    a.output?.device === b.output?.device &&
    a.output?.rate === b.output?.rate &&
    a.output?.exclusive === b.output?.exclusive &&
    a.output?.valid_bits === b.output?.valid_bits &&
    a.output?.note === b.output?.note &&
    a.podcast?.show_id === b.podcast?.show_id &&
    a.podcast?.show === b.podcast?.show &&
    a.podcast?.guid === b.podcast?.guid &&
    a.podcast?.title === b.podcast?.title &&
    JSON.stringify(a.settings) === JSON.stringify(b.settings)
  );
}

function foldSort(s: string): string {
  return s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
}

function stripThe(s: string): string {
  return s.startsWith("The ") || s.startsWith("the ") ? s.slice(4) : s;
}

function shelfKey(t: Track): [string, string, number, number, string] {
  const artist = t.album_artist || t.artist;
  return [foldSort(stripThe(artist)), foldSort(t.album), t.disc ?? 0, t.track ?? 0, t.rel.toLowerCase()];
}

function cmpShelf(a: [string, string, number, number, string], b: [string, string, number, number, string]): number {
  for (let i = 0; i < 5; i++) {
    if (a[i] < b[i]) return -1;
    if (a[i] > b[i]) return 1;
  }
  return 0;
}

export function usePlayer(): PlayerApi {
  const v = useContext(Ctx);
  if (!v) throw new Error("usePlayer outside PlayerProvider");
  return v;
}

export function usePlayerClock(): PlayerClock {
  return useContext(ClockCtx);
}

export function PlayerProvider({ children, onError }: { children: ReactNode; onError: (msg: string) => void }) {
  const [status, setStatus] = useState<PlayerStatus | null>(null);
  const [clock, setClock] = useState<PlayerClock>({ position_ms: 0, duration_ms: null });
  const [queue, setQueue] = useState<QueueView>({ items: [], current: null });
  const [tracks, setTracksState] = useState<Track[]>([]);
  const [tracksVersion, setTracksVersion] = useState(0);
  const [byRel, setByRel] = useState<Map<string, Track>>(new Map());
  const statusRef = useRef<PlayerStatus | null>(null);
  const tracksRef = useRef<Track[]>([]);
  const byRelRef = useRef<Map<string, Track>>(new Map());
  const lastError = useRef<string | null>(null);

  const setTracks = useCallback((t: Track[]) => {
    const map = new Map(t.map((x) => [x.rel, x]));
    tracksRef.current = t;
    byRelRef.current = map;
    setTracksState(t);
    setByRel(map);
    setTracksVersion((v) => v + 1);
  }, []);

  const patchTracks = useCallback((changed: Track[]) => {
    if (changed.length === 0) return;
    const prev = tracksRef.current;
    const map = new Map(byRelRef.current);
    const updates = new Map(changed.map((c) => [c.rel.toLowerCase(), c]));
    let resort = false;
    const next = prev.map((t) => {
      const u = updates.get(t.rel.toLowerCase());
      if (!u) return t;
      updates.delete(t.rel.toLowerCase());
      if (u.rel !== t.rel) map.delete(t.rel);
      map.set(u.rel, u);
      if (
        u.artist !== t.artist ||
        u.album_artist !== t.album_artist ||
        u.album !== t.album ||
        u.disc !== t.disc ||
        u.track !== t.track
      ) {
        resort = true;
      }
      return u;
    });
    if (updates.size > 0) {
      for (const u of updates.values()) {
        next.push(u);
        map.set(u.rel, u);
      }
      resort = true;
    }
    if (resort) {
      const keyed = next.map((t) => [t, shelfKey(t)] as const);
      keyed.sort((a, b) => cmpShelf(a[1], b[1]));
      for (let i = 0; i < keyed.length; i++) next[i] = keyed[i][0];
    }
    tracksRef.current = next;
    byRelRef.current = map;
    setTracksState(next);
    setByRel(map);
    setTracksVersion((v) => v + 1);
  }, []);

  const applyLocalRatings = useCallback((ratingOf: (lowerRel: string) => number | undefined) => {
    const map = new Map(byRelRef.current);
    let changed = false;
    const next = tracksRef.current.map((t) => {
      const r = ratingOf(t.rel.toLowerCase());
      if (r === undefined || r === t.rating) return t;
      changed = true;
      const updated = { ...t, rating: r };
      map.set(t.rel, updated);
      return updated;
    });
    if (!changed) return;
    tracksRef.current = next;
    byRelRef.current = map;
    setTracksState(next);
    setByRel(map);
  }, []);

  // Receive player status and queue changes pushed from the backend (no polling).
  useEffect(() => {
    let alive = true;
    const applyStatus = (s: PlayerStatus) => {
      if (!alive) return;
      setClock((prev) =>
        prev.position_ms === s.position_ms && prev.duration_ms === s.duration_ms
          ? prev
          : { position_ms: s.position_ms, duration_ms: s.duration_ms }
      );
      if (!sameStatusMeta(statusRef.current, s)) {
        statusRef.current = s;
        setStatus(s);
      } else {
        statusRef.current = s;
      }
      if (s.error && s.error !== lastError.current) onError(s.error);
      lastError.current = s.error;
    };
    const applyQueue = (q: QueueView) => {
      if (!alive) return;
      setQueue(q);
    };

    const unStatus = api.onPlayerStatus(applyStatus);
    const unRatings = api.onRatingsChanged(({ rels, stars }) => {
      const set = new Set(rels.map((r) => r.toLowerCase()));
      applyLocalRatings((k) => (set.has(k) ? stars : undefined));
    });
    const unQueue = api.onPlayerQueue(applyQueue);

    // Initial snapshot before subsequent push events arrive.
    api.playerStatus().then(applyStatus).catch(() => {});
    api.playerQueue().then(applyQueue).catch(() => {});

    return () => {
      alive = false;
      unStatus.then((f) => f());
      unRatings.then((f) => f());
      unQueue.then((f) => f());
    };
  }, [onError, applyLocalRatings]);

  // Phone: while music plays, Android shows a notification that keeps
  // eSync running with the screen off.
  const playingState = status?.state === "playing";
  const playingRel = status?.rel ?? null;
  useEffect(() => {
    if (!android) return;
    const t = playingRel ? byRel.get(playingRel) : undefined;
    const title = t ? [t.title, t.artist].filter(Boolean).join(" · ") : "";
    try {
      android.playing(playingState, title);
    } catch {
      // the bridge is gone (app closing)
    }
  }, [playingState, playingRel, byRel]);

  const tryIt = useCallback(async (p: Promise<unknown>) => {
    try {
      await p;
      return true;
    } catch (e) {
      onError(String(e));
      return false;
    }
  }, [onError]);
  const wrap = useCallback(async (p: Promise<unknown>) => { await tryIt(p); }, [tryIt]);

  const play = useCallback((rels: string[], start: number | null) => wrap(api.play(rels, start)), [wrap]);
  const enqueue = useCallback((rels: string[], place: QueuePlace) => tryIt(api.enqueue(rels, place)), [tryIt]);
  const move = useCallback((from: number, to: number) => wrap(api.playerMove(from, to)), [wrap]);
  const command = useCallback((cmd: PlayerCommand, arg?: number) => wrap(api.playerCommand(cmd, arg)), [wrap]);
  const updateSettings = useCallback(async (patch: Partial<PlayerSettings>) => {
    const cur = statusRef.current;
    if (!cur) return;
    const next = { ...cur.settings, ...patch };
    const updated = { ...cur, settings: next };
    statusRef.current = updated;
    setStatus(updated);
    await wrap(api.setPlayerSettings(next));
  }, [wrap]);
  const rate = useCallback(async (rels: string[], stars: number) => {
    const set = new Set(rels.map((r) => r.toLowerCase()));
    const prevRatings = new Map<string, number>();
    for (const t of tracksRef.current) {
      const k = t.rel.toLowerCase();
      if (set.has(k)) prevRatings.set(k, t.rating);
    }
    applyLocalRatings((k) => (set.has(k) ? stars : undefined));
    try {
      const ok = await api.setRating(rels, stars);
      if (!ok) applyLocalRatings((k) => prevRatings.get(k));
      return ok;
    } catch (e) {
      applyLocalRatings((k) => prevRatings.get(k));
      onError(String(e));
      return false;
    }
  }, [applyLocalRatings, onError]);

  const value = useMemo<PlayerApi>(
    () => ({
      status,
      queue,
      byRel,
      tracks,
      tracksVersion,
      setTracks,
      patchTracks,
      play,
      enqueue,
      move,
      command,
      updateSettings,
      rate,
    }),
    [status, queue, byRel, tracks, tracksVersion, setTracks, patchTracks, play, enqueue, move, command, updateSettings, rate]
  );

  return (
    <Ctx.Provider value={value}>
      <ClockCtx.Provider value={clock}>{children}</ClockCtx.Provider>
    </Ctx.Provider>
  );
}

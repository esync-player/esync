// Player state shared by the now-playing bar, the library and the queue.
import { createContext, ReactNode, useCallback, useContext, useEffect, useRef, useState } from "react";
import { android } from "../platform";
import { api, PlayerCommand, QueuePlace, PlayerSettings, PlayerStatus, QueueView, Track } from "../api";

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
  enqueue: (rels: string[], place: QueuePlace) => Promise<void>;
  /** Move a queue entry from one play position to another. */
  move: (from: number, to: number) => Promise<void>;
  command: (cmd: PlayerCommand, arg?: number) => Promise<void>;
  updateSettings: (patch: Partial<PlayerSettings>) => Promise<void>;
  rate: (rels: string[], stars: number) => Promise<boolean>;
}

const Ctx = createContext<PlayerApi | null>(null);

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

export function PlayerProvider({ children, onError }: { children: ReactNode; onError: (msg: string) => void }) {
  const [status, setStatus] = useState<PlayerStatus | null>(null);
  const [queue, setQueue] = useState<QueueView>({ items: [], current: null });
  const [tracks, setTracksState] = useState<Track[]>([]);
  const [tracksVersion, setTracksVersion] = useState(0);
  const [byRel, setByRel] = useState<Map<string, Track>>(new Map());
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

  // Receive player status and queue changes pushed from the backend (no polling).
  useEffect(() => {
    let alive = true;
    const applyStatus = (s: PlayerStatus) => {
      if (!alive) return;
      setStatus(s);
      if (s.error && s.error !== lastError.current) onError(s.error);
      lastError.current = s.error;
    };
    const applyQueue = (q: QueueView) => {
      if (!alive) return;
      setQueue(q);
    };

    const unStatus = api.onPlayerStatus(applyStatus);
    const unRatings = api.onRatingsChanged(({ rels, stars }) => {
      const changed = rels.map((r) => byRelRef.current.get(r) ?? [...byRelRef.current.values()].find((t) => t.rel.toLowerCase() === r.toLowerCase()))
        .filter((t): t is Track => !!t)
        .map((t) => ({ ...t, rating: stars }));
      patchTracks(changed);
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
  }, [onError, patchTracks]);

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

  const wrap = async (p: Promise<unknown>) => {
    try {
      await p;
    } catch (e) {
      onError(String(e));
    }
  };

  const value: PlayerApi = {
    status,
    queue,
    byRel,
    tracks,
    tracksVersion,
    setTracks,
    patchTracks,
    play: (rels, start) => wrap(api.play(rels, start)),
    enqueue: (rels, place) => wrap(api.enqueue(rels, place)),
    move: (from, to) => wrap(api.playerMove(from, to)),
    command: (cmd, arg) => wrap(api.playerCommand(cmd, arg)),
    updateSettings: async (patch) => {
      if (!status) return;
      const next = { ...status.settings, ...patch };
      setStatus({ ...status, settings: next });
      await wrap(api.setPlayerSettings(next));
    },
    rate: async (rels, stars) => {
      const set = new Set(rels.map((r) => r.toLowerCase()));
      const map = new Map(byRelRef.current);
      const next = tracksRef.current.map((t) => {
        if (!set.has(t.rel.toLowerCase())) return t;
        const updated = { ...t, rating: stars };
        map.set(t.rel, updated);
        return updated;
      });
      tracksRef.current = next;
      byRelRef.current = map;
      setTracksState(next);
      setByRel(map);
      try {
        return await api.setRating(rels, stars);
      } catch (e) {
        onError(String(e));
        return false;
      }
    },
  };

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

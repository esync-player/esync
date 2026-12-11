// Player state shared by the now-playing bar, the library and the queue.
import { createContext, ReactNode, useCallback, useContext, useEffect, useRef, useState } from "react";
import { api, PlayerCommand, PlayerSettings, PlayerStatus, QueueView, Track } from "../api";

interface PlayerApi {
  status: PlayerStatus | null;
  queue: QueueView;
  /** Library tracks by relative path (for titles, art, ratings). */
  byRel: Map<string, Track>;
  tracks: Track[];
  setTracks: (t: Track[]) => void;
  play: (rels: string[], start: number) => Promise<void>;
  enqueue: (rels: string[], next: boolean) => Promise<void>;
  command: (cmd: PlayerCommand, arg?: number) => Promise<void>;
  updateSettings: (patch: Partial<PlayerSettings>) => Promise<void>;
  rate: (rels: string[], stars: number) => Promise<boolean>;
}

const Ctx = createContext<PlayerApi | null>(null);

export function usePlayer(): PlayerApi {
  const v = useContext(Ctx);
  if (!v) throw new Error("usePlayer outside PlayerProvider");
  return v;
}

export function PlayerProvider({ children, onError }: { children: ReactNode; onError: (msg: string) => void }) {
  const [status, setStatus] = useState<PlayerStatus | null>(null);
  const [queue, setQueue] = useState<QueueView>({ items: [], current: null });
  const [tracks, setTracksState] = useState<Track[]>([]);
  const [byRel, setByRel] = useState<Map<string, Track>>(new Map());
  const queueVersion = useRef(-1);
  // The song now playing and how far into it we've heard, for play counts.
  const heard = useRef<{ id: number | null; rel: string | null; counted: boolean }>({ id: null, rel: null, counted: false });
  const lastError = useRef<string | null>(null);

  const setTracks = useCallback((t: Track[]) => {
    setTracksState(t);
    setByRel(new Map(t.map((x) => [x.rel, x])));
  }, []);

  // Poll the engine: fast while playing, slowly otherwise.
  useEffect(() => {
    let alive = true;
    let timer: number | undefined;
    const tick = async () => {
      try {
        const s = await api.playerStatus();
        if (!alive) return;
        setStatus(s);
        // A play counts once half the song (or 4 minutes) has been heard.
        const h = heard.current;
        if (s.item_id !== h.id) heard.current = { id: s.item_id, rel: s.rel, counted: false };
        const dur = s.duration_ms ?? 0;
        if (!heard.current.counted && heard.current.rel && dur > 0 && s.position_ms >= Math.min(dur / 2, 240_000)) {
          heard.current.counted = true;
          api.recordPlay(heard.current.rel).catch(() => {});
        }
        if (s.error && s.error !== lastError.current) onError(s.error);
        lastError.current = s.error;
        if (s.queue_version !== queueVersion.current) {
          queueVersion.current = s.queue_version;
          setQueue(await api.playerQueue());
        }
        timer = window.setTimeout(tick, s.state === "playing" ? 250 : 750);
      } catch {
        timer = window.setTimeout(tick, 1000);
      }
    };
    tick();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [onError]);

  const refresh = async () => {
    try {
      const s = await api.playerStatus();
      setStatus(s);
      if (s.queue_version !== queueVersion.current) {
        queueVersion.current = s.queue_version;
        setQueue(await api.playerQueue());
      }
    } catch {
      // next poll will catch up
    }
  };
  const later = () => window.setTimeout(refresh, 60);

  const wrap = async (p: Promise<unknown>) => {
    try {
      await p;
    } catch (e) {
      onError(String(e));
    }
    later();
  };

  const value: PlayerApi = {
    status,
    queue,
    byRel,
    tracks,
    setTracks,
    play: (rels, start) => wrap(api.play(rels, start)),
    enqueue: (rels, next) => wrap(api.enqueue(rels, next)),
    command: (cmd, arg) => wrap(api.playerCommand(cmd, arg)),
    updateSettings: async (patch) => {
      if (!status) return;
      const next = { ...status.settings, ...patch };
      setStatus({ ...status, settings: next });
      await wrap(api.setPlayerSettings(next));
    },
    rate: async (rels, stars) => {
      const set = new Set(rels);
      setTracks(tracks.map((t) => (set.has(t.rel) ? { ...t, rating: stars } : t)));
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

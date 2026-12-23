// The song playing now: its cover, and its position between the player's updates.
import { useEffect, useState } from "react";
import { api, PlayerStatus, Track } from "../api";
import { usePlayerClock } from "../player/PlayerContext";

export function useArt(status: PlayerStatus | null, size: number): string | null {
  const rel = status?.rel ?? null;
  const show = status?.podcast?.show_id ?? null;
  const [art, setArt] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const load = rel ? api.trackArt(rel, size) : show ? api.podcastCover(show) : Promise.resolve(null);
    load.catch(() => null).then((a) => { if (live) setArt(a); });
    return () => { live = false; };
  }, [rel, show, size]);
  return art;
}

/** Position and length in ms, moving along once a second while playing. */
export function usePosition(status: PlayerStatus | null, fallback?: number | null): { pos: number; dur: number } {
  const clock = usePlayerClock();
  const playing = status?.state === "playing";
  const [now, setNow] = useState(() => Date.now());
  const [from, setFrom] = useState({ pos: 0, t: Date.now() });
  useEffect(() => {
    setFrom({ pos: clock.position_ms, t: Date.now() });
    setNow(Date.now());
  }, [clock.position_ms, status?.item_id]);
  useEffect(() => {
    if (!playing) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [playing]);
  const dur = clock.duration_ms ?? fallback ?? 0;
  return { pos: Math.min(dur || Infinity, from.pos + (playing ? Math.max(0, now - from.t) : 0)), dur };
}

/** The song playing, in a window that hasn't loaded the library. */
export function useSong(status: PlayerStatus | null): Track | null {
  const rel = status?.rel ?? null;
  const [song, setSong] = useState<Track | null>(null);
  useEffect(() => {
    let live = true;
    (rel ? api.trackInfo(rel) : Promise.resolve(null)).catch(() => null).then((t) => { if (live) setSong(t); });
    return () => { live = false; };
  }, [rel]);
  return song;
}

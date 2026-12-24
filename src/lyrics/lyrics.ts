// The playing song's words, and where in them the music is. Every window
// that shows lyrics (main, visualizer, mini player, TV, phone) uses these.
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { api, PlayerStatus } from "../api";

export interface LyricLine {
  ms: number;
  /** Empty where the singing stops for a while. */
  text: string;
}

export interface Lyrics {
  /** Timed lines; empty when the words have no times. */
  lines: LyricLine[];
  plain: string;
  instrumental: boolean;
  /** Null: no words. */
  source: "file" | "lrclib" | null;
  /** The listener's correction: later (+) or sooner (-). */
  offset_ms: number;
  hidden: boolean;
  /** Looking online is on. */
  online: boolean;
  /** The lyrics site couldn't be reached. */
  failed: boolean;
}

export const adjustLyrics = (rel: string, offsetMs: number, hidden: boolean) => invoke<void>("lyrics_adjust", { rel, offsetMs, hidden });
export const setLyricsOnline = (on: boolean) => invoke<boolean>("lyrics_online", { set: on });

/** Skipping through songs doesn't look each one up. */
const SETTLE_MS = 500;

/** The words of `rel`; null while they're being looked up. */
export function useLyrics(rel: string | null): Lyrics | null {
  const [found, setFound] = useState<{ rel: string; lyrics: Lyrics | null } | null>(null);
  const [again, setAgain] = useState(0);
  useEffect(() => {
    const un = listen("lyrics-changed", () => setAgain((n) => n + 1));
    return () => { un.then((f) => f()); };
  }, []);
  const last = useRef<string | null>(null);
  useEffect(() => {
    if (!rel) return;
    let live = true;
    // A correction shows right away.
    const wait = last.current === rel ? 0 : SETTLE_MS;
    last.current = rel;
    const t = window.setTimeout(() => {
      invoke<Lyrics | null>("song_lyrics", { rel }).then((lyrics) => { if (live) setFound({ rel, lyrics }); }).catch(() => {});
    }, wait);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [rel, again]);
  return rel && found?.rel === rel ? found.lyrics : null;
}

/** Whether looking online is on, and a way to change it. */
export function useLyricsOnline(): [boolean, (on: boolean) => void] {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const ask = () => { invoke<boolean>("lyrics_online", { set: null }).then(setOn).catch(() => {}); };
    ask();
    const un = listen("lyrics-changed", ask);
    return () => { un.then((f) => f()); };
  }, []);
  return [on, (v) => { setOn(v); setLyricsOnline(v).catch(() => setOn(!v)); }];
}

interface SongAt { rel: string | null; item_id: number; position_ms: number }

export interface SongClock {
  rel: string | null;
  playing: boolean;
  /** Milliseconds into the song, right now. */
  now: () => number;
}

/** What's heard `leadMs` from now: the song, and a clock that keeps running between the player's updates. */
export function useSongClock(leadMs = 0, on = true): SongClock {
  const [song, setSong] = useState<{ rel: string | null; playing: boolean }>({ rel: null, playing: false });
  const at = useRef({ pos: 0, t: 0, playing: false });
  useEffect(() => {
    if (!on) return;
    let alive = true;
    let seq = 0;
    const take = (rel: string | null, pos: number, playing: boolean, t: number) => {
      const cur = at.current;
      const guess = cur.pos + (cur.playing ? t - cur.t : 0);
      // Updates arrive a little unevenly: only a real difference moves the clock.
      if (playing !== cur.playing || Math.abs(guess - pos) > 120) at.current = { pos, t, playing };
      setSong((s) => (s.rel === rel && s.playing === playing ? s : { rel, playing }));
    };
    const onStatus = (s: PlayerStatus) => {
      if (!alive) return;
      const n = ++seq;
      const playing = s.state === "playing";
      if (!leadMs) {
        take(s.rel, s.position_ms, playing, performance.now());
        return;
      }
      const asked = performance.now();
      invoke<SongAt | null>("song_at", { leadMs: Math.round(leadMs) }).then((a) => {
        if (alive && n === seq && a) take(a.rel, a.position_ms, playing, (asked + performance.now()) / 2);
      }).catch(() => {});
    };
    const un = api.onPlayerStatus(onStatus);
    api.playerStatus().then(onStatus).catch(() => {});
    return () => {
      alive = false;
      un.then((f) => f());
    };
  }, [leadMs, on]);
  const now = useRef(() => {
    const a = at.current;
    return a.pos + (a.playing ? performance.now() - a.t : 0);
  });
  return { ...song, now: now.current };
}

/** The line being sung at `ms` (-1 before the first). */
export function lineAt(lines: LyricLine[], ms: number): number {
  let lo = 0;
  let hi = lines.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].ms <= ms) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

/** A line lights up just before it's sung, so it can be read in time. */
const EARLY_MS = 150;

/** The line being sung now, following the music. */
export function useLine(lyrics: Lyrics | null, clock: SongClock): number {
  const [line, setLine] = useState(-1);
  const lines = lyrics?.lines;
  const offset = lyrics?.offset_ms ?? 0;
  useEffect(() => {
    if (!lines?.length) {
      setLine(-1);
      return;
    }
    const tick = () => setLine(lineAt(lines, clock.now() - offset + EARLY_MS));
    tick();
    // (While paused too: a seek moves the words.)
    const id = window.setInterval(tick, clock.playing ? 60 : 300);
    return () => window.clearInterval(id);
  }, [lines, offset, clock.playing, clock.now]);
  return line;
}

/** With no blank line to mark a break, a line leaves the visualizer after this long. */
const STAY_MS = 9000;
/** After a break, the next line shows this long before it's sung. */
const NEXT_MS = 4000;

export interface Shown {
  now: number | null;
  next: number | null;
}

/** Which lines to lay over a visualizer at `ms`: the one being sung, and the one after. */
export function shownAt(lyrics: Lyrics, ms: number): Shown {
  const { lines } = lyrics;
  const at = ms - lyrics.offset_ms + EARLY_MS;
  const i = lineAt(lines, at);
  const next = lines[i + 1];
  const singing = i >= 0 && !!lines[i].text && at - lines[i].ms < STAY_MS;
  return {
    now: singing ? i : null,
    next: next?.text && (singing || next.ms - at < NEXT_MS) ? i + 1 : null,
  };
}

// The DJ from anywhere on the phone (Home's Start DJ tile, the banner).
import { useEffect, useState } from "react";
import { api } from "../api";

/** Start a DJ show: the PC's newest recording when there's one the phone
 *  hasn't played, else a fresh show. Shuffle and repeat go off while it
 *  plays and come back when it ends (the player sees to that). */
export async function startDj(minutes?: number): Promise<void> {
  const pc = await api.djPcShow().catch(() => null);
  const show = pc?.show ?? (await api.djShow(minutes));
  if (show.sets.length === 0) throw new Error("The DJ needs more music to work with. Give the library a moment to load, then try again.");
  await api.djPlayShow(show);
}

/** Whether a DJ show is playing, kept up to date. */
export function useDjMode(): boolean {
  const [on, setOn] = useState(false);
  useEffect(() => {
    let live = true;
    api.djMode().then((v) => live && setOn(v)).catch(() => {});
    const un = api.onDjMode((v) => live && setOn(v));
    return () => {
      live = false;
      un.then((f) => f());
    };
  }, []);
  return on;
}

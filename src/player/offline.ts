// Phone + Google Drive: which songs are on the phone, and which the listener
// asked to keep for offline. Shared by every page through one poll.
import { useEffect, useState } from "react";
import { api } from "../api";
import { isPhone } from "../platform";

export interface Offline {
  /** Drive is the library (otherwise everything is on the phone already). */
  enabled: boolean;
  onPhone: Set<string>;
  kept: Set<string>;
  keep: (rels: string[], keep: boolean) => Promise<void>;
}

let state: Omit<Offline, "keep"> = { enabled: false, onPhone: new Set(), kept: new Set() };
const subs = new Set<() => void>();
let timer: number | undefined;

async function poll() {
  try {
    const st = await api.driveStatus();
    if (!st.enabled) {
      if (state.enabled) { state = { enabled: false, onPhone: new Set(), kept: new Set() }; subs.forEach((f) => f()); }
      return;
    }
    const p = await api.driveOnPhone();
    state = { enabled: true, onPhone: new Set(p.on_phone), kept: new Set(p.downloads) };
    subs.forEach((f) => f());
  } catch { /* the computer app has no Drive commands in use */ }
}

async function keep(rels: string[], k: boolean) {
  await api.driveDownload(rels, k);
  await poll();
}

export function useOffline(): Offline {
  const [, bump] = useState(0);
  useEffect(() => {
    if (!isPhone) return;
    const f = () => bump((n) => n + 1);
    subs.add(f);
    // Downloads and syncs announce themselves; a slow check catches streamed songs settling in.
    if (subs.size === 1) { poll(); timer = window.setInterval(poll, 60000); }
    const un = api.onDriveProgress(() => poll());
    const un2 = api.onDriveSync(() => poll());
    return () => {
      subs.delete(f);
      if (subs.size === 0) window.clearInterval(timer);
      un.then((u) => u());
      un2.then((u) => u());
    };
  }, []);
  return { ...state, keep };
}

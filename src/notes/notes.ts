// What changed in eSync, in the listener's words. Each change is a file of
// its own in this folder, named <date>-<short-name>.json, so changes made at
// the same time never touch the same file. The name is how eSync remembers
// that a note was read: version numbers are only given out when a release is
// built, and people skip versions, so notes don't mention them.
import { isIOS, isPhone, os } from "../platform";

type Place = "computer" | "phone" | "windows" | "macos" | "linux" | "android" | "ios";

interface NoteFile {
  kind: "new" | "fixed";
  title: string;
  text: string;
  /** Where the change can be seen; everywhere when left out. */
  on?: Place[];
}

export interface Note extends NoteFile {
  id: string;
  /** The day it was made, as YYYY-MM-DD. */
  date: string;
}

const files = import.meta.glob<NoteFile>("./*.json", { eager: true, import: "default" });

const here: Place[] = isPhone
  ? ["phone", isIOS ? "ios" : "android"]
  : ["computer", os as Place];

/** This device's notes, newest first. */
export const NOTES: Note[] = Object.entries(files)
  .map(([path, n]) => {
    const id = path.replace(/^\.\/|\.json$/g, "");
    return { ...n, id, date: id.slice(0, 10) };
  })
  .filter((n) => !n.on || n.on.some((p) => here.includes(p)))
  .sort((a, b) => (a.id < b.id ? 1 : -1));

const SEEN_KEY = "esync.notesSeen";

/** Notes not shown on this device yet. All of them, the first time. */
export function unseenNotes(): Note[] {
  try {
    const seen: unknown = JSON.parse(localStorage.getItem(SEEN_KEY) ?? "[]");
    return Array.isArray(seen) ? NOTES.filter((n) => !seen.includes(n.id)) : NOTES;
  } catch {
    return []; // storage unavailable: better quiet than the same list at every start
  }
}

export function markNotesSeen() {
  try {
    localStorage.setItem(SEEN_KEY, JSON.stringify(NOTES.map((n) => n.id)));
  } catch {
    // storage unavailable
  }
}

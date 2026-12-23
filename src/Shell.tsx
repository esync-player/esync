// What every eSync page needs, whichever window it's in: the theme, the
// settings, the player, and messages along the bottom.
import { ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Alert, Button, CssBaseline, IconButton, Snackbar, ThemeProvider, useMediaQuery } from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { makeTheme } from "./theme";
import { api, Settings } from "./api";
import { PlayerProvider, usePlayer } from "./player/PlayerContext";
import { isPhone } from "./platform";
import { look, Skin, STARTERS, useSkins } from "./skins/skin";

export type ThemePref = "system" | "light" | "dark";
const THEME_KEY = "rbsync.theme";

function loadThemePref(): ThemePref {
  try {
    const v = localStorage.getItem(THEME_KEY);
    if (v === "system" || v === "light" || v === "dark") return v;
  } catch {
    // storage unavailable; fall through to the default
  }
  return "dark";
}

export function useThemePref(): [ThemePref, (p: ThemePref) => void] {
  const [pref, setPref] = useState<ThemePref>(loadThemePref);
  // Changed in another of eSync's windows.
  useEffect(() => {
    const onStorage = (e: StorageEvent) => { if (e.key === THEME_KEY) setPref(loadThemePref()); };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);
  const save = (p: ThemePref) => {
    setPref(p);
    try {
      localStorage.setItem(THEME_KEY, p);
    } catch {
      // not persisted; still applies for this session
    }
  };
  return [pref, save];
}

/** The skin in use (the computer): the chosen one, or the standard look in light or dark. */
export function useSkin(): Skin {
  const { active } = useSkins();
  const [pref] = useThemePref();
  const systemDark = useMediaQuery("(prefers-color-scheme: dark)");
  return active ?? STARTERS[(pref === "system" ? systemDark : pref === "dark") ? 0 : 1];
}

export interface Notify {
  (message: string, severity?: "success" | "error" | "info" | "warning", action?: { label: string; run: () => void }): void;
}

export interface ShellApi {
  settings: Settings | null;
  updateSettings: (next: Settings) => Promise<void>;
  notify: Notify;
  themePref: ThemePref;
  setThemePref: (p: ThemePref) => void;
}

interface Toast { message: string; severity: "success" | "error" | "info" | "warning"; action?: { label: string; run: () => void } }

/** `tool`: a window of its own, with nothing behind its pages. */
export default function Shell({ children, tool = false, clear = false }: {
  children: (s: ShellApi) => ReactNode;
  tool?: boolean;
  /** Nothing behind the page at all (the mini player's odd shapes). */
  clear?: boolean;
}) {
  const [themePref, setThemePref] = useThemePref();
  const systemDark = useMediaQuery("(prefers-color-scheme: dark)");
  const skin = useSkin();
  const mode = isPhone ? (themePref === "system" ? (systemDark ? "dark" : "light") : themePref) : look(skin).dark ? "dark" : "light";
  const theme = useMemo(() => makeTheme(mode, isPhone ? undefined : skin, tool), [mode, skin, tool]);
  const background = clear ? "transparent" : theme.palette.background.default;
  useEffect(() => {
    document.documentElement.style.colorScheme = mode;
    document.documentElement.style.background = background;
    document.body.style.backgroundColor = background;
  }, [mode, background]);

  const [toast, setToast] = useState<Toast | null>(null);
  const notify: Notify = useCallback((message, severity = "info", action) => setToast({ message, severity, action }), []);
  const playerError = useCallback((m: string) => setToast({ message: m, severity: "error" }), []);
  const [settings, updateSettings] = useSettings(notify);

  return (
    <ThemeProvider theme={theme}>
      <CssBaseline />
      <PlayerProvider onError={playerError}>
        <PlayerKeys />
        {children({ settings, updateSettings, notify, themePref, setThemePref })}
      </PlayerProvider>

      <Snackbar open={!!toast} autoHideDuration={toast?.severity === "error" ? null : toast?.action ? 10000 : 5000} onClose={() => setToast(null)}
        anchorOrigin={{ vertical: "bottom", horizontal: "center" }}>
        {toast ? <Alert severity={toast.severity} variant="filled" onClose={() => setToast(null)} sx={{ borderRadius: 1, alignItems: "center" }}
          action={toast.action ? (
            <>
              <Button color="inherit" size="small" onClick={() => { toast.action?.run(); setToast(null); }}>{toast.action.label}</Button>
              <IconButton color="inherit" size="small" aria-label="Close" onClick={() => setToast(null)}><CloseIcon fontSize="small" /></IconButton>
            </>
          ) : undefined}>{toast.message}</Alert> : undefined}
      </Snackbar>
    </ThemeProvider>
  );
}

/** eSync's settings. On the computer several windows show and change them, so each tells the others. */
function useSettings(notify: Notify): [Settings | null, (next: Settings) => Promise<void>] {
  const [settings, setSettings] = useState<Settings | null>(null);
  const me = useRef("");
  useEffect(() => {
    api.getSettings().then(setSettings).catch((e) => notify(String(e), "error"));
    if (isPhone) return;
    me.current = getCurrentWindow().label;
    const un = listen<{ from: string; settings: Settings }>("settings-changed", (e) => {
      if (e.payload.from !== me.current) setSettings(e.payload.settings);
    });
    return () => { un.then((f) => f()); };
  }, [notify]);
  const update = async (next: Settings) => {
    setSettings(next);
    if (!isPhone) emit("settings-changed", { from: me.current, settings: next });
    try {
      await api.saveSettings(next);
    } catch (e) {
      notify(String(e), "error");
    }
  };
  return [settings, update];
}

/** Space plays/pauses; OS media controls handle hardware media keys (with a window-level fallback if unavailable). */
function PlayerKeys() {
  const player = usePlayer();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      const typing = t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable);
      if (e.key === " " && !typing) {
        e.preventDefault();
        player.command("toggle");
      } else if (!player.status?.os_media && !isPhone) {
        // (On the phone the media session already handles these keys: doing
        // it here too would undo every press.)
        if (e.key === "MediaPlayPause") player.command("toggle");
        else if (e.key === "MediaTrackNext") player.command("next");
        else if (e.key === "MediaTrackPrevious") player.command("prev");
        else if (e.key === "MediaStop") player.command("stop");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [player]);
  return null;
}

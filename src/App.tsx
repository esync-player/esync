import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Alert, BottomNavigation, BottomNavigationAction, Box, Button, CssBaseline, IconButton, Snackbar, Stack, ThemeProvider, Tooltip, Typography, useMediaQuery } from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import SyncIcon from "@mui/icons-material/Sync";
import UsbIcon from "@mui/icons-material/Usb";
import QueueMusicIcon from "@mui/icons-material/QueueMusic";
import PaletteIcon from "@mui/icons-material/Palette";
import SettingsIcon from "@mui/icons-material/Settings";
import LibraryMusicIcon from "@mui/icons-material/LibraryMusic";
import AutoAwesomeIcon from "@mui/icons-material/AutoAwesome";
import RadioIcon from "@mui/icons-material/Radio";
import PodcastsIcon from "@mui/icons-material/Podcasts";
import AlbumIcon from "@mui/icons-material/Album";
import DarkModeIcon from "@mui/icons-material/DarkModeOutlined";
import LightModeIcon from "@mui/icons-material/LightModeOutlined";
import { makeTheme } from "./theme";
import { api, Preview, Settings } from "./api";
import DevicePage from "./pages/DevicePage";
import SyncPage from "./pages/SyncPage";
import PlaylistsPage from "./pages/PlaylistsPage";
import SettingsPage from "./pages/SettingsPage";
import ThemesPage from "./pages/ThemesPage";
import LibraryPage from "./pages/LibraryPage";
// Loaded only when opened: Butterchurn and its presets are a few MB.
const VisualizerPage = lazy(() => import("./pages/VisualizerPage"));
import DjPage from "./pages/DjPage";
import PodcastsPage from "./pages/PodcastsPage";
import RipPage from "./pages/RipPage";
import { PlayerProvider, usePlayer } from "./player/PlayerContext";
import NowPlayingBar from "./components/NowPlayingBar";
import QueueDrawer from "./components/QueueDrawer";
import NowPlayingScreen from "./components/NowPlayingScreen";
import BrandMark from "./components/BrandMark";
import SoundDialog from "./components/SoundDialog";
import { UpdateBanner } from "./components/Updates";
import WelcomeDialog from "./components/WelcomeDialog";
import { isPhone } from "./platform";

// The phone app: music on the phone, no iPod, CD or TV tools.
const PHONE_PAGES: Page[] = ["library", "dj", "podcasts", "playlists", "visualizer", "settings"];

// Pages only for syncing an iPod.
const IPOD_PAGES: Page[] = ["device", "sync", "themes"];

type Page = "library" | "rip" | "dj" | "podcasts" | "visualizer" | "device" | "sync" | "playlists" | "themes" | "settings";

// Pages that lay themselves out to fill the window, with their own list scrolling
// inside. Every other page is a column of cards that scrolls as one page.
const FILL_PAGES: Page[] = ["library", "rip", "visualizer", "playlists", "sync"];

const NAV: { id: Page; label: string; icon: JSX.Element }[] = [
  { id: "library", label: "Library", icon: <LibraryMusicIcon /> },
  { id: "rip", label: "Rip CD", icon: <AlbumIcon /> },
  { id: "dj", label: "DJ", icon: <RadioIcon /> },
  { id: "podcasts", label: "Podcasts", icon: <PodcastsIcon /> },
  { id: "visualizer", label: "Visualizer", icon: <AutoAwesomeIcon /> },
  { id: "device", label: "Device", icon: <UsbIcon /> },
  { id: "sync", label: "Sync", icon: <SyncIcon /> },
  { id: "playlists", label: "Playlists", icon: <QueueMusicIcon /> },
  { id: "themes", label: "Themes", icon: <PaletteIcon /> },
  { id: "settings", label: "Settings", icon: <SettingsIcon /> },
];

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

export interface Notify {
  (message: string, severity?: "success" | "error" | "info" | "warning", action?: { label: string; run: () => void }): void;
}

export default function App() {
  const systemDark = useMediaQuery("(prefers-color-scheme: dark)");
  const [themePref, setThemePrefState] = useState<ThemePref>(loadThemePref);
  const mode = themePref === "system" ? (systemDark ? "dark" : "light") : themePref;
  const theme = useMemo(() => makeTheme(mode), [mode]);
  const setThemePref = (p: ThemePref) => {
    setThemePrefState(p);
    try {
      localStorage.setItem(THEME_KEY, p);
    } catch {
      // not persisted; still applies for this session
    }
  };
  useEffect(() => {
    document.documentElement.style.colorScheme = mode;
    document.body.style.backgroundColor = theme.palette.background.default;
  }, [mode, theme]);
  const [page, setPage] = useState<Page>("library");
  const fill = FILL_PAGES.includes(page);
  const [queueOpen, setQueueOpen] = useState(false);
  const [soundOpen, setSoundOpen] = useState(false);
  const [playerOpen, setPlayerOpen] = useState(false);
  const [settings, setSettings] = useState<Settings | null>(null);
  const nav = NAV.filter((n) => settings?.ipod !== false || !IPOD_PAGES.includes(n.id));
  // On short windows the rail drops its labels (they show as tooltips) so it
  // always fits, instead of pushing the whole window into scrolling. A labelled
  // item is about 57px plus 2px spacing; the rail also holds the eSync mark and
  // the dark mode toggle, and sits above the 88px now playing bar.
  const tallRail = useMediaQuery(`(min-height: ${nav.length * 59 + 128 + 88}px)`);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [toast, setToast] = useState<{ message: string; severity: "success" | "error" | "info" | "warning"; action?: { label: string; run: () => void } } | null>(null);

  const notify: Notify = useCallback((message, severity = "info", action) => setToast({ message, severity, action }), []);
  const playerError = useCallback((m: string) => setToast({ message: m, severity: "error" }), []);

  useEffect(() => {
    api.getSettings().then(setSettings).catch((e) => notify(String(e), "error"));
  }, []);

  // A new CD rip finished: say so wherever the listener is. The Library
  // page shows the review.
  const pageRef = useRef(page);
  pageRef.current = page;
  useEffect(() => {
    const un = api.onRipsPending((rips) => {
      if (rips.length === 0 || pageRef.current === "library") return;
      const r = rips[rips.length - 1];
      notify(`New CD rip found: ${r.album || r.folder}. eSync can fix the album for you.`, "info", { label: "Review", run: () => setPage("library") });
    });
    // A good rip was tidied up without asking.
    const un2 = api.onRipFixed((r) => {
      const what = `${r.album || r.folder}${r.artist ? ` by ${r.artist}` : ""}`;
      const paused = r.paused.length ? ` ${r.paused.join(" and ")} paused during the fix and started again.` : "";
      if (r.skipped) {
        notify(`Fixed the new CD rip of ${what}, but ${r.skipped} ${r.skipped === 1 ? "file" : "files"} couldn't be changed. Right-click a song and pick "Fix album after a CD rip" to see why.`, "warning");
      } else {
        notify(`Fixed the new CD rip of ${what}: names, tags and cover now follow the standard. You can undo it in Edits.${paused}`, "success");
      }
    });
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, [notify]);

  // Phone: the Back button closes the player or queue, then returns to the
  // Library; from there Android puts eSync in the background (MainActivity.kt).
  const backRef = useRef<() => boolean>(() => false);
  backRef.current = () => {
    if (playerOpen) { setPlayerOpen(false); return true; }
    if (queueOpen) { setQueueOpen(false); return true; }
    if (soundOpen) { setSoundOpen(false); return true; }
    if ((window as unknown as { esyncPageBack?: () => boolean }).esyncPageBack?.()) return true;
    if (page !== "library") { setPage("library"); return true; }
    return false;
  };
  useEffect(() => {
    if (!isPhone) return;
    (window as unknown as { esyncBack?: () => boolean }).esyncBack = () => backRef.current();
  }, []);

  const updateSettings = async (next: Settings) => {
    setSettings(next);
    try {
      await api.saveSettings(next);
    } catch (e) {
      notify(String(e), "error");
    }
  };

  return (
    <ThemeProvider theme={theme}>
      <CssBaseline />
      <PlayerProvider onError={playerError}>
      <PlayerKeys />
      <Box sx={{ display: "flex", flexDirection: "column", height: "100%", overflow: "hidden" }}>
      <UpdateBanner />
      <Box sx={{ display: "flex", flex: 1, minHeight: 0 }}>
        {/* Material 3 navigation rail (a bar along the bottom on a phone) */}
        {!isPhone && <Stack component="nav" alignItems="center" spacing={tallRail ? 0.25 : 1} sx={{ width: 88, flexShrink: 0, pt: 0, pb: 0.5, bgcolor: "background.default", borderRight: 1, borderColor: "divider", overflow: "hidden" }}>
          {/* eSync mark, centred over the rail with a hairline under it */}
          <Box sx={{ width: "100%", display: "flex", justifyContent: "center", py: "12px", mb: 0, borderBottom: 1, borderColor: "divider", flexShrink: 0 }}>
            <BrandMark size={63} />
          </Box>
          {nav.map((n) => {
            const active = page === n.id;
            const item = (
              <Box key={n.id} onClick={() => setPage(n.id)} role="button" aria-label={n.label} aria-current={active ? "page" : undefined}
                sx={{ display: "flex", flexDirection: "column", alignItems: "center", cursor: "pointer", width: 72, userSelect: "none", flexShrink: 0 }}>
                <Box sx={{ width: 56, height: 32, borderRadius: 16, display: "grid", placeItems: "center",
                  bgcolor: active ? "primary.main" : "transparent", color: active ? "primary.contrastText" : "text.secondary",
                  transition: "background-color 150ms", "&:hover": { bgcolor: active ? "primary.main" : "action.hover" } }}>
                  {n.icon}
                </Box>
                {tallRail && (
                  <Typography variant="caption" sx={{ mt: 0.5, fontWeight: active ? 700 : 500, color: active ? "text.primary" : "text.secondary" }}>
                    {n.label}
                  </Typography>
                )}
              </Box>
            );
            return tallRail ? item : <Tooltip key={n.id} title={n.label} placement="right">{item}</Tooltip>;
          })}
          <Box sx={{ flex: 1 }} />
          <Tooltip title={mode === "dark" ? "Switch to light mode" : "Switch to dark mode"} placement="right">
            <IconButton aria-label="Toggle dark mode" onClick={() => setThemePref(mode === "dark" ? "light" : "dark")}>
              {mode === "dark" ? <LightModeIcon /> : <DarkModeIcon />}
            </IconButton>
          </Tooltip>
        </Stack>}

        <Box component="main" sx={{ flex: 1, minWidth: 0, minHeight: 0, overflow: fill ? "hidden" : "auto", p: isPhone ? 1.5 : fill ? 3 : 4, bgcolor: "background.default" }}>
          {settings && page === "library" && <LibraryPage key={settings.library_root} settings={settings} notify={notify} />}
          {settings && page === "rip" && <RipPage settings={settings} onChange={updateSettings} notify={notify} />}
          {page === "dj" && <DjPage notify={notify} />}
          {page === "podcasts" && <PodcastsPage notify={notify} />}
          {page === "visualizer" && <Suspense fallback={null}><VisualizerPage notify={notify} /></Suspense>}
          {settings && page === "device" && <DevicePage settings={settings} onChange={updateSettings} notify={notify} />}
          {settings && page === "sync" && <SyncPage settings={settings} preview={preview} setPreview={setPreview} notify={notify} />}
          {settings && page === "playlists" && <PlaylistsPage settings={settings} preview={preview} goToSync={() => setPage("sync")} notify={notify} />}
          {settings && page === "themes" && <ThemesPage settings={settings} notify={notify} />}
          {settings && page === "settings" && <SettingsPage settings={settings} onChange={updateSettings} themePref={themePref} onThemeChange={setThemePref} />}
        </Box>
      </Box>
      <NowPlayingBar onQueue={() => setQueueOpen(true)} onSound={() => setSoundOpen(true)} onExpand={() => setPlayerOpen(true)} />
      {isPhone && (
        <BottomNavigation showLabels value={page} onChange={(_, v: Page) => setPage(v)} sx={{ flexShrink: 0, borderTop: 1, borderColor: "divider" }}>
          {NAV.filter((n) => PHONE_PAGES.includes(n.id)).map((n) => (
            <BottomNavigationAction key={n.id} value={n.id} label={n.label} icon={n.icon} sx={{ minWidth: 0, px: 0.5 }} />
          ))}
        </BottomNavigation>
      )}
      </Box>
      {isPhone && <NowPlayingScreen open={playerOpen} onClose={() => setPlayerOpen(false)} onQueue={() => { setPlayerOpen(false); setQueueOpen(true); }} />}
      <QueueDrawer open={queueOpen} onClose={() => setQueueOpen(false)} notify={notify} />
      <SoundDialog open={soundOpen} onClose={() => setSoundOpen(false)} />
      {settings && !settings.welcomed && <WelcomeDialog settings={settings} onDone={(s, dj) => { updateSettings(s); setPage(dj ? "dj" : "library"); }} />}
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

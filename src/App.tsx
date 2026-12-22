import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Alert, Box, Button, CssBaseline, IconButton, Snackbar, ThemeProvider, Tooltip, useMediaQuery } from "@mui/material";
import CloseIcon from "@mui/icons-material/Close";
import SyncIcon from "@mui/icons-material/SyncRounded";
import UsbIcon from "@mui/icons-material/UsbRounded";
import PaletteIcon from "@mui/icons-material/PaletteOutlined";
import SettingsIcon from "@mui/icons-material/SettingsOutlined";
import HomeIcon from "@mui/icons-material/HomeOutlined";
import LibraryMusicIcon from "@mui/icons-material/LibraryMusicOutlined";
import SearchIcon from "@mui/icons-material/SearchRounded";
import GraphicEqIcon from "@mui/icons-material/GraphicEqRounded";
import AlbumIcon from "@mui/icons-material/AlbumOutlined";
import DarkModeIcon from "@mui/icons-material/DarkModeOutlined";
import LightModeIcon from "@mui/icons-material/LightModeOutlined";
import { makeTheme } from "./theme";
import { api, Preview, Settings } from "./api";
import DevicePage from "./pages/DevicePage";
import SyncPage from "./pages/SyncPage";
import PlaylistsPage from "./pages/PlaylistsPage";
import SettingsPage from "./pages/SettingsPage";
import ThemesPage from "./pages/ThemesPage";
import LibraryPage, { Filter, View } from "./pages/LibraryPage";
// Loaded only when opened: Butterchurn and its presets are a few MB.
const VisualizerPage = lazy(() => import("./pages/VisualizerPage"));
const DesktopBackdrop = lazy(() => import("./vis/DesktopBackdrop"));
import DjPage from "./pages/DjPage";
import PodcastsPage from "./pages/PodcastsPage";
import RipPage from "./pages/RipPage";
import { PlayerProvider, usePlayer } from "./player/PlayerContext";
import QueueDrawer from "./components/QueueDrawer";
import SoundDialog from "./components/SoundDialog";
import { UpdateBanner } from "./components/Updates";
import WelcomeDialog from "./components/WelcomeDialog";
import { isPhone } from "./platform";
import PhoneApp from "./phone/PhoneApp";
import HomePage from "./phone/HomePage";
import SearchPage, { LibrarySection } from "./phone/SearchPage";
import { useDjMode } from "./phone/dj";
import Rail, { RailItem } from "./shell/Rail";
import PlayerBar from "./shell/PlayerBar";
import DjBanner from "./shell/DjBanner";
import SectionChips from "./shell/SectionChips";
import { useVisPrefs } from "./vis/prefs";
import { listen } from "@tauri-apps/api/event";

// Pages only for syncing an iPod.
const IPOD_PAGES: Page[] = ["device", "sync", "themes"];

type Page = "home" | "library" | "search" | "visualizer" | "rip" | "device" | "sync" | "themes" | "settings";

// Pages that lay themselves out to fill the window, with their own list
// scrolling inside. Every other page is a column of cards that scrolls as one
// page. (Library fills for the music views and playlists; see `fill` below.)
const FILL_PAGES: Page[] = ["rip", "visualizer", "sync"];

// The phone's four (Home, Library, Search, Visualizer), then what only a
// computer does: ripping CDs and the iPod.
const NAV: RailItem<Page>[] = [
  { id: "home", label: "Home", icon: <HomeIcon /> },
  { id: "library", label: "Library", icon: <LibraryMusicIcon /> },
  { id: "search", label: "Search", icon: <SearchIcon /> },
  { id: "visualizer", label: "Visualizer", icon: <GraphicEqIcon /> },
  { id: "rip", label: "Rip CD", icon: <AlbumIcon />, group: "Computer" },
  { id: "device", label: "Device", icon: <UsbIcon />, group: "iPod" },
  { id: "sync", label: "Sync", icon: <SyncIcon /> },
  { id: "themes", label: "Themes", icon: <PaletteIcon /> },
];

// Library, like the phone's: the music views, then playlists, the DJ and
// podcasts, and (on the computer) the tag clean-up list.
const MUSIC_VIEWS: View[] = ["songs", "albums", "artists", "folders", "genres", "fix"];
const SECTIONS: { id: LibrarySection; label: string }[] = [
  { id: "songs", label: "Songs" },
  { id: "albums", label: "Albums" },
  { id: "artists", label: "Artists" },
  { id: "folders", label: "Folders" },
  { id: "playlists", label: "Playlists" },
  { id: "dj", label: "DJ" },
  { id: "podcasts", label: "Podcasts" },
  { id: "genres", label: "Genres" },
  { id: "fix", label: "Needs attention" },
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
  // Desktop: the visualizer runs behind the window (Settings can turn it off).
  const [visPrefs] = useVisPrefs();
  const backdrop = !isPhone && visPrefs.background;
  const theme = useMemo(() => makeTheme(mode, isPhone, backdrop), [mode, backdrop]);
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
  const [page, setPage] = useState<Page>("home");
  const [section, setSection] = useState<LibrarySection>("songs");
  const [jump, setJump] = useState<{ seq: number; view: View; filter: Filter } | null>(null);
  const musicView = MUSIC_VIEWS.includes(section as View);
  const fill = FILL_PAGES.includes(page) || (page === "library" && (musicView || section === "playlists"));
  const [queueOpen, setQueueOpen] = useState(false);
  const [soundOpen, setSoundOpen] = useState(false);
  const [settings, setSettings] = useState<Settings | null>(null);
  const nav = NAV.filter((n) => settings?.ipod !== false || !IPOD_PAGES.includes(n.id))
    // With no iPod pages the "iPod" heading goes too.
    .map((n) => (n.group === "iPod" && settings?.ipod === false ? { ...n, group: undefined } : n));
  // On short windows the rail drops its labels (they show as tooltips) so it
  // always fits, instead of pushing the whole window into scrolling. A
  // labelled item is 56px; the rail also holds the eSync mark (88px), two
  // group headings, light/dark and Settings, and sits above the 84px player.
  const tallRail = useMediaQuery(`(min-height: ${nav.length * 56 + 88 + 60 + 104 + 84}px)`);
  const djOn = useDjMode();
  const openLibrary = (s: LibrarySection, filter?: Filter) => {
    setSection(s);
    if (MUSIC_VIEWS.includes(s as View)) setJump({ seq: Date.now(), view: s as View, filter: filter ?? null });
    setPage("library");
  };
  // Library sections other than the music views mount on first visit, then stay.
  const [seenPlaylists, setSeenPlaylists] = useState(false);
  useEffect(() => { if (page === "library" && section === "playlists") setSeenPlaylists(true); }, [page, section]);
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
  const sectionRef = useRef(section);
  sectionRef.current = section;
  useEffect(() => {
    const un = api.onRipsPending((rips) => {
      if (rips.length === 0 || (pageRef.current === "library" && MUSIC_VIEWS.includes(sectionRef.current as View))) return;
      const r = rips[rips.length - 1];
      notify(`New CD rip found: ${r.album || r.folder}. eSync can fix the album for you.`, "info", { label: "Review", run: () => openLibrary("songs") });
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
      {isPhone ? (
        <PhoneApp settings={settings} onSettings={updateSettings} notify={notify} themePref={themePref} onThemeChange={setThemePref} />
      ) : <>
      {backdrop && <Suspense fallback={null}><BackdropHost full={page === "visualizer"} /></Suspense>}
      <Box sx={{ position: "relative", zIndex: 1, display: "flex", flexDirection: "column", height: "100%", overflow: "hidden" }}>
      <UpdateBanner />
      <Box sx={{ display: "flex", flex: 1, minHeight: 0 }}>
        <Rail items={nav} active={page === "settings" ? null : page} onPick={setPage} labels={tallRail}
          footer={<>
            <Tooltip title={mode === "dark" ? "Switch to light mode" : "Switch to dark mode"} placement="right">
              <IconButton aria-label="Toggle dark mode" sx={{ borderRadius: 0, width: 48, height: 44 }} onClick={() => setThemePref(mode === "dark" ? "light" : "dark")}>
                {mode === "dark" ? <LightModeIcon /> : <DarkModeIcon />}
              </IconButton>
            </Tooltip>
            <Tooltip title="Settings" placement="right">
              <IconButton aria-label="Settings" aria-current={page === "settings" ? "page" : undefined} onClick={() => setPage("settings")}
                sx={{ borderRadius: 0, width: 48, height: 44, color: page === "settings" ? "primary.main" : "text.secondary", bgcolor: page === "settings" ? "action.selected" : undefined }}>
                <SettingsIcon />
              </IconButton>
            </Tooltip>
          </>} />

        <Box sx={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column" }}>
          {djOn && page !== "visualizer" && <DjBanner notify={notify} />}
          {page === "library" && (
            <Box sx={{ flexShrink: 0, pl: 1.5 }}>
              <SectionChips items={SECTIONS} active={section} onPick={(s) => openLibrary(s)} px={1.5} />
            </Box>
          )}
          <Box component="main" sx={{ flex: 1, minWidth: 0, minHeight: 0, overflow: fill ? "hidden" : "auto",
            p: page === "home" || page === "search" ? 0 : page === "library" ? "8px 24px 24px" : fill ? 3 : 4 }}>
            {page === "home" && <HomePage active djOn={djOn} notify={notify} openDj={() => openLibrary("dj")} openSettings={() => setPage("settings")} />}
            {page === "search" && <SearchPage active openLibrary={openLibrary} />}
            {/* The library stays loaded (Home and Search read it from here). */}
            {settings && (
              <Box sx={{ display: page === "library" && musicView ? "flex" : "none", flexDirection: "column", height: "100%" }}>
                <LibraryPage key={settings.library_root} settings={settings} notify={notify} active={page === "library" && musicView}
                  phoneNav={{ view: musicView ? (section as View) : "songs", setView: (v) => setSection(v), jump }} />
              </Box>
            )}
            {settings && seenPlaylists && (
              <Box sx={{ display: page === "library" && section === "playlists" ? "flex" : "none", flexDirection: "column", height: "100%" }}>
                <PlaylistsPage settings={settings} preview={preview} goToSync={() => setPage("sync")} notify={notify} active={page === "library" && section === "playlists"} />
              </Box>
            )}
            {page === "library" && section === "dj" && <DjPage notify={notify} />}
            {page === "library" && section === "podcasts" && <PodcastsPage notify={notify} />}
            {settings && page === "rip" && <RipPage settings={settings} onChange={updateSettings} notify={notify} />}
            {page === "visualizer" && <Suspense fallback={null}><VisualizerPage notify={notify} backdrop={backdrop} /></Suspense>}
            {settings && page === "device" && <DevicePage settings={settings} onChange={updateSettings} notify={notify} />}
            {settings && page === "sync" && <SyncPage settings={settings} preview={preview} setPreview={setPreview} notify={notify} />}
            {settings && page === "themes" && <ThemesPage settings={settings} notify={notify} />}
            {settings && page === "settings" && <SettingsPage settings={settings} onChange={updateSettings} themePref={themePref} onThemeChange={setThemePref} />}
          </Box>
        </Box>
      </Box>
      <PlayerBar onQueue={() => setQueueOpen(true)} onSound={() => setSoundOpen(true)} />
      </Box>
      <QueueDrawer open={queueOpen} onClose={() => setQueueOpen(false)} notify={notify} />
      <SoundDialog open={soundOpen} onClose={() => setSoundOpen(false)} />
      </>}
      {settings && !settings.welcomed && <WelcomeDialog settings={settings} onDone={(s, dj) => { updateSettings(s); if (!isPhone) { if (dj) openLibrary("dj"); else setPage("home"); } }} />}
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

/** The visualizer behind the desktop window, following the player. */
function BackdropHost({ full }: { full: boolean }) {
  const player = usePlayer();
  const [poppedOut, setPoppedOut] = useState(false);
  useEffect(() => {
    const un = listen<boolean>("vis-window", (e) => setPoppedOut(e.payload));
    return () => { un.then((f) => f()); };
  }, []);
  return <DesktopBackdrop full={full} playing={player.status?.state === "playing"} poppedOut={poppedOut} />;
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

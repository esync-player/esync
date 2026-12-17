// The phone app: four tabs (Home, Library, Search, Visualizer), a slim
// header with the gear, the player above the tabs, and the real visualizer
// running dimmed behind everything. Tapping Visualizer slides the panels
// away and gives it full power.
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { Box, Button, ButtonBase, IconButton, Slide, Stack, Typography } from "@mui/material";
import SettingsIcon from "@mui/icons-material/SettingsOutlined";
import CloseIcon from "@mui/icons-material/CloseRounded";
import HomeIcon from "@mui/icons-material/HomeOutlined";
import LibraryIcon from "@mui/icons-material/LibraryMusicOutlined";
import SearchIcon from "@mui/icons-material/SearchRounded";
import GraphicEqIcon from "@mui/icons-material/GraphicEqRounded";
import { api, Settings } from "../api";
import { usePlayer } from "../player/PlayerContext";
import LibraryPage, { Filter, View } from "../pages/LibraryPage";
import PlaylistsPage from "../pages/PlaylistsPage";
import DjPage from "../pages/DjPage";
import PodcastsPage from "../pages/PodcastsPage";
import SettingsPage from "../pages/SettingsPage";
import NowPlayingScreen from "../components/NowPlayingScreen";
import QueueDrawer from "../components/QueueDrawer";
import BrandMark, { Wordmark } from "../components/BrandMark";
import type { Notify, ThemePref } from "../App";
import { UpdateBanner } from "../components/Updates";
import MiniPlayer from "./MiniPlayer";
import HomePage from "./HomePage";
import SearchPage, { LibrarySection } from "./SearchPage";
import { useDjMode } from "./dj";
import { MONO } from "./look";

// Butterchurn and its presets are a few MB: loaded after the first paint.
const VisLayer = lazy(() => import("./VisLayer"));

type Tab = "home" | "library" | "search" | "vis";

const MUSIC_VIEWS: View[] = ["songs", "albums", "artists", "folders", "genres"];
const SECTIONS: { id: LibrarySection; label: string }[] = [
  { id: "songs", label: "Songs" },
  { id: "albums", label: "Albums" },
  { id: "artists", label: "Artists" },
  { id: "folders", label: "Folders" },
  { id: "playlists", label: "Playlists" },
  { id: "dj", label: "DJ" },
  { id: "podcasts", label: "Podcasts" },
  { id: "genres", label: "Genres" },
];

export default function PhoneApp({ settings, onSettings, notify, themePref, onThemeChange }: {
  settings: Settings | null;
  onSettings: (s: Settings) => void;
  notify: Notify;
  themePref: ThemePref;
  onThemeChange: (p: ThemePref) => void;
}) {
  const player = usePlayer();
  const djOn = useDjMode();
  const [tab, setTab] = useState<Tab>("home");
  // The tab under the visualizer, for when it's put away.
  const [lastTab, setLastTab] = useState<Exclude<Tab, "vis">>("home");
  const [section, setSection] = useState<LibrarySection>("songs");
  const [jump, setJump] = useState<{ seq: number; view: View; filter: Filter } | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [queueOpen, setQueueOpen] = useState(false);
  const [playerOpen, setPlayerOpen] = useState(false);
  const [visFull, setVisFull] = useState(false);
  // Pages other than the music views mount on first visit, then stay.
  const [seen, setSeen] = useState<Set<LibrarySection>>(new Set());
  useEffect(() => setSeen((s) => (s.has(section) ? s : new Set(s).add(section))), [section]);

  const isVis = tab === "vis";
  const view: Tab = isVis ? lastTab : tab;
  const go = (t: Tab) => {
    if (t !== "vis") setLastTab(t);
    setTab(t);
    setVisFull(false);
  };
  const openLibrary = (s: LibrarySection, filter?: Filter) => {
    setSection(s);
    if (MUSIC_VIEWS.includes(s as View)) setJump({ seq: Date.now(), view: s as View, filter: filter ?? null });
    go("library");
  };

  // Phone Back: close what's open, then step back toward Home; from Home,
  // Android puts eSync in the background (MainActivity.kt).
  const backRef = useRef<() => boolean>(() => false);
  backRef.current = () => {
    if (playerOpen) { setPlayerOpen(false); return true; }
    if (queueOpen) { setQueueOpen(false); return true; }
    if (settingsOpen) { setSettingsOpen(false); return true; }
    if (visFull) { setVisFull(false); return true; }
    if (isVis) { setTab(lastTab); return true; }
    if (tab === "library" && MUSIC_VIEWS.includes(section as View) && (window as unknown as { esyncPageBack?: () => boolean }).esyncPageBack?.()) return true;
    if (tab !== "home") { go("home"); return true; }
    return false;
  };
  useEffect(() => {
    (window as unknown as { esyncBack?: () => boolean }).esyncBack = () => backRef.current();
  }, []);

  const playing = player.status?.state === "playing";
  const musicView = MUSIC_VIEWS.includes(section as View);
  const fillPage = view === "library" && (musicView || section === "playlists");
  // Panels slide away while the visualizer has the screen.
  const away = isVis ? { opacity: 0, pointerEvents: "none !important" } : { opacity: 1 };

  return (
    <Box sx={{ position: "relative", height: "100%", overflow: "hidden", bgcolor: "#0A0A0C" }}>
      <Suspense fallback={null}>
        <VisLayer full={isVis} playing={playing} immersive={visFull} onImmersive={setVisFull} />
      </Suspense>

      <Box sx={{ position: "absolute", inset: 0, zIndex: 1, display: "flex", flexDirection: "column", pointerEvents: "none", "& > *": { pointerEvents: "auto" } }}>
        <UpdateBanner />
        {/* Header: the mark on the left, the gear on the right */}
        <Stack direction="row" alignItems="center" className="es-panel"
          sx={{ height: 56, flexShrink: 0, pl: 2, pr: 0.5, gap: 1.25, borderBottom: 1, borderColor: "divider", transition: "transform .45s, opacity .45s",
            transform: isVis ? "translateY(-100%)" : "none", ...away }}>
          <BrandMark size={30} />
          <Wordmark size={21} />
          <Typography sx={{ fontFamily: MONO, fontSize: 10, letterSpacing: "1px", color: "text.secondary", ml: 0.5 }}>
            {view === "library" ? SECTIONS.find((s) => s.id === section)?.label.toUpperCase() : view.toUpperCase()}
          </Typography>
          <Box sx={{ flex: 1 }} />
          <IconButton aria-label="Settings" onClick={() => setSettingsOpen(true)} sx={{ width: 48, height: 48 }}><SettingsIcon /></IconButton>
        </Stack>

        {/* The DJ is on */}
        {djOn && !isVis && (
          <Stack direction="row" alignItems="center" spacing={1.25} sx={{ flexShrink: 0, bgcolor: "#D90429", color: "#fff", pl: 2, pr: 1, py: 0.75 }}>
            <Box sx={{ fontFamily: MONO, fontWeight: 500, fontSize: 11, letterSpacing: "1px", border: "1px solid rgba(255,255,255,.7)", px: 0.6, py: 0.2, flexShrink: 0 }}>DJ ON</Box>
            <Typography sx={{ flex: 1, fontSize: 12.5, lineHeight: 1.35 }}>Shuffle and repeat are off. They come back when the DJ ends.</Typography>
            <Button size="small" onClick={() => api.djEnd().catch((e) => notify(String(e), "error"))}
              sx={{ bgcolor: "#0A0A0C", color: "#fff", borderRadius: 0, px: 1.25, minHeight: 36, fontWeight: 600, "&:hover": { bgcolor: "#0A0A0C" } }}>End DJ</Button>
          </Stack>
        )}

        {/* The page (one scroll area at most) */}
        <Box component="main" sx={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column", transition: "opacity .4s, transform .4s",
          transform: isVis ? "translateY(40px)" : "none", ...away }}>
          {view === "library" && (
            <Stack direction="row" gap={0.75} className="es-noscroll" sx={{ flexShrink: 0, px: 2, pt: 1.5, pb: 1, overflowX: "auto" }}>
              {SECTIONS.map((s) => {
                const on = section === s.id;
                return (
                  <ButtonBase key={s.id} onClick={() => openLibrary(s.id)} aria-pressed={on}
                    sx={{ height: 36, px: 1.5, flexShrink: 0, fontSize: 13, fontWeight: 500, border: "1px solid", borderColor: on ? "#F2F2F4" : "rgba(242,242,244,.25)",
                      bgcolor: on ? "#F2F2F4" : "rgba(10,10,12,.5)", color: on ? "#0A0A0C" : "#F2F2F4" }}>{s.label}</ButtonBase>
                );
              })}
            </Stack>
          )}
          <Box sx={{ flex: 1, minHeight: 0, overflowY: fillPage ? "hidden" : "auto", px: fillPage || view !== "library" ? 0 : 1.5, pb: view === "library" && !fillPage ? 2 : 0 }}>
            {view === "home" && <HomePage active={tab === "home"} djOn={djOn} notify={notify} openDj={() => openLibrary("dj")} openSettings={() => setSettingsOpen(true)} />}
            {view === "search" && <SearchPage active={tab === "search"} openLibrary={openLibrary} />}
            {/* The music views stay mounted (the library loads and checks the
                folder from here), so they keep their place between tabs. */}
            {settings && (
              <Box sx={{ display: view === "library" && musicView ? "flex" : "none", flexDirection: "column", height: "100%", px: 1.5, pt: 0.5 }}>
                <LibraryPage key={settings.library_root} settings={settings} notify={notify}
                  phoneNav={{ view: musicView ? (section as View) : "songs", setView: (v) => setSection(v), jump }} />
              </Box>
            )}
            {settings && seen.has("playlists") && (
              <Box sx={{ display: view === "library" && section === "playlists" ? "flex" : "none", flexDirection: "column", height: "100%", px: 1.5, pt: 0.5 }}>
                <PlaylistsPage settings={settings} preview={null} goToSync={() => {}} notify={notify} />
              </Box>
            )}
            {view === "library" && section === "dj" && <Box sx={{ pt: 0.5 }}><DjPage notify={notify} /></Box>}
            {view === "library" && section === "podcasts" && <Box sx={{ pt: 0.5 }}><PodcastsPage notify={notify} /></Box>}
          </Box>
        </Box>

        {!visFull && <MiniPlayer onExpand={() => setPlayerOpen(true)} onQueue={() => setQueueOpen(true)} />}

        {/* Tabs */}
        {!visFull && (
          <Box component="nav" className="es-panel" sx={{ height: 64, flexShrink: 0, display: "grid", gridTemplateColumns: "repeat(4, minmax(0, 1fr))", borderTop: 1, borderColor: "divider", bgcolor: "rgba(10,10,12,.82)" }}>
            {([
              ["home", "Home", <HomeIcon key="i" />],
              ["library", "Library", <LibraryIcon key="i" />],
              ["search", "Search", <SearchIcon key="i" />],
              ["vis", "Visualizer", <GraphicEqIcon key="i" />],
            ] as [Tab, string, JSX.Element][]).map(([id, label, icon]) => {
              const on = tab === id;
              return (
                <ButtonBase key={id} onClick={() => (on && id === "vis" ? go(lastTab) : go(id))} aria-current={on ? "page" : undefined}
                  sx={{ flexDirection: "column", gap: 0.4, borderTop: "3px solid", borderColor: on ? "primary.main" : "transparent",
                    color: on ? "text.primary" : "#9A9CA3", fontSize: 11, fontWeight: 600, letterSpacing: ".3px" }}>
                  {icon}{label}
                </ButtonBase>
              );
            })}
          </Box>
        )}
      </Box>

      {/* Settings: the gear opens it over everything */}
      <Slide direction="up" in={settingsOpen} mountOnEnter unmountOnExit>
        <Box sx={{ position: "absolute", inset: 0, zIndex: 1200, bgcolor: "background.default", display: "flex", flexDirection: "column", borderTop: "3px solid", borderColor: "primary.main" }}>
          <Stack direction="row" alignItems="center" sx={{ pl: 2, pr: 0.5, height: 56, flexShrink: 0 }}>
            <Typography sx={{ flex: 1, fontFamily: '"Space Grotesk", sans-serif', fontWeight: 700, fontSize: 22 }}>Settings</Typography>
            <IconButton aria-label="Close settings" onClick={() => setSettingsOpen(false)} sx={{ width: 48, height: 48 }}><CloseIcon /></IconButton>
          </Stack>
          <Box sx={{ flex: 1, minHeight: 0, overflowY: "auto", px: 1.5, pb: 3 }}>
            {settings && <SettingsPage settings={settings} onChange={onSettings} themePref={themePref} onThemeChange={onThemeChange} />}
          </Box>
        </Box>
      </Slide>

      <NowPlayingScreen open={playerOpen} onClose={() => setPlayerOpen(false)} onQueue={() => { setPlayerOpen(false); setQueueOpen(true); }} />
      <QueueDrawer open={queueOpen} onClose={() => setQueueOpen(false)} notify={notify} />
    </Box>
  );
}

// The phone app: four tabs (Home, Library, Search, Visualizer), a slim
// header with the gear, the player above the tabs, and the real visualizer
// running dimmed behind everything. Tapping Visualizer slides the panels
// away and gives it full power.
//
// On a tablet the same app spreads out: the tabs become a side rail (the
// computer's), the player runs along the bottom, and Home and Search use
// two columns and wider grids.
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { Box, ButtonBase, IconButton, Slide, Stack, Typography, useMediaQuery } from "@mui/material";
import SettingsIcon from "@mui/icons-material/SettingsOutlined";
import CloseIcon from "@mui/icons-material/CloseRounded";
import HomeIcon from "@mui/icons-material/HomeOutlined";
import LibraryIcon from "@mui/icons-material/LibraryMusicOutlined";
import SearchIcon from "@mui/icons-material/SearchRounded";
import GraphicEqIcon from "@mui/icons-material/GraphicEqRounded";
import { Settings } from "../api";
import { usePlayer } from "../player/PlayerContext";
import LibraryPage, { Filter, Jump, View } from "../pages/LibraryPage";
import PlaylistsPage from "../pages/PlaylistsPage";
import DjPage from "../pages/DjPage";
import PodcastsPage from "../pages/PodcastsPage";
import SettingsPage from "../pages/SettingsPage";
import NowPlayingScreen from "../components/NowPlayingScreen";
import { LibraryPlace, SongMenuProvider } from "../components/SongMenu";
import QueueDrawer from "../components/QueueDrawer";
import BrandMark, { Wordmark } from "../components/BrandMark";
import type { Notify, ThemePref } from "../App";
import { UpdateBanner } from "../components/Updates";
import MiniPlayer from "./MiniPlayer";
import HomePage from "./HomePage";
import IpodPage from "./IpodPage";
import SearchPage, { LibrarySection } from "./SearchPage";
import { useDjMode } from "./dj";
import { MONO } from "./look";
import { canFillIpod, TABLET_QUERY } from "../platform";
import Rail, { RAIL_W, RailItem } from "../shell/Rail";
import PlayerBar from "../shell/PlayerBar";
import DjBanner from "../shell/DjBanner";
import SectionChips from "../shell/SectionChips";

// Loaded after the first paint, so startup stays quick.
const VisLayer = lazy(() => import("./VisLayer"));

type Tab = "home" | "library" | "search" | "vis";

const TABS: RailItem<Tab>[] = [
  { id: "home", label: "Home", icon: <HomeIcon /> },
  { id: "library", label: "Library", icon: <LibraryIcon /> },
  { id: "search", label: "Search", icon: <SearchIcon /> },
  { id: "vis", label: "Visualizer", icon: <GraphicEqIcon /> },
];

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
  ...(canFillIpod ? [{ id: "ipod" as const, label: "iPod" }] : []),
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
  const tablet = useMediaQuery(TABLET_QUERY);
  const [tab, setTab] = useState<Tab>("home");
  // The tab under the visualizer, for when it's put away.
  const [lastTab, setLastTab] = useState<Exclude<Tab, "vis">>("home");
  const [section, setSection] = useState<LibrarySection>("songs");
  const [jump, setJump] = useState<Jump | null>(null);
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

  // Go to album, artist or folder, from any song's menu.
  const goTo = (to: LibraryPlace) => {
    setPlayerOpen(false);
    setQueueOpen(false);
    openLibrary(to.view);
    setJump({ ...to, seq: Date.now() });
  };

  // Phone Back: close what's open, then step back toward Home; from Home,
  // Android puts eSync in the background (MainActivity.kt).
  const backRef = useRef<() => boolean>(() => false);
  const menuBack = useRef<() => boolean>(() => false);
  backRef.current = () => {
    if (menuBack.current()) return true;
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

  const pickTab = (id: Tab) => (tab === id && id === "vis" ? go(lastTab) : go(id));

  // The page (one scroll area at most)
  const page = (
    <Box component="main" sx={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column", transition: "opacity .4s, transform .4s",
      transform: isVis ? "translateY(40px)" : "none", ...away }}>
      {view === "library" && (
        <SectionChips items={SECTIONS} active={section} onPick={(id) => openLibrary(id)} />
      )}
      <Box sx={{ flex: 1, minHeight: 0, overflowY: fillPage ? "hidden" : "auto", px: fillPage || view !== "library" ? 0 : 1.5, pb: view === "library" && !fillPage ? 2 : 0 }}>
        {view === "home" && <HomePage active={tab === "home"} djOn={djOn} notify={notify} openDj={() => openLibrary("dj")} openSettings={() => setSettingsOpen(true)} />}
        {view === "search" && <SearchPage active={tab === "search"} openLibrary={openLibrary} />}
        {/* The music views stay mounted (the library loads and checks the
            folder from here), so they keep their place between tabs. */}
        {settings && (
          <Box sx={{ display: view === "library" && musicView ? "flex" : "none", flexDirection: "column", height: "100%", px: 1.5, pt: 0.5 }}>
            <LibraryPage key={settings.library_root} settings={settings} notify={notify} active={view === "library" && musicView}
              phoneNav={{ view: musicView ? (section as View) : "songs", setView: (v) => setSection(v), jump }} />
          </Box>
        )}
        {settings && seen.has("playlists") && (
          <Box sx={{ display: view === "library" && section === "playlists" ? "flex" : "none", flexDirection: "column", height: "100%", px: 1.5, pt: 0.5 }}>
            <PlaylistsPage settings={settings} preview={null} goToSync={() => {}} notify={notify} active={view === "library" && section === "playlists"} />
          </Box>
        )}
        {view === "library" && section === "dj" && <Box sx={{ pt: 0.5 }}><DjPage notify={notify} /></Box>}
        {/* Stays, so what's ticked is still ticked after a look elsewhere. */}
        {seen.has("ipod") && (
          <Box sx={{ display: view === "library" && section === "ipod" ? "block" : "none", pt: 0.5 }}>
            <IpodPage active={view === "library" && section === "ipod"} notify={notify} />
          </Box>
        )}
        {view === "library" && section === "podcasts" && <Box sx={{ pt: 0.5 }}><PodcastsPage notify={notify} /></Box>}
      </Box>
    </Box>
  );

  return (
    <SongMenuProvider goTo={goTo} notify={notify} back={menuBack}>
    <Box sx={{ position: "relative", height: "100%", overflow: "hidden", bgcolor: "#0A0A0C" }}>
      <Suspense fallback={null}>
        <VisLayer full={isVis} playing={playing} immersive={visFull} onImmersive={setVisFull}
          insetLeft={tablet && !visFull ? RAIL_W : 0} insetBottom={tablet ? 104 : 180} />
      </Suspense>

      {tablet ? (
        <Box sx={{ position: "absolute", inset: 0, zIndex: 1, display: "flex", flexDirection: "column", pointerEvents: "none", "& > *": { pointerEvents: "auto" } }}>
          <UpdateBanner />
          <Box sx={{ flex: 1, minHeight: 0, display: "flex", pointerEvents: "none !important", "& > *": { pointerEvents: "auto" } }}>
            {!visFull && (
              <Rail items={TABS} active={tab} onPick={pickTab} touch
                footer={<IconButton aria-label="Settings" onClick={() => setSettingsOpen(true)} sx={{ width: 56, height: 52, borderRadius: 0 }}><SettingsIcon /></IconButton>} />
            )}
            <Box sx={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", pointerEvents: "none !important", "& > *": { pointerEvents: "auto" } }}>
              {djOn && !isVis && <DjBanner notify={notify} />}
              {page}
            </Box>
          </Box>
          {!visFull && <PlayerBar touch onQueue={() => setQueueOpen(true)} onExpand={() => setPlayerOpen(true)} />}
        </Box>
      ) : (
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
          {djOn && !isVis && <DjBanner notify={notify} />}

          {page}

          {!visFull && <MiniPlayer onExpand={() => setPlayerOpen(true)} onQueue={() => setQueueOpen(true)} />}

          {/* Tabs */}
          {!visFull && (
            <Box component="nav" className="es-panel" sx={{ height: 64, flexShrink: 0, display: "grid", gridTemplateColumns: "repeat(4, minmax(0, 1fr))", borderTop: 1, borderColor: "divider", bgcolor: "rgba(10,10,12,.82)" }}>
              {TABS.map(({ id, label, icon }) => {
                const on = tab === id;
                return (
                  <ButtonBase key={id} onClick={() => pickTab(id)} aria-current={on ? "page" : undefined}
                    sx={{ flexDirection: "column", gap: 0.4, borderTop: "3px solid", borderColor: on ? "primary.main" : "transparent",
                      color: on ? "text.primary" : "#9A9CA3", fontSize: 11, fontWeight: 600, letterSpacing: ".3px" }}>
                    {icon}{label}
                  </ButtonBase>
                );
              })}
            </Box>
          )}
          </Box>
      )}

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
    </SongMenuProvider>
  );
}

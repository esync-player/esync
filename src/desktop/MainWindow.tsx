// The computer's main window: the library, the queue and the player, each
// in a section that can be resized, over the running visualizer. Everything
// else has a window of its own, opened from the eSync button (EMenu).
import { lazy, MutableRefObject, ReactNode, Suspense, useEffect, useRef, useState } from "react";
import { Box, InputBase } from "@mui/material";
import SearchIcon from "@mui/icons-material/SearchRounded";
import { listen } from "@tauri-apps/api/event";
import { api, Preview, Settings } from "../api";
import Shell, { ShellApi, useSkin } from "../Shell";
import { usePlayer } from "../player/PlayerContext";
import LibraryPage, { Filter, Jump, View } from "../pages/LibraryPage";
import PlaylistsPage from "../pages/PlaylistsPage";
import DjPage from "../pages/DjPage";
import PodcastsPage from "../pages/PodcastsPage";
import HomePage from "../phone/HomePage";
import type { LibrarySection } from "../phone/SearchPage";
import { useDjMode } from "../phone/dj";
import { DISPLAY, SMALL_R } from "../phone/look";
import { PaneWidth } from "../phone/wide";
import { LibraryPlace, SongMenuProvider } from "../components/SongMenu";
import SoundDialog from "../components/SoundDialog";
import WelcomeDialog from "../components/WelcomeDialog";
import WhatsNew from "../components/WhatsNew";
import { UpdateBanner } from "../components/Updates";
import DjBanner from "../shell/DjBanner";
import SectionChips from "../shell/SectionChips";
import type { Skin } from "../skins/skin";
import { useVisPrefs } from "../vis/prefs";
import EMenu from "./EMenu";
import SidePanel from "./SidePanel";
import PlayerPanel from "./PlayerPanel";
import LiveFrame from "./LiveFrame";
import { SURFACES } from "../skins/surfaces";
import Splitter, { SPLIT as GAP } from "./Splitter";
import TitleStrip, { STRIP_H, StripButton } from "./TitleStrip";
import { miniSize } from "./mini";
import { PLAYER_H, QUEUE_W, useLayout } from "./layout";
import { closeWin, fillWin, minimizeWin, openMini, openWin, quit, reopenWins, rollWin, useMainHidden, WinId } from "./windows";

// Loaded after the first paint, so startup stays quick.
const DesktopBackdrop = lazy(() => import("../vis/DesktopBackdrop"));

type Section = "home" | LibrarySection;

const MUSIC_VIEWS: View[] = ["songs", "albums", "artists", "folders", "genres", "fix"];
const SECTIONS: { id: Section; label: string }[] = [
  { id: "home", label: "Home" },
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

/** Space around the sections, and the least each one can shrink to. */
const EDGE = 10;
const MIN = { queue: 220, player: 104, library: 400, upper: 180 };
/** Room for the eSync button in the section under it. */
const BADGE_ROOM = 82;

export default function MainWindow() {
  return <Shell>{(shell) => <Main {...shell} />}</Shell>;
}

function useWindowSize() {
  const get = () => ({ w: window.innerWidth, h: window.innerHeight });
  const [size, setSize] = useState(get);
  useEffect(() => {
    const on = () => setSize(get());
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return size;
}

function Main({ settings, updateSettings, notify }: ShellApi) {
  const skin = useSkin();
  const [layout, setLayout] = useLayout();
  const size = useWindowSize();
  const hidden = useMainHidden();
  // Go to album, artist or folder, from any section's song menu.
  const goTo = useRef<(to: LibraryPlace) => void>(() => {});
  const [rolled, setRolled] = useState(false);
  const [soundOpen, setSoundOpen] = useState(false);
  useEffect(() => { reopenWins().catch(() => {}); }, []);

  const toMini = (alone: boolean) => openMini(miniSize(layout.mini ?? skin.mini), alone).catch((e) => notify(String(e), "error"));
  const pick = (id: WinId, open: boolean) => {
    const go = open ? closeWin(id) : id === "mini" ? toMini(false) : openWin(id);
    Promise.resolve(go).catch((e) => notify(String(e), "error"));
  };

  // Living panels need air around them, and their contents kept off their edges.
  const alive = SURFACES[skin.tex].live;
  // (A small window has less of it to give.)
  const SPLIT = alive ? Math.max(16, Math.min(alive.room, Math.round(Math.min(size.w, size.h) * 0.047))) : GAP;
  const PAD = alive ? Math.round(alive.room * 0.7) : EDGE;
  const inset = alive ? Math.min(alive.inset, Math.round(SPLIT * 0.55)) : 0;
  const top = STRIP_H + (alive ? SPLIT : 0);
  const inner = size.w - PAD * 2;
  const queueW = Math.max(MIN.queue, Math.min(layout.queueW, inner - SPLIT - MIN.library));
  const maxPlayer = Math.max(MIN.player, size.h - top - PAD - SPLIT - MIN.upper);
  const playerH = rolled ? size.h - top - PAD : Math.max(MIN.player, Math.min(layout.playerH, maxPlayer));
  // Only the strip and the player are left when it's rolled up.
  const roll = async () => {
    const next = !rolled;
    setRolled(next);
    try {
      await rollWin(next ? top + playerH + PAD : null);
    } catch (e) {
      setRolled(!next);
      notify(String(e), "error");
    }
  };

  const playerTop = skin.player === "top";
  const queueLeft = skin.queue === "left";
  // The section in the top left corner makes room for the eSync button.
  const corner = playerTop || rolled ? "player" : queueLeft ? "queue" : "library";

  const go = (to: LibraryPlace) => {
    if (rolled) roll();
    goTo.current(to);
  };

  return (
    <SongMenuProvider goTo={go} notify={notify}>
      <Backdrop hidden={hidden} bright={layout.bright} own={skin.vis} />
      {alive && <Alive skin={skin} room={SPLIT} hidden={hidden} />}
      <Box sx={{ position: "relative", zIndex: 1, height: "100%", display: "flex", flexDirection: "column", overflow: "hidden", userSelect: "none", border: "1px solid var(--line2)" }}>
        <TitleStrip live={!!alive} onDoubleClick={fillWin} title={<Box component="span" sx={{ fontFamily: DISPLAY, fontWeight: 700, fontSize: 16, letterSpacing: "-.02em" }}>eSync</Box>}
          sx={{ pl: "94px", ...(alive ? { mb: `${SPLIT}px` } : { background: "linear-gradient(color-mix(in srgb, var(--bg) 88%, transparent), color-mix(in srgb, var(--bg) 60%, transparent))" }) }}>
          <StripButton icon={rolled ? "unroll" : "roll"} label={rolled ? "Unroll" : "Roll up to the player"} onClick={roll} />
          <StripButton icon="min" label="Minimize" onClick={minimizeWin} />
          <StripButton icon="fill" label="Fill the screen" onClick={() => { if (rolled) setRolled(false); (rolled ? rollWin(null) : Promise.resolve()).then(fillWin); }} />
          {layout.xToMini
            ? <StripButton icon="close" label="Shrink to the mini player" onClick={() => toMini(true)} />
            : <StripButton icon="close" label="Close eSync" onClick={quit} />}
        </TitleStrip>
        <EMenu hidden={settings?.ipod === false ? ["ipod"] : undefined} onPick={pick} />
        <UpdateBanner />

        <Box sx={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column", p: `0 ${PAD}px ${PAD}px` }}>
          {/* Rolled up, the library stays loaded (the rest reads songs from it). */}
          <Box sx={{ order: 2, flex: 1, minHeight: 0, display: rolled ? "none" : "flex" }}>
            <Panel inset={inset} order={2} grow>
              <Library goTo={goTo} settings={settings} updateSettings={updateSettings} notify={notify} width={inner - SPLIT - queueW - inset * 2} indent={corner === "library" ? BADGE_ROOM - PAD : 0} />
            </Panel>
            <Splitter across size={SPLIT} order={queueLeft ? 1 : 3} label="Resize the queue" value={queueW} sign={queueLeft ? 1 : -1} min={MIN.queue} max={Math.max(MIN.queue, inner - SPLIT - MIN.library)}
              onChange={(v) => setLayout({ queueW: v })} onReset={() => setLayout({ queueW: QUEUE_W })} />
            <Panel inset={inset} order={queueLeft ? 0 : 4} width={queueW}>
              <SidePanel notify={notify} indent={corner === "queue" ? `${BADGE_ROOM}px` : 1.75} />
            </Panel>
          </Box>
          {!rolled && (
            <Splitter across={false} size={SPLIT} order={playerTop ? 1 : 3} label="Resize the player" value={playerH} sign={playerTop ? 1 : -1} min={MIN.player} max={maxPlayer}
              onChange={(v) => setLayout({ playerH: v })} onReset={() => setLayout({ playerH: PLAYER_H })} />
          )}
          <Panel inset={inset} order={playerTop ? 0 : 4} height={playerH}>
            <PlayerPanel height={playerH - inset * 2} width={inner - inset * 2} indent={corner === "player" ? BADGE_ROOM : 12} onSound={() => setSoundOpen(true)} />
          </Panel>
        </Box>
      </Box>
      <WhatsNew settings={settings} />
      <SoundDialog open={soundOpen} onClose={() => setSoundOpen(false)} />
    </SongMenuProvider>
  );
}

/** The library section: chips and a search box over the page they pick. */
function Library({ goTo, settings, updateSettings, notify, width, indent }: {
  /** Set here: opens a place in the library. */
  goTo: MutableRefObject<(to: LibraryPlace) => void>;
  settings: Settings | null;
  updateSettings: ShellApi["updateSettings"];
  notify: ShellApi["notify"];
  width: number;
  /** Room for the eSync button at the top left. */
  indent: number;
}) {
  const [section, setSection] = useState<Section>("home");
  const [jump, setJump] = useState<Jump | null>(null);
  const [query, setQuery] = useState("");
  // Where the search started from, to go back to when it's cleared.
  const before = useRef<Section | null>(null);
  const music = MUSIC_VIEWS.includes(section as View);
  const djOn = useDjMode();
  const [preview, setPreview] = useState<Pick<Preview, "playlists"> | null>(null);

  const open = (s: Section, filter?: Filter) => {
    before.current = null;
    setQuery("");
    setSection(s);
    if (MUSIC_VIEWS.includes(s as View)) setJump({ seq: Date.now(), view: s as View, filter: filter ?? null });
  };
  goTo.current = (to) => {
    open(to.view);
    setJump({ ...to, seq: Date.now() });
  };
  const search = (q: string) => {
    setQuery(q);
    if (q && !music) {
      before.current = section;
      setSection("songs");
      setJump(null);
    } else if (!q && before.current) {
      setSection(before.current);
      before.current = null;
    }
  };

  // Playlists mount on the first visit, then stay.
  const [seenPlaylists, setSeenPlaylists] = useState(false);
  useEffect(() => { if (section === "playlists") setSeenPlaylists(true); }, [section]);

  const sectionRef = useRef(section);
  sectionRef.current = section;
  useEffect(() => {
    const subs = [
      // A new CD rip finished: say so wherever the listener is. The music
      // views show the review themselves.
      api.onRipsPending((rips) => {
        if (rips.length === 0 || MUSIC_VIEWS.includes(sectionRef.current as View)) return;
        const r = rips[rips.length - 1];
        notify(`New CD rip found: ${r.album || r.folder}. eSync can fix the album for you.`, "info", { label: "Review", run: () => open("songs") });
      }),
      // A good rip was tidied up without asking.
      api.onRipFixed((r) => {
        const what = `${r.album || r.folder}${r.artist ? ` by ${r.artist}` : ""}`;
        const paused = r.paused.length ? ` ${r.paused.join(" and ")} paused during the fix and started again.` : "";
        if (r.skipped) {
          notify(`Fixed the new CD rip of ${what}, but ${r.skipped} ${r.skipped === 1 ? "file" : "files"} couldn't be changed. Right-click a song and pick "Fix album after a CD rip" to see why.`, "warning");
        } else {
          notify(`Fixed the new CD rip of ${what}: names, tags and cover now follow the standard. You can undo it in Edits.${paused}`, "success");
        }
      }),
      // The iPod window checked what a sync would do.
      listen<Pick<Preview, "playlists"> | null>("sync-preview", (e) => setPreview(e.payload)),
    ];
    return () => subs.forEach((p) => p.then((f) => f()));
  }, [notify]);

  const page = (show: boolean, children: ReactNode) => <Box sx={{ display: show ? "flex" : "none", flexDirection: "column", height: "100%", p: "4px 16px 16px" }}>{children}</Box>;

  return (
    <PaneWidth.Provider value={width}>
      <Box sx={{ height: "100%", display: "flex", flexDirection: "column" }}>
        <Box sx={{ flexShrink: 0, display: "flex", flexWrap: "wrap", alignItems: "center", columnGap: 1.5, p: "2px 12px 0", pl: `${Math.max(12, indent)}px` }}>
          <Box sx={{ flex: "999 1 420px", minWidth: 0 }}><SectionChips items={SECTIONS} active={section} onPick={(s) => open(s)} px={0} wrap /></Box>
          <Box component="label" sx={{ flex: "1 1 190px", maxWidth: 320, height: 36, my: 0.75, px: 1.25, display: "flex", alignItems: "center", gap: 1, border: "1px solid var(--line2)", borderRadius: SMALL_R, "&:focus-within": { borderColor: "var(--acct)" } }}>
            <SearchIcon sx={{ fontSize: 18 }} />
            <InputBase type="search" value={query} onChange={(e) => search(e.target.value)} placeholder="Search your library" inputProps={{ "aria-label": "Search your library" }} sx={{ flex: 1, fontSize: 13.5 }} />
          </Box>
        </Box>
        {djOn && <DjBanner notify={notify} />}
        <Box component="main" sx={{ flex: 1, minHeight: 0, overflow: music || section === "playlists" ? "hidden" : "auto", p: section === "dj" || section === "podcasts" ? "12px 20px 24px" : 0 }}>
          {section === "home" && <HomePage active djOn={djOn} notify={notify} openDj={() => open("dj")} openSettings={() => openWin("set")} />}
          {/* The library stays loaded (Home and the player read songs from it). */}
          {settings && page(music, (
            <LibraryPage key={settings.library_root} settings={settings} notify={notify} active={music}
              phoneNav={{ view: music ? (section as View) : "songs", setView: setSection, jump, search: { query, set: (q) => { if (!q) before.current = null; setQuery(q); } } }} />
          ))}
          {settings && seenPlaylists && page(section === "playlists", (
            <PlaylistsPage settings={settings} preview={preview} goToSync={() => openWin("ipod")} notify={notify} active={section === "playlists"} />
          ))}
          {section === "dj" && <DjPage notify={notify} />}
          {section === "podcasts" && <PodcastsPage notify={notify} />}
        </Box>
      </Box>
      {settings && !settings.welcomed && <WelcomeDialog settings={settings} onDone={(s, dj) => { updateSettings(s); open(dj ? "dj" : "home"); }} />}
    </PaneWidth.Provider>
  );
}

/** One see-through section over the visualizer. `inset`: its look is drawn by LiveFrame, and what's in it stays this far from the edge. */
function Panel({ inset, order, grow, width, height, children }: { inset: number; order: number; grow?: boolean; width?: number; height?: number; children: ReactNode }) {
  return (
    <Box component="section" data-live={inset ? "" : undefined} sx={{ order, minWidth: 0, minHeight: 0, overflow: "hidden", borderRadius: "var(--r)",
      ...(inset ? { p: `${inset}px` } : { bgcolor: "var(--pan)", backgroundImage: "var(--tex)", borderStyle: "solid", borderWidth: "var(--edge)", borderColor: "var(--edgec)",
        outline: "var(--stitch)", outlineOffset: "-6px", boxShadow: "var(--shadow)" }),
      ...(grow ? { flex: 1 } : { flexShrink: 0, width, height }) }}>
      {children}
    </Box>
  );
}

function Alive({ skin, room, hidden }: { skin: Skin; room: number; hidden: boolean }) {
  return <LiveFrame skin={skin} room={room} playing={usePlayer().status?.state === "playing"} hidden={hidden} />;
}

function Backdrop({ hidden, bright, own }: { hidden: boolean; bright: number; own?: string }) {
  const player = usePlayer();
  const [prefs] = useVisPrefs();
  const [poppedOut, setPoppedOut] = useState(false);
  useEffect(() => {
    const un = listen<boolean>("vis-window", (e) => setPoppedOut(e.payload));
    return () => { un.then((f) => f()); };
  }, []);
  if (!prefs.background) return null;
  return (
    <Suspense fallback={null}>
      <DesktopBackdrop playing={player.status?.state === "playing"} hidden={hidden} poppedOut={poppedOut} bright={bright} own={own} />
    </Suspense>
  );
}

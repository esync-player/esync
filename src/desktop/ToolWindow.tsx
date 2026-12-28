// eSync's smaller windows: the visualizer, ripping CDs, the iPod, skins and
// settings. Each is a page of its own under a slim title strip.
import { lazy, ReactNode, Suspense, useEffect, useState } from "react";
import { Box } from "@mui/material";
import { emit } from "@tauri-apps/api/event";
import Shell, { Notify, ShellApi, useSkin } from "../Shell";
import type { Preview, Settings } from "../api";
import RipPage from "../pages/RipPage";
import DevicePage from "../pages/DevicePage";
import SyncPage from "../pages/SyncPage";
import ThemesPage from "../pages/ThemesPage";
import SettingsPage from "../pages/SettingsPage";
import SectionChips from "../shell/SectionChips";
import { SURFACES } from "../skins/surfaces";
import LiveFrame from "./LiveFrame";
import SkinTool from "./SkinTool";
import { STRIP_H, ToolStrip } from "./TitleStrip";
import WindowSettings from "./WindowSettings";
import { rollWin, ToolId } from "./windows";

const VisTool = lazy(() => import("./VisTool"));

const TITLES: Record<ToolId, string> = { vis: "Visualizer", rip: "Rip CD", ipod: "iPod", set: "Settings", skin: "Skins" };

/** The living frame round a window whose skin has one. */
const LIVE_EDGE = 16;

export default function ToolWindow({ id }: { id: ToolId }) {
  const [rolled, setRolled] = useState(false);
  const skin = useSkin();
  const alive = !!SURFACES[skin.tex].live;
  const edge = alive ? LIVE_EDGE : 0;
  const roll = () => {
    setRolled(!rolled);
    // (The 2 is the window's own outline.)
    rollWin(rolled ? null : STRIP_H + 2 + edge * 2).catch(() => setRolled(rolled));
  };
  return (
    <Shell tool>
      {(shell) => (
        <Box sx={{ height: "100%", display: "flex", flexDirection: "column", border: "1px solid var(--line2)", backgroundImage: "var(--tex)", p: `${edge}px` }}>
          {/* Still, but it feels the pointer: only the main window hears the music. */}
          {alive && <LiveFrame skin={skin} room={LIVE_EDGE * 2} playing={false} />}
          {alive && <Box data-live="" sx={{ position: "absolute", inset: edge - 4, pointerEvents: "none" }} />}
          <ToolStrip id={id} title={TITLES[id]} rolled={rolled} onRoll={roll} />
          <Box component="main" sx={{ flex: 1, minHeight: 0, position: "relative", ...(alive ? { p: "0 6px 10px" } : {}), visibility: rolled ? "hidden" : "visible" }}><Content id={id} {...shell} /></Box>
        </Box>
      )}
    </Shell>
  );
}

/** A page that scrolls as a whole. */
const Scroll = ({ children }: { children: ReactNode }) => <Box sx={{ height: "100%", overflow: "auto", p: 2.5 }}>{children}</Box>;
/** A page with its own list scrolling inside. */
const Fill = ({ children }: { children: ReactNode }) => <Box sx={{ height: "100%", p: 2.5, overflow: "hidden" }}>{children}</Box>;

function Content({ id, settings, updateSettings, notify, themePref, setThemePref }: ShellApi & { id: ToolId }) {
  if (id === "vis") return <Suspense fallback={null}><VisTool notify={notify} /></Suspense>;
  if (id === "skin") return <SkinTool notify={notify} />;
  if (!settings) return null;
  if (id === "rip") return <Fill><RipPage settings={settings} onChange={updateSettings} notify={notify} /></Fill>;
  if (id === "ipod") return <Ipod settings={settings} onChange={updateSettings} notify={notify} />;
  return (
    <Scroll>
      <SettingsPage settings={settings} onChange={updateSettings} themePref={themePref} onThemeChange={setThemePref} windows={<WindowSettings />} />
    </Scroll>
  );
}

type IpodTab = "sync" | "device" | "themes";

function Ipod({ settings, onChange, notify }: { settings: Settings; onChange: (s: Settings) => void; notify: Notify }) {
  const [tab, setTab] = useState<IpodTab>(settings.device_root ? "sync" : "device");
  const [preview, setPreview] = useState<Preview | null>(null);
  // Playlists (in the main window) shows which ones a sync would change.
  useEffect(() => { emit("sync-preview", preview && { playlists: preview.playlists }); }, [preview]);
  return (
    <Box sx={{ height: "100%", display: "flex", flexDirection: "column" }}>
      <Box sx={{ px: 2.5, pt: 1.25, flexShrink: 0 }}>
        <SectionChips<IpodTab> items={[{ id: "sync", label: "Sync" }, { id: "device", label: "Device" }, { id: "themes", label: "Themes" }]} active={tab} onPick={setTab} px={0} wrap />
      </Box>
      <Box sx={{ flex: 1, minHeight: 0 }}>
        {tab === "sync" && <Fill><SyncPage settings={settings} preview={preview} setPreview={setPreview} notify={notify} /></Fill>}
        {tab === "device" && <Scroll><DevicePage settings={settings} onChange={onChange} notify={notify} /></Scroll>}
        {tab === "themes" && <Scroll><ThemesPage settings={settings} notify={notify} /></Scroll>}
      </Box>
    </Box>
  );
}

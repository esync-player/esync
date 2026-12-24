// The main window's side section: the queue, or the playing song's lyrics.
import { Box, ButtonBase, Stack } from "@mui/material";
import type { Notify } from "../Shell";
import { QueueList } from "../components/QueueDrawer";
import LyricsPanel from "../lyrics/LyricsPanel";
import { DISPLAY, SMALL_R } from "../phone/look";
import { Layout, useLayout } from "./layout";

const TABS: { id: Layout["side"]; label: string }[] = [{ id: "queue", label: "Queue" }, { id: "lyrics", label: "Lyrics" }];

export default function SidePanel({ notify, indent }: {
  notify: Notify;
  /** Space left of the heading (the eSync button can sit there). */
  indent: number | string;
}) {
  const [layout, setLayout] = useLayout();
  const tabs = (
    <Stack direction="row" gap={1.5} role="group" aria-label="Side section" sx={{ flex: "1 0 auto" }}>
      {TABS.map((t) => {
        const on = layout.side === t.id;
        return (
          <ButtonBase key={t.id} aria-pressed={on} onClick={() => setLayout({ side: t.id })}
            sx={{ height: 40, borderRadius: SMALL_R, fontFamily: DISPLAY, fontWeight: 600, fontSize: 18, color: on ? "text.primary" : "text.secondary", boxShadow: on ? "inset 0 -2px var(--acc)" : "none", "&:hover": { color: "text.primary" } }}>
            {t.label}
          </ButtonBase>
        );
      })}
    </Stack>
  );
  if (layout.side === "queue") return <QueueList notify={notify} indent={indent} heading={tabs} />;
  return (
    <Box sx={{ height: "100%", display: "flex", flexDirection: "column" }}>
      <Box sx={{ p: 1, pl: indent, flexShrink: 0 }}>{tabs}</Box>
      <Box sx={{ flex: 1, minHeight: 0 }}><LyricsPanel pad={1.75} /></Box>
    </Box>
  );
}

// The slim title strip across the top of eSync's windows, in place of the
// system's title bar: drag it to move the window, and its buttons.
import { ReactNode } from "react";
import { Box, ButtonBase, SvgIcon, Tooltip } from "@mui/material";
import { MONO, SMALL_R } from "../phone/look";
import { closeWin, ToolId, useWinDrag } from "./windows";

const ICONS = {
  roll: "M5 6h14M8 15l4-4 4 4",
  unroll: "M5 6h14M8 11l4 4 4-4",
  min: "M6 18h12",
  fill: "M6 6h12v12H6z",
  close: "m6.500 6.500 11 11M17.500 6.500l-11 11",
};

export const STRIP_H = 38;

/** Line icons for the window buttons and the menu. */
export function LineIcon({ d, size = 20 }: { d: string; size?: number }) {
  return (
    <SvgIcon viewBox="0 0 24 24" sx={{ fontSize: size, fill: "none", stroke: "currentColor", strokeWidth: 1.8, strokeLinecap: "round", strokeLinejoin: "round" }}>
      <path d={d} />
    </SvgIcon>
  );
}

export function StripButton({ icon, label, onClick }: { icon: keyof typeof ICONS; label: string; onClick: () => void }) {
  return (
    <Tooltip title={label}>
      <ButtonBase onClick={onClick} aria-label={label} sx={{ width: 42, height: STRIP_H, flexShrink: 0, color: "text.primary", borderRadius: SMALL_R, "&:hover, &.Mui-focusVisible": { bgcolor: "var(--hov)" } }}>
        <LineIcon d={ICONS[icon]} />
      </ButtonBase>
    </Tooltip>
  );
}

export default function TitleStrip({ title, onDoubleClick, children, live, sx }: { title: ReactNode; /** LiveFrame draws it. */ live?: boolean; onDoubleClick?: () => void; children: ReactNode; sx?: object }) {
  const drag = useWinDrag();
  return (
    <Box component="header" data-live={live ? "" : undefined} {...drag} onDoubleClick={(e: React.MouseEvent) => { if (!(e.target as HTMLElement).closest("button, [data-nodrag]")) onDoubleClick?.(); }}
      sx={{ position: "relative", height: STRIP_H, flexShrink: 0, display: "flex", alignItems: "center", userSelect: "none", touchAction: "none", cursor: "default", ...sx }}>
      <Box sx={{ flex: 1, minWidth: 0, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>{title}</Box>
      {children}
    </Box>
  );
}

/** The strip of one of the smaller windows. */
export function ToolStrip({ id, title, rolled, onRoll }: { id: ToolId; title: string; rolled: boolean; onRoll: () => void }) {
  return (
    <TitleStrip onDoubleClick={onRoll} sx={{ pl: 2, borderBottom: "1px solid var(--line)" }}
      title={<Box component="h1" sx={{ m: 0, fontFamily: MONO, fontSize: 12, fontWeight: 500, letterSpacing: ".06em" }}>{title}</Box>}>
      <StripButton icon={rolled ? "unroll" : "roll"} label={rolled ? "Unroll" : "Roll up"} onClick={onRoll} />
      <StripButton icon="close" label="Close" onClick={() => closeWin(id)} />
    </TitleStrip>
  );
}

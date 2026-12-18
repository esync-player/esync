// The side rail on the computer and the tablet, in the phone's style: the
// eSync mark in a square at the top, then square items with a crimson bar
// on the edge of the open one (the phone puts that bar on top of its tabs).
import { Fragment, ReactNode } from "react";
import { Box, ButtonBase, Tooltip, Typography } from "@mui/material";
import BrandMark from "../components/BrandMark";
import { MONO } from "../phone/look";

export const RAIL_W = 88;

export interface RailItem<T extends string> {
  id: T;
  label: string;
  icon: JSX.Element;
  /** A small heading over this item, starting a group (e.g. "iPod"). */
  group?: string;
}

export default function Rail<T extends string>({ items, active, onPick, labels = true, touch = false, footer }: {
  items: RailItem<T>[];
  active: T | null;
  onPick: (id: T) => void;
  /** Short windows hide the labels (they show as tooltips instead). */
  labels?: boolean;
  touch?: boolean;
  /** Pinned to the bottom (settings, light or dark). */
  footer?: ReactNode;
}) {
  return (
    <Box component="nav" className="es-panel"
      sx={{ width: RAIL_W, flexShrink: 0, display: "flex", flexDirection: "column", alignItems: "stretch", borderRight: 1, borderColor: "divider", overflow: "hidden" }}>
      {/* The mark: 63px with the same 12px all round, a hairline under it. */}
      <Box sx={{ display: "flex", justifyContent: "center", py: "12px", borderBottom: 1, borderColor: "divider", flexShrink: 0 }}>
        <BrandMark size={63} />
      </Box>
      <Box sx={{ display: "flex", flexDirection: "column", pt: labels ? 0.5 : 0.75, gap: labels ? 0 : 0.5, flex: 1, minHeight: 0 }}>
        {items.map((n) => {
          const on = active === n.id;
          const item = (
            <ButtonBase onClick={() => onPick(n.id)} aria-label={n.label} aria-current={on ? "page" : undefined}
              sx={{ position: "relative", flexDirection: "column", gap: 0.4, flexShrink: 0, height: labels ? (touch ? 68 : 56) : (touch ? 56 : 44),
                color: on ? "text.primary" : "text.secondary", fontSize: 11, fontWeight: 600, letterSpacing: ".3px",
                bgcolor: on ? "action.selected" : "transparent", transition: "background-color 150ms, color 150ms",
                "&:hover": { bgcolor: on ? "action.selected" : "action.hover", color: "text.primary" },
                "&::before": { content: '""', position: "absolute", left: 0, top: 0, bottom: 0, width: 3, bgcolor: on ? "primary.main" : "transparent" } }}>
              <Box sx={{ display: "grid", placeItems: "center", color: on ? "primary.main" : "inherit", "& svg": { fontSize: 24 } }}>{n.icon}</Box>
              {labels && n.label}
            </ButtonBase>
          );
          return (
            <Fragment key={n.id}>
              {n.group && (
                <Box sx={{ mt: 0.75, pt: labels ? 0.75 : 0.5, borderTop: 1, borderColor: "divider" }}>
                  {labels && <Typography sx={{ fontFamily: MONO, fontSize: 9.5, letterSpacing: "1.5px", textTransform: "uppercase", color: "text.secondary", textAlign: "center", pb: 0.25 }}>{n.group}</Typography>}
                </Box>
              )}
              {labels ? item : <Tooltip title={n.label} placement="right">{item}</Tooltip>}
            </Fragment>
          );
        })}
      </Box>
      {footer && <Box sx={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 0.25, py: 1, borderTop: 1, borderColor: "divider", flexShrink: 0 }}>{footer}</Box>}
    </Box>
  );
}

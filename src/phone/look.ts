import { alpha, Theme } from "@mui/material/styles";

// The phone's own look: square edges, Space Grotesk headings, small
// monospace labels, frosted panels over the live visualizer.
// (On the computer a skin picks its own heading font, corners and accent: --font, --r, --acc.)
export const DISPLAY = 'var(--font, "Space Grotesk", Inter, "Roboto Flex", system-ui, sans-serif)';
export const MONO = '"JetBrains Mono", ui-monospace, "Roboto Mono", "Droid Sans Mono", monospace';

/** A small all-caps label (dates, section kickers, tags). */
export const kicker = { fontFamily: MONO, fontSize: 11, letterSpacing: "1.5px", textTransform: "uppercase" as const, color: "text.secondary" };

/** Big page heading. */
export const pageTitle = { fontFamily: DISPLAY, fontWeight: 700, fontSize: 34, letterSpacing: "-1px", lineHeight: 1, m: 0 };

/** Section heading. */
export const sectionTitle = { fontFamily: DISPLAY, fontWeight: 600, fontSize: 18, m: 0 };

/** Text-coloured ink at some strength: light on dark, dark on light. */
export const ink = (a: number) => (t: Theme) => alpha(t.palette.text.primary, a);

/** A see-through fill for things floating over the visualizer. */
export const scrim = (a: number) => (t: Theme) => alpha(t.palette.background.default, a);

/** Corners that follow the skin (square on the phone). */
export const CARD_R = "var(--r, 0)";
export const SMALL_R = "var(--r2, 0)";

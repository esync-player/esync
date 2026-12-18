// The phone's own look: square edges, Space Grotesk headings, small
// monospace labels, frosted panels over the live visualizer.
export const DISPLAY = '"Space Grotesk", Inter, "Roboto Flex", system-ui, sans-serif';
export const MONO = '"JetBrains Mono", ui-monospace, "Roboto Mono", "Droid Sans Mono", monospace';

/** A small all-caps label (dates, section kickers, tags). */
export const kicker = { fontFamily: MONO, fontSize: 11, letterSpacing: "1.5px", textTransform: "uppercase" as const, color: "text.secondary" };

/** Big page heading. */
export const pageTitle = { fontFamily: DISPLAY, fontWeight: 700, fontSize: 34, letterSpacing: "-1px", lineHeight: 1, m: 0 };

/** Section heading. */
export const sectionTitle = { fontFamily: DISPLAY, fontWeight: 600, fontSize: 18, m: 0 };

/** Text-coloured ink at some strength: light on dark, dark on light. */
export const ink = (a: number) => (t: { palette: { mode: string } }) =>
  t.palette.mode === "dark" ? `rgba(242,242,244,${a})` : `rgba(10,10,12,${a})`;

/** A see-through fill for things floating over the visualizer. */
export const scrim = (a: number) => (t: { palette: { mode: string } }) =>
  t.palette.mode === "dark" ? `rgba(10,10,12,${a})` : `rgba(242,242,244,${a})`;

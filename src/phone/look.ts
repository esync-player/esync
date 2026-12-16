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

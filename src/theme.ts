// Material 3 flavoured MUI theme: tonal surfaces, large rounded shapes,
// pill buttons. Colours are the eSync brand (brand/brand-tokens.json):
// crimson on matte obsidian, titanium white text, gunmetal hairlines.
import { createTheme } from "@mui/material/styles";

export const BRAND = {
  crimson: "#D90429",
  crimsonOled: "#E1062C",
  obsidian: "#0A0A0C",
  void: "#050505",
  gunmetal: "#23252A",
  titanium: "#F2F2F4",
};

/** The window colour before the theme loads (kept in step with public/theme-boot.js). */
export const WINDOW_BG = { dark: BRAND.obsidian, light: BRAND.titanium };

/**
 * The eSync look, on every device (it started on the phone): square edges,
 * Space Grotesk headings, small monospace labels and see-through panels so
 * the visualizer running behind the app shows through.
 *
 * `touch`: the phone and tablet (scroll bars hidden, everything is a swipe).
 * `glass`: the visualizer runs behind the app, so cards are see-through and
 * the frame is frosted. Always on for touch; on the computer it follows the
 * "Visualizer behind the window" setting.
 */
export function makeTheme(mode: "light" | "dark", touch = false, glassDesktop = false) {
  const light = mode === "light";
  const scroll = light ? "#B4B6BC" : "#3A3C43";
  const glass = touch || glassDesktop;
  const base = makeDesktopTheme(mode, light, scroll);
  const solid = light ? "#FFFFFF" : "#141417";
  const display = '"Space Grotesk", Inter, "Roboto Flex", system-ui, sans-serif';
  const mono = '"JetBrains Mono", ui-monospace, "Roboto Mono", "Droid Sans Mono", monospace';
  const scrollBars = touch
    ? { "*": { scrollbarWidth: "none" }, "*::-webkit-scrollbar": { width: 0, height: 0 } }
    : {
        "*": { scrollbarWidth: "thin", scrollbarColor: `${scroll} transparent` },
        ".quiet-scroll": { scrollbarColor: "transparent transparent" },
        ".quiet-scroll:hover": { scrollbarColor: `${scroll} transparent` },
      };
  const paper = glass
    ? touch
      ? (light ? "rgba(255,255,255,0.84)" : "rgba(18,18,22,0.72)")
      : (light ? "rgba(255,255,255,0.80)" : "rgba(20,20,24,0.66)")
    : solid;
  return createTheme(base, {
    palette: { background: { paper } },
    shape: { borderRadius: 2 },
    typography: {
      h3: { fontFamily: display, fontWeight: 700, letterSpacing: -1 },
      h4: { fontFamily: display, fontWeight: 700, letterSpacing: -0.8 },
      h5: { fontFamily: display, fontWeight: 700, letterSpacing: -0.6 },
      h6: { fontFamily: display, fontWeight: 600 },
      overline: { fontFamily: mono, letterSpacing: "1.5px" },
    },
    components: {
      MuiCssBaseline: {
        styleOverrides: {
          "html, body, #root": { height: "100%", overflow: "hidden" },
          ...scrollBars,
          // Frosted panels over the visualizer: header, rail, player, tabs.
          ".es-panel": glass
            ? { backgroundColor: light ? "rgba(242,242,244,.76)" : "rgba(14,14,17,.62)", WebkitBackdropFilter: "blur(20px) saturate(1.2)", backdropFilter: "blur(20px) saturate(1.2)" }
            : { backgroundColor: light ? "#FFFFFF" : "#101114" },
        },
      },
      MuiButton: { styleOverrides: { root: { borderRadius: 0, paddingInline: 18, minHeight: 40 } } },
      MuiCard: { styleOverrides: { root: { borderRadius: 0 } } },
      MuiChip: { styleOverrides: { root: { borderRadius: 0 } } },
      MuiAlert: { styleOverrides: { root: { borderRadius: 0 } } },
      MuiLinearProgress: { styleOverrides: { root: { borderRadius: 0 }, bar: { borderRadius: 0 } } },
      // Tabs: a crimson bar under the one that's open, like the phone's tabs.
      MuiTabs: { styleOverrides: { indicator: { height: 3, borderRadius: 0 } } },
      MuiTab: { styleOverrides: { root: { textTransform: "none", fontWeight: 600, minHeight: 44, "&.Mui-selected": { color: light ? BRAND.obsidian : BRAND.titanium } } } },
      // Menus, dialogs and sheets stay solid: nothing should show through
      // something you're reading closely.
      MuiPopover: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiMenu: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiAutocomplete: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiDialog: { styleOverrides: { paper: { backgroundColor: solid, borderRadius: 0 } } },
      MuiDrawer: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiSnackbarContent: { styleOverrides: { root: { backgroundColor: solid } } },
      MuiOutlinedInput: { styleOverrides: { root: { borderRadius: 0 } } },
      MuiToggleButton: { styleOverrides: { root: { borderRadius: 0 } } },
      MuiToggleButtonGroup: { styleOverrides: { grouped: { borderRadius: 0 } } },
    },
  });
}

function makeDesktopTheme(mode: "light" | "dark", light: boolean, scroll: string) {
  return createTheme({
    palette: {
      mode,
      primary: { main: light ? BRAND.crimson : BRAND.crimsonOled, contrastText: "#FFFFFF" },
      secondary: { main: light ? "#5D5F66" : "#A8AAB2" },
      error: { main: light ? "#BA1A1A" : "#FFB4AB" },
      background: { default: light ? WINDOW_BG.light : WINDOW_BG.dark, paper: light ? "#FFFFFF" : "#141417" },
      text: { primary: light ? BRAND.obsidian : BRAND.titanium, secondary: light ? "#4A4C53" : "#A8AAB2" },
      divider: light ? "#D6D7DB" : BRAND.gunmetal,
    },
    shape: { borderRadius: 16 },
    typography: {
      fontFamily: '"Roboto Flex", Roboto, "Segoe UI", system-ui, sans-serif',
      button: { textTransform: "none", fontWeight: 500, letterSpacing: 0.1 },
    },
    components: {
      // The window never scrolls as a whole: each page decides what scrolls.
      // Scroll bars are slim and in the theme's colours; the .quiet-scroll ones
      // (side lists) only show while the pointer is over them.
      MuiCssBaseline: {
        styleOverrides: {
          "html, body, #root": { height: "100%", overflow: "hidden" },
          "*": { scrollbarWidth: "thin", scrollbarColor: `${scroll} transparent` },
          ".quiet-scroll": { scrollbarColor: "transparent transparent" },
          ".quiet-scroll:hover": { scrollbarColor: `${scroll} transparent` },
        },
      },
      MuiButton: { styleOverrides: { root: { borderRadius: 20, paddingInline: 24, minHeight: 40 } }, defaultProps: { disableElevation: true } },
      MuiCard: { defaultProps: { elevation: 0 }, styleOverrides: { root: { borderRadius: 12 } } },
      MuiPaper: { styleOverrides: { root: { backgroundImage: "none" } } },
      MuiLinearProgress: { styleOverrides: { root: { borderRadius: 4, height: 6 } } },
      MuiChip: { styleOverrides: { root: { borderRadius: 8 } } },
      MuiTextField: { defaultProps: { variant: "outlined", size: "small", fullWidth: true } },
    },
  });
}

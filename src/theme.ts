// Material 3 flavoured MUI theme: tonal surfaces, large rounded shapes,
// pill buttons. Colours are the eSync brand (brand/brand-tokens.json):
// crimson on matte obsidian, titanium white text, gunmetal hairlines.
import { BRAND, WINDOW_BG } from "./brand";
import { createTheme } from "@mui/material/styles";
import { contrast, FONTS, look, mix, Skin, skinVars } from "./skins/skin";

/**
 * The eSync look, on every device (it started on the phone): square edges,
 * Space Grotesk headings, small monospace labels and see-through panels so
 * the visualizer running behind the app shows through.
 *
 * Without a `skin`: the phone and tablet (scroll bars hidden, everything is
 * a swipe). With one: the computer, where the skin decides the colours,
 * corners and font. `tool`: a window of its own with nothing behind it, so
 * its cards are a plain step off the background.
 */
export function makeTheme(mode: "light" | "dark", skin?: Skin, tool = false) {
  const light = mode === "light";
  const scroll = skin ? "var(--line2)" : light ? "#B4B6BC" : "#3A3C43";
  const l = skin && look(skin);
  const base = makeDesktopTheme(mode, light, scroll);
  const solid = l?.solid ?? (light ? "#FFFFFF" : "#141417");
  const display = skin ? FONTS[skin.font].css : '"Space Grotesk", Inter, "Roboto Flex", system-ui, sans-serif';
  // Corners: cards and dialogs, then buttons and fields.
  const card = skin?.r ?? 0;
  const small = Math.round(card * 0.55);
  const mono = '"JetBrains Mono", ui-monospace, "Roboto Mono", "Droid Sans Mono", monospace';
  const scrollBars = !skin
    ? { "*": { scrollbarWidth: "none" }, "*::-webkit-scrollbar": { width: 0, height: 0 } }
    : {
        "*": { scrollbarWidth: "thin", scrollbarColor: `${scroll} transparent` },
        ".quiet-scroll": { scrollbarColor: "transparent transparent" },
        ".quiet-scroll:hover": { scrollbarColor: `${scroll} transparent` },
      };
  const paper = skin && l
    ? tool ? mix(l.solid, l.text, 0.05) : l.pan
    : light ? "rgba(255,255,255,0.84)" : "rgba(18,18,22,0.72)";
  return createTheme(base, {
    palette: skin && l ? {
      primary: { main: contrast(skin.acc, l.solid) >= 3 ? skin.acc : l.acct, contrastText: contrast(skin.acc, l.solid) >= 3 ? l.onacc : skin.bg },
      background: { default: tool ? l.solid : skin.bg, paper },
      text: { primary: l.text, secondary: l.dim },
      divider: l.line,
    } : { background: { paper } },
    shape: { borderRadius: Math.max(2, card / 3) },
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
          ...(skin ? { ":root": skinVars(skin) } : {}),
          ...scrollBars,
          // Frosted panels over the visualizer: header, rail, player, tabs.
          ".es-panel": { backgroundColor: light ? "rgba(242,242,244,.76)" : "rgba(14,14,17,.62)", WebkitBackdropFilter: "blur(20px) saturate(1.2)", backdropFilter: "blur(20px) saturate(1.2)" },
        },
      },
      MuiButton: { styleOverrides: { root: { borderRadius: small, paddingInline: 18, minHeight: 40 } } },
      MuiCard: { styleOverrides: { root: { borderRadius: card } } },
      MuiChip: { styleOverrides: { root: { borderRadius: small } } },
      MuiAlert: { styleOverrides: { root: { borderRadius: small } } },
      MuiLinearProgress: { styleOverrides: { root: { borderRadius: 0 }, bar: { borderRadius: 0 } } },
      // Tabs: a crimson bar under the one that's open, like the phone's tabs.
      MuiTabs: { styleOverrides: { indicator: { height: 3, borderRadius: 0 } } },
      MuiTab: { styleOverrides: { root: { textTransform: "none", fontWeight: 600, minHeight: 44, "&.Mui-selected": { color: l?.text ?? (light ? BRAND.obsidian : BRAND.titanium) } } } },
      // Menus, dialogs and sheets stay solid: nothing should show through
      // something you're reading closely.
      MuiPopover: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiMenu: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiAutocomplete: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiDialog: { styleOverrides: { paper: { backgroundColor: solid, borderRadius: card } } },
      MuiDrawer: { styleOverrides: { paper: { backgroundColor: solid } } },
      MuiSnackbarContent: { styleOverrides: { root: { backgroundColor: solid } } },
      MuiOutlinedInput: { styleOverrides: { root: { borderRadius: small } } },
      MuiToggleButton: { styleOverrides: { root: { borderRadius: small } } },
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

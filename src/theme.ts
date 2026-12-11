// Material 3 flavoured MUI theme: tonal surfaces, large rounded shapes,
// pill buttons. Colours from the M3 baseline scheme (seed #6750A4).
import { createTheme } from "@mui/material/styles";

export function makeTheme(mode: "light" | "dark") {
  const light = mode === "light";
  return createTheme({
    palette: {
      mode,
      primary: { main: light ? "#6750A4" : "#D0BCFF", contrastText: light ? "#FFFFFF" : "#381E72" },
      secondary: { main: light ? "#625B71" : "#CCC2DC" },
      error: { main: light ? "#B3261E" : "#F2B8B5" },
      background: { default: light ? "#FEF7FF" : "#141218", paper: light ? "#F3EDF7" : "#211F26" },
      text: { primary: light ? "#1D1B20" : "#E6E0E9", secondary: light ? "#49454F" : "#CAC4D0" },
      divider: light ? "#CAC4D0" : "#49454F",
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
          "*": { scrollbarWidth: "thin", scrollbarColor: `${light ? "#B0A7BC" : "#5B5664"} transparent` },
          ".quiet-scroll": { scrollbarColor: "transparent transparent" },
          ".quiet-scroll:hover": { scrollbarColor: `${light ? "#B0A7BC" : "#5B5664"} transparent` },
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

// Paint the window in the saved theme's colour before the app loads, so it
// doesn't flash white. A file rather than inline, for the app's CSP.
// Colours match WINDOW_BG in src/theme.ts (eSync obsidian / titanium).
try {
  var t = localStorage.getItem("rbsync.theme") || "dark";
  var dark = t === "dark" || (t === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.style.background = dark ? "#0A0A0C" : "#F2F2F4";
} catch (e) {
  document.documentElement.style.background = "#0A0A0C";
}

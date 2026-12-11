// Paint the window in the saved theme's colour before the app loads, so it
// doesn't flash white. A file rather than inline, for the app's CSP.
try {
  var t = localStorage.getItem("rbsync.theme") || "dark";
  var dark = t === "dark" || (t === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.style.background = dark ? "#141218" : "#FEF7FF";
} catch (e) {
  document.documentElement.style.background = "#141218";
}

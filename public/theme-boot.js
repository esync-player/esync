// Paint the window in the saved skin's colour before the app loads, so it
// doesn't flash white. A file rather than inline, for the app's CSP.
// Colours match WINDOW_BG in src/brand.ts (eSync obsidian / titanium).
(function () {
  // The mini player is see-through around its shape.
  if (location.hash === "#win=mini") return;
  var bg = "#0A0A0C";
  try {
    var t = localStorage.getItem("rbsync.theme") || "dark";
    var dark = t === "dark" || (t === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
    if (!dark) bg = "#F2F2F4";
    var skin = JSON.parse(localStorage.getItem("rbsync.skin") || "{}").active;
    if (skin && /^#[0-9a-f]{6}$/i.test(skin.bg)) bg = skin.bg;
  } catch (e) {}
  document.documentElement.style.background = bg;
})();

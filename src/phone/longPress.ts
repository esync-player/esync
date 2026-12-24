// iPhone and iPad: a long press opens a song's (or album's, folder's,
// playlist's) menu. Android's browser sends "contextmenu" for one by itself;
// iOS doesn't (WebKit bug 213953), so this sends it.

const HOLD_MS = 500;
/** Moving further than this is a scroll. */
const SLOP_PX = 10;

export function startLongPress() {
  // Holding a finger down must not select text or lift a picture out.
  const css = document.createElement("style");
  css.textContent = `body { -webkit-user-select: none; user-select: none; -webkit-touch-callout: none; }
input, textarea, [contenteditable] { -webkit-user-select: text; user-select: text; }`;
  document.head.append(css);

  let press: { x: number; y: number; timer: number } | null = null;
  let opened = false;
  const drop = () => {
    if (press) window.clearTimeout(press.timer);
    press = null;
  };

  document.addEventListener("touchstart", (e) => {
    drop();
    opened = false;
    const target = e.target as Element;
    if (e.touches.length !== 1 || target.closest("input, textarea, [contenteditable]")) return;
    const { clientX: x, clientY: y } = e.touches[0];
    const timer = window.setTimeout(() => {
      press = null;
      // Whoever shows a menu for it cancels the event.
      opened = !target.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 2 }));
    }, HOLD_MS);
    press = { x, y, timer };
  }, { passive: true, capture: true });
  document.addEventListener("touchmove", (e) => {
    const t = e.touches[0];
    if (press && Math.hypot(t.clientX - press.x, t.clientY - press.y) > SLOP_PX) drop();
  }, { passive: true, capture: true });
  document.addEventListener("touchcancel", drop, { capture: true });
  // Letting go after the menu opened isn't a tap on the song (or on the
  // menu's backdrop, which would close it).
  document.addEventListener("touchend", (e) => {
    drop();
    if (opened && e.cancelable) e.preventDefault();
    opened = false;
  }, { passive: false, capture: true });
  // Should iOS start sending its own: only one menu.
  document.addEventListener("contextmenu", (e) => {
    if (!e.isTrusted) return;
    if (opened) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
    drop();
  }, { capture: true });
}

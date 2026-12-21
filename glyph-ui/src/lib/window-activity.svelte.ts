// A covered WebView2 window can stay visible to the page for hours. Track
// focus separately so switching windows also puts visual work to sleep.
export const activity = $state({ hidden: false, focused: true, thermalLimited: false });

export function watchWindowActivity() {
  const held = new WeakSet<Animation>();
  let frame = 0;
  const idle = () => activity.hidden || !activity.focused || activity.thermalLimited;
  function syncLoops() {
    frame = 0;
    if (!document.getAnimations || typeof CSSAnimation === "undefined") return;
    const pause = idle();
    for (const a of document.getAnimations()) {
      // Include plugin pseudo-elements and animations created after blur.
      // Finite animations must finish (dialogs and transitions rely on it).
      if (pause) {
        if (a instanceof CSSAnimation && a.playState === "running" && a.effect?.getTiming().iterations === Infinity) {
          held.add(a);
          a.pause();
        }
      } else if (held.delete(a) && a.playState === "paused") {
        a.play();
      }
    }
  }
  function started() {
    if (!frame) frame = requestAnimationFrame(syncLoops);
  }
  function sync() {
    activity.hidden = document.hidden;
    activity.focused = document.hasFocus();
    // Android may report the current status before the UI mounts.
    activity.thermalLimited = (window as Window & { __glyphThermalLimited?: boolean }).__glyphThermalLimited === true;
    document.removeEventListener("animationstart", started);
    if (idle()) document.addEventListener("animationstart", started);
    cancelAnimationFrame(frame);
    syncLoops();
  }
  sync();
  window.addEventListener("glyph-thermal", sync);
  window.addEventListener("focus", sync);
  window.addEventListener("blur", sync);
  document.addEventListener("visibilitychange", sync);
  return () => {
    window.removeEventListener("glyph-thermal", sync);
    window.removeEventListener("focus", sync);
    window.removeEventListener("blur", sync);
    document.removeEventListener("visibilitychange", sync);
    document.removeEventListener("animationstart", started);
    cancelAnimationFrame(frame);
    activity.hidden = false;
    activity.focused = true;
    activity.thermalLimited = false;
    syncLoops();
  };
}

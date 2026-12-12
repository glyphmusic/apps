// A covered WebView2 window can stay visible to the page for hours. Track
// focus separately so switching windows also puts visual work to sleep.
export const activity = $state({ hidden: false, focused: true });

export function watchWindowActivity() {
  const held = new WeakSet<Animation>();
  let frame = 0;
  function syncLoops() {
    frame = 0;
    if (!document.getAnimations || typeof CSSAnimation === "undefined") return;
    const idle = activity.hidden || !activity.focused;
    for (const a of document.getAnimations()) {
      // Include plugin pseudo-elements and animations created after blur.
      // Finite animations must finish (dialogs and transitions rely on it).
      if (idle) {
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
    document.removeEventListener("animationstart", started);
    if (activity.hidden || !activity.focused) document.addEventListener("animationstart", started);
    cancelAnimationFrame(frame);
    syncLoops();
  }
  sync();
  window.addEventListener("focus", sync);
  window.addEventListener("blur", sync);
  document.addEventListener("visibilitychange", sync);
  return () => {
    window.removeEventListener("focus", sync);
    window.removeEventListener("blur", sync);
    document.removeEventListener("visibilitychange", sync);
    document.removeEventListener("animationstart", started);
    cancelAnimationFrame(frame);
    activity.hidden = false;
    activity.focused = true;
    syncLoops();
  };
}

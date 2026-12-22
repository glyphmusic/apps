/** Shared by the renderer and the mode picker on desktop and phone. */
export function animationFps(performanceMode = false) {
  return performanceMode ? 24 : 60;
}

/** Carry fractional refreshes forward. At 60 Hz, 24 fps alternates between
 *  three refreshes and two. Starting a new timer per paint would give 20 fps.
 *
 *  `restFps`: a low rate for motion that never ends (phones). It sleeps between
 *  frames instead of asking for every refresh: each one puts the whole screen
 *  together again and keeps the display at full speed, which warms the phone. */
export function animateFrames(
  draw: FrameRequestCallback,
  performanceMode?: () => boolean | undefined,
  restFps?: () => number | undefined,
): () => void {
  let interval = 0, next = 0, timer: ReturnType<typeof setTimeout> | undefined;
  function frame(now: number) {
    const slow = restFps?.();
    if (slow) {
      interval = 0;
      // Before the draw: it may stop the animation.
      timer = setTimeout(() => { raf = requestAnimationFrame(frame); }, 1000 / slow);
      draw(now);
      return;
    }
    raf = requestAnimationFrame(frame);
    const ms = 1000 / animationFps(performanceMode?.());
    if (interval !== ms) {
      interval = ms;
      next = now;
    }
    // Allow for rounded timestamps and drop missed frames after a stall.
    if (now + 0.5 < next) return;
    next = (now - next >= interval ? now : next) + interval;
    draw(now);
  }
  let raf = requestAnimationFrame(frame);
  return () => {
    clearTimeout(timer);
    cancelAnimationFrame(raf);
  };
}

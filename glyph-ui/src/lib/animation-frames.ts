/** Shared by the renderer and the mode picker on desktop and phone. */
export function animationFps(performanceMode = false) {
  return performanceMode ? 24 : 60;
}

/** Carry fractional refreshes forward. At 60 Hz, 24 fps alternates between
 *  three refreshes and two. Starting a new timer per paint would give 20 fps. */
export function animateFrames(draw: FrameRequestCallback, performanceMode?: () => boolean | undefined): () => void {
  let interval = 0, next = 0;
  function frame(now: number) {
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
  return () => cancelAnimationFrame(raf);
}

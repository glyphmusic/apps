import { expect, it, vi } from "vitest";
import { animateFrames } from "../animation-frames";

it("paces Full effects at 60 fps and Performance mode at 24 fps across refresh rates and live switches", () => {
  let tick: FrameRequestCallback;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => { tick = cb; return 1; });
  vi.stubGlobal("cancelAnimationFrame", () => {});
  try {
    for (const hz of [24, 50, 60, 75, 90, 120, 144]) {
      let perf = false;
      const paints: number[] = [];
      const stop = animateFrames(now => paints.push(now), () => perf);
      for (let second = 0; second < 3; second++) {
        perf = second === 1;
        paints.length = 0;
        // Simulate rounded browser timestamps. At 60 Hz a 24 fps frame
        // needs either two or three refreshes, never three every time.
        for (let i = 0; i < hz; i++) tick!(second * 1000 + Math.round(i * 10000 / hz) / 10);
        const fps = Math.min(hz, perf ? 24 : 60);
        expect(paints.length, `${hz} Hz, ${fps} fps`).toBe(fps);
        const gaps = paints.slice(1).map((t, i) => t - paints[i]);
        expect(Math.max(...gaps)).toBeLessThanOrEqual(Math.ceil(hz / fps) * 1000 / hz + 0.1);
      }
      stop();
    }

    // Losing every third refresh still leaves 40 chances to draw 24 frames.
    let paints = 0;
    const stop = animateFrames(() => paints++, () => true);
    for (let i = 0; i < 60; i++) if (i % 3 !== 2) tick!(i * 1000 / 60);
    expect(paints).toBe(24);
    tick!(3000);
    tick!(3017);
    expect(paints).toBe(25);
    stop();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("sleeps between frames at a phone's resting rate instead of asking for every refresh (#111)", () => {
  vi.useFakeTimers();
  let asked = 0;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => { asked++; return setTimeout(() => cb(performance.now()), 8); });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => clearTimeout(id));
  try {
    let paints = 0;
    const stop = animateFrames(() => paints++, undefined, () => 8);
    vi.advanceTimersByTime(3000);
    expect(paints).toBeGreaterThanOrEqual(20);
    expect(paints).toBeLessThanOrEqual(24);
    expect(asked - paints).toBeLessThanOrEqual(1);
    stop();
    const before = paints;
    vi.advanceTimersByTime(1000);
    expect(paints).toBe(before);
  } finally {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  }
});

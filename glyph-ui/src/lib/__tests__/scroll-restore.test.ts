import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { restoreScrollPosition } from "../state/list-nav.svelte";

function fakeScroller(maxScroll: number) {
  let scrollTop = 0;
  const listeners = new Map<string, Set<EventListener>>();
  const el = {
    get scrollTop() {
      return scrollTop;
    },
    set scrollTop(v: number) {
      scrollTop = Math.max(0, Math.min(maxScroll, v));
    },
    setMaxScroll(next: number) {
      maxScroll = next;
    },
    firstElementChild: null as Element | null,
    addEventListener(type: string, fn: EventListener) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(fn);
    },
    removeEventListener(type: string, fn: EventListener) {
      listeners.get(type)?.delete(fn);
    },
    emit(type: string) {
      for (const fn of listeners.get(type) ?? []) fn(new Event(type));
    },
  };
  return el;
}

describe("restoreScrollPosition", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("applies target immediately when container is already tall enough", () => {
    const sc = fakeScroller(2000);
    const applied: number[] = [];
    const stop = restoreScrollPosition(sc as unknown as HTMLElement, 720, (top) => applied.push(top));
    expect(sc.scrollTop).toBe(720);
    expect(applied).toEqual([720]);
    stop();
  });

  it("retries across frames when container grows asynchronously", () => {
    const rafQueue: FrameRequestCallback[] = [];
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });
    vi.stubGlobal("cancelAnimationFrame", () => {});

    const sc = fakeScroller(200);
    const applied: number[] = [];
    const stop = restoreScrollPosition(sc as unknown as HTMLElement, 950, (top) => applied.push(top));
    expect(sc.scrollTop).toBe(200);

    sc.setMaxScroll(1500);
    const cb = rafQueue.shift();
    cb?.(16);
    expect(sc.scrollTop).toBe(950);
    expect(applied[applied.length - 1]).toBe(950);
    stop();
  });

  it("cancels pending restoration as soon as the user scrolls", () => {
    const rafQueue: FrameRequestCallback[] = [];
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });
    vi.stubGlobal("cancelAnimationFrame", () => {});

    const sc = fakeScroller(200);
    restoreScrollPosition(sc as unknown as HTMLElement, 950);
    expect(sc.scrollTop).toBe(200);

    sc.emit("touchstart");
    sc.setMaxScroll(1500);
    sc.scrollTop = 50;
    while (rafQueue.length) rafQueue.shift()?.(16);
    expect(sc.scrollTop).toBe(50);
  });
});

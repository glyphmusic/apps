import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Listener = (e: any) => void;

class FakeEl {
  dataset: Record<string, string> = {};
  scrollWidth = 1000;
  clientWidth = 400;
  scrollHeight = 100;
  clientHeight = 100;
  scrollLeft = 0;
  scrollTop = 0;
  parentElement: FakeEl | null = null;
  overflowY = "hidden";
  classes = new Set<string>();
  classList = {
    add: (c: string) => this.classes.add(c),
    remove: (c: string) => this.classes.delete(c),
    toggle: (c: string, on?: boolean) => (on ? this.classes.add(c) : this.classes.delete(c)),
    contains: (c: string) => this.classes.has(c),
  };
  private listeners = new Map<string, Set<Listener>>();

  addEventListener(type: string, fn: Listener) {
    let set = this.listeners.get(type);
    if (!set) this.listeners.set(type, (set = new Set()));
    set.add(fn);
  }
  removeEventListener(type: string, fn: Listener) {
    this.listeners.get(type)?.delete(fn);
  }
  dispatch(type: string, event: any) {
    for (const fn of [...(this.listeners.get(type) ?? [])]) fn(event);
  }
}

function makeWheel(init: { deltaY?: number; deltaX?: number; deltaMode?: number; ctrlKey?: boolean; target?: any }) {
  return {
    deltaY: init.deltaY ?? 0,
    deltaX: init.deltaX ?? 0,
    deltaMode: init.deltaMode ?? 0,
    ctrlKey: init.ctrlKey ?? false,
    target: init.target ?? null,
    defaultPrevented: false,
    preventDefault() {
      this.defaultPrevented = true;
    },
  };
}

describe("sideScroll wheel behavior", () => {
  let now = 1000;
  let rafId = 0;
  let rafQueue = new Map<number, (t: number) => void>();
  let docListeners = new Map<string, Set<Listener>>();
  let docEl: FakeEl;

  function flushFrames(count: number, stepMs = 16) {
    for (let i = 0; i < count && rafQueue.size > 0; i++) {
      now += stepMs;
      const entries = [...rafQueue.entries()];
      rafQueue.clear();
      for (const [, cb] of entries) cb(now);
    }
  }

  function dispatchWheel(el: FakeEl, init: { deltaY?: number; deltaX?: number; deltaMode?: number; ctrlKey?: boolean }) {
    const e = makeWheel({ ...init, target: el });
    el.dispatch("wheel", e);
    for (const fn of [...(docListeners.get("wheel") ?? [])]) fn(e);
    return e;
  }

  beforeEach(async () => {
    vi.resetModules();
    now = 1000;
    rafId = 0;
    rafQueue = new Map();
    docListeners = new Map();
    docEl = new FakeEl();

    (globalThis as any).Element = FakeEl;
    (globalThis as any).window = globalThis;
    (globalThis as any).performance = { now: () => now };
    (globalThis as any).getComputedStyle = (el: FakeEl) => ({ overflowY: el.overflowY });
    (globalThis as any).requestAnimationFrame = (cb: (t: number) => void) => {
      const id = ++rafId;
      rafQueue.set(id, cb);
      return id;
    };
    (globalThis as any).cancelAnimationFrame = (id: number) => {
      rafQueue.delete(id);
    };
    (globalThis as any).document = {
      documentElement: docEl,
      scrollingElement: docEl,
      addEventListener(type: string, fn: Listener) {
        let set = docListeners.get(type);
        if (!set) docListeners.set(type, (set = new Set()));
        set.add(fn);
      },
      removeEventListener(type: string, fn: Listener) {
        docListeners.get(type)?.delete(fn);
      },
    };
  });

  afterEach(() => {
    delete (globalThis as any).document;
    delete (globalThis as any).getComputedStyle;
    delete (globalThis as any).requestAnimationFrame;
    delete (globalThis as any).cancelAnimationFrame;
  });

  it("accumulates rapid mouse wheel ticks without losing scroll distance", async () => {
    const { sideScroll, _resetScrollIntent } = await import("../scroll-intent");
    _resetScrollIntent();
    const row = new FakeEl();
    const handle = sideScroll(row as unknown as HTMLElement);

    // 3 quick notches of 100px each, 32ms apart
    const e1 = dispatchWheel(row, { deltaY: 100 });
    expect(e1.defaultPrevented).toBe(true);
    flushFrames(2, 16);
    const e2 = dispatchWheel(row, { deltaY: 100 });
    expect(e2.defaultPrevented).toBe(true);
    flushFrames(2, 16);
    const e3 = dispatchWheel(row, { deltaY: 100 });
    expect(e3.defaultPrevented).toBe(true);

    // Let smooth animation settle
    flushFrames(60, 16);
    expect(row.scrollLeft).toBe(300);
    handle.destroy();
  });

  it("handles line-mode wheel events (deltaMode === 1) cleanly", async () => {
    const { sideScroll, _resetScrollIntent } = await import("../scroll-intent");
    _resetScrollIntent();
    const row = new FakeEl();
    const handle = sideScroll(row as unknown as HTMLElement);

    dispatchWheel(row, { deltaY: 3, deltaMode: 1 });
    flushFrames(60, 16);
    expect(row.scrollLeft).toBe(120);
    handle.destroy();
  });

  it("scrolls directly for small trackpad pixel deltas", async () => {
    const { sideScroll, _resetScrollIntent } = await import("../scroll-intent");
    _resetScrollIntent();
    const row = new FakeEl();
    const handle = sideScroll(row as unknown as HTMLElement);

    const e = dispatchWheel(row, { deltaY: 18, deltaMode: 0 });
    expect(e.defaultPrevented).toBe(true);
    expect(row.scrollLeft).toBe(18);
    expect(rafQueue.size).toBe(0);
    handle.destroy();
  });

  it("yields to Shift+wheel (deltaX dominant) and stops in-flight animation", async () => {
    const { sideScroll, _resetScrollIntent } = await import("../scroll-intent");
    _resetScrollIntent();
    const row = new FakeEl();
    const handle = sideScroll(row as unknown as HTMLElement);

    dispatchWheel(row, { deltaY: 100 });
    expect(rafQueue.size).toBe(1);

    const shiftWheel = dispatchWheel(row, { deltaX: 100, deltaY: 0 });
    expect(shiftWheel.defaultPrevented).toBe(false);
    expect(rafQueue.size).toBe(0);
    handle.destroy();
  });

  it("absorbs edge overscroll during an active horizontal gesture and reverses immediately", async () => {
    const { sideScroll, _resetScrollIntent } = await import("../scroll-intent");
    _resetScrollIntent();
    const page = new FakeEl();
    page.scrollHeight = 2000;
    page.clientHeight = 800;
    page.scrollTop = 200;
    page.overflowY = "auto";

    const row = new FakeEl();
    row.parentElement = page;
    row.scrollWidth = 600;
    row.clientWidth = 400; // max = 200
    const handle = sideScroll(row as unknown as HTMLElement);

    // Scroll to the right edge
    dispatchWheel(row, { deltaY: 200 });
    flushFrames(60, 16);
    expect(row.scrollLeft).toBe(200);

    // One extra tick right while still in the sideways gesture: absorbed, does not leak to page
    now += 80;
    const extra = dispatchWheel(row, { deltaY: 100 });
    expect(extra.defaultPrevented).toBe(true);

    // Reversing left works immediately (no vertical lockout)
    now += 80;
    const rev = dispatchWheel(row, { deltaY: -100 });
    expect(rev.defaultPrevented).toBe(true);
    flushFrames(60, 16);
    expect(row.scrollLeft).toBe(100);
    handle.destroy();
  });

  it("lets vertical page wheel scroll continue over a row, then hands off after a brief pause", async () => {
    const { sideScroll, _resetScrollIntent } = await import("../scroll-intent");
    _resetScrollIntent();
    const page = new FakeEl();
    page.scrollHeight = 2000;
    page.clientHeight = 800;
    page.scrollTop = 100;
    page.overflowY = "auto";

    const row = new FakeEl();
    row.parentElement = page;
    const handle = sideScroll(row as unknown as HTMLElement);

    // User scrolls page vertically above the row
    const pageWheel = makeWheel({ deltaY: 100, target: page });
    for (const fn of [...(docListeners.get("wheel") ?? [])]) fn(pageWheel);

    // 100ms later cursor passes over the row: should NOT hijack vertical scroll
    now += 100;
    const overRow = dispatchWheel(row, { deltaY: 100 });
    expect(overRow.defaultPrevented).toBe(false);

    // After pausing >260ms, wheel on the row scrolls it sideways
    now += 300;
    const side = dispatchWheel(row, { deltaY: 100 });
    expect(side.defaultPrevented).toBe(true);
    flushFrames(60, 16);
    expect(row.scrollLeft).toBe(100);
    handle.destroy();
  });

  it("ignores ctrl+wheel pinch zoom", async () => {
    const { sideScroll, _resetScrollIntent } = await import("../scroll-intent");
    _resetScrollIntent();
    const row = new FakeEl();
    const handle = sideScroll(row as unknown as HTMLElement);

    const zoom = dispatchWheel(row, { deltaY: 100, ctrlKey: true });
    expect(zoom.defaultPrevented).toBe(false);
    expect(row.scrollLeft).toBe(0);
    handle.destroy();
  });
});

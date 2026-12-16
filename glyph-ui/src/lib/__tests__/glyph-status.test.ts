import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  __resetStatusForTest,
  checkStatusSoon,
  gstatus,
  inspectLatency,
  latency,
  statusMark,
  watchStatus,
  type GlyphStatus,
} from "../glyph-status.svelte";

const OK_STATUS: GlyphStatus = {
  overall: "ok",
  checked_at: "2026-12-06T12:00:00Z",
  message: null,
  services: [{ id: "server", name: "Glyph server", state: "up", shown_state: "up", note: "", since: null, uptime_24h: 100 }],
};

const DOWN_STATUS: GlyphStatus = {
  overall: "major",
  checked_at: "2026-12-06T12:01:00Z",
  message: { text: "Server outage", level: "down", since: "2026-12-06T12:01:00Z" },
  services: [{ id: "server", name: "Glyph server", state: "down", shown_state: "down", note: "503", since: "2026-12-06T12:01:00Z", uptime_24h: 98 }],
};

class MockWebSocket {
  static instances: MockWebSocket[] = [];
  url: string;
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: string }) => void) | null = null;
  onerror: (() => void) | null = null;
  onclose: (() => void) | null = null;
  sent: string[] = [];
  closed = false;

  constructor(url: string) {
    this.url = url;
    MockWebSocket.instances.push(this);
  }
  send(data: string) {
    this.sent.push(data);
  }
  close() {
    if (this.closed) return;
    this.closed = true;
    this.onclose?.();
  }
  emitOpen() {
    this.onopen?.();
  }
  emitMessage(data: unknown) {
    this.onmessage?.({ data: typeof data === "string" ? data : JSON.stringify(data) });
  }
}

async function flush() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

describe("glyph-status live push, 5-minute check, and offline trigger", () => {
  const listeners = new Map<string, Set<() => void>>();
  let online = true;
  let fetchMock: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-06T12:00:00Z"));
    MockWebSocket.instances = [];
    listeners.clear();
    online = true;

    const add = (ev: string, fn: () => void) => {
      let s = listeners.get(ev);
      if (!s) { s = new Set(); listeners.set(ev, s); }
      s.add(fn);
    };
    vi.stubGlobal("window", { addEventListener: add, removeEventListener: () => {} });
    vi.stubGlobal("document", { hidden: false, addEventListener: add, removeEventListener: () => {} });
    vi.stubGlobal("navigator", { get onLine() { return online; } });
    vi.stubGlobal("WebSocket", MockWebSocket);

    fetchMock = vi.fn().mockResolvedValue({ ok: true, json: async () => OK_STATUS });
    vi.stubGlobal("fetch", fetchMock);
    __resetStatusForTest();
  });

  afterEach(() => {
    __resetStatusForTest();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("receives server error messages immediately over /api/live", async () => {
    watchStatus();
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(statusMark()).toBeNull();
    expect(MockWebSocket.instances).toHaveLength(1);
    expect(MockWebSocket.instances[0].url).toBe("wss://status.glyph.my/api/live");

    const ws = MockWebSocket.instances[0];
    ws.emitOpen();
    expect(gstatus.live).toBe(true);

    // Server broadcasts an outage message: client updates right away with no extra HTTP call.
    ws.emitMessage({ t: "status", data: DOWN_STATUS });
    expect(statusMark()).toBe("down");
    expect(gstatus.data?.message?.text).toBe("Server outage");
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // Server clears the outage: mark disappears immediately.
    ws.emitMessage({ t: "status", data: OK_STATUS });
    expect(statusMark()).toBeNull();
  });

  it("ignores pongs across suspension and never assigns a late pong to a new ping", async () => {
    watchStatus();
    const ws = MockWebSocket.instances[0];
    ws.emitOpen();
    const stop = inspectLatency();
    expect(ws.sent).toEqual(["ping"]);
    const visibility = (hidden: boolean) => {
      Object.assign(document, { hidden });
      listeners.get("visibilitychange")?.forEach((fn) => fn());
    };
    visibility(true);
    await vi.advanceTimersByTimeAsync(1_000);
    visibility(false);
    ws.emitMessage("pong");
    expect(latency.samples).toEqual([]);
    expect(ws.sent).toEqual(["ping", "ping"]);
    await vi.advanceTimersByTimeAsync(40);
    ws.emitMessage("pong");
    expect(latency.samples).toEqual([40]);
    await vi.advanceTimersByTimeAsync(9_000);
    expect(ws.closed).toBe(true);
    expect(latency.timedOut).toBe(true);
    await vi.advanceTimersByTimeAsync(3_000);
    const next = MockWebSocket.instances[1];
    next.emitOpen();
    ws.emitMessage("pong");
    expect(latency.samples).toEqual([]);
    await vi.advanceTimersByTimeAsync(70);
    next.emitMessage("pong");
    expect(latency.samples).toEqual([70]);
    expect(latency.timedOut).toBe(false);
    stop();
  });

  it("polls every 5 minutes when the live socket is not connected", async () => {
    watchStatus();
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // Simulate WebSocket failing to stay open; fallback 5-minute poll checks status.
    MockWebSocket.instances[0].close();
    expect(gstatus.live).toBe(false);

    fetchMock.mockResolvedValueOnce({ ok: true, json: async () => DOWN_STATUS });
    await vi.advanceTimersByTimeAsync(5 * 60 * 1000);
    await flush();

    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(statusMark()).toBe("down");
  });

  it("checks status immediately when the client suspects something is offline, throttled to 30s", async () => {
    watchStatus();
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // Within 15s of a fresh OK status, skip redundant check.
    expect(checkStatusSoon()).toBe(false);
    expect(fetchMock).toHaveBeenCalledTimes(1);

    // After 20s, a local server/network error triggers an immediate status check.
    await vi.advanceTimersByTimeAsync(20_000);
    fetchMock.mockResolvedValueOnce({ ok: true, json: async () => DOWN_STATUS });
    expect(checkStatusSoon()).toBe(true);
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(statusMark()).toBe("down");

    // Repeated errors within 30s are throttled.
    await vi.advanceTimersByTimeAsync(10_000);
    expect(checkStatusSoon()).toBe(false);
    expect(fetchMock).toHaveBeenCalledTimes(2);

    // Skips when the browser itself knows the device is offline.
    await vi.advanceTimersByTimeAsync(30_000);
    online = false;
    expect(checkStatusSoon()).toBe(false);
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });
});

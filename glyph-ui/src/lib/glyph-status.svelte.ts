import { receiveAnnouncements } from "./announcements.svelte";
import { serviceDomain, svc } from "./service";
// Is Glyph working? The status of https://status.glyph.my (its own Worker, up
// when the server or GitHub are down; repo glyphmusic/status). The titlebar
// and the phone header show a small mark next to the profile picture while a
// part is down or the owner posted a message; Settings > Status shows it all.
//
// The app keeps a hibernating WebSocket open to /api/live so owner messages
// and 5-minute check results arrive right away without extra HTTP requests.
// Without the socket (or if no update arrived in 5 minutes), it falls back to
// polling /api/status every 5 minutes (with backoff on failures). When the
// client itself notices a server/network problem, checkStatusSoon() checks
// right away (throttled so it never hammers the Worker).

// The status Worker runs on status.<service domain>.
export const statusHost = () => `status.${serviceDomain()}`;
export const statusPageUrl = () => svc("/status");
const apiUrl = () => `https://${statusHost()}/api/status`;
const liveUrl = () => `wss://${statusHost()}/api/live`;
const EVERY_MS = 5 * 60 * 1000;
/** The open Settings > Status page asks this often (the checks run every 5 min). */
export const PAGE_EVERY_MS = 5 * 60 * 1000;
/** Longest wait between asks while they keep failing. */
const BACKOFF_MAX = 2 * 60 * 60 * 1000;
const COOL = 15000, COOL_MAX = 5 * 60 * 1000, COOL_RESET = 10 * 60 * 1000, COOL_KEY = "glyph-status-refresh";
/** Coming back to the app asks again when the last answer is this old. */
const STALE_MS = 5 * 60 * 1000;
const WS_PING_MS = 50_000;
const WS_RETRY_BASE_MS = 3_000;
const WS_RETRY_MAX_MS = 5 * 60 * 1000;
/** Minimum gap between reactive checks triggered by local offline/network errors. */
const SUSPECT_COOLDOWN_MS = 30_000;
const SUSPECT_FRESH_MS = 15_000;

export type PartState = "up" | "slow" | "down" | "unknown";
export type StatusService = { id: string; name: string; state: PartState; shown_state?: PartState; note: string; since: string | null; uptime_24h: number | null };
export type StatusUpdate = { t: string; level: string; text: string };
export type StatusIncident = { start: string; end: string | null; level: string; text: string; updates: StatusUpdate[] };
export type GlyphStatus = {
  overall: "ok" | "partial" | "major" | "unknown";
  checked_at: string | null;
  message: { text: string; level: string; since: string | null; updated?: string } | null;
  services: StatusService[];
  checks?: { t: string; s: Record<string, string>; m?: Record<string, number>; n?: Record<string, string> }[];
  incidents?: StatusIncident[];
  /** Messages shown once as a dialog to everyone who has not seen them. */
  announcements?: unknown;
};

export const gstatus = $state({
  data: null as GlyphStatus | null,
  /** The last request failed (the page itself is unreachable or we are offline). */
  failed: false,
  loading: false,
  /** Live WebSocket to /api/live is open and receiving pushes. */
  live: false,
  /** When the last answer came (ms). */
  at: 0,
  /** Failed asks in a row. */
  fails: 0,
  /** The refresh button works again from this time (ms). */
  coolUntil: 0,
});

// Refresh presses in a row and the last one, kept across restarts.
let cool = { n: 0, last: 0, until: 0 };
try { cool = { ...cool, ...JSON.parse(localStorage.getItem(COOL_KEY) || "{}") }; gstatus.coolUntil = cool.until; } catch { /* no storage */ }

let inflight: Promise<void> | null = null;
let ws: WebSocket | null = null;
let wsTries = 0;
let wsPingTimer: ReturnType<typeof setTimeout> | undefined;
let wsRetryTimer: ReturnType<typeof setTimeout> | undefined;
let lastSuspectCheck = 0;
let pingStarted: number | "background" | null = null;
let inspecting = false;
export const SLOW_MS = 200;
export const POOR_MS = 500;
export const latency = $state({ samples: [] as number[], timedOut: false });

// Only one outstanding ping: the status service echoes a bare "pong" with no ID.
// Leave the background heartbeat alone and never time it across a hidden tab.
function schedulePing() {
  clearTimeout(wsPingTimer);
  const confirm = latency.samples.slice(-2).some((ms) => ms >= SLOW_MS);
  const delay = inspecting || confirm ? 3_000 : 15_000;
  wsPingTimer = setTimeout(ping, document.hidden ? WS_PING_MS : delay);
}

function ping() {
  if (!ws || !gstatus.live || pingStarted !== null) return;
  clearTimeout(wsPingTimer);
  try { ws.send("ping"); } catch { ws.close(); return; }
  pingStarted = document.hidden ? "background" : performance.now();
  wsPingTimer = setTimeout(() => {
    if (pingStarted !== "background") latency.timedOut = true;
    pingStarted = null;
    // A delayed pong must never be attributed to the next sample.
    ws?.close();
  }, document.hidden ? WS_PING_MS : 6_000);
}

export function inspectLatency() {
  inspecting = true;
  ping();
  return () => { inspecting = false; };
}

function applyStatus(next: GlyphStatus) {
  gstatus.data = next;
  gstatus.failed = false;
  gstatus.fails = 0;
  gstatus.at = Date.now();
  receiveAnnouncements(next.announcements);
}

/** Asks the status page now (one request at a time). */
export function refreshStatus(): Promise<void> {
  inflight ??= (async () => {
    gstatus.loading = true;
    try {
      const r = await fetch(apiUrl(), { cache: "no-store" });
      if (!r.ok) throw new Error(String(r.status));
      applyStatus((await r.json()) as GlyphStatus);
    } catch {
      gstatus.failed = true;
      gstatus.fails++;
    } finally {
      gstatus.loading = false;
      inflight = null;
    }
  })();
  return inflight;
}

/** Opens the hibernating live WebSocket to status.glyph.my/api/live. */
function connectLive() {
  if (ws || typeof window === "undefined" || typeof WebSocket === "undefined") return;
  if (typeof navigator !== "undefined" && navigator.onLine === false) return;
  clearTimeout(wsRetryTimer);
  wsRetryTimer = undefined;
  let socket: WebSocket;
  try {
    socket = new WebSocket(liveUrl());
  } catch {
    return;
  }
  ws = socket;
  socket.onopen = () => {
    if (ws !== socket) return;
    const missed = wsTries > 0 || (gstatus.at > 0 && Date.now() - gstatus.at > 60_000);
    gstatus.live = true;
    wsTries = 0;
    ping();
    if (missed) void refreshStatus();
  };
  socket.onmessage = (e) => {
    if (ws !== socket || typeof e.data !== "string") return;
    if (e.data === "pong") {
      if (pingStarted === "background") {
        pingStarted = null;
        if (document.hidden) schedulePing();
        else ping();
      } else if (pingStarted !== null) {
        const ms = Math.max(1, Math.round(performance.now() - pingStarted));
        latency.samples = [...latency.samples.slice(-7), ms];
        latency.timedOut = false;
        pingStarted = null;
        schedulePing();
      }
      return;
    }
    let m: { t?: string; data?: unknown } | null = null;
    try { m = JSON.parse(e.data); } catch { return; }
    if (m && m.t === "status" && m.data) {
      applyStatus(m.data as GlyphStatus);
    } else if (m && m.t === "announce" && m.data) {
      receiveAnnouncements([m.data]);
    }
  };
  socket.onerror = () => {
    try { socket.close(); } catch { /* already closing */ }
  };
  socket.onclose = () => {
    if (ws !== socket) return;
    clearTimeout(wsPingTimer);
    pingStarted = null;
    latency.samples = [];
    wsPingTimer = undefined;
    ws = null;
    gstatus.live = false;
    wsTries++;
    const hidden = typeof document !== "undefined" && document.hidden;
    if (!hidden || wsTries < 3) {
      const wait = Math.min(WS_RETRY_BASE_MS * 2 ** (wsTries - 1), WS_RETRY_MAX_MS);
      wsRetryTimer = setTimeout(() => {
        wsRetryTimer = undefined;
        connectLive();
      }, wait);
    }
  };
}

/** Asks every `every` ms (later and later while asks fail) until the
 *  returned stop is called. Skips while hidden, or while the live socket
 *  already delivered a fresh update within `every` ms. */
export function autoRefresh(every: number): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  const next = () => {
    if (stopped) return;
    const wait = gstatus.failed ? Math.min(every * 2 ** Math.max(0, gstatus.fails - 1), BACKOFF_MAX) : every;
    timer = setTimeout(async () => {
      const hidden = typeof document !== "undefined" && document.hidden;
      if (!hidden) {
        if (!gstatus.live || Date.now() - gstatus.at >= every) await refreshStatus();
        if (!ws && !wsRetryTimer) connectLive();
      }
      next();
    }, wait);
  };
  next();
  return () => { stopped = true; clearTimeout(timer); };
}

let started = false;
/** Starts the live status socket and 5-minute check once; any number of callers is fine. */
export function watchStatus() {
  if (started || typeof window === "undefined") return;
  started = true;
  void refreshStatus();
  connectLive();
  autoRefresh(EVERY_MS);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      if (gstatus.live) {
        if (pingStarted !== null) pingStarted = "background";
        else schedulePing();
      }
      return;
    }
    if (!ws) connectLive();
    else ping();
    if (Date.now() - gstatus.at > STALE_MS) void refreshStatus();
  });
  window.addEventListener("online", () => {
    if (!ws) connectLive();
    else ping();
    if (gstatus.failed || Date.now() - gstatus.at > SUSPECT_FRESH_MS) void refreshStatus();
  });
}

/** Called when the client itself notices a server/network problem or goes offline.
 *  Checks status.glyph.my immediately (throttled to at most once every 30 s). */
export function checkStatusSoon(): boolean {
  if (typeof window === "undefined") return false;
  if (typeof navigator !== "undefined" && navigator.onLine === false) return false;
  const now = Date.now();
  if (now - lastSuspectCheck < SUSPECT_COOLDOWN_MS) return false;
  if (!gstatus.failed && gstatus.at > 0 && now - gstatus.at < SUSPECT_FRESH_MS) return false;
  lastSuspectCheck = now;
  void refreshStatus();
  if (!ws) connectLive();
  return true;
}

/** Resets internal timers/socket state (for unit tests only). */
export function __resetStatusForTest() {
  started = false;
  inflight = null;
  lastSuspectCheck = 0;
  wsTries = 0;
  clearTimeout(wsPingTimer);
  pingStarted = null;
  inspecting = false;
  latency.samples = [];
  latency.timedOut = false;
  wsPingTimer = undefined;
  clearTimeout(wsRetryTimer);
  wsRetryTimer = undefined;
  if (ws) {
    const old = ws;
    ws = null;
    try { old.close(); } catch { /* ignore */ }
  }
  gstatus.data = null;
  gstatus.failed = false;
  gstatus.loading = false;
  gstatus.live = false;
  gstatus.at = 0;
  gstatus.fails = 0;
}

/** The refresh button: asks now, then waits 15 s, 30 s, 60 s ... (up to
 *  5 min) before it works again; 10 min without a press starts over. */
export function refreshByHand(): boolean {
  const now = Date.now();
  if (now < cool.until) return false;
  const n = now - cool.last > COOL_RESET ? 0 : cool.n + 1;
  cool = { n, last: now, until: now + Math.min(COOL * 2 ** n, COOL_MAX) };
  gstatus.coolUntil = cool.until;
  try { localStorage.setItem(COOL_KEY, JSON.stringify(cool)); } catch { /* no storage */ }
  void refreshStatus();
  return true;
}

/** What the mark next to the profile picture shows, or null when all is fine:
 *  "down" (red) for an outage, "issue" (yellow) for problems, "info" (accent)
 *  for a plain note from the owner. */
export function statusMark(): "down" | "issue" | "info" | null {
  const d = gstatus.data;
  if (!d) return null;
  if (d.overall === "major" || d.message?.level === "down") return "down";
  if (d.overall === "partial" || d.message?.level === "issue") return "issue";
  if (d.message) return "info";
  return null;
}

/** One short line for the mark's tooltip: the overall state, then the message. */
export function statusLine(t: (k: string) => string): string {
  const d = gstatus.data;
  if (!d) return "";
  const head = t(`gstatus.overall.${d.overall}`);
  if (!d.message) return head;
  const text = d.message.text.length > 140 ? `${d.message.text.slice(0, 139)}…` : d.message.text;
  return `${head} · ${text}`;
}

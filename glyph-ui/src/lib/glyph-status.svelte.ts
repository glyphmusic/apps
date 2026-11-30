// Is Glyph working? The status of https://status.glyph.my (its own Worker, up
// when the server or GitHub are down; repo glyphmusic/status). The titlebar
// and the phone header show a small mark next to the profile picture while a
// part is down or the owner posted a message; Settings > Status shows it all.
//
// Every request counts against the account's free daily Worker requests
// (100k a day, shared with the server), so the app asks once at start and
// then every 30 minutes, the open Status page every 5 minutes. Failed asks
// wait longer each time, and the refresh button waits longer after each
// press (15 s, 30 s, 60 s ... up to 5 min, kept across restarts).

export const STATUS_PAGE_URL = "https://status.glyph.my";
const API_URL = "https://status.glyph.my/api/status";
const EVERY_MS = 30 * 60 * 1000;
/** The open Settings > Status page asks this often (the checks run every 5 min). */
export const PAGE_EVERY_MS = 5 * 60 * 1000;
/** Longest wait between asks while they keep failing. */
const BACKOFF_MAX = 2 * 60 * 60 * 1000;
const COOL = 15000, COOL_MAX = 5 * 60 * 1000, COOL_RESET = 10 * 60 * 1000, COOL_KEY = "glyph-status-refresh";
/** Coming back to the app asks again when the last answer is this old. */
const STALE_MS = 10 * 60 * 1000;

export type PartState = "up" | "slow" | "down" | "unknown";
export type StatusService = { id: string; name: string; state: PartState; note: string; since: string | null; uptime_24h: number | null };
export type StatusUpdate = { t: string; level: string; text: string };
export type StatusIncident = { start: string; end: string | null; level: string; text: string; updates: StatusUpdate[] };
export type GlyphStatus = {
  overall: "ok" | "partial" | "major" | "unknown";
  checked_at: string | null;
  message: { text: string; level: string; since: string | null; updated?: string } | null;
  services: StatusService[];
  checks?: { t: string; s: Record<string, string>; m?: Record<string, number>; n?: Record<string, string> }[];
  incidents?: StatusIncident[];
};

export const gstatus = $state({
  data: null as GlyphStatus | null,
  /** The last request failed (the page itself is unreachable or we are offline). */
  failed: false,
  loading: false,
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

/** Asks the status page now (one request at a time). */
export function refreshStatus(): Promise<void> {
  inflight ??= (async () => {
    gstatus.loading = true;
    try {
      const r = await fetch(API_URL, { cache: "no-store" });
      if (!r.ok) throw new Error(String(r.status));
      gstatus.data = (await r.json()) as GlyphStatus;
      gstatus.failed = false;
      gstatus.fails = 0;
      gstatus.at = Date.now();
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

/** Asks every `every` ms (later and later while asks fail) until the
 *  returned stop is called. A hidden window skips its asks. */
export function autoRefresh(every: number): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  const next = () => {
    if (stopped) return;
    const wait = gstatus.failed ? Math.min(every * 2 ** Math.max(0, gstatus.fails - 1), BACKOFF_MAX) : every;
    timer = setTimeout(async () => { if (!document.hidden) await refreshStatus(); next(); }, wait);
  };
  next();
  return () => { stopped = true; clearTimeout(timer); };
}

let started = false;
/** Starts the slow background check once; any number of callers is fine. */
export function watchStatus() {
  if (started || typeof window === "undefined") return;
  started = true;
  void refreshStatus();
  autoRefresh(EVERY_MS);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && Date.now() - gstatus.at > STALE_MS && !gstatus.failed) void refreshStatus();
  });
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

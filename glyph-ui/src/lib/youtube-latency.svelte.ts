// How long YouTube takes to answer this device. In local mode the music comes
// straight from there, so the connection bars show this instead of the way to
// status.glyph.my. An empty answer (204), no cookies, only while visible.

const URL = "https://www.youtube.com/generate_204";
const EVERY_MS = 15_000;
/** While the card is open, or to confirm a slow or missing answer. */
const FAST_MS = 3_000;
const TIMEOUT_MS = 6_000;
/** After this long the connection may be closed: the next answer includes the handshake. */
const COLD_MS = 60_000;

export const ytLatency = $state({ samples: [] as number[], timedOut: false });

let watchers = 0, inspectors = 0, fails = 0, warmAt = -COLD_MS, busy = false;
let timer: ReturnType<typeof setTimeout> | undefined;

function schedule(slowMs: number) {
  clearTimeout(timer);
  if (!watchers || document.hidden) return;
  const confirm = fails === 1 || ytLatency.samples.slice(-2).some((ms) => ms >= slowMs);
  timer = setTimeout(() => void ping(slowMs), inspectors || confirm ? FAST_MS : EVERY_MS);
}

async function request(): Promise<number> {
  const t0 = performance.now();
  await fetch(URL, { mode: "no-cors", cache: "no-store", credentials: "omit", signal: AbortSignal.timeout(TIMEOUT_MS) });
  return Math.max(1, Math.round(performance.now() - t0));
}

async function ping(slowMs: number) {
  if (busy || !watchers || document.hidden) return;
  clearTimeout(timer);
  busy = true;
  let hidden = false;
  const onHide = () => { hidden = true; };
  document.addEventListener("visibilitychange", onHide);
  try {
    // The first request only opens the connection and is not counted.
    if (performance.now() - warmAt > COLD_MS) await request();
    const ms = await request();
    warmAt = performance.now();
    fails = 0;
    // Time spent in the background says nothing about the connection.
    if (!hidden) {
      ytLatency.samples = [...ytLatency.samples.slice(-7), ms];
      ytLatency.timedOut = false;
    }
  } catch {
    warmAt = -COLD_MS;
    // One lost answer is not an outage yet.
    if (!hidden && ++fails >= 2) {
      ytLatency.samples = [];
      ytLatency.timedOut = true;
    }
  } finally {
    document.removeEventListener("visibilitychange", onHide);
    busy = false;
    schedule(slowMs);
  }
}

/** Measures until the returned stop is called. `inspect`: the card is open, so more often. */
export function watchYoutube(slowMs: number, inspect = false): () => void {
  watchers++;
  if (inspect) inspectors++;
  const wake = () => { if (document.hidden) clearTimeout(timer); else void ping(slowMs); };
  document.addEventListener("visibilitychange", wake);
  window.addEventListener("online", wake);
  wake();
  return () => {
    watchers--;
    if (inspect) inspectors--;
    document.removeEventListener("visibilitychange", wake);
    window.removeEventListener("online", wake);
    if (!watchers) clearTimeout(timer);
  };
}

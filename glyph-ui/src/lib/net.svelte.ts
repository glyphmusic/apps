// No internet right now? Set by OfflineBar (the browser's online/offline
// events and the core's "net" event, see controller.rs on_offline_changed).
// While it is down, song rows that cannot play are greyed out and rows ask
// the network for nothing (no cover or album lookups, no prefetch).
import { backend } from "./api/backend";
import { trackKey, type Track } from "./api/types";

export const net = $state({
  /** The browser / webview reports no network. */
  navDown: typeof navigator !== "undefined" && navigator.onLine === false,
  /** The core reports no internet (phones). */
  coreDown: false,
  /** UI keys of songs that play without internet besides downloads (own files, imports, play cache). */
  keys: new Set<string>(),
});

export function netDown(): boolean {
  return net.navDown || net.coreDown;
}

// Songs whose offline state was asked since the connection went.
let asked = new Set<string>();
let batch: Track[] = [];
let timer: ReturnType<typeof setTimeout> | undefined;

/** Starts over for a new drop (a song may have been saved since). */
export function resetOffline() {
  asked = new Set();
  batch = [];
  clearTimeout(timer);
  timer = undefined;
  net.keys = new Set();
}

/** A row that shows `t` while offline: asks the core (in batches, disk only)
 *  whether it can still play. */
export function checkOffline(t: Track) {
  const k = trackKey(t);
  if (asked.has(k)) return;
  asked.add(k);
  batch.push(t);
  timer ??= setTimeout(flush, 40);
}

async function flush() {
  const tracks = batch;
  batch = [];
  timer = undefined;
  if (!tracks.length) return;
  const keys = await backend().call<string[] | undefined>("offline_playable", { tracks }).catch(() => undefined);
  if (!keys?.length) return;
  const next = new Set(net.keys);
  for (const k of keys) next.add(k);
  net.keys = next;
}

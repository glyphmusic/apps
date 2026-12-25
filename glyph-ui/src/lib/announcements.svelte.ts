// Messages from the Glyph team to every app, shown one after another as a
// dialog (overlays/Announcement.svelte). They come over the status service's
// live socket (glyph-status.svelte.ts): some only to the apps open right now,
// others are also in every status answer, so people who open Glyph later get
// them too. Which ones were shown is remembered on this device.

export interface Announcement { id: string; title?: string; text: string; at?: string }

const SEEN_KEY = "glyph.announcements.seen";
const SEEN_MAX = 200;

export const announcements = $state({
  queue: [] as Announcement[],
  /** The dialog is on screen (keys and Android back go to it). */
  open: false,
});

let seen: string[] = [];
function readSeen(): string[] {
  try {
    const list = JSON.parse(localStorage.getItem(SEEN_KEY) || "[]");
    if (Array.isArray(list)) seen = [...new Set([...seen, ...list])];
  } catch { /* no storage: remembered until the app closes */ }
  return seen;
}

/** Queues every message that was not shown here yet, oldest first. */
export function receiveAnnouncements(list: unknown) {
  if (!Array.isArray(list) || !list.length) return;
  const known = new Set([...readSeen(), ...announcements.queue.map((a) => a.id)]);
  const fresh = (list as Announcement[]).filter((a) => a && typeof a.id === "string" && typeof a.text === "string" && a.text && !known.has(a.id));
  if (fresh.length) announcements.queue = [...announcements.queue, ...fresh.sort((a, b) => (a.at ?? "").localeCompare(b.at ?? ""))];
}

/** Closes the message on screen; it does not come back on this device. */
export function dismissAnnouncement() {
  const [first, ...rest] = announcements.queue;
  if (!first) return;
  seen = [...readSeen(), first.id].slice(-SEEN_MAX);
  try { localStorage.setItem(SEEN_KEY, JSON.stringify(seen)); } catch { /* no storage */ }
  announcements.queue = rest;
}

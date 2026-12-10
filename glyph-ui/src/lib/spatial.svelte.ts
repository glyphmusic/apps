// Which songs have real spatial audio (a 5.1 / 7.1 version). Rows ask
// through `spatialOf` while they are on screen; the asks are sent in small
// batches to the core (`spatial_check`), which answers what it already knows
// at once and checks the rest one by one in the background
// (`glyph://spatial` events). See glyph-core/src/spatial.rs.
import { backend } from "./api/backend";
import type { Track } from "./api/types";
import { app } from "./state.svelte";

export type SpatialInfo = { channels: number; alternative: boolean };

const known = $state<Record<string, SpatialInfo>>({});
/** Bumped when unanswered songs should be asked again (spatial turned on). */
let round = $state(0);
const asked = new Set<string>();
let pending: Track[] = [];
let timer: ReturnType<typeof setTimeout> | null = null;
let listening = false;
let lastMode: string | null = null;

export function spatialKey(t: Track): string {
  return `${t.source}:${t.id}`;
}

function flush() {
  timer = null;
  if (!pending.length) return;
  const tracks = pending.splice(0, 200);
  if (pending.length) timer = setTimeout(flush, 150);
  backend()
    .call<Record<string, SpatialInfo>>("spatial_check", { tracks })
    .then((r) => { if (r) for (const [k, v] of Object.entries(r)) known[k] = v; })
    .catch(() => { /* web player / older core: no spatial facts */ });
}

function listen() {
  if (listening) return;
  listening = true;
  try {
    backend().on("spatial", (p) => { known[p.key] = { channels: p.channels, alternative: p.alternative }; });
  } catch { listening = false; }
}

/** Turning spatial on asks again for songs that had no answer yet. */
function followMode() {
  const mode = app.config?.audio?.channels ?? null;
  if (mode === lastMode) return;
  const turnedOn = mode === "spatial" && lastMode !== null;
  lastMode = mode;
  if (turnedOn) {
    for (const k of [...asked]) if (!(k in known)) asked.delete(k);
    setTimeout(() => round++, 0);
  }
}

/** The spatial facts of a song (asks the core once while it is shown). */
export function spatialOf(t: Track | null | undefined): SpatialInfo | undefined {
  if (!t) return undefined;
  void round;
  followMode();
  const k = spatialKey(t);
  const hit = known[k];
  if (hit || asked.has(k)) return hit;
  asked.add(k);
  listen();
  pending.push(t);
  if (!timer) timer = setTimeout(flush, 150);
  return undefined;
}

/** "5.1" for 6 channels, "7.1" for 8: how surround layouts are named. */
export function spatialLabel(channels: number): string {
  return channels >= 3 ? `${channels - 1}.1` : `${channels}`;
}

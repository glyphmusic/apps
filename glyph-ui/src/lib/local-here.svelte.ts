// Local songs (music folders `file:`, opened or imported files `local:`)
// only play on the device that has the file. Liked or added on one device,
// they show up on every other device of the account (and for other people)
// too: there they are greyed out and named "Local song on another device"
// instead of being looked up online. The core says which files are here
// (`local_here`); rows ask in small batches, answers are kept for a minute.
import { backend } from "./api/backend";
import type { Track } from "./api/types";
import { t as tr } from "./i18n.svelte";

const TTL_MS = 60_000;
const BATCH_DELAY_MS = 40;

export const localHere = $state({
  /** Local song ids whose file is on this device. */
  here: new Set<string>(),
  /** Local song ids asked about at least once. */
  known: new Set<string>(),
});

const askedAt = new Map<string, number>();
let pending = new Map<string, Track>();
let timer: ReturnType<typeof setTimeout> | undefined;

export function isFolderSong(t: Track | null | undefined): boolean {
  if (!t?.id.startsWith("file:")) return false;
  // Older playlist imports used file:<row>. Real folder IDs have a
  // 20-character path hash, even when every digit happens to be decimal.
  return t.source !== "musicbrainz" || !/^file:\d{1,19}$/.test(t.id);
}

export function isLocalSong(t: Track | null | undefined): boolean {
  return !!t && (t.id.startsWith("local:") || isFolderSong(t));
}

/** A local song whose file is not on this device (false until the core answered). */
export function isElsewhere(t: Track | null | undefined): boolean {
  if (!t || !isLocalSong(t)) return false;
  return localHere.known.has(t.id) && !localHere.here.has(t.id);
}

/** No artist to show: empty, or the "Unknown" older versions put on local songs without one. */
export function noArtist(name: string | null | undefined, t?: Track | null): boolean {
  const a = name?.trim();
  return !a || (a === "Unknown" && isLocalSong(t));
}

/** Second line of a local song of another device: the label, then its artist. */
export function elsewhereLabel(t: Track): string {
  const a = noArtist(t.artist, t) ? "" : t.artist.trim();
  return a ? `${tr("local.elsewhere")} · ${a}` : tr("local.elsewhere");
}

/** Asks the core about `t` soon (call from an effect, never a derived). */
export function checkLocalHere(t: Track | null | undefined) {
  if (!t || !isLocalSong(t)) return;
  const last = askedAt.get(t.id);
  if (last !== undefined && Date.now() - last < TTL_MS) return;
  askedAt.set(t.id, Date.now());
  pending.set(t.id, t);
  timer ??= setTimeout(() => { timer = undefined; void flush(); }, BATCH_DELAY_MS);
}

/** Checks a whole list at once (before playing it). */
export async function localHereNow(tracks: Track[]): Promise<void> {
  const ask = tracks.filter((t) => isLocalSong(t) && !localHere.known.has(t.id));
  if (!ask.length) return;
  for (const t of ask) askedAt.set(t.id, Date.now());
  await apply(ask);
}

async function flush() {
  const tracks = [...pending.values()];
  pending = new Map();
  if (tracks.length) await apply(tracks);
}

async function apply(tracks: Track[]) {
  let ids: string[] | undefined;
  try {
    ids = await backend().call<string[] | undefined>("local_here", { tracks });
  } catch {
    // Older core: leave the songs as they were (playable, looked up online).
    return;
  }
  const yes = new Set(ids ?? []);
  const here = new Set(localHere.here);
  const known = new Set(localHere.known);
  for (const t of tracks) {
    known.add(t.id);
    if (yes.has(t.id)) here.add(t.id);
    else here.delete(t.id);
  }
  localHere.here = here;
  localHere.known = known;
}

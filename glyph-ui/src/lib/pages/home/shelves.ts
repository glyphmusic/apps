import { primaryArtist, trackKey, type Track } from "../../api/types";
import { artistGenres } from "../../api/web-taste";
import { uniqBy } from "../../fmt";
import type { Insights, Month } from "../taste/insights.svelte";

export type Shelf = { key: string; tracks: Track[]; detail?: string };
type Similarity = (a: Track, b: Track) => number | undefined;

export const artistKey = (name: string) => primaryArtist(name).trim().toLowerCase();
const byArtist = (track: Track) => artistKey(track.artist);
function genres(name: string, tags: Insights["tags"]): string[] {
  const key = artistKey(name);
  return artistGenres(key, tags[key]).map((g) => g.toLowerCase());
}

export function monthGenres(month: Month, tags: Insights["tags"]) {
  const count = new Map<string, number>();
  for (const [name, ms] of month.artists) {
    const labels = genres(name, tags);
    for (const g of labels) count.set(g, (count.get(g) ?? 0) + ms / labels.length);
  }
  const total = [...count.values()].reduce((a, b) => a + b, 0);
  return [...count].sort((a, b) => b[1] - a[1]).map(([name, value]) => ({ name, share: value / total }));
}

/** The first `max` songs that pass. Stops there: the liked songs can be thousands. */
function firstOf(tracks: Track[], max: number, allowed: (track: Track) => boolean): Track[] {
  const out: Track[] = [];
  for (const track of tracks) {
    if (out.length >= max) break;
    if (allowed(track)) out.push(track);
  }
  return out;
}

export function buildShelves(
  stats: Insights | null, liked: Track[], recent: Track[], candidates: Track[],
  popular: Set<string>, allowed: (track: Track) => boolean, similarity: Similarity, isLiked: (track: Track) => boolean,
): Shelf[] {
  const tags = stats?.tags ?? {};
  const months = stats?.months ?? [];
  const shelves: Shelf[] = [];
  const add = (name: string, tracks: Track[], detail?: string) => {
    const picks = uniqBy(tracks.filter(allowed), trackKey).slice(0, 24);
    if (picks.length) shelves.push({ key: "shelf." + name, tracks: picks, detail });
  };
  const last = new Set(recent.map(trackKey));
  const known = (track: Track) => last.has(trackKey(track)) || isLiked(track);
  const seeds = firstOf(recent, 4, allowed);
  const favourites = [...seeds, ...firstOf(liked, 32, allowed)];
  const scene = new Set(favourites.flatMap((t) => genres(t.artist, tags)));
  const artists = new Set(favourites.map(byArtist));
  const near = new Set(seeds.flatMap((t) => genres(t.artist, tags)));
  const related = new Set(seeds.map(byArtist));
  const options = uniqBy(candidates, trackKey)
    .filter((track) => !known(track) && allowed(track))
    .map((track) => {
      const labels = genres(track.artist, tags);
      const audio = Math.max(0, ...seeds.map((seed) => similarity(seed, track) ?? 0));
      const affinity = labels.filter((g) => near.has(g)).length + (related.has(byArtist(track)) ? 2 : 0) + audio * 2;
      return { track, labels, affinity };
    }).sort((a, b) => b.affinity - a.affinity);

  // Recent is a deduplicated list without a time limit and can include
  // songs last heard many months ago. Trust actual last-play timestamps.
  add("rediscover", stats?.dormant ?? []);
  add("continue", options.filter((x) => x.affinity >= 1).map((x) => x.track), seeds[0]?.artist);
  add("repeat", stats?.current ?? []);
  const gems = options.filter(({ track }) => !popular.has(trackKey(track)));
  add("gems", gems.sort((a, b) => (a.track.popularity ?? Infinity) - (b.track.popularity ?? Infinity)).map((x) => x.track));
  if (scene.size) {
    add("outside", options.filter(({ labels, track }) =>
      !artists.has(byArtist(track)) && labels.length && labels.every((g) => !scene.has(g))).map((x) => x.track));
  }
  if (months.length >= 2) {
    const earlier = new Set(months.slice(1, 4).flatMap((month) => monthGenres(month, tags).map((g) => g.name)));
    const emerging = monthGenres(months[0], tags).filter((g) => earlier.size && !earlier.has(g.name));
    for (const { name } of emerging) {
      const shift = [...options.map((x) => x.track), ...favourites].filter((t) => genres(t.artist, tags).includes(name));
      if (shift.length) { add("shift", shift, name); break; }
    }
  }
  // Same local hours as the late-night period in Taste. This stays on the device.
  const picks = uniqBy((stats?.night ?? []).filter(allowed), trackKey).slice(0, 24);
  if (picks.length) shelves.push({ key: "taste.period.night", tracks: picks });
  return shelves;
}

// Keep context for songs opened from Home after navigating to the player.
let active = new Map<string, string>();
export function rememberShelf(shelf?: Shelf) {
  active = new Map(shelf?.tracks.map((t) => [trackKey(t), shelf.key]));
}
export function shelfReason(track: Track) { return active.get(trackKey(track)); }

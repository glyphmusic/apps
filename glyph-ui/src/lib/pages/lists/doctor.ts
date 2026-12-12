import { primaryArtist, trackKey, type Track } from "../../api/types";

// Only suggest review. A live version or remix might be intentional.
const variant = /\b(live|acoustic|karaoke|cover|instrumental|remix|sped[ -]?up|slowed|nightcore|radio edit|remaster(?:ed)?|demo)\b/i;
export function inspectPlaylist(tracks: Track[], unavailable: (tr: Track) => boolean) {
  const ids = new Set<string>(), codes = new Set<string>(), names = new Map<string, Track>();
  const original = new Set<string>();
  const base = (tr: Track) => {
    const title = tr.title.toLowerCase().split(variant)[0].replace(/[^\p{L}\p{N}]+$/gu, "");
    return primaryArtist(tr.artist).toLowerCase() + "|" + title;
  };
  for (const tr of tracks) if (!variant.test(tr.title)) original.add(base(tr));
  const result: { track: Track; index: number; issue: string }[] = [];
  tracks.forEach((track, index) => {
    const key = trackKey(track);
    const id = track.source + ":" + track.id;
    const isrc = track.isrc?.trim().toUpperCase();
    const prev = names.get(key);
    const sameLength = prev?.duration_ms && track.duration_ms && Math.abs(prev.duration_ms - track.duration_ms) <= 2000;
    const duplicate = (track.id && ids.has(id)) || (isrc && codes.has(isrc)) || sameLength;
    const alt = variant.test(track.title) && (original.has(base(track)) || /karaoke|nightcore|slowed|sped[ -]?up/i.test(track.title));
    const issue = unavailable(track) ? "missing" : duplicate ? "duplicate" : alt || prev ? "version" : null;
    if (issue) result.push({ track, index, issue });
    ids.add(id);
    if (isrc) codes.add(isrc);
    names.set(key, track);
  });
  return result;
}

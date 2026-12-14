import { primaryArtist, trackKey, type Track } from "../../api/types";

// Only suggest review. A live version or remix might be intentional.
const variant = /\b(live|acoustic|karaoke|cover|instrumental|remix|sped[ -]?up|slowed|nightcore|radio edit|remaster(?:ed)?|demo)\b/i;
export interface Finding {
  track: Track;
  index: number;
  issue: "missing" | "duplicate" | "version";
  key: string;
  occurrence: string;
  shareable: boolean;
}

export function inspectPlaylist(tracks: Track[], unavailable: (tr: Track) => boolean) {
  const ids = new Map<string, Track>(), codes = new Map<string, Track>(), names = new Map<string, Track>();
  const original = new Map<string, Track>();
  const counts = new Map<string, number>();
  const base = (tr: Track) => {
    const title = tr.title.toLowerCase().split(variant)[0].replace(/[^\p{L}\p{N}]+$/gu, "");
    return primaryArtist(tr.artist).toLowerCase() + "|" + title;
  };
  for (const tr of tracks) if (!variant.test(tr.title)) original.set(base(tr), tr);
  const result: Finding[] = [];
  tracks.forEach((track, index) => {
    const key = trackKey(track);
    const id = track.source + ":" + track.id;
    const isrc = track.isrc?.trim().toUpperCase();
    const prev = names.get(key);
    const sameLength = prev?.duration_ms && track.duration_ms && Math.abs(prev.duration_ms - track.duration_ms) <= 2000;
    const duplicate = (track.id && ids.get(id)) || (isrc && codes.get(isrc)) || (sameLength && prev);
    const isVariant = variant.test(track.title);
    const alt = isVariant && original.get(base(track));
    const version = alt || prev || (isVariant && /karaoke|nightcore|slowed|sped[ -]?up/i.test(track.title));
    const issue = unavailable(track) ? "missing" : duplicate ? "duplicate" : version ? "version" : null;
    if (issue) {
      // The same song can be a good match against one recording and a false positive against another.
      const other = issue === "missing" ? undefined : duplicate || alt || prev;
      const pair = other ? [track, other] : [track];
      const recordings = pair.map(tr => JSON.stringify([tr.source, tr.id || trackKey(tr)]));
      const subject = recordings[0];
      const key = JSON.stringify([issue, ...recordings.sort()]);
      const row = JSON.stringify([key, subject]);
      const n = counts.get(row) ?? 0;
      counts.set(row, n + 1);
      const shareable = pair.every(tr => !!tr.id && !/^(local|import|file):/i.test(tr.id));
      result.push({ track, index, issue, key, occurrence: row + n, shareable });
    }
    ids.set(id, track);
    if (isrc) codes.set(isrc, track);
    names.set(key, track);
  });
  return result;
}

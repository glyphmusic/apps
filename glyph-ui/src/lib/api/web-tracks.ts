import type { Rating, Release, Track } from "./types";
import { isYoutubeCover, primaryArtist, rating as trackRating, trackKey } from "./types";
import type { PlaybackSource } from "./web-server";
import { serverAudio } from "./web-player";

export const norm = (s: string) => s.trim().toLowerCase();
export const normAmp = (s: string) => s.replace(/&/g, " and ").trim().toLowerCase().replace(/\s+/g, " ");

export function webTrackScore(t: Track, query: string): number {
  const q = normAmp(query);
  const title = normAmp(t.title);
  const artist = normAmp(t.artist);
  let s = 0;
  if (title === q) s += 3.0;
  else if (title.startsWith(q)) s += 2.0;
  else if (title.includes(q)) s += 1.2;
  if (artist === q) s += 2.5;
  else if (artist && (artist.includes(q) || q.includes(artist))) s += 1.0;
  const pop = t.popularity ?? 0;
  if (pop > 0) s += (Math.min(pop, 100) / 100) * (s > 0 ? 1.4 : 0.4);
  const srcs = [t.source, ...Object.keys(t.external_ids ?? {})];
  if (srcs.length >= 2) s += 0.25;
  if (t.source === "youtube" && !srcs.includes("deezer") && !srcs.includes("spotify")) {
    const extra = t.title.length - Math.max(query.length, 38);
    if (t.title.length > 52 && extra > 12) s -= Math.min((extra - 12) * 0.045, 2.0);
    const tl = t.title.toLowerCase(), ql = query.toLowerCase();
    if (/(reaction|reacts to|review|tutorial|how to|podcast|interview|full album|1 hour|10 hours|compilation|mashup|behind the scenes|vlog|explained|gameplay|amv|#shorts|type beat|karaoke)/.test(tl) && !ql.includes("mix") && !ql.includes("album")) {
      s -= 1.6;
    }
    if ((t.duration_ms ?? 0) > 600_000 && !/(mix|album|set|hour|live|concert|podcast)/.test(ql)) s -= 1.5;
  }
  return s;
}

function mergeRating(a: Rating, b: Rating): Rating {
  if (a === "explicit" || b === "explicit") return "explicit";
  if (a === "clean" || b === "clean") return "clean";
  return "unknown";
}

/** Same song from several providers: one row, all ids kept (dedupe::merge). */
export function mergeInto(list: Track[], add: Track[]): Track[] {
  const at = new Map(list.map((t, i) => [trackKey(t), i]));
  for (const t of add) {
    const k = trackKey(t);
    const i = at.get(k);
    if (i == null) { at.set(k, list.length); list.push(t); continue; }
    const cur = list[i];
    const mergedRating = mergeRating(trackRating(cur), trackRating(t));
    const ids = { ...(t.external_ids ?? {}), ...(cur.external_ids ?? {}) };
    if (t.source !== cur.source) ids[t.source] = t.id;
    const cover_url = (!cur.cover_url || (isYoutubeCover(cur.cover_url) && t.cover_url && !isYoutubeCover(t.cover_url)))
      ? (t.cover_url ?? cur.cover_url)
      : cur.cover_url;
    list[i] = {
      ...cur,
      artist: t.artist.toLowerCase().startsWith(cur.artist.toLowerCase() + ", ") ? t.artist : cur.artist,
      external_ids: ids,
      cover_url,
      album: cur.album ?? t.album,
      duration_ms: cur.duration_ms ?? t.duration_ms,
      isrc: cur.isrc ?? t.isrc,
      explicit: mergedRating === "explicit",
      explicit_rating: mergedRating,
    };
  }
  return list;
}

/** A server that does not know `direct=1` yet answers with its own audio path
 *  (`/v1/audio/<provider>/<id>`). Never play that: YouTube becomes its official
 *  embed, Audius its public stream URL; anything else counts as no source. */
export function direct(src: PlaybackSource | null): PlaybackSource | null {
  if (!src || src.kind === "embed" || !serverAudio(src.url)) return src;
  const m = /\/v1\/(?:audio|download)\/([a-z]+)\/([A-Za-z0-9_.-]+)$/.exec(new URL(src.url, location.href).pathname);
  if (m?.[1] === "youtube" && /^[A-Za-z0-9_-]{11}$/.test(m[2])) return { kind: "embed", provider: "youtube", embed_id: m[2] };
  if (m?.[1] === "audius") return { kind: "stream", provider: "audius", url: `https://api.audius.co/v1/tracks/${encodeURIComponent(m[2])}/stream?app_name=glyph` };
  return null;
}

const kindOf = (n: number): Release["kind"] => (n <= 3 ? "single" : n <= 6 ? "ep" : "album");

export function albumsOf(tracks: Track[], artist?: string): Release[] {
  const groups = new Map<string, Track[]>();
  for (const t of tracks) {
    if (!t.album || norm(t.album) === norm(t.title)) continue;
    const a = primaryArtist(t.artist);
    if (artist && norm(a) !== norm(artist)) continue;
    const k = `${norm(a)}|${norm(t.album)}`;
    const group = groups.get(k);
    if (group) group.push(t);
    else groups.set(k, [t]);
  }
  return [...groups.values()].map((g) => ({
    id: `${primaryArtist(g[0].artist)}|${g[0].album}`, title: g[0].album!, artist: primaryArtist(g[0].artist),
    kind: kindOf(g.length), year: null, cover_url: g.find((t) => t.cover_url)?.cover_url ?? null, tracks: null,
  }));
}

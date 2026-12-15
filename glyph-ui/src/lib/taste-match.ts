import { primaryArtist, trackKey, type TasteProfile, type TasteShares, type Track, type WeightedTag } from "./api/types";
import { GENRE_MOODS, lookupBuiltinGenres } from "./api/web-taste";
import { uniqBy } from "./fmt";

export function positiveShares(taste: TasteProfile) {
  const shares = (tags: WeightedTag[]): TasteShares => tags
    .filter((tag) => tag.feedback >= 0 && tag.share_pct > 0)
    .map((tag) => [tag.name, tag.share_pct]);
  return { genres: shares(taste.top_genres), moods: shares(taste.moods), eras: shares(taste.top_eras ?? []) };
}

const key = (name: string) => name.trim().toLowerCase();
const artist = (track: Track) => key(primaryArtist(track.artist));

function overlap(left: Map<string, number>, right: Map<string, number>) {
  const total = (values: Map<string, number>) => [...values.values()].reduce((a, b) => a + b, 0);
  const a = total(left), b = total(right);
  if (!a || !b) return null;
  let shared = 0;
  for (const [name, value] of left) shared += Math.min(value / a, (right.get(name) ?? 0) / b);
  return shared;
}

/** Keep the other listener's taste private. Infer their side of the mix from public songs. */
export function matchTracks(listening: Track[], artists: string[], theirs: Track[], taste: TasteProfile | null, known: Set<string>) {
  const songs = new Set(listening.map(trackKey));
  const a = new Set([...listening.map(artist), ...artists.map(key)].filter(Boolean));
  const b = new Set(theirs.map(artist).filter(Boolean));
  const common = new Set([...b].filter((name) => a.has(name)));
  const cached = new Map(taste?.liked_artists.map((entry) => [key(entry.name), entry.genres]));
  const labels = (name: string) => cached.get(name)?.length ? cached.get(name)! : lookupBuiltinGenres(name);
  const own = taste && positiveShares(taste);
  const genres = new Map(own?.genres.map(([name, pct]) => [key(name), pct]));
  const moods = new Map(own?.moods.map(([name, pct]) => [key(name), pct]));
  function infer(tracks: Track[]) {
    const genres = new Map<string, number>(), moods = new Map<string, number>();
    for (const track of tracks) {
      for (const genre of labels(artist(track))) {
        const k = key(genre);
        genres.set(k, (genres.get(k) ?? 0) + 100 / tracks.length);
        for (const mood of GENRE_MOODS[genre] ?? []) {
          const m = key(mood);
          moods.set(m, (moods.get(m) ?? 0) + 1);
        }
      }
    }
    return { genres, moods };
  }
  const { genres: publicGenres, moods: publicMoods } = infer(theirs);
  const local = genres.size && moods.size ? { genres, moods } : infer(listening);
  const genreMatch = overlap(genres.size ? genres : local.genres, publicGenres);
  const moodMatch = overlap(moods.size ? moods : local.moods, publicMoods);
  // Measure coverage of the public sample so a larger library doesn't dilute the score.
  const artistMatch = common.size / Math.max(1, b.size);
  const songMatch = theirs.filter((track) => songs.has(trackKey(track))).length / Math.max(1, theirs.length);
  const weight = 30 + (genreMatch == null ? 0 : 45) + (moodMatch == null ? 0 : 25);
  const percent = Math.round(100 * (15 * artistMatch + 15 * songMatch + 45 * (genreMatch ?? 0) + 25 * (moodMatch ?? 0)) / weight);

  function rank(tracks: Track[], incoming: boolean) {
    const target = incoming ? genres : publicGenres;
    return tracks.map((track) => {
      const name = artist(track);
      const tags = labels(name);
      const genre = Math.max(0, ...tags.map((g) => target.get(key(g)) ?? 0));
      const mood = incoming ? Math.max(0, ...tags.flatMap((g) => GENRE_MOODS[g] ?? []).map((m) => moods.get(key(m)) ?? 0)) : 0;
      return { track, fit: genre * 0.45 + mood * 0.25 + (common.has(name) ? 15 : 0) };
    }).sort((x, y) => y.fit - x.fit);
  }
  const left = rank(listening.slice(0, 10), false), right = rank(theirs, true);
  const discoveries = right.filter(({ fit, track }) => fit > 0 && !known.has(trackKey(track))).map(({ track }) => track);
  const mix: Track[] = [];
  for (let i = 0; i < Math.max(left.length, right.length); i++) {
    if (right[i]) mix.push(right[i].track);
    if (left[i]) mix.push(left[i].track);
  }
  return { percent, discoveries, tracks: uniqBy(mix, trackKey) };
}

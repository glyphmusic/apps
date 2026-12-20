import { splitArtists, type ArtistInfo, type ArtistPage, type QueueState, type RepeatMode, type Track } from "../api/types";

export interface TrackPerson {
  name: string;
  main: boolean;
}

/** Featured names written in a song title: "Song (feat. B & C)", "Song [with B]". */
export function titleFeatures(title: string): string[] {
  const matches = title.matchAll(/[([]\s*(?:feat\.?|ft\.?|featuring|with)\s+([^)\]]+)[)\]]/gi);
  return splitArtists(Array.from(matches, m => m[1]).join(", "));
}

/** Returns up to `limit` tracks coming up next in the queue (wrapping on `repeat === "all"`). */
export function upcomingQueueTracks(queue: Pick<QueueState, "items" | "index">, repeat: RepeatMode, limit = 3): Track[] {
  const items = queue.items;
  if (!items.length || limit <= 0) return [];
  const cur = queue.index ?? -1;
  const out: Track[] = [];
  for (let i = cur + 1; i < items.length && out.length < limit; i++) {
    out.push(items[i]);
  }
  if (repeat === "all" && cur >= 0) {
    for (let i = 0; i < cur && out.length < limit; i++) {
      out.push(items[i]);
    }
  }
  return out;
}

/** Main artist first, then co-artists and title features, deduplicated case-insensitively. */
export function trackPeople(track: Track): TrackPerson[] {
  const out: TrackPerson[] = [];
  const seen = new Set<string>();
  const add = (n: string, main: boolean) => {
    const trimmed = n.trim();
    const k = trimmed.toLowerCase();
    if (!k || seen.has(k)) return;
    seen.add(k);
    out.push({ name: trimmed, main });
  };
  splitArtists(track.artist).forEach((n, i) => add(n, i === 0));
  titleFeatures(track.title).forEach((n) => add(n, false));
  return out;
}

function nonEmptyUrl(u: string | null | undefined, failed?: ReadonlySet<string>): string | null {
  const s = typeof u === "string" ? u.trim() : "";
  if (!s) return null;
  if (failed?.has(s)) return null;
  return s;
}

/**
 * Merges an incoming `ArtistPage` event or response onto a cached copy without
 * clobbering already-known banner, portrait, fan count, bio, or tracks when an
 * intermediate (`info_loading: true`) or transiently degraded update arrives.
 */
export function mergeArtistPage(
  prev: ArtistPage | undefined,
  next: ArtistPage,
  failedUrls?: ReadonlySet<string>,
): ArtistPage {
  const prevInfo = prev?.info ?? null;
  const nextInfo = next.info ?? null;

  let mergedInfo: ArtistInfo | null;
  if (!prevInfo && !nextInfo) {
    mergedInfo = null;
  } else {
    const photo = nonEmptyUrl(nextInfo?.photo, failedUrls) ?? nonEmptyUrl(prevInfo?.photo, failedUrls);
    const photoLow = nonEmptyUrl(nextInfo?.photo_low, failedUrls) ?? nonEmptyUrl(prevInfo?.photo_low, failedUrls);
    const photoMedium = nonEmptyUrl(nextInfo?.photo_medium, failedUrls) ?? nonEmptyUrl(prevInfo?.photo_medium, failedUrls);
    const banner = nonEmptyUrl(nextInfo?.banner, failedUrls) ?? nonEmptyUrl(prevInfo?.banner, failedUrls);
    const bannerLow = nonEmptyUrl(nextInfo?.banner_low, failedUrls) ?? nonEmptyUrl(prevInfo?.banner_low, failedUrls);
    const bannerMedium = nonEmptyUrl(nextInfo?.banner_medium, failedUrls) ?? nonEmptyUrl(prevInfo?.banner_medium, failedUrls);
    const fans =
      nextInfo?.fans != null && nextInfo.fans > 0
        ? nextInfo.fans
        : prevInfo?.fans != null && prevInfo.fans > 0
          ? prevInfo.fans
          : (nextInfo?.fans ?? prevInfo?.fans ?? null);
    const glyphFans = nextInfo?.glyph_fans ?? prevInfo?.glyph_fans ?? null;
    const bio = nextInfo?.bio?.trim() ? nextInfo.bio : (prevInfo?.bio?.trim() ? prevInfo.bio : (nextInfo?.bio ?? prevInfo?.bio ?? null));
    const verified =
      typeof nextInfo?.verified === "boolean"
        ? nextInfo.verified
        : typeof prevInfo?.verified === "boolean"
          ? prevInfo.verified
          : undefined;
    const listeners =
      nextInfo?.listeners != null && nextInfo.listeners > 0
        ? nextInfo.listeners
        : (prevInfo?.listeners ?? nextInfo?.listeners ?? null);
    const tags = nextInfo?.tags?.length ? nextInfo.tags : (prevInfo?.tags ?? []);
    const links = nextInfo?.links?.length ? nextInfo.links : (prevInfo?.links ?? []);
    const totalSongs = nextInfo?.total_songs ?? prevInfo?.total_songs ?? null;
    const totalReleases = nextInfo?.total_releases ?? prevInfo?.total_releases ?? null;

    mergedInfo = {
      name: nextInfo?.name || prevInfo?.name || next.name || prev?.name || "",
      bio,
      photo,
      photo_low: photoLow,
      photo_medium: photoMedium,
      banner,
      banner_low: bannerLow,
      banner_medium: bannerMedium,
      fans,
      glyph_fans: glyphFans,
      ...(verified !== undefined ? { verified } : {}),
      total_songs: totalSongs,
      total_releases: totalReleases,
      listeners,
      tags,
      links,
    };
  }

  return {
    ...prev,
    ...next,
    tracks: next.tracks.length ? next.tracks : (prev?.tracks ?? []),
    similar: next.similar.length ? next.similar : (prev?.similar ?? []),
    similar_artists: next.similar_artists?.length ? next.similar_artists : prev?.similar_artists,
    releases: next.releases.length ? next.releases : (prev?.releases ?? []),
    info: mergedInfo,
    info_loading: typeof next.info_loading === "boolean" ? next.info_loading : Boolean(next.loading && !mergedInfo),
  };
}

/**
 * True while the artist's banner/photo/bio lookup is still in flight, even if
 * an intermediate event already populated partial stats like `fans`/`verified`.
 */
export function isArtistInfoLoading(
  page: ArtistPage | undefined,
  preloading: boolean,
  attempted: boolean,
): boolean {
  if (!page) return preloading || !attempted;
  if (typeof page.info_loading === "boolean") return page.info_loading;
  return Boolean(page.loading && !page.info);
}

/**
 * Picks the best available banner URL without flashing a song cover while the
 * real artist banner/photo is still loading, and falling back cleanly on error.
 */
export function pickArtistBanner(
  info: ArtistInfo | null,
  infoLoading: boolean,
  coverFallback: string | null,
  failedUrls: ReadonlySet<string>,
): string | null {
  for (const url of [info?.banner, info?.banner_medium, info?.banner_low, info?.photo, info?.photo_medium, info?.photo_low]) {
    const usable = nonEmptyUrl(url, failedUrls);
    if (usable) return usable;
  }
  if (!infoLoading) {
    const cover = nonEmptyUrl(coverFallback, failedUrls);
    if (cover) return cover;
  }
  return null;
}

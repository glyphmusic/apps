// Top artists and songs as pictures, for statistics, the recap and Your taste.
import { backend } from "../../api/backend";
import type { Track } from "../../api/types";
import { cachedCover } from "../../components/Cover.svelte";
import { tf } from "../../i18n.svelte";
import { app } from "../../state.svelte";
import { artistLine } from "../../state/track-artists.svelte";
import { artistTrack } from "../lists/actions";
import type { ChartCard, ListRow } from "../share/chart-card";
import { fmtListen, type StatsSummary } from "./types";

type Urls = (string | null | undefined)[];

async function coverUrls(track: Track, large: boolean): Promise<Urls> {
  const b = backend();
  const sharp = app.config?.storage?.data_saver ? b.coverLow : large ? b.coverHigh : b.coverMedium;
  const ask = (sharp ? sharp.call(b, track) : b.cover(track)).catch(() => null);
  // A cover search that hangs must not hold up the picture.
  const url = await Promise.race([ask, new Promise<null>((r) => setTimeout(() => r(null), 5000))]);
  return [url, cachedCover(track), track.cover_url];
}

async function photoUrls(name: string, large: boolean, track?: Track | null): Promise<Urls> {
  let pair = app.artistPhotoPair(name);
  for (let i = 0; i < 25 && !(pair.low || pair.medium || pair.high) && app.artistPhotoLoading(name); i++) {
    await new Promise((r) => setTimeout(r, 200));
    pair = app.artistPhotoPair(name);
  }
  const photos = large ? [pair.high, pair.medium, pair.low] : [pair.medium, pair.low, pair.high];
  if (photos.some(Boolean)) return photos;
  const song = track ?? artistTrack(name);
  return song ? coverUrls(song, large) : [];
}

export function artistRow(name: string, o: { sub?: string; note?: string; track?: Track | null } = {}): ListRow {
  return { name, sub: o.sub, note: o.note, image: (large) => photoUrls(name, large, o.track) };
}

export function artistsCard(artists: StatsSummary["top_artists"], title: string, sub: string): ChartCard {
  return { title, sub, chart: { kind: "list", round: true, rows: artists.slice(0, 10).map((a) => artistRow(a.name, { note: fmtListen(a.ms), track: a.track })) } };
}

export function songsCard(songs: StatsSummary["top_tracks"], title: string, sub: string): ChartCard {
  return { title, sub, chart: { kind: "list", rows: songs.slice(0, 10).map((x) => ({
    name: x.track.title, sub: artistLine(x.track), note: tf("stats.track_line", { n: x.plays, t: fmtListen(x.ms) }),
    image: (large) => coverUrls(x.track, large),
  })) } };
}

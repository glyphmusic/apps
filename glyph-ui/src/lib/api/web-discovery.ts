import type {
  ArtistInfo, ArtistMetaItem, ArtistPage, BackendEvents, Config, DailyMix, HomeFeeds, Library,
  Release, ReleaseKind, SearchResults, TasteThemeResponse, Track,
} from "./types";
import { primaryArtist, trackKey } from "./types";
import { mergeArtistPage } from "../state/artist-cache";
import { privateCountsLate } from "./private-listen";
import type { Handler } from "./web";
import { server, type SearchEvent } from "./web-server";
import { load, save, saveSoon } from "./web-store";
import { exportTaste, importTaste } from "./web-taste-sync";
import { Places, SearchRank } from "./search-rank";
import { albumsOf, mergeInto, norm, normAmp } from "./web-tracks";
import { highQualityUrl, lowBannerUrl, lowQualityUrl, mediumBannerUrl, mediumQualityUrl } from "../images";
import { filterTrackByEnabled } from "../settings/sources";
import { fuzzyMatchText, splitArtistQuery } from "../fuzzy";
import {
  activeBreaks,
  artistGenres,
  excludedKeys,
  snoozeTrack,
  buildLocalDailyMixes,
  buildLocalThemeMix,
  buildServerRecommendPayload,
  clearThemeMixCache,
  forgetSavedMixes,
  settleMixes,
  THEME_MIX_ENOUGH,
  computeTasteProfile,
  emptyTasteStore,
  extractWebTheme,
  fallbackOnboardingCatalog,
  filterMixTracks,
  mixesForQuery,
  storeThemeMix,
  themeEntryFresh,
  todayDateKey,
  type LocalTasteStore,
  type WebMixTheme,
} from "./web-taste";

interface DiscoveryHost {
  isDriftPick?(track: Track): boolean;
  config(): Config;
  library(): Library;
  editLibrary(edit: (library: Library) => boolean): Promise<void>;
  scheduleSync(delay: number): void;
  rememberSearch(tracks: Track[]): void;
  emit<K extends "home" | "search" | "artist" | "album">(event: K, value: BackendEvents[K]): void;
}

const HOME_TTL = 10 * 60_000;
const MAX_ARTIST_NAME = 40;
const ARTIST_META_TTL_MS = 14 * 24 * 3600_000;
function loadWebArtistMeta(): [string, ArtistMetaItem & { savedAt?: number }][] {
  const saved = load<[string, ArtistMetaItem & { savedAt?: number }][]>("artist_meta_v2") ?? [];
  const now = Date.now();
  return Array.isArray(saved)
    ? saved.filter((e) => Array.isArray(e) && typeof e[0] === "string" && e[1] && (!e[1].savedAt || now - e[1].savedAt < ARTIST_META_TTL_MS))
    : [];
}
let artistMetaSaveTimer = 0;
function saveWebArtistMetaSoon(m: Map<string, ArtistMetaItem & { savedAt?: number }>) {
  clearTimeout(artistMetaSaveTimer);
  artistMetaSaveTimer = window.setTimeout(() => {
    const now = Date.now();
    const out: [string, ArtistMetaItem & { savedAt?: number }][] = [];
    for (const [k, v] of m) {
      if (typeof v.verified === "boolean" && (!v.savedAt || now - v.savedAt < ARTIST_META_TTL_MS)) {
        out.push([k, v]);
      }
    }
    save("artist_meta_v2", out.slice(-1500));
  }, 1000);
}

/** Everything one search found, before copies are left out. */
interface SearchFound {
  ranking: SearchRank;
  tracks: Track[];
  places: Places;
  /** `source:id` -> score. Later pages change none: their songs go below. */
  scores: Map<string, number>;
}

/** Search and recommendations always read the current library, including after an account switch. */
export class WebDiscovery {
  constructor(private host: DiscoveryHost) {}

  private get library() { return this.host.library(); }
  private get config() { return this.host.config(); }
  tasteStore = { ...emptyTasteStore(), ...(load<Partial<LocalTasteStore>>("taste") ?? {}) };
  private search: { query: string; page: number; results: SearchResults; abort: AbortController; found: SearchFound } | null = null;
  private home: { at: number; feeds: HomeFeeds } | null = null;
  /** The Home request on its way, shared by everyone who asks meanwhile. */
  private homeRequest: Promise<HomeFeeds> | null = null;
  /** Bumped by `invalidateHome`; what an older request brings is not kept. */
  private homeGen = 0;
  private artists = new Map<string, ArtistPage>();
  private artistRetryAt = new Map<string, number>();
  private artistRequests = new Map<string, Promise<ArtistPage>>();
  private artistMetaCache = new Map<string, ArtistMetaItem & { savedAt?: number }>(loadWebArtistMeta());

  clearArtistPages() {
    this.artists.clear();
    this.artistRetryAt.clear();
    this.artistRequests = new Map();
  }
  cachedArtist(key: string) { return this.artists.get(key); }
  invalidateHome() { this.home = null; this.homeRequest = null; this.homeGen++; }
  /** Back online: a request begun on the dead connection must not hold up the next one. */
  dropHomeRequest() { this.homeRequest = null; }
  resetLikesSync() { this.syncedLikesKey = ""; }

  private currentDailyMixes(): DailyMix[] {
    const cfg = this.tasteCfg();
    if (!cfg.enabled) return [];
    const cand = [...(this.home?.feeds.recs ?? []), ...(this.home?.feeds.trending ?? [])];
    const fresh = cfg.server_collab && this.tasteStore.server_mixes?.length
      ? this.tasteStore.server_mixes
      : buildLocalDailyMixes(this.library, this.tasteStore, cand, cfg);
    return this.keptMixes(fresh, cand);
  }

  /** Today's saved Daily Mixes (else `fresh`, then saved) and this week's Weekly Mix. */
  private keptMixes(fresh: DailyMix[], candidates: Track[]): DailyMix[] {
    const { mixes, changed } = settleMixes(this.tasteStore, this.library, fresh, candidates, this.tasteCfg(), Boolean(this.config.audio.hide_explicit));
    if (changed) this.saveTaste();
    return mixes;
  }

  private computeSearchMixes(
    query: string,
    hits: Track[],
    theme: WebMixTheme | null,
    serverResp: TasteThemeResponse | null,
    final: boolean,
  ): DailyMix[] {
    const cfg = this.tasteCfg();
    if (!cfg.enabled) return [];
    const hide = Boolean(this.config.audio.hide_explicit);
    const out = mixesForQuery(this.currentDailyMixes(), query, theme);
    if (theme) {
      const today = todayDateKey();
      const nowS = Math.floor(Date.now() / 1000);
      const entry = this.tasteStore.theme_mixes?.[theme.key];
      let mix: DailyMix | null = null;
      let keep = final;
      if (themeEntryFresh(entry, today, nowS)) {
        mix = entry?.mix ? filterMixTracks(entry.mix, this.library, this.tasteStore, hide) : null;
        if (mix && mix.tracks.length < 3) mix = null;
      } else {
        const srvMix = serverResp?.mix ? filterMixTracks(serverResp.mix, this.library, this.tasteStore, hide) : null;
        if (srvMix && srvMix.tracks.length >= 5) {
          mix = srvMix;
          keep = true;
        } else {
          const pool = [
            ...(this.home?.feeds.recs ?? []),
            ...(this.home?.feeds.trending ?? []),
            ...this.currentDailyMixes().flatMap((m) => m.tracks),
          ];
          mix = buildLocalThemeMix(
            this.library,
            this.tasteStore,
            pool,
            serverResp?.tracks ?? [],
            hits,
            theme,
            cfg,
            hide,
          );
          // Only finalize locally without waiting when Server Taste is off.
          if (!cfg.server_collab && mix && mix.tracks.length >= THEME_MIX_ENOUGH) keep = true;
        }
        if (keep) {
          storeThemeMix(this.tasteStore, theme.key, mix, today, nowS);
          this.saveTaste();
        }
      }
      if (mix) {
        const filtered = out.filter((m) => m.id !== mix!.id);
        out.length = 0;
        out.push(mix, ...filtered);
      }
    }
    return out.slice(0, 4);
  }

  private async runSearch(query: string, page: number, progress: boolean): Promise<SearchResults> {
    if (!norm(query)) {
      const empty: SearchResults = { query, tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: false, more: false, errors: [] };
      if (progress) this.host.emit("search", empty);
      return empty;
    }
    const prev = this.search?.query === query ? this.search : null;
    if (!prev || page === 0) this.search?.abort.abort();
    const abort = prev && page > 0 ? prev.abort : new AbortController();
    const base: SearchResults = prev && page > 0 ? prev.results : { query, tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: true, more: false, errors: [] };
    const theme = page === 0 ? extractWebTheme(query) : null;
    const found: SearchFound = prev && page > 0
      ? prev.found
      : { ranking: new SearchRank(query, Boolean(theme)), tracks: [], places: new Places(), scores: new Map() };
    const s = { query, page, results: { ...base, loading: true }, abort, found };
    this.search = s;
    let got = 0;
    let themeServer: TasteThemeResponse | null = null;
    const today = todayDateKey();
    const nowS = Math.floor(Date.now() / 1000);
    const cfg = this.tasteCfg();
    // Mixes for the query at once: a theme mix made here with enough songs is kept, and then the server is not asked.
    const initialMixes = page === 0 ? this.computeSearchMixes(query, [], theme, null, false) : [];
    const needServerTheme = Boolean(
      page === 0
      && theme
      && cfg.enabled
      && cfg.server_collab
      && !themeEntryFresh(this.tasteStore.theme_mixes?.[theme.key], today, nowS),
    );
    // Merging a provider upgrade replaces the track object. Only new or
    // replaced entries need a fresh score as the search stream fills up.
    const scores = new WeakMap<Track, number>();
    // What the listener likes breaks ties between equally good matches.
    const liked = new Set(cfg.enabled ? this.library.liked.map(trackKey) : []);
    const followed = new Set(cfg.enabled ? this.library.followed.map(norm) : []);
    const picked = new Set(cfg.enabled ? this.library.search_history.flatMap((h) => (h.kind === "song" ? [trackKey(h.track)] : [])) : []);
    const personal = (track: Track) => {
      const key = trackKey(track);
      return (liked.has(key) ? 1 : 0) + (picked.has(key) ? 0.8 : 0) + (followed.has(norm(primaryArtist(track.artist))) ? 1.2 : 0);
    };
    const score = (track: Track) => {
      const id = `${track.source}:${track.id}`;
      if (page > 0) return found.scores.get(id) ?? -Infinity;
      let value = scores.get(track);
      if (value === undefined) {
        value = found.ranking.score(track, found.places.of(track), personal(track));
        scores.set(track, value);
        found.scores.set(id, value);
      }
      return value;
    };
    const rank = (r: SearchResults) => {
      found.tracks.sort((a, b) => { const x = score(a), y = score(b); return x === y ? 0 : y > x ? 1 : -1; });
      const shown = found.ranking.arrange(found.tracks, score);
      r.tracks = shown.tracks;
      r.top = shown.top;
      r.artists = this.artistsOf(r.tracks, query);
      // Allow strong / popular songs to lead above artist rows.
      const qn = normAmp(query);
      const topA = r.artists[0] ? normAmp(r.artists[0].name) : "";
      const artistExact = Boolean(topA && (found.ranking.namesArtist(topA) || (topA.startsWith(qn) && qn.length >= 4 && !qn.includes(" "))));
      const topT = r.tracks[0];
      if (topT && r.artists.length) {
        const topSc = score(topT);
        const titleExact = found.ranking.namesTitle(topT);
        const pop = topT.popularity ?? 0;
        const wins = (titleExact && (!artistExact || pop >= 65)) || (!artistExact && (topSc >= 4.2 || (pop >= 72 && topSc >= 2.8)));
        r.lead_tracks = wins ? 1 : 0;
      } else {
        r.lead_tracks = 0;
      }
      r.albums = albumsOf(found.tracks).slice(0, 10);
    };
    const update = (final = false) => {
      const r = s.results;
      if (page === 0) r.mixes = this.computeSearchMixes(query, r.tracks, theme, themeServer, final);
      if (progress && this.search === s) this.host.emit("search", { ...r });
    };
    if (page === 0) {
      if (initialMixes.length) {
        s.results.mixes = initialMixes;
        if (progress && this.search === s) this.host.emit("search", { ...s.results });
      }
    }
    const themePromise: Promise<void> = needServerTheme && theme
      ? (() => {
          const seeds: Track[] = [];
          for (const r of this.library.recent) if (r.kind === "song" && seeds.length < 2 && !seeds.some((x) => x.artist === r.track.artist)) seeds.push(r.track);
          for (const t of [...this.tasteStore.onboarding_tracks, ...this.library.liked]) if (seeds.length < 4 && !seeds.some((x) => x.artist === t.artist)) seeds.push(t);
          const taste = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "home", seeds, [], 20, this.config.audio.hide_explicit);
          return server.tasteTheme({
            theme: { genres: theme.genres, moods: theme.moods, eras: theme.eras },
            query,
            hide_explicit: Boolean(this.config.audio.hide_explicit),
            taste,
          }, abort.signal).then((resp) => {
            if (!resp || abort.signal.aborted) return;
            themeServer = resp;
            if (resp.artist_tags?.length) {
              this.mergeArtistTags(resp.artist_tags);
              this.saveTaste();
            }
            if (this.search === s) update(false);
          }).catch(() => { /* fallback builds locally */ });
        })()
      : Promise.resolve();
    try {
      const enabled = this.config.providers.enabled;
      const onEv = (e: SearchEvent) => {
        if (e.event === "results") {
          const tracks = e.tracks.map((t) => filterTrackByEnabled(t, enabled))
            .filter((t): t is Track => t !== null && found.ranking.relevant(t));
          if (!tracks.length) return;
          got += tracks.length;
          if (page === 0) found.places.note(e.provider, tracks);
          mergeInto(found.tracks, tracks);
          rank(s.results);
          update(false);
        } else if (e.event === "provider_error" && enabled.includes(e.provider)) {
          s.results.errors.push({ source: e.provider, message: e.message });
        }
      };
      // Server already expands split_artist_query internally; send a single request.
      await server.search(query, page, onEv, abort.signal);
      s.results.error = null;
    } catch (e) {
      if ((e as Error)?.name === "AbortError") return s.results;
      s.results.error = String((e as Error)?.message ?? e);
    }
    if (abort.signal.aborted) return s.results;
    if (!got) rank(s.results);
    s.results.loading = false;
    s.results.more = got > 0 && page < 5;
    this.host.rememberSearch(s.results.tracks);
    update(true);
    // Let theme mixes finish in the background without stalling search completion.
    if (needServerTheme) void themePromise.then(() => { if (!abort.signal.aborted && this.search === s) update(true); });
    return s.results;
  }

  /** Artists of the results: the ones named like the query first, then by how often they show up. */
  private artistsOf(tracks: Track[], query: string): SearchResults["artists"] {
    const q = norm(query);
    const splitA = splitArtistQuery(query);
    const sa = splitA ? norm(splitA.artist) : "";
    const lead = tracks[0] ? norm(primaryArtist(tracks[0].artist)) : "";
    const count = new Map<string, { name: string; n: number; first: number; track: Track }>();
    tracks.forEach((t, i) => {
      const name = primaryArtist(t.artist);
      const k = norm(name);
      // Longer ones are video titles in the wrong field.
      if (!k || k.length > MAX_ARTIST_NAME) return;
      const c = count.get(k);
      if (c) c.n++; else count.set(k, { name, n: 1, first: i, track: t });
    });
    const hits = (name: string) => {
      const n = norm(name);
      if (n === q || n === sa) return 4;
      // The artist of the best song, then artists that share a word with the search.
      if (n === lead) return 3;
      if ((q && (n.includes(q) || q.includes(n))) || (sa && (n.includes(sa) || sa.includes(n)))) return 2;
      return Number(Boolean(q && fuzzyMatchText(n, sa || q)));
    };
    return [...count.values()]
      .map(artist => ({ ...artist, match: hits(artist.name) }))
      .sort((a, b) => b.match - a.match || b.n - a.n || a.first - b.first)
      .slice(0, 8)
      .map((c) => ({ name: c.name, track: c.track, fans: null }));
  }

  /** Every result of one search (pages 0 and 1), without updating the search view.
   *  `both`: page 1 is always asked, as soon as page 0 has its first results. */
  async searchAll(query: string, onResults?: (tracks: Track[]) => void, both = false): Promise<Track[]> {
    if (!norm(query)) return [];
    const out: Track[] = [];
    const ctl = new AbortController();
    const enabled = this.config.providers.enabled;
    let next: Promise<void> | undefined;
    const once = (page: number): Promise<void> => server.search(query, page, (e) => {
      if (e.event !== "results") return;
      if (both && page === 0) next ??= once(1);
      const tracks = e.tracks.map((t) => filterTrackByEnabled(t, enabled)).filter((t): t is Track => t !== null);
      if (tracks.length) {
        mergeInto(out, tracks);
        onResults?.(out);
      }
    }, ctl.signal).catch(() => {});
    await once(0);
    if (both || out.length < 25) await (next ?? once(1));
    return out;
  }

  private syncedFollowsKey = "";
  private syncFollowedToServer() {
    const names = [...new Set(this.library.followed.map((a) => a.trim()).filter(Boolean))].sort((a, b) =>
      a.toLowerCase().localeCompare(b.toLowerCase()),
    );
    if (!names.length) return;
    const key = names.map((n) => n.toLowerCase()).join("\0");
    if (key === this.syncedFollowsKey) return;
    this.syncedFollowsKey = key;
    server.syncArtistFollows(names).catch(() => {
      if (this.syncedFollowsKey === key) this.syncedFollowsKey = "";
    });
  }

  private syncedLikesKey = "";
  syncLikesToServer() {
    if (this.config.sharing?.community_charts === false) return;
    const tracks = this.library.liked.filter((t) => !t.id.startsWith("local:")).slice(0, 300);
    const key = [...new Set(tracks.map(trackKey))].sort().join("\0");
    if (key === this.syncedLikesKey) return;
    this.syncedLikesKey = key;
    server.syncCommunityLikes(tracks).catch(() => {
      if (this.syncedLikesKey === key) this.syncedLikesKey = "";
    });
  }

  async artistPage(name: string): Promise<ArtistPage> {
    const k = norm(name);
    if (!k) return { name, tracks: [], loading: false, similar: [], releases: [], info: null };
    const hit = this.artists.get(k);
    if (hit && Date.now() < (this.artistRetryAt.get(k) ?? Infinity)) return hit;
    // Hover, playback and navigation can all request the same page at once.
    const pending = this.artistRequests.get(k);
    if (pending) return pending;
    const requests = this.artistRequests;
    const request = this.loadArtistPage(name, k, () => requests === this.artistRequests);
    requests.set(k, request);
    try {
      return await request;
    } finally {
      requests.delete(k);
    }
  }

  private async loadArtistPage(name: string, k: string, current: () => boolean): Promise<ArtistPage> {
    const infoRes = await server.artist(name, this.config.language || "en").catch(() => null);
    if (!current()) return this.artistPage(name);
    const previous = this.artists.get(k);
    if (previous && !infoRes) {
      this.artistRetryAt.set(k, Date.now() + 60_000);
      return previous;
    }
    const tracks = infoRes?.top ?? [];
    const similarArtists: ArtistMetaItem[] = (infoRes?.similar_artists ?? []).filter((a) => norm(a.name) !== k);
    for (const sim of similarArtists) {
      const sk = norm(sim.name);
      if (sk && (sim.verified != null || sim.photo)) {
        const prev = this.artistMetaCache.get(sk);
        const nextVerified = sim.verified ?? prev?.verified ?? null;
        this.artistMetaCache.set(sk, {
          name: sim.name,
          photo: sim.photo ?? prev?.photo ?? null,
          verified: nextVerified,
          savedAt: typeof nextVerified === "boolean" ? Date.now() : prev?.savedAt,
        });
      }
    }
    const similar = (infoRes?.similar ?? []).filter((a) => norm(a) !== k);
    const parseKind = (raw?: string | null): ReleaseKind => {
      const s = (raw ?? "").toLowerCase();
      if (s === "ep") return "ep";
      if (s === "single") return "single";
      if (s === "compile" || s === "compilation") return "compilation";
      return "album";
    };
    const releases: Release[] = infoRes?.releases?.length
      ? infoRes.releases.map((r) => ({
          id: r.id,
          title: r.title,
          artist: infoRes.name || name,
          kind: parseKind(r.record_type),
          year: r.released ? Number(r.released.slice(0, 4)) || null : null,
          date: r.released ?? null,
          cover_url: r.cover_url ?? null,
          cover_low_url: r.cover_low_url ?? null,
          cover_medium_url: r.cover_medium_url ?? null,
          tracks: r.tracks ?? null,
        }))
      : albumsOf(tracks, name);
    const ds = Boolean(this.config.storage.data_saver);
    const rawPhoto = infoRes?.photo ?? infoRes?.banner ?? null;
    const rawBanner = infoRes?.banner ?? infoRes?.photo ?? null;
    const photoLow = infoRes?.photo_low ?? (rawPhoto ? lowQualityUrl(rawPhoto) : null);
    const bannerLow = infoRes?.banner_low ?? (rawBanner ? lowBannerUrl(rawBanner) : photoLow);
    const photoMedium = ds ? photoLow : (infoRes?.photo_medium ?? (rawPhoto ? mediumQualityUrl(rawPhoto) : null));
    const bannerMedium = ds ? bannerLow : (infoRes?.banner_medium ?? (rawBanner ? mediumBannerUrl(rawBanner) : photoMedium));
    const photo = ds ? photoLow : (rawPhoto ? highQualityUrl(rawPhoto) : null);
    const banner = ds ? bannerLow : (rawBanner ? highQualityUrl(rawBanner) : photo);
    const info: ArtistInfo = {
      name: infoRes?.name ?? name,
      bio: infoRes?.bio ?? null,
      photo,
      photo_low: photoLow,
      photo_medium: photoMedium,
      banner,
      banner_low: bannerLow,
      banner_medium: bannerMedium,
      fans: infoRes?.fans ?? null,
      glyph_fans: infoRes?.glyph_fans ?? null,
      verified: Boolean(infoRes?.verified),
      total_songs: infoRes?.total_songs ?? (tracks.length || null),
      total_releases: infoRes?.total_releases ?? (releases.length || null),
      listeners: null,
      tags: infoRes?.tags ?? [],
      links: infoRes?.links ?? (infoRes?.url ? [{ label: "Wikipedia", url: infoRes.url }] : []),
    };
    if (infoRes) {
      this.artistMetaCache.set(k, {
        name: info.name,
        photo: rawPhoto ? highQualityUrl(rawPhoto) : null,
        photo_low: photoLow,
        photo_medium: rawPhoto ? mediumQualityUrl(rawPhoto) : null,
        verified: Boolean(info.verified),
        savedAt: Date.now(),
      });
      saveWebArtistMetaSoon(this.artistMetaCache);
    }
    let page: ArtistPage = {
      name: info.name || name,
      tracks,
      loading: false,
      similar,
      similar_artists: similarArtists,
      releases,
      info,
    };
    if (!tracks.length) {
      // Show the profile before fallback search finishes. Use the requested
      // name for events, since the server can return a different spelling.
      if (infoRes) this.host.emit("artist", { ...page, name, loading: true, info_loading: false });
      const byArtist = (t: Track) => norm(primaryArtist(t.artist)) === k || norm(t.artist).includes(k);
      let shown = false;
      const all = await this.searchAll(name, results => {
        if (shown || !current()) return;
        const first = results.filter(byArtist);
        if (!first.length) return;
        shown = true;
        this.host.emit("artist", { ...page, name, tracks: first, loading: true, info_loading: false });
      });
      if (!current()) return this.artistPage(name);
      page.tracks = all.filter(byArtist);
      if (!releases.length) page.releases = albumsOf(page.tracks, name);
      info.total_songs ??= page.tracks.length || null;
      info.total_releases ??= page.releases.length || null;
    }
    if (previous) page = mergeArtistPage(previous, page);
    if (info.bio?.trim() && infoRes?.catalog_complete !== false) this.artistRetryAt.delete(k);
    else this.artistRetryAt.set(k, Date.now() + (infoRes ? 5 * 60_000 : 60_000));
    this.artists.set(k, page);
    // Recommendations are optional. A slow provider must not hold up playback
    // or the rest of the profile, or repopulate a cleared cache.
    if (!similar.length && page.tracks.length) {
      void server.similar(name, page.tracks[0].title).then(results => {
        if (this.artists.get(k) !== page) return;
        const names = [...new Set(results.map(t => primaryArtist(t.artist)).filter(a => norm(a) !== k))].slice(0, 12);
        if (!names.length) return;
        page.similar = names;
        this.host.emit("artist", { ...page, name });
      }).catch(() => {});
    }
    return page;
  }

  private async fetchArtistsMeta(names: string[]): Promise<ArtistMetaItem[]> {
    const out: ArtistMetaItem[] = [];
    const missing: string[] = [];
    const seen = new Set<string>();
    const ds = Boolean(this.config.storage.data_saver);
    for (const raw of names) {
      const n = String(raw).trim();
      const k = norm(n);
      if (!k || seen.has(k)) continue;
      seen.add(k);
      const pg = this.artists.get(k);
      if (pg?.info) {
        const low = pg.info.photo_low ?? (pg.info.photo ? lowQualityUrl(pg.info.photo) : null);
        const medium = ds ? low : (pg.info.photo_medium ?? (pg.info.photo ? mediumQualityUrl(pg.info.photo) : null));
        const high = ds ? low : (pg.info.photo ? highQualityUrl(pg.info.photo) : null);
        out.push({ name: n, photo: high, photo_low: low, photo_medium: medium, verified: Boolean(pg.info.verified) });
        continue;
      }
      const hit = this.artistMetaCache.get(k);
      if (hit && hit.verified != null) {
        const low = hit.photo_low ?? (hit.photo ? lowQualityUrl(hit.photo) : null);
        const medium = ds ? low : (hit.photo_medium ?? (hit.photo ? mediumQualityUrl(hit.photo) : null));
        const high = ds ? low : (hit.photo ? highQualityUrl(hit.photo) : null);
        out.push({ name: n, photo: high, photo_low: low, photo_medium: medium, verified: hit.verified });
      } else {
        missing.push(n);
      }
    }
    if (!missing.length) return out;
    const resp = await server.artistsMeta(missing).catch(() => null);
    let metaDirty = false;
    for (const item of resp?.items ?? []) {
      const k = norm(item.name);
      const low = item.photo_low ?? (item.photo ? lowQualityUrl(item.photo) : null);
      const medium = item.photo_medium ?? (item.photo ? mediumQualityUrl(item.photo) : null);
      const high = item.photo ? highQualityUrl(item.photo) : null;
      if (k && item.verified != null) {
        this.artistMetaCache.set(k, {
          ...item,
          photo: ds ? (this.artistMetaCache.get(k)?.photo ?? high) : high,
          photo_low: low,
          photo_medium: ds ? (this.artistMetaCache.get(k)?.photo_medium ?? medium) : medium,
          savedAt: Date.now(),
        });
        metaDirty = true;
      }
      out.push({ ...item, photo: ds ? low : high, photo_low: low, photo_medium: ds ? low : medium });
    }
    if (metaDirty) saveWebArtistMetaSoon(this.artistMetaCache);
    return out;
  }

  /** The songs of an album. Found songs show at once, a slow source only adds its own later. */
  private async albumTracks(title: string, artist: string): Promise<Track[]> {
    const a = norm(primaryArtist(artist)), al = norm(title);
    const ofAlbum = (t: Track) => norm(t.album ?? "") === al && (norm(primaryArtist(t.artist)) === a || norm(t.artist).includes(a));
    // An artist page opened before already has some of them.
    const known = (this.artists.get(a)?.tracks ?? []).filter(ofAlbum);
    let shown = 0;
    const songs = (results: Track[]) => {
      const list = mergeInto([...known], results.filter(ofAlbum));
      if (list.length > shown) {
        shown = list.length;
        this.host.emit("album", { title, artist, tracks: list });
      }
      return list;
    };
    songs([]);
    return songs(await this.searchAll(`${artist} ${title}`, songs, true));
  }

  private reasons = new Map<string, { reason: string; because_of: string[] }>();

  clearReasons() { this.reasons.clear(); }

  private rememberReason(track: Track, reason: string, artists: string[]) {
    const key = trackKey(track);
    this.reasons.delete(key);
    this.reasons.set(key, { reason, because_of: artists.slice(0, 2) });
    if (this.reasons.size > 240) this.reasons.delete(this.reasons.keys().next().value!);
  }

  rememberSimilar(tracks: Track[], seed: Track) {
    for (const tr of tracks.slice(0, 60)) this.rememberReason(tr, "similar", [seed.artist]);
  }

  isSnoozed(track: Track) {
    return !!activeBreaks(this.tasteStore)[trackKey(track)];
  }

  private saveTasteLibrary() {
    return this.host.editLibrary((lib) => {
      lib.disliked_tracks = Object.keys(this.tasteStore.disliked_tracks);
      lib.snoozed_tracks = activeBreaks(this.tasteStore);
      return true;
    });
  }

  refreshSnoozes() {
    this.invalidateHome();
    clearThemeMixCache(this.tasteStore);
    this.saveTaste();
    return this.saveTasteLibrary();
  }

  saveTaste() {
    saveSoon("taste", () => this.tasteStore);
    this.library.disliked_tracks = Object.keys(this.tasteStore.disliked_tracks);
    this.library.snoozed_tracks = activeBreaks(this.tasteStore);
    this.host.scheduleSync(4000);
  }

  tasteCfg() {
    return this.config.taste ?? { enabled: true, server_collab: true, metadata_enrichment: true };
  }

  private mergeArtistTags(items: NonNullable<TasteThemeResponse["artist_tags"]>) {
    for (const it of items) {
      const key = norm(it.artist);
      this.tasteStore.artist_tags[key] = {
        genres: artistGenres(key, it.genres, it.tags),
        moods: it.moods ?? [],
        eras: it.eras ?? [],
        similar: it.similar ?? [],
      };
    }
  }

  applyServerTasteResponse(resp: import("./types").TasteRecommendResponse) {
    if (!this.tasteCfg().server_collab) return;
    for (const rec of resp.recommendations ?? []) this.rememberReason(rec.track, rec.reason, rec.because_of ?? []);
    if (resp.artist_tags?.length) {
      this.mergeArtistTags(resp.artist_tags);
    }
    if (resp.collab) {
      this.tasteStore.collab_recs = resp.collab.recommendations ?? [];
      this.tasteStore.collab_contributors = resp.collab.contributors ?? 0;
      this.tasteStore.collab_model_ready = Boolean(resp.collab.model_ready);
    }
    if (resp.intent) {
      this.tasteStore.last_server_intent = resp.intent;
    }
    if (resp.mixes?.length) {
      this.tasteStore.server_mixes = resp.mixes;
    }
    this.saveTaste();
  }

  private async refreshTasteOnline() {
    const cfg = this.tasteCfg();
    if (!cfg.enabled) return;
    if (!cfg.server_collab) {
      this.tasteStore.collab_recs = [];
      this.tasteStore.collab_contributors = 0;
      this.tasteStore.collab_model_ready = false;
      this.tasteStore.last_server_intent = null;
      this.tasteStore.server_mixes = [];
      this.saveTaste();
      return;
    }
    const seeds: Track[] = [];
    for (const r of this.library.recent) if (r.kind === "song" && seeds.length < 2 && !seeds.some((s) => s.artist === r.track.artist)) seeds.push(r.track);
    for (const t of [...this.tasteStore.onboarding_tracks, ...this.library.liked]) if (seeds.length < 4 && !seeds.some((s) => s.artist === t.artist)) seeds.push(t);
    const payload = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "home", seeds, [], 20, this.config.audio.hide_explicit);
    const recResp = await server.tasteRecommend(payload).catch(() => null);
    if (recResp && this.tasteCfg().server_collab) {
      this.applyServerTasteResponse(recResp);
      return;
    }
    // Fallback for older servers without `/v1/taste/recommend`.
    const prof = computeTasteProfile(this.library, this.tasteStore, cfg, true);
    if (cfg.metadata_enrichment) {
      const missing = prof.liked_artists
        .map((a) => a.name)
        .filter((name) => !this.tasteStore.artist_tags[norm(name)])
        .slice(0, 15);
      if (missing.length) {
        const res = await server.tasteTags(missing).catch(() => null);
        if (res?.items) {
          this.mergeArtistTags(res.items);
        }
      }
    }
    if (prof.liked_artists.length) {
      const collab = await server
        .tasteCollab({
          positive: prof.liked_artists.map((a) => ({ artist: a.name, weight: a.score })),
          negative: prof.disliked_artists.map((d) => d.name),
          avoided_tags: prof.avoided_genres.map((g) => g.name),
          limit: 15,
          contribute: true,
        })
        .catch(() => null);
      if (collab && this.tasteCfg().server_collab) {
        this.tasteStore.collab_recs = collab.recommendations ?? [];
        this.tasteStore.collab_contributors = collab.contributors ?? 0;
        this.tasteStore.collab_model_ready = Boolean(collab.model_ready);
      }
    }
    this.saveTaste();
  }

  async homeFeeds(): Promise<HomeFeeds> {
    const ttl = this.config.storage.data_saver ? 12 * 3600_000 : HOME_TTL;
    if (this.home && Date.now() - this.home.at < ttl) return this.home.feeds;
    if (this.homeRequest) return this.homeRequest;
    const request: Promise<HomeFeeds> = this.requestHomeFeeds(this.homeGen).finally(() => {
      if (this.homeRequest === request) this.homeRequest = null;
    });
    this.homeRequest = request;
    return request;
  }

  private async requestHomeFeeds(gen: number): Promise<HomeFeeds> {
    const cfg = this.tasteCfg();
    const seeds: Track[] = [];
    for (const r of this.library.recent) if (r.kind === "song" && seeds.length < 2 && !seeds.some((s) => s.artist === r.track.artist)) seeds.push(r.track);
    for (const t of [...this.tasteStore.onboarding_tracks, ...this.library.liked]) if (seeds.length < 4 && !seeds.some((s) => s.artist === t.artist)) seeds.push(t);

    // Server-first Home Taste Engine (default ON): single request returns ranked recs, mixes, collab & tags.
    if (cfg.enabled && cfg.server_collab) {
      const payload = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "home", seeds, [], 20, this.config.audio.hide_explicit);
      const [trending, community, recResp] = await Promise.all([
        server.chart(),
        server.communityCharts(20),
        server.tasteRecommend(payload).catch(() => null),
      ]);
      if (recResp && this.tasteCfg().server_collab && (recResp.recommendations?.length || recResp.mixes?.length)) {
        this.applyServerTasteResponse(recResp);
        const hidden = new Set((this.library.hidden_artists ?? []).map(norm));
        const disliked = excludedKeys(this.tasteStore);
        const recs = (recResp.recommendations ?? [])
          .map((r) => r.track)
          .filter((t) => !hidden.has(norm(primaryArtist(t.artist))) && !disliked.has(trackKey(t)))
          .slice(0, 16);
        const mixes = this.keptMixes(
          recResp.mixes?.length ? recResp.mixes : buildLocalDailyMixes(this.library, this.tasteStore, [...recs, ...trending], cfg),
          [...recs, ...trending],
        );
        const community_liked = community.most_liked.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
        const community_hot = community.hot.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
        const community_played = community.most_played.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
        const feeds: HomeFeeds = { recs, trending, community_liked, community_played, community_hot, chart_stats: community.stats, new_releases: [], mixes, loading: false };
        if (gen === this.homeGen && (trending.length || recs.length || mixes.length || community_liked.length || community_played.length || community_hot.length)) this.home = { at: Date.now(), feeds };
        this.syncFollowedToServer();
        this.syncLikesToServer();
        return feeds;
      }
    }

    // Local-only opt-out or server fallback.
    void this.refreshTasteOnline();
    const [trending, community, ...similar] = await Promise.all([
      server.chart(),
      server.communityCharts(20),
      ...seeds.map((s) => server.similar(primaryArtist(s.artist), s.title).catch(() => [] as Track[])),
    ]);
    const hidden = new Set((this.library.hidden_artists ?? []).map(norm));
    const disliked = excludedKeys(this.tasteStore);
    const known = new Set([...this.library.liked, ...seeds].map(trackKey));
    const per = new Map<string, number>();
    const recs: Track[] = [];
    for (let i = 0; recs.length < 24 && similar.some((l) => i < l.length); i++) {
      for (const [index, l] of similar.entries()) {
        const t = l[i];
        if (!t || known.has(trackKey(t)) || disliked.has(trackKey(t))) continue;
        const a = norm(primaryArtist(t.artist));
        if (hidden.has(a) || (this.tasteStore.artist_feedback[a] ?? 0) < 0) continue;
        if ((per.get(a) ?? 0) >= 2) continue;
        per.set(a, (per.get(a) ?? 0) + 1);
        known.add(trackKey(t));
        recs.push(t);
        const seed = seeds[index];
        if (seed) this.rememberReason(t, "similar", [seed.artist]);
      }
    }
    const mixes = cfg.enabled
      ? this.keptMixes(buildLocalDailyMixes(this.library, this.tasteStore, [...recs, ...trending], cfg), [...recs, ...trending])
      : [];
    const community_liked = community.most_liked.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
    const community_hot = community.hot.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
    const community_played = community.most_played.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
    const feeds: HomeFeeds = { recs, trending, community_liked, community_played, community_hot, chart_stats: community.stats, new_releases: [], mixes, loading: false };
    if (gen === this.homeGen && (trending.length || recs.length || mixes.length || community_liked.length || community_played.length || community_hot.length)) this.home = { at: Date.now(), feeds };
    this.syncFollowedToServer();
    this.syncLikesToServer();
    return feeds;
  }

  handlers(): Record<string, Handler> {
    const handlers: Record<string, Handler> = {
      search_pick_feedback: (a) => {
        const cfg = this.tasteCfg();
        if (!cfg.enabled || !cfg.server_collab) return;
        const q = String(a.query ?? "").trim();
        const tr = a.track as Track | undefined;
        if (q.length < 2 || !tr || tr.id.startsWith("local:") || !privateCountsLate(trackKey(tr))) return;
        void server.recordSearchPick(q, tr, Number(a.listened_ms ?? 0), a.duration_ms != null ? Number(a.duration_ms) : null, Boolean(a.skipped)).catch(() => {});
      },
      recommend_feedback: (a) => {
        const k = norm(String(a.artist ?? ""));
        if (k) {
          if (a.preference == null) {
            delete this.tasteStore.artist_feedback[k];
            delete this.tasteStore.artist_skips[k];
          } else {
            this.tasteStore.artist_feedback[k] = Number(a.preference);
          }
          clearThemeMixCache(this.tasteStore);
          this.saveTaste();
          this.invalidateHome();
          void this.homeFeeds().then((f) => this.host.emit("home", f));
        }
      },
      taste_profile: () => computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true),
      taste_mixes: () => this.currentDailyMixes(),
      taste_refresh: async () => {
        clearThemeMixCache(this.tasteStore);
        forgetSavedMixes(this.tasteStore);
        await this.refreshTasteOnline();
        this.invalidateHome();
        void this.homeFeeds().then((f) => this.host.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_onboarding_catalog: async () => {
        const remote = await server.tasteOnboarding().catch(() => null);
        if (remote?.artists?.length) return remote;
        const chart = await server.chart().catch(() => [] as Track[]);
        return fallbackOnboardingCatalog(chart);
      },
      taste_onboarding_save: async (a) => {
        this.tasteStore.onboarding_artists = Array.isArray(a.artists) ? a.artists.map(String) : [];
        this.tasteStore.onboarding_tracks = Array.isArray(a.tracks) ? (a.tracks as Track[]) : [];
        this.tasteStore.onboarding_genres = Array.isArray(a.genres) ? a.genres.map(String) : [];
        this.tasteStore.onboarding_done = true;
        if (a.follow_artists === true) {
          await this.host.editLibrary((lib) => {
            for (const name of this.tasteStore.onboarding_artists) {
              if (!lib.followed.some((f) => norm(f) === norm(name))) lib.followed.unshift(name);
            }
            return true;
          });
        }
        clearThemeMixCache(this.tasteStore);
        forgetSavedMixes(this.tasteStore);
        this.saveTaste();
        this.invalidateHome();
        void this.refreshTasteOnline().then(() => this.homeFeeds()).then((f) => this.host.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_snooze_track: async (a) => {
        snoozeTrack(this.tasteStore, a.track as Track, Number(a.days));
        await this.refreshSnoozes();
        void this.homeFeeds().then(f => this.host.emit("home", f));
      },
      taste_reason: (a) => {
        const track = a.track as Track;
        return this.reasons.get(trackKey(track)) ?? (this.host.isDriftPick?.(track) ? { reason: "drift" } : null);
      },
      taste_dislike_track: async (a) => {
        const tr = a.track as Track;
        const k = trackKey(tr);
        if (a.disliked) this.tasteStore.disliked_tracks[k] = tr;
        else delete this.tasteStore.disliked_tracks[k];
        clearThemeMixCache(this.tasteStore);
        this.saveTaste();
        await this.saveTasteLibrary();
        this.invalidateHome();
        void this.homeFeeds().then((f) => this.host.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_tag_feedback: (a) => {
        const k = norm(String(a.tag ?? ""));
        if (k) {
          if (a.preference == null || a.preference === 0) delete this.tasteStore.tag_feedback[k];
          else this.tasteStore.tag_feedback[k] = Math.max(-1, Math.min(1, Number(a.preference)));
          clearThemeMixCache(this.tasteStore);
          forgetSavedMixes(this.tasteStore);
          this.saveTaste();
          this.invalidateHome();
          void this.homeFeeds().then((f) => this.host.emit("home", f));
        }
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_version_feedback: (a) => {
        const k = norm(String(a.style ?? ""));
        if (k) {
          if (a.preference == null || a.preference === 0) delete this.tasteStore.version_feedback[k];
          else this.tasteStore.version_feedback[k] = Math.max(-1, Math.min(1, Number(a.preference)));
          clearThemeMixCache(this.tasteStore);
          forgetSavedMixes(this.tasteStore);
          this.saveTaste();
          this.invalidateHome();
          void this.homeFeeds().then((f) => this.host.emit("home", f));
        }
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_export: () => exportTaste(this.tasteStore),
      taste_import: async (a) => {
        const n = importTaste(this.tasteStore, String(a.text ?? ""));
        if (!n) throw new Error("no taste data in this file");
        clearThemeMixCache(this.tasteStore);
        forgetSavedMixes(this.tasteStore, true);
        this.saveTaste();
        await this.saveTasteLibrary();
        this.invalidateHome();
        void this.homeFeeds().then((f) => this.host.emit("home", f));
        return { imported: n, profile: computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true) };
      },
      taste_reset: async () => {
        this.clearReasons();
        this.tasteStore = emptyTasteStore();
        this.saveTaste();
        await this.saveTasteLibrary();
        this.invalidateHome();
        void this.homeFeeds().then((f) => this.host.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      // ---- data ----
      search: (a) => this.runSearch(String(a.query), 0, true),
      deezer_playlists: (a) => server.deezerPlaylists(String(a.query), a.id ? String(a.id) : undefined),
      search_more: (a) => this.runSearch(String(a.query), (this.search && this.search.query === a.query ? this.search.page : 0) + 1, true),
      home: () => this.homeFeeds(),
      artist: (a) => this.artistPage(String(a.name)),
      artist_photo: async (a) => {
        const pair = await handlers.artist_photo_pair(a) as { low?: string | null; medium?: string | null; high?: string | null };
        return this.config.storage.data_saver ? (pair?.low ?? null) : (pair?.high ?? pair?.medium ?? pair?.low ?? null);
      },
      artist_photo_pair: async (a) => {
        const name = String(a.name);
        const k = norm(name);
        const ds = Boolean(this.config.storage.data_saver);
        const pgInfo = this.artists.get(k)?.info;
        const meta = this.artistMetaCache.get(k);
        let rawHigh = pgInfo?.photo ?? meta?.photo ?? null;
        let rawLow = pgInfo?.photo_low ?? meta?.photo_low ?? null;
        let rawMed = pgInfo?.photo_medium ?? meta?.photo_medium ?? null;
        if (!rawHigh && !rawLow && !rawMed) {
          const items = await this.fetchArtistsMeta([name]);
          rawHigh = items[0]?.photo ?? null;
          rawLow = items[0]?.photo_low ?? null;
          rawMed = items[0]?.photo_medium ?? null;
        }
        const high = !ds && rawHigh ? highQualityUrl(rawHigh) : null;
        const medium = !ds ? (rawMed ?? (rawHigh ? mediumQualityUrl(rawHigh) : null)) : null;
        const low = rawLow ?? (rawHigh ? lowQualityUrl(rawHigh) : null);
        return { low, medium, high };
      },
      artist_verified: async (a) => {
        const items = await this.fetchArtistsMeta([String(a.name)]);
        return Boolean(items[0]?.verified);
      },
      artists_meta: (a) => this.fetchArtistsMeta(Array.isArray(a.names) ? a.names.map(String) : []),
      album: (a) => this.albumTracks(String(a.title), String(a.artist)),
      album_meta: () => null,
    };
    return handlers;
  }
}

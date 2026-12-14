import { backend } from "../api/backend";
import { primaryArtist, type ArtistMetaItem, type ArtistPage, type BackendState, type Config, type PlayerState, type QueueState, type Track } from "../api/types";
import { highQualityUrl, lowQualityUrl, mediumQualityUrl, type ImagePair } from "../images";
import { inSideWindow } from "../window";
import { mergeArtistPage, trackPeople, upcomingQueueTracks } from "./artist-cache";
import { loadArtistPhotos, loadArtistVerified, pruneTrackedKeys, saveArtistPhotos, saveArtistVerified, syncTrackRatings } from "./cache";

interface ArtistHost {
  readonly config: Config;
  readonly openArtist: string | null;
  readonly backendState: BackendState;
  readonly player: PlayerState;
  readonly queue: QueueState;
}

/** One cache for artist pages, photos, and verification across all views. */
export class ArtistState {
  constructor(private host: ArtistHost, private scheduleClock: () => void) {}

  artists = $state<Record<string, ArtistPage>>({});
  private artistLru: string[] = [];
  private heldArtists = new Map<string, number>();
  private artistFreshAt = new Map<string, string>();
  /** Pictures of artists whose page was not opened (tiles), and verified badges. */
  artistPhotos = $state<Record<string, string | null>>(loadArtistPhotos());
  artistPhotosLow = $state<Record<string, string | null>>({});
  artistPhotosMedium = $state<Record<string, string | null>>({});
  private artistPhotoSettled = $state<Record<string, boolean>>({});
  private artistPreloading = $state<Record<string, boolean>>({});
  private artistPreloadDone = $state<Record<string, boolean>>({});
  private artistPreloadInFlight = new Map<string, Promise<ArtistPage | null>>();
  private artistPreloadRetryAt = new Map<string, number>();
  private upcomingArtistTimer: ReturnType<typeof setTimeout> | null = null;
  private upcomingArtistGen = 0;
  private photoAsked = new Map<string, number>();
  private failedPhotoUrls = new Set<string>();
  private photoRetries = new Map<string, number>();
  private warmedImages = new Set<string>();
  // Keep the image alive through decoding even after the hover card unmounts.
  private warmingImages = new Map<string, HTMLImageElement>();
  verified = $state<Record<string, boolean>>(loadArtistVerified());
  private verifiedAsked = new Set<string>(Object.keys(loadArtistVerified()));
  private verifiedRetryAt = new Map<string, number>();
  private verifiedPending = new Map<string, string>();
  private verifiedTimer: ReturnType<typeof setTimeout> | null = null;
  private pruneQueued = false;

  // Both lookups run in $derived expressions. Evict reactive entries after rendering.
  private scheduleArtistPrune() {
    const limit = 300;
    if (this.pruneQueued || (this.photoAsked.size <= limit && this.verifiedAsked.size <= limit)) return;
    this.pruneQueued = true;
    queueMicrotask(() => {
      this.pruneQueued = false;
      if (this.photoAsked.size > limit) {
        pruneTrackedKeys(this.photoAsked, this.artistPhotos, limit,
          [this.artistPhotosLow, this.artistPhotosMedium, this.artistPhotoSettled], this.protectedArtistKeys());
      }
      pruneTrackedKeys(this.verifiedAsked, this.verified, limit);
    });
  }

  private protectedArtistKeys(): Set<string> {
    const keep = new Set<string>();
    const open = this.host.openArtist?.trim().toLowerCase();
    if (open) keep.add(open);
    for (const k of this.heldArtists.keys()) keep.add(k);
    const addTrack = (tr: Track | null | undefined) => {
      if (!tr) return;
      for (const p of trackPeople(tr)) {
        const k = p.name.toLowerCase();
        if (k) keep.add(k);
      }
      const primary = primaryArtist(tr.artist).trim().toLowerCase();
      if (primary) keep.add(primary);
    };
    addTrack(this.host.player.current);
    for (const next of upcomingQueueTracks(this.host.queue, this.host.player.repeat, 3)) {
      addTrack(next);
    }
    return keep;
  }

  cacheArtist(a: ArtistPage, aliasKey?: string) {
    syncTrackRatings(a.tracks);
    const k = a.name.toLowerCase();
    const alias = aliasKey?.trim().toLowerCase();
    const prev = this.artists[k] ?? (alias ? this.artists[alias] : undefined);
    const merged = mergeArtistPage(prev, a, this.failedPhotoUrls);
    this.artists[k] = merged;
    if (alias && alias !== k) this.artists[alias] = merged;
    const ds = Boolean(this.host.config.storage?.data_saver);
    if (ds) {
      if (merged.info?.banner_low) this.warmImage(merged.info.banner_low);
      if (merged.info?.photo_low) this.warmImage(merged.info.photo_low);
    } else {
      if (merged.info?.banner_low) this.warmImage(merged.info.banner_low);
      if (merged.info?.banner_medium) this.warmImage(merged.info.banner_medium);
      if (merged.info?.banner) this.warmImage(merged.info.banner);
      if (merged.info?.photo_low) this.warmImage(merged.info.photo_low);
      if (merged.info?.photo_medium) this.warmImage(merged.info.photo_medium);
      if (merged.info?.photo) this.warmImage(merged.info.photo);
    }
    if (!merged.loading && !merged.info_loading && merged.tracks.length > 0 && merged.info) {
      const stamp = `${ds ? "1" : "0"}:${Date.now()}`;
      this.artistFreshAt.set(k, stamp);
      if (alias && alias !== k) this.artistFreshAt.set(alias, stamp);
    }
    let verifiedChanged = false;
    if (merged.info && typeof merged.info.verified === "boolean") {
      if (this.verified[k] !== merged.info.verified) verifiedChanged = true;
      this.verified[k] = merged.info.verified;
      this.verifiedAsked.add(k);
      if (alias && alias !== k) {
        if (this.verified[alias] !== merged.info.verified) verifiedChanged = true;
        this.verified[alias] = merged.info.verified;
        this.verifiedAsked.add(alias);
      }
    }
    let photosChanged = false;
    const validPhotoLow = merged.info?.photo_low && !this.failedPhotoUrls.has(merged.info.photo_low)
      ? merged.info.photo_low
      : (merged.info?.photo && !this.failedPhotoUrls.has(merged.info.photo) ? lowQualityUrl(merged.info.photo) : null);
    const validPhotoMedium = !ds && merged.info?.photo_medium && !this.failedPhotoUrls.has(merged.info.photo_medium)
      ? merged.info.photo_medium
      : (!ds && merged.info?.photo && !this.failedPhotoUrls.has(merged.info.photo) ? mediumQualityUrl(merged.info.photo) : null);
    const validPhoto = !ds && merged.info?.photo && !this.failedPhotoUrls.has(merged.info.photo)
      ? merged.info.photo
      : null;
    if (validPhotoLow) {
      this.artistPhotosLow[k] = validPhotoLow;
      if (alias && alias !== k) this.artistPhotosLow[alias] = validPhotoLow;
    }
    if (validPhotoMedium) {
      this.artistPhotosMedium[k] = validPhotoMedium;
      if (alias && alias !== k) this.artistPhotosMedium[alias] = validPhotoMedium;
    }
    if (validPhoto && this.artistPhotos[k] !== validPhoto) {
      this.artistPhotos[k] = validPhoto;
      photosChanged = true;
    }
    if (alias && alias !== k && validPhoto && this.artistPhotos[alias] !== validPhoto) {
      this.artistPhotos[alias] = validPhoto;
      photosChanged = true;
    }
    if (validPhoto || validPhotoMedium || validPhotoLow || (!merged.loading && !merged.info_loading)) {
      this.artistPhotoSettled[k] = true;
      if (alias && alias !== k) this.artistPhotoSettled[alias] = true;
    }
    for (const sim of merged.similar_artists ?? []) {
      const sk = sim.name.trim().toLowerCase();
      if (!sk) continue;
      if (typeof sim.verified === "boolean") {
        if (this.verified[sk] !== sim.verified) verifiedChanged = true;
        this.verified[sk] = sim.verified;
        this.verifiedAsked.add(sk);
      }
      const simLow = sim.photo_low ?? (sim.photo ? lowQualityUrl(sim.photo) : null);
      const simMed = !ds ? (sim.photo_medium ?? (sim.photo ? mediumQualityUrl(sim.photo) : null)) : null;
      if (simLow && !this.artistPhotosLow[sk] && !this.failedPhotoUrls.has(simLow)) {
        this.artistPhotosLow[sk] = simLow;
        this.artistPhotoSettled[sk] = true;
      }
      if (simMed && !this.artistPhotosMedium[sk] && !this.failedPhotoUrls.has(simMed)) {
        this.artistPhotosMedium[sk] = simMed;
        this.artistPhotoSettled[sk] = true;
      }
      if (!ds && sim.photo && !this.artistPhotos[sk] && !this.failedPhotoUrls.has(sim.photo)) {
        this.artistPhotos[sk] = highQualityUrl(sim.photo);
        this.artistPhotoSettled[sk] = true;
        photosChanged = true;
      }
    }
    if (verifiedChanged) saveArtistVerified($state.snapshot(this.verified) as Record<string, boolean>);
    if (photosChanged) saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
    for (const key of alias && alias !== k ? [k, alias] : [k]) {
      const idx = this.artistLru.indexOf(key);
      if (idx !== -1) this.artistLru.splice(idx, 1);
      this.artistLru.push(key);
    }
    this.trimArtistCache(32, k);
  }

  trimArtistCache(limit: number, extraKeep?: string) {
    const keep = this.protectedArtistKeys();
    if (extraKeep) keep.add(extraKeep);
    while (this.artistLru.length > limit) {
      const dropIdx = this.artistLru.findIndex((x) => !keep.has(x));
      if (dropIdx === -1) break;
      const victim = this.artistLru.splice(dropIdx, 1)[0];
      delete this.artists[victim];
      delete this.artistPreloadDone[victim];
      this.artistPreloadRetryAt.delete(victim);
    }
  }

  private isArtistClientFresh(k: string): boolean {
    const cur = this.artists[k];
    if (!cur || cur.loading || cur.info_loading || !cur.tracks.length || !cur.info) return false;
    const raw = this.artistFreshAt.get(k);
    if (!raw) return false;
    const ds = this.host.config.storage?.data_saver ? "1" : "0";
    if (!raw.startsWith(`${ds}:`)) return false;
    const ts = Number(raw.slice(2));
    return Number.isFinite(ts) && Date.now() - ts < 5 * 60_000;
  }
  fetchArtist(name: string, force = false) {
    const k = name.toLowerCase();
    const cur = this.artists[k];
    if (!force && this.isArtistClientFresh(k)) {
      // Recently visited & already warm in RAM: touch LRU and skip redundant IPC round-trip.
      const idx = this.artistLru.indexOf(k);
      if (idx !== -1) this.artistLru.splice(idx, 1);
      this.artistLru.push(k);
      return;
    }
    if (!cur) {
      this.artists[k] = { name, tracks: [], loading: true, info_loading: true, info: null, similar: [], releases: [] };
    } else if (!cur.tracks.length && !cur.loading) {
      this.artists[k] = { ...cur, loading: true };
    }
    this.scheduleClock();
    backend().call<ArtistPage>("artist", { name }).then((a) => {
      if (!a) {
        if (this.artists[k]?.loading) this.artists[k] = { ...this.artists[k], loading: false, info_loading: false };
        return;
      }
      this.cacheArtist(a, k);
    }).catch(() => {
      if (this.artists[k]) {
        this.artists[k] = { ...this.artists[k], loading: false, info_loading: false };
      }
    });
  }
  retryArtist(name: string) {
    name = name.trim();
    if (!name) return;
    const k = name.toLowerCase();
    this.artistFreshAt.delete(k);
    const cur = this.artists[k];
    this.artists[k] = cur
      ? { ...cur, loading: true, info_loading: !cur.info }
      : { name, tracks: [], loading: true, info_loading: true, info: null, similar: [], releases: [] };
    this.fetchArtist(name, true);
  }

  /** Pre-decodes an artist banner or portrait so opening Now Playing or Artist shows it immediately. */
  warmImage(url: string | null | undefined) {
    if (!url || typeof Image === "undefined") return;
    if (this.failedPhotoUrls.has(url) || this.warmedImages.has(url) || this.warmingImages.has(url)) return;
    const im = new Image();
    this.warmingImages.set(url, im);
    im.decoding = "async";
    const done = (ok: boolean) => {
      this.warmingImages.delete(url);
      if (ok) this.markImageWarm(url);
    };
    im.onload = () => {
      if (typeof im.decode === "function") im.decode().then(() => done(true), () => done(true));
      else done(true);
    };
    im.onerror = () => done(false);
    im.src = url;
  }

  markImageWarm(url: string | null | undefined) {
    if (!url || this.failedPhotoUrls.has(url)) return;
    this.warmedImages.delete(url);
    this.warmedImages.add(url);
    while (this.warmedImages.size > 500) {
      const oldest = this.warmedImages.keys().next().value;
      if (oldest === undefined) break;
      this.warmedImages.delete(oldest);
    }
  }

  isImageWarm(url: string | null | undefined): boolean {
    return !!url && this.warmedImages.has(url) && !this.failedPhotoUrls.has(url);
  }

  /** An open hover card holds its artist: it is never dropped from the cache meanwhile. */
  holdArtist(key: string) {
    if (key) this.heldArtists.set(key, (this.heldArtists.get(key) ?? 0) + 1);
  }
  releaseArtist(key: string) {
    const n = (this.heldArtists.get(key) ?? 0) - 1;
    if (n > 0) this.heldArtists.set(key, n);
    else this.heldArtists.delete(key);
  }

  isArtistPreloading(name: string): boolean {
    const k = name.trim().toLowerCase();
    return !!k && !!this.artistPreloading[k];
  }

  hasArtistPreloadDone(name: string): boolean {
    const k = name.trim().toLowerCase();
    return !!k && !!this.artistPreloadDone[k];
  }

  /**
   * Quietly preloads an artist's banner, portrait, and fan count in the
   * background without pushing the artist into the sidebar's recent list.
   */
  preloadArtist(name: string): Promise<ArtistPage | null> {
    if (inSideWindow() || this.host.backendState.kind !== "ready" || this.host.config.storage.data_saver) return Promise.resolve(null);
    const who = name.trim();
    const k = who.toLowerCase();
    if (!k) return Promise.resolve(null);
    const existing = this.artists[k];
    const info = existing?.info;
    if (existing && !existing.loading && !existing.info_loading && (info?.banner || info?.banner_medium || info?.banner_low)) {
      this.warmImage(info.banner_medium || info.banner_low || info.banner);
      if (info.banner) this.warmImage(info.banner);
      if (existing.info?.photo) this.warmImage(existing.info.photo);
      this.artistPreloadDone[k] = true;
      return Promise.resolve(existing);
    }
    const inflight = this.artistPreloadInFlight.get(k);
    if (inflight) return inflight;
    const retryAt = this.artistPreloadRetryAt.get(k);
    if (retryAt !== undefined && performance.now() < retryAt) {
      return Promise.resolve(existing ?? null);
    }
    this.artistPreloading[k] = true;
    const p = backend().call<ArtistPage>("artist", { name: who, quiet: true }).then((a) => {
      if (a) this.cacheArtist(a, k);
      this.artistPreloadDone[k] = true;
      // Stats may arrive without artwork. Allow a later hover to retry,
      // but avoid repeated lookups for artists who have no banner.
      const cached = this.artists[k]?.info;
      if (cached?.banner || cached?.banner_medium || cached?.banner_low) this.artistPreloadRetryAt.delete(k);
      else this.artistPreloadRetryAt.set(k, performance.now() + 30_000);
      return a ?? null;
    }).catch(() => {
      this.artistPreloadDone[k] = true;
      this.artistPreloadRetryAt.set(k, performance.now() + 30_000);
      return null;
    }).finally(() => {
      delete this.artistPreloading[k];
      this.artistPreloadInFlight.delete(k);
    });
    this.artistPreloadInFlight.set(k, p);
    return p;
  }

  /** Preloads the song's main artist (banner, pfp, fans) and featured artists' pfps. */
  preloadTrackArtists(track: Track | null | undefined): Promise<ArtistPage | null> {
    if (!track || inSideWindow() || this.host.backendState.kind !== "ready") return Promise.resolve(null);
    const people = trackPeople(track);
    const main = people[0]?.name ?? primaryArtist(track.artist);
    for (const feat of people.slice(1)) {
      const p = this.artistPhoto(feat.name);
      if (p) this.warmImage(p);
    }
    return main ? this.preloadArtist(main) : Promise.resolve(null);
  }

  /**
   * Debounces and sequentially preloads the artists of the next three tracks
   * in the queue so skipping or auto-advancing already has banner, pfp, and
   * fan count ready in memory.
   */
  scheduleUpcomingArtistPreload() {
    if (this.upcomingArtistTimer) {
      clearTimeout(this.upcomingArtistTimer);
      this.upcomingArtistTimer = null;
    }
    const gen = ++this.upcomingArtistGen;
    if (inSideWindow() || this.host.backendState.kind !== "ready") return;
    this.upcomingArtistTimer = setTimeout(() => {
      this.upcomingArtistTimer = null;
      if (gen !== this.upcomingArtistGen || inSideWindow() || this.host.backendState.kind !== "ready") return;
      const upcoming = upcomingQueueTracks(this.host.queue, this.host.player.repeat, 3);
      if (!upcoming.length) return;
      void (async () => {
        const seenMain = new Set<string>();
        const curMain = this.host.player.current ? primaryArtist(this.host.player.current.artist).trim().toLowerCase() : "";
        if (curMain) seenMain.add(curMain);
        for (const tr of upcoming) {
          if (gen !== this.upcomingArtistGen || this.host.backendState.kind !== "ready") return;
          const people = trackPeople(tr);
          const main = people[0]?.name ?? primaryArtist(tr.artist);
          const k = main.trim().toLowerCase();
          for (const feat of people.slice(1)) {
            const p = this.artistPhoto(feat.name);
            if (p) this.warmImage(p);
          }
          if (k && !seenMain.has(k)) {
            seenMain.add(k);
            await this.preloadArtist(main);
          }
        }
      })();
    }, 600);
  }

  /** A cached artist photo failed to load (file gone or broken URL): forget it and retry once. */
  dropArtistPhoto(name: string, failedUrl?: string | null) {
    const k = name.trim().toLowerCase();
    if (!k) return;
    if (failedUrl) {
      this.failedPhotoUrls.add(failedUrl);
      this.warmedImages.delete(failedUrl);
    }
    const pg = this.artists[k];
    if (pg?.info) {
      const dropHigh = pg.info.photo && (!failedUrl || pg.info.photo === failedUrl);
      const dropMed = pg.info.photo_medium && (!failedUrl || pg.info.photo_medium === failedUrl);
      const dropLow = pg.info.photo_low && (!failedUrl || pg.info.photo_low === failedUrl);
      if (dropHigh || dropMed || dropLow) {
        this.artists[k] = {
          ...pg,
          info: {
            ...pg.info,
            ...(dropHigh ? { photo: null } : {}),
            ...(dropMed ? { photo_medium: null } : {}),
            ...(dropLow ? { photo_low: null } : {}),
          },
        };
      }
    }
    let changed = false;
    if (this.artistPhotos[k]) {
      this.failedPhotoUrls.add(this.artistPhotos[k]!);
      delete this.artistPhotos[k];
      changed = true;
    }
    if (this.artistPhotosMedium[k]) {
      this.failedPhotoUrls.add(this.artistPhotosMedium[k]!);
      delete this.artistPhotosMedium[k];
    }
    if (this.artistPhotosLow[k]) {
      this.failedPhotoUrls.add(this.artistPhotosLow[k]!);
      delete this.artistPhotosLow[k];
    }
    if (changed) saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
    const tries = this.photoRetries.get(k) ?? 0;
    if (tries < 1) {
      this.photoRetries.set(k, tries + 1);
      delete this.artistPhotoSettled[k];
      this.photoAsked.delete(k);
    } else {
      this.artistPhotoSettled[k] = true;
    }
  }
  artistPhotoLoading(name: string): boolean {
    const k = name.trim().toLowerCase();
    if (!k) return false;
    const ds = Boolean(this.host.config.storage?.data_saver);
    const pageLow = this.artists[k]?.info?.photo_low;
    const pageHigh = this.artists[k]?.info?.photo;
    if (pageLow && !this.failedPhotoUrls.has(pageLow)) return false;
    if (!ds && pageHigh && !this.failedPhotoUrls.has(pageHigh)) return false;
    const cachedLow = this.artistPhotosLow[k];
    if (cachedLow && !this.failedPhotoUrls.has(cachedLow)) return false;
    const cachedPhoto = this.artistPhotos[k];
    if (cachedPhoto && !this.failedPhotoUrls.has(cachedPhoto)) return false;
    const pg = this.artists[k];
    if (pg?.info_loading || this.artistPreloading[k]) return true;
    if (this.artistPhotoSettled[k]) return false;
    if (pg && !pg.loading && !pg.info_loading) return false;
    return this.host.backendState.kind === "ready" || this.host.backendState.kind === "connecting";
  }

  /**
   * Returns 3-tier (low / medium / high) portrait URLs for an artist.
   * Under Data Saver, `medium` and `high` are always `null` so only low-res images are fetched.
   */
  artistPhotoPair(name: string): ImagePair {
    const k = name.trim().toLowerCase();
    if (!k) return { low: null, medium: null, high: null };
    const ds = Boolean(this.host.config.storage?.data_saver);
    const ok = (u: string | null | undefined) => (u && !this.failedPhotoUrls.has(u) ? u : null);
    const pgInfo = this.artists[k]?.info;
    const knownHigh = ok(pgInfo?.photo) ?? ok(this.artistPhotos[k]);
    const knownMedium = !ds
      ? (ok(pgInfo?.photo_medium)
        ?? ok(this.artistPhotosMedium[k])
        ?? (knownHigh && /^https?:\/\//i.test(knownHigh) ? ok(mediumQualityUrl(knownHigh)) : null))
      : null;
    const knownLow = ok(pgInfo?.photo_low)
      ?? ok(this.artistPhotosLow[k])
      ?? (knownHigh && /^https?:\/\//i.test(knownHigh) ? ok(lowQualityUrl(knownHigh)) : null);

    const needFetch = ds ? !knownLow : (!knownHigh);
    const at = this.photoAsked.get(k);
    if (needFetch && this.host.backendState.kind === "ready" && (at === undefined || performance.now() - at > 30_000)) {
      this.photoAsked.set(k, performance.now());
      this.scheduleArtistPrune();
      const reqName = name.trim() || k;
      backend().call<{ low?: string | null; medium?: string | null; high?: string | null } | undefined>("artist_photo_pair", { name: reqName }).then(async (pair) => {
        let low = pair?.low ?? null;
        let medium = pair?.medium ?? null;
        let high = pair?.high ?? null;
        if (pair === undefined) {
          const single = await backend().call<string | null>("artist_photo", { name: reqName }).catch(() => null);
          if (single) {
            low = /^https?:\/\//i.test(single) ? lowQualityUrl(single) : single;
            medium = ds ? null : (/^https?:\/\//i.test(single) ? mediumQualityUrl(single) : single);
            high = ds ? null : (/^https?:\/\//i.test(single) ? highQualityUrl(single) : single);
          }
        }
        if (low && !this.failedPhotoUrls.has(low)) {
          this.artistPhotosLow[k] = low;
        }
        if (!ds && medium && !this.failedPhotoUrls.has(medium)) {
          this.artistPhotosMedium[k] = medium;
        }
        if (!ds && high && !this.failedPhotoUrls.has(high)) {
          this.artistPhotos[k] = high;
          this.warmImage(high);
          saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
        }
        this.artistPhotoSettled[k] = true;
      }).catch(() => {
        this.artistPhotoSettled[k] = true;
      });
    }
    if (ds) {
      return { low: knownLow, medium: null, high: null };
    }
    return { low: knownLow ?? knownMedium ?? knownHigh, medium: knownMedium ?? knownHigh, high: knownHigh };
  }

  artistPhoto(name: string): string | null {
    const pair = this.artistPhotoPair(name);
    return this.host.config.storage?.data_saver ? pair.low : (pair.high ?? pair.low);
  }
  /** Is the artist verified? Coalesced into batch `/v1/artists/meta` calls; transient failures retry after a cooldown. */
  isVerifiedArtist(name: string): boolean {
    const who = name.trim();
    const k = who.toLowerCase();
    if (!k) return false;
    const page = this.artists[k]?.info;
    if (page && typeof page.verified === "boolean") return page.verified;
    if (k in this.verified) return this.verified[k];
    if (this.host.backendState.kind === "ready" && !this.verifiedAsked.has(k)) {
      const retryAt = this.verifiedRetryAt.get(k);
      if (retryAt !== undefined && performance.now() < retryAt) return false;
      this.verifiedAsked.add(k);
      this.scheduleArtistPrune();
      this.verifiedPending.set(k, who);
      if (!this.verifiedTimer) {
        this.verifiedTimer = setTimeout(() => {
          this.verifiedTimer = null;
          void this.flushVerifiedBatch();
        }, 40);
      }
    }
    return false;
  }

  private async flushVerifiedBatch() {
    if (!this.verifiedPending.size) return;
    const entries = [...this.verifiedPending.entries()];
    this.verifiedPending.clear();
    const retryAfter = performance.now() + 60_000;
    for (let i = 0; i < entries.length; i += 25) {
      const slice = entries.slice(i, i + 25);
      const names = slice.map(([, original]) => original);
      const batchKeys = new Set(slice.map(([k]) => k));
      try {
        const items = await backend().call<ArtistMetaItem[]>("artists_meta", { names });
        const answered = new Set<string>();
        let verifiedChanged = false;
        let photosChanged = false;
        for (const item of items ?? []) {
          const ik = item.name.trim().toLowerCase();
          if (!ik) continue;
          if (typeof item.verified === "boolean") {
            if (this.verified[ik] !== item.verified) verifiedChanged = true;
            this.verified[ik] = item.verified;
            this.verifiedRetryAt.delete(ik);
            answered.add(ik);
          }
          const ds = Boolean(this.host.config.storage?.data_saver);
          const low = item.photo_low ?? (item.photo ? lowQualityUrl(item.photo) : null);
          const med = !ds ? (item.photo_medium ?? (item.photo ? mediumQualityUrl(item.photo) : null)) : null;
          if (low && !this.artistPhotosLow[ik] && !this.failedPhotoUrls.has(low)) {
            this.artistPhotosLow[ik] = low;
            this.artistPhotoSettled[ik] = true;
          }
          if (med && !this.artistPhotosMedium[ik] && !this.failedPhotoUrls.has(med)) {
            this.artistPhotosMedium[ik] = med;
            this.artistPhotoSettled[ik] = true;
          }
          if (!ds && item.photo && !this.artistPhotos[ik] && !this.artists[ik]?.info?.photo && !this.failedPhotoUrls.has(item.photo)) {
            this.artistPhotos[ik] = highQualityUrl(item.photo);
            this.artistPhotoSettled[ik] = true;
            photosChanged = true;
          }
        }
        if (verifiedChanged) saveArtistVerified($state.snapshot(this.verified) as Record<string, boolean>);
        if (photosChanged) saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
        // Any artist whose verification was deferred (`null`) can retry after cooldown.
        for (const k of batchKeys) {
          if (!answered.has(k)) {
            this.verifiedAsked.delete(k);
            this.verifiedRetryAt.set(k, retryAfter);
          }
        }
      } catch {
        // Fallback for older backends without `artists_meta`: per-name `artist_verified`.
        for (const [k, original] of slice) {
          backend().call<boolean>("artist_verified", { name: original }).then((v) => {
            if (typeof v === "boolean") {
              this.verified[k] = v;
              saveArtistVerified($state.snapshot(this.verified) as Record<string, boolean>);
            }
          }).catch(() => {
            this.verifiedAsked.delete(k);
            this.verifiedRetryAt.set(k, retryAfter);
          });
        }
      }
    }
  }

  trimMemory(hard: boolean, keepOpen: boolean) {
    this.trimArtistCache(hard && !keepOpen ? 0 : hard ? 1 : 2);
    const cap = hard ? 0 : 48;
    const protect = hard ? undefined : this.protectedArtistKeys();
    pruneTrackedKeys(this.photoAsked, this.artistPhotos, cap, [this.artistPhotoSettled], protect);
    pruneTrackedKeys(this.verifiedAsked, this.verified, cap, [], protect);
    if (hard) this.warmedImages.clear();
  }

  trimLookups() {
    const protect = this.protectedArtistKeys();
    pruneTrackedKeys(this.photoAsked, this.artistPhotos, 256, [this.artistPhotosLow, this.artistPhotosMedium, this.artistPhotoSettled], protect);
    pruneTrackedKeys(this.verifiedAsked, this.verified, 256, [], protect);
  }

  resetForDataSaver() {
    this.photoAsked.clear();
    this.artistFreshAt.clear();
    this.artistPreloadDone = {};
    for (const k of Object.keys(this.artists)) {
      if (k !== this.host.openArtist?.toLowerCase()) delete this.artists[k];
    }
    this.artistLru = this.artistLru.filter((k) => k === this.host.openArtist?.toLowerCase());
  }
}

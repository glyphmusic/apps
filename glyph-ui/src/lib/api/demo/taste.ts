// Demo backend handlers for the hybrid taste engine, onboarding catalog,
// Daily Mixes, and interactive Taste Profile feedback.
import type { DemoCtx, DemoHandler } from "../demo";
import type { DailyMix, TasteConfig, Track } from "../types";
import { trackKey } from "../types";
import { TRACKS } from "../demo-data";
import {
  buildLocalDailyMixes,
  activeBreaks,
  snoozeTrack,
  buildLocalThemeMix,
  clearThemeMixCache,
  computeTasteProfile,
  emptyTasteStore,
  extractWebTheme,
  fallbackOnboardingCatalog,
  filterMixTracks,
  forgetSavedMixes,
  mixesForQuery,
  settleMixes,
  storeThemeMix,
  themeEntryFresh,
  todayDateKey,
  type LocalTasteStore,
} from "../web-taste";
import { exportTaste, importTaste } from "../web-taste-sync";

const stores = new WeakMap<DemoCtx, LocalTasteStore>();

export function storeOf(ctx: DemoCtx): LocalTasteStore {
  let s = stores.get(ctx);
  if (!s) {
    s = emptyTasteStore();
    s.artist_plays = { "tame impala": 8, "men i trust": 6, gorillaz: 5, "daft punk": 4 };
    s.artist_replays = { "tame impala": 2 };
    s.artist_skips = { "skip demo": 3 };
    s.time_buckets = [12, 24, 38, 26];
    s.version_plays = { acoustic: 4 };
    s.version_skips = { nightcore: 3, karaoke: 2 };
    s.collab_recs = [
      { artist: "Pond", score: 0.92, because_of: ["Tame Impala", "Men I Trust"], genres: ["Psychedelic", "Indie"], collaborative: true },
      { artist: "Khruangbin", score: 0.84, because_of: ["Tame Impala", "Gorillaz"], genres: ["Psychedelic", "Funk"], collaborative: true },
      { artist: "Crumb", score: 0.78, because_of: ["Men I Trust"], genres: ["Psychedelic", "Indie"], collaborative: true },
    ];
    s.collab_contributors = 42;
    s.collab_model_ready = true;
    stores.set(ctx, s);
  }
  return s;
}

function tasteCfg(ctx: DemoCtx): TasteConfig {
  return ctx.config.taste ?? { enabled: true, server_collab: true, metadata_enrichment: true };
}

export function demoMixes(ctx: DemoCtx) {
  const s = storeOf(ctx);
  const cfg = tasteCfg(ctx);
  const fresh = buildLocalDailyMixes(ctx.library, s, TRACKS, cfg);
  return settleMixes(s, ctx.library, fresh, TRACKS, cfg, Boolean(ctx.config.audio.hide_explicit)).mixes;
}

export function demoSearchMixes(ctx: DemoCtx, query: string, hits: Track[]): DailyMix[] {
  const cfg = tasteCfg(ctx);
  if (!cfg.enabled) return [];
  const s = storeOf(ctx);
  const hide = Boolean(ctx.config.audio.hide_explicit);
  const theme = extractWebTheme(query);
  const out = mixesForQuery(demoMixes(ctx), query, theme);
  if (theme) {
    const today = todayDateKey();
    const nowS = Math.floor(Date.now() / 1000);
    const entry = s.theme_mixes?.[theme.key];
    let mix: DailyMix | null = null;
    if (themeEntryFresh(entry, today, nowS)) {
      mix = entry?.mix ? filterMixTracks(entry.mix, ctx.library, s, hide) : null;
      if (mix && mix.tracks.length < 3) mix = null;
    } else {
      mix = buildLocalThemeMix(ctx.library, s, TRACKS, [], hits, theme, cfg, hide, 3);
      storeThemeMix(s, theme.key, mix, today, nowS);
    }
    if (mix) {
      const rest = out.filter((m) => m.id !== mix!.id);
      out.length = 0;
      out.push(mix, ...rest);
    }
  }
  return out.slice(0, 4);
}

export const handlers: Record<string, DemoHandler> = {
  taste_profile: (ctx) => computeTasteProfile(ctx.library, storeOf(ctx), tasteCfg(ctx), true),
  taste_mixes: (ctx) => demoMixes(ctx),
  taste_refresh: (ctx) => computeTasteProfile(ctx.library, storeOf(ctx), tasteCfg(ctx), true),
  taste_onboarding_catalog: () => fallbackOnboardingCatalog(TRACKS),
  taste_onboarding_save: (ctx, a) => {
    const s = storeOf(ctx);
    s.onboarding_artists = Array.isArray(a.artists) ? a.artists.map(String) : [];
    s.onboarding_tracks = Array.isArray(a.tracks) ? (a.tracks as Track[]) : [];
    s.onboarding_genres = Array.isArray(a.genres) ? a.genres.map(String) : [];
    s.onboarding_done = true;
    if (a.follow_artists === true) {
      for (const name of s.onboarding_artists) {
        if (!ctx.library.followed.some((f) => f.toLowerCase() === name.toLowerCase())) {
          ctx.library.followed = [name, ...ctx.library.followed];
        }
      }
      ctx.saveLibrary();
    }
    return computeTasteProfile(ctx.library, s, tasteCfg(ctx), true);
  },
  taste_snooze_track: (ctx, a) => {
    const s = storeOf(ctx);
    snoozeTrack(s, a.track as Track, Number(a.days));
    ctx.library.snoozed_tracks = activeBreaks(s);
    ctx.saveLibrary();
  },
  taste_reason: (ctx, a) => {
    const artist = (a.track as Track).artist;
    const rec = storeOf(ctx).collab_recs.find(r => r.artist === artist);
    return rec ? { reason: "collab", because_of: rec.because_of } : null;
  },
  taste_dislike_track: (ctx, a) => {
    const s = storeOf(ctx);
    const tr = a.track as Track;
    const k = trackKey(tr);
    if (a.disliked) s.disliked_tracks[k] = tr;
    else delete s.disliked_tracks[k];
    clearThemeMixCache(s);
    forgetSavedMixes(s);
    ctx.library.disliked_tracks = Object.keys(s.disliked_tracks);
    ctx.saveLibrary();
    return computeTasteProfile(ctx.library, s, tasteCfg(ctx), true);
  },
  taste_tag_feedback: (ctx, a) => {
    const s = storeOf(ctx);
    const k = String(a.tag ?? "").trim().toLowerCase();
    if (k) {
      if (a.preference == null || a.preference === 0) delete s.tag_feedback[k];
      else s.tag_feedback[k] = Math.max(-1, Math.min(1, Number(a.preference)));
      clearThemeMixCache(s);
      forgetSavedMixes(s);
    }
    return computeTasteProfile(ctx.library, s, tasteCfg(ctx), true);
  },
  taste_version_feedback: (ctx, a) => {
    const s = storeOf(ctx);
    const k = String(a.style ?? "").trim().toLowerCase();
    if (k) {
      if (a.preference == null || a.preference === 0) delete s.version_feedback[k];
      else s.version_feedback[k] = Math.max(-1, Math.min(1, Number(a.preference)));
      clearThemeMixCache(s);
      forgetSavedMixes(s);
    }
    return computeTasteProfile(ctx.library, s, tasteCfg(ctx), true);
  },
  taste_export: (ctx) => exportTaste(storeOf(ctx)),
  taste_import: (ctx, a) => {
    const s = storeOf(ctx);
    const n = importTaste(s, String(a.text ?? ""));
    if (!n) throw new Error("no taste data in this file");
    return { imported: n, profile: computeTasteProfile(ctx.library, s, tasteCfg(ctx), true) };
  },
  taste_reset: (ctx) => {
    const fresh = emptyTasteStore();
    stores.set(ctx, fresh);
    ctx.library.disliked_tracks = [];
    ctx.library.snoozed_tracks = {};
    ctx.saveLibrary();
    return computeTasteProfile(ctx.library, fresh, tasteCfg(ctx), true);
  },
  recommend_feedback: (ctx, a) => {
    const s = storeOf(ctx);
    const k = String(a.artist ?? "").trim().toLowerCase();
    if (k) {
      if (a.preference == null) {
        delete s.artist_feedback[k];
        delete s.artist_skips[k];
      } else {
        s.artist_feedback[k] = Number(a.preference);
      }
    }
  },
};

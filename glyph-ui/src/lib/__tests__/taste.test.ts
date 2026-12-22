import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { DemoBackend } from "../api/demo";
import { WebDrift } from "../api/web-drift";
import { TRACKS } from "../api/demo-data";
import {
  artistGenres,
  buildLocalDailyMixes,
  activeBreaks,
  isTemporarySkip,
  recordFatigue,
  snoozeTrack,
  buildServerRecommendPayload,
  computeTasteProfile,
  detectVersions,
  emptyTasteStore,
  extractWebTheme,
  inferWebIntent,
  mixesForQuery,
  recordWebSessionEvent,
  settleMixes,
  weekKey,
} from "../api/web-taste";
import type { OnboardingCatalogResponse, TasteProfile, DailyMix, HomeFeeds, SearchResults } from "../api/types";
import { primaryArtist, trackKey } from "../api/types";
import { WebStats } from "../api/web-stats";
import { buildShelves, monthGenres } from "../pages/home/shelves";

describe("taste engine (web & demo)", () => {
  const prevWindow = (globalThis as { window?: unknown }).window;
  beforeAll(() => {
    if (typeof (globalThis as { window?: unknown }).window === "undefined") {
      (globalThis as { window?: unknown }).window = globalThis;
    }
  });
  afterAll(() => {
    if (prevWindow === undefined) delete (globalThis as { window?: unknown }).window;
  });
  it("keeps the timeline local and drops rediscoveries replayed on another device", () => {
    const stats = new WebStats();
    const [old, replayed, paused] = TRACKS;
    const trackStats = (track: typeof old, last: number) => [trackKey(track), { track, plays: 4, ms: 123000, last }];
    const now = Math.floor(Date.now() / 1000);
    stats.applyRemote("local", "desktop:2025-03", {
      tracks: Object.fromEntries([old, replayed, paused].map((t) => trackStats(t, now - 60 * 86400))),
    });
    stats.applyRemote("local", "phone:2025-04", { tracks: Object.fromEntries([trackStats(replayed, now)]) });
    stats.addPlay(replayed, "alice");
    expect(stats.insights(true, "alice")).toHaveLength(1);
    expect(stats.insights(true, "bob")).toEqual([]);
    expect(stats.insights(true)).toEqual([]);
    expect(JSON.stringify(stats.syncItems("local"))).not.toContain("alice");
    const info = stats.insights(false);
    if (Array.isArray(info)) throw new Error("Missing insights");
    const shelves = buildShelves({ ...info, tags: {} }, [], [], [], new Set(), (t) => t.id !== paused.id, () => undefined, () => false);
    expect(shelves.find((s) => s.key === "shelf.rediscover")?.tracks).toEqual([old]);
    stats.clear();
    expect(stats.insights(true, "alice")).toEqual([]);
  });
  it("Drift steers only automatic picks even after a manual song moves into the station", () => {
    const api = new DemoBackend();
    const lib = api.library;
    api.destroy();
    const store = emptyTasteStore();
    const q = { items: [TRACKS[0]], index: 0, user: 0 };
    const station = new WebDrift(q, TRACKS[0]);
    q.items.push(...station.refill(TRACKS.slice(1), lib, store, false));
    expect(q.items.length).toBeGreaterThan(4);
    const manual = { ...TRACKS[0], title: "Queued by hand" };
    const moved = { ...TRACKS[1], title: "Dragged by hand" };
    q.items.splice(1, 0, manual);
    q.items.splice(3, 0, moved);
    q.user = 1;
    expect(station.observe(q.items[2], true)).toBe(false);
    expect(station.observe(manual, true)).toBe(false);
    expect(station.observe(q.items[4], true)).toBe(true);
    for (const mode of ["deep", "stay", "surprise", "switch", "auto"] as const) {
      expect(station.steer(mode, lib, store, false)).toBeTruthy();
      expect(q.items[0]).toBe(TRACKS[0]);
      expect(q.items[1]).toBe(manual);
      expect(q.items[3]).toBe(moved);
      expect(new Set(q.items.map(trackKey)).size).toBe(q.items.length);
    }
  });

  it("detects versions, respects taste modes, preserves primary artists, and clears skips on restore", async () => {
    expect(detectVersions("Discover")).toEqual([]);
    expect(detectVersions("Alive")).toEqual([]);
    expect(detectVersions("Undercover Martyn")).toEqual([]);
    expect(detectVersions("Song (Live at Red Rocks)")).toContain("live");
    expect(detectVersions("Song - Sped Up")).toContain("sped_up");
    expect(detectVersions("Song (Slowed + Reverb)")).toContain("slowed");
    expect(detectVersions("Song - Acoustic Remix")).toEqual(expect.arrayContaining(["acoustic", "remix"]));
    expect(detectVersions("Song (Karaoke Version)")).toContain("karaoke");

    expect(primaryArtist("Tyler, The Creator")).toBe("Tyler, The Creator");
    expect(primaryArtist("Tyler, The Creator feat. Kali Uchis")).toBe("Tyler, The Creator");

    const backend = new DemoBackend();
    const store = emptyTasteStore();
    store.collab_recs = [
      { artist: "Pond", score: 0.9, because_of: ["Tame Impala"], genres: ["Psychedelic"], collaborative: true },
    ];
    store.collab_contributors = 15;
    store.collab_model_ready = true;
    store.onboarding_artists = ["Tyler, The Creator", "The Weeknd"];
    store.artist_tags["the weeknd"] = { genres: [], moods: [], similar: ["Bruno Mars"] };

    const serverMode = computeTasteProfile(backend.library, store, { enabled: true, server_collab: true, metadata_enrichment: true }, true);
    expect(serverMode.mode).toBe("server");
    expect(serverMode.collab_recs).toHaveLength(1);
    expect(serverMode.top_genres.length).toBeGreaterThan(0);
    expect(serverMode.intent).toBeDefined();
    expect(serverMode.liked_artists.find((a) => a.name === "Tyler, The Creator")?.genres).toContain("Hip-Hop");
    expect(serverMode.liked_artists.find((a) => a.name === "The Weeknd")?.genres).toContain("Pop");

    const localOnly = computeTasteProfile(backend.library, store, { enabled: true, server_collab: false, metadata_enrichment: true }, true);
    expect(localOnly.mode).toBe("local");
    expect(localOnly.collab_recs).toEqual([]);

    const off = computeTasteProfile(backend.library, store, { enabled: false, server_collab: true, metadata_enrichment: true }, true);
    expect(off.mode).toBe("off");
    expect(off.collab_recs).toEqual([]);

    // Restoring a high-skip artist via recommend_feedback(null) clears it.
    const before = await backend.call<TasteProfile>("taste_profile");
    expect(before.disliked_artists.some((d) => d.name.toLowerCase() === "skip demo")).toBe(true);
    await backend.call("recommend_feedback", { artist: "Skip Demo", preference: null });
    const after = await backend.call<TasteProfile>("taste_profile");
    expect(after.disliked_artists.some((d) => d.name.toLowerCase() === "skip demo")).toBe(false);
  });

  it("counts specific styles once in both the taste profile and monthly listening time", () => {
    const backend = new DemoBackend();
    const library = { ...backend.library, liked: [], recent: [], followed: [] };
    backend.destroy();
    const store = emptyTasteStore();
    store.onboarding_artists = ["Daft Punk"];
    store.onboarding_genres = ["Electronic"];
    store.artist_plays = { alpha: 30, beta: 20, gamma: 10 };
    const tags = {
      alpha: artistGenres("alpha", ["Electronic", "House"], ["electronic", "deep house", "house"]),
      beta: ["Electronic", "EDM", "Deep House", "House"],
      gamma: ["Electronic", "Drum & Bass"],
    };
    for (const [k, genres] of Object.entries(tags)) store.artist_tags[k] = { genres, moods: [], similar: [] };
    const profile = computeTasteProfile(library, store, { enabled: true, server_collab: true, metadata_enrichment: true }, true);
    expect(profile.top_genres[0].name).toBe("Deep House");
    expect(profile.top_genres.map((g) => g.name)).not.toContain("Electronic");
    expect(monthGenres({ month: "2026-12", artists: [["Alpha", 30], ["Beta", 20], ["Gamma", 10]] }, tags))
      .toEqual([{ name: "deep house", share: 5 / 6 }, { name: "drum & bass", share: 1 / 6 }]);
    expect(artistGenres("unknown", ["Electronic"])).toEqual(["Electronic"]);
    expect(artistGenres("flume", ["Electronic"])[0]).toBe("Future Bass");
  });

  it("builds Daily Mixes without hidden artists, disliked tracks, or consecutive same-artist tracks", () => {
    const backend = new DemoBackend();
    const store = emptyTasteStore();
    const hated = TRACKS[0];
    store.disliked_tracks[trackKey(hated)] = hated;
    const hit = TRACKS[1], key = trackKey(hit);
    for (let i = 0; i < 5; i++) recordFatigue(store, hit, true, 100 + i);
    expect(isTemporarySkip(store, hit, 200)).toBe(true);
    expect(isTemporarySkip(store, { ...hit, title: "Another song" }, 200)).toBe(false);
    expect(recordFatigue(store, hit, false, 200)).toBe(true);
    expect(activeBreaks(store, 200)[key]).toBeUndefined();
    recordFatigue(store, hit, false, 300);
    expect(activeBreaks(store, 300)[key]).toBe(300 + 3 * 86_400);
    expect(activeBreaks(store, 300 + 3 * 86_400)[key]).toBeUndefined();
    snoozeTrack(store, hit, 7);
    recordFatigue(store, hit, true);
    expect(activeBreaks(store)[key]).toBeDefined();
    expect(store.disliked_tracks[key]).toBeUndefined();
    backend.library.hidden_artists = ["Gorillaz"];

    const mixes = buildLocalDailyMixes(backend.library, store, TRACKS, {
      enabled: true,
      server_collab: true,
      metadata_enrichment: true,
    });
    expect(mixes.length).toBeGreaterThanOrEqual(2);
    for (const mix of mixes) {
      expect(mix.tracks.some((t) => trackKey(t) === trackKey(hated))).toBe(false);
      expect(mix.tracks.some((t) => trackKey(t) === key)).toBe(false);
      expect(mix.tracks.some((t) => primaryArtist(t.artist).toLowerCase() === "gorillaz")).toBe(false);
      for (let i = 1; i < mix.tracks.length; i++) {
        expect(primaryArtist(mix.tracks[i].artist).toLowerCase()).not.toBe(
          primaryArtist(mix.tracks[i - 1].artist).toLowerCase(),
        );
      }
    }

    const disabled = buildLocalDailyMixes(backend.library, store, TRACKS, {
      enabled: false,
      server_collab: false,
      metadata_enrichment: false,
    });
    expect(disabled).toEqual([]);
  });

  it("runs onboarding, profile feedback, track dislike, mixes, and reset via DemoBackend", async () => {
    const backend = new DemoBackend();

    const catalog = await backend.call<OnboardingCatalogResponse>("taste_onboarding_catalog");
    expect(catalog.artists.length).toBeGreaterThan(15);
    expect(catalog.genres.length).toBeGreaterThan(5);

    const saved = await backend.call<TasteProfile>("taste_onboarding_save", {
      artists: ["Daft Punk", "Miles Davis", "Radiohead"],
      tracks: [TRACKS[1]],
      genres: ["Electronic", "Jazz"],
      follow_artists: false,
    });
    expect(saved.onboarding_done).toBe(true);
    expect(saved.onboarding_artists).toEqual(["Daft Punk", "Miles Davis", "Radiohead"]);
    expect(saved.liked_artists.some((a) => a.name.toLowerCase() === "daft punk")).toBe(true);

    const disliked = await backend.call<TasteProfile>("taste_dislike_track", {
      track: TRACKS[2],
      disliked: true,
    });
    expect(disliked.disliked_tracks.some((t) => trackKey(t) === trackKey(TRACKS[2]))).toBe(true);

    const tagDown = await backend.call<TasteProfile>("taste_tag_feedback", {
      tag: "Metal",
      preference: -1,
    });
    expect(tagDown.avoided_genres.some((g) => g.name.toLowerCase() === "metal")).toBe(true);

    const verPrefer = await backend.call<TasteProfile>("taste_version_feedback", {
      style: "acoustic",
      preference: 1,
    });
    expect(verPrefer.habits.versions.find((v) => v.style === "acoustic")?.feedback).toBe(1);

    const home = await backend.call<HomeFeeds>("home");
    expect(home.mixes && home.mixes.length).toBeGreaterThan(0);

    const mixes = await backend.call<DailyMix[]>("taste_mixes");
    expect(mixes.length).toBeGreaterThan(0);

    const reset = await backend.call<TasteProfile>("taste_reset");
    expect(reset.onboarding_done).toBe(false);
    expect(reset.disliked_tracks).toEqual([]);
  });

  it("infers real-time session intent (vibe reset, comfort, artist dive) and builds server recommend payload", () => {
    const backend = new DemoBackend();
    const store = emptyTasteStore();

    // Two consecutive early skips trigger vibe_reset + vibe_pivot
    recordWebSessionEvent(store, { title: "A", artist: "Tame Impala", outcome: "skipped_early", context: "radio" });
    recordWebSessionEvent(store, { title: "B", artist: "Gorillaz", outcome: "skipped_early", context: "radio" });
    const resetIntent = inferWebIntent(store, [], [], 0.5);
    expect(resetIntent.mode).toBe("vibe_reset");
    expect(resetIntent.vibe_pivot).toBe(true);

    // Replays trigger comfort mode
    const comfortStore = emptyTasteStore();
    recordWebSessionEvent(comfortStore, { title: "Let It Happen", artist: "Tame Impala", outcome: "replayed", context: "library" });
    recordWebSessionEvent(comfortStore, { title: "Let It Happen", artist: "Tame Impala", outcome: "replayed", context: "library" });
    const comfortIntent = inferWebIntent(comfortStore, [], [], 0.35);
    expect(comfortIntent.mode).toBe("comfort");
    expect(comfortIntent.vibe_pivot).toBe(false);

    // Transition pairs are recorded across distinct positive artists and included in server payload
    const pairStore = emptyTasteStore();
    recordWebSessionEvent(pairStore, { title: "Song 1", artist: "Daft Punk", outcome: "completed", context: "library" });
    recordWebSessionEvent(pairStore, { title: "Song 2", artist: "Justice", outcome: "completed", context: "library" });
    expect(pairStore.session_pairs).toEqual([["Daft Punk", "Justice"]]);

    const payload = buildServerRecommendPayload(
      backend.library,
      pairStore,
      { enabled: true, server_collab: true, metadata_enrichment: true },
      "home",
      [TRACKS[0]],
    );
    expect(payload.purpose).toBe("home");
    expect(Array.isArray(payload.positive_artists)).toBe(true);
    expect((payload.session as { recent_events: unknown[] }).recent_events.length).toBe(2);
    expect(payload.session_pairs).toEqual([["Daft Punk", "Justice"]]);
  });

  it("settles daily/weekly mixes and matches mixes/themes in search", async () => {
    expect(weekKey(new Date(2026, 10, 29))).toBe("2026-W48");
    expect(weekKey(new Date(2027, 0, 1))).toBe("2026-W53");
    const backend = new DemoBackend();
    const lib = backend.library;
    lib.liked = TRACKS.slice(0, 8);
    const store = emptyTasteStore();
    const cfg = { enabled: true, server_collab: false, metadata_enrichment: false };
    const monday = new Date(2026, 10, 23, 9);
    const first = settleMixes(store, lib, buildLocalDailyMixes(lib, store, TRACKS, cfg), TRACKS, cfg, false, monday);
    const weekly = first.mixes.find((m) => m.kind === "weekly");
    expect(weekly).toBeTruthy();
    expect(first.changed).toBe(true);
    const other: DailyMix = { id: "x", kind: "genre", title: "Other", subtitle: "", accent_hue: 0, tracks: TRACKS.slice(0, 3) };
    const later = settleMixes(store, lib, [other], TRACKS.slice(5), cfg, false, new Date(2026, 10, 23, 11));
    expect(later.mixes.some((m) => m.id === "x")).toBe(false);
    const nextDay = settleMixes(store, lib, [other], TRACKS.slice(5), cfg, false, new Date(2026, 10, 25, 11));
    expect(nextDay.mixes.some((m) => m.id === "x")).toBe(true);
    expect(nextDay.mixes.find((m) => m.kind === "weekly")?.tracks).toEqual(weekly?.tracks);
    expect(mixesForQuery(nextDay.mixes, "Weekly Mix", null).map((m) => m.kind)).toEqual(["weekly"]);
    expect(mixesForQuery(nextDay.mixes, "Wochenmix", null).map((m) => m.kind)).toEqual(["weekly"]);
    expect(mixesForQuery(nextDay.mixes, "weeknd", null).some((m) => m.kind === "weekly")).toBe(false);

    expect(extractWebTheme("hip hop")?.title).toBe("Hip-Hop Mix");
    expect(extractWebTheme("hipp hop")?.title).toBe("Hip-Hop Mix");
    expect(extractWebTheme("Chill")?.title).toBe("Chill Mix");
    expect(extractWebTheme("chilll")?.title).toBe("Chill Mix");
    expect(extractWebTheme("dnb")?.genres).toEqual(["Drum & Bass"]);
    expect(extractWebTheme("deep house")?.genres).toEqual(["Deep House"]);
    expect(extractWebTheme("elctronic")?.title).toBe("Electronic Mix");
    expect(extractWebTheme("90er rap")?.title).toBe("90s Rap Mix");
    expect(extractWebTheme("Daft Punk")).toBeNull();

    const daily = await backend.call<DailyMix[]>("taste_mixes");
    expect(mixesForQuery(daily, "Today's Mix", null).length).toBe(daily.length);
    expect(mixesForQuery(daily, "todey mxi blabla", null).length).toBe(daily.length);
    expect(mixesForQuery(daily, "tagesmxi", null).length).toBe(daily.length);
    expect(mixesForQuery(daily, "für dcih erstellt", null).length).toBe(daily.length);
    expect(mixesForQuery(daily, "blabla", null)).toEqual([]);

    const todaySearch = await backend.call<SearchResults>("search", { query: "todey mxi blabla" });
    expect(todaySearch.mixes && todaySearch.mixes.length).toBeGreaterThan(0);

    const fuzzyTrack = await backend.call<SearchResults>("search", { query: "tame impla" });
    expect(fuzzyTrack.tracks.some((t) => t.artist === "Tame Impala")).toBe(true);

    const vonSong = await backend.call<SearchResults>("search", { query: "Borderline von Tame Impala" });
    expect(vonSong.tracks[0]?.title).toBe("Borderline");
    expect(vonSong.tracks[0]?.artist).toBe("Tame Impala");

    const vonSongs = await backend.call<SearchResults>("search", { query: "songs von Gorillaz" });
    expect(vonSongs.tracks.length).toBeGreaterThan(0);
    expect(vonSongs.tracks[0]?.artist).toBe("Gorillaz");
    expect(vonSongs.artists.some((a) => a.name === "Gorillaz")).toBe(true);

    const hipHop = await backend.call<SearchResults>("search", { query: "Hip Hop" });
    expect(hipHop.mixes?.[0]?.title).toBe("Hip-Hop Mix");
    expect(hipHop.mixes?.[0]?.tracks.length).toBeGreaterThanOrEqual(3);

    const artistSearch = await backend.call<SearchResults>("search", { query: "Daft Punk" });
    expect(artistSearch.mixes ?? []).toEqual([]);
  });
});

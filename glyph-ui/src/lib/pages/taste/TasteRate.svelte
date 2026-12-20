<script lang="ts" module>
  import type { Track } from "../../api/types";

  type Card =
    | { kind: "song"; track: Track; outside: boolean }
    | { kind: "artist"; name: string; seed: Track | null; tracks: Track[] | null };

  type SavedBase = { artists: string[]; tracks: Track[]; genres: string[] };
  type WarmStatus = "pending" | "ready" | "failed";

  const DECK_TTL_MS = 5 * 60_000;
  let cachedDeck: { queue: Card[]; idx: number; rated: number; base: SavedBase; at: number } | null = null;
  const warmState = new Map<string, WarmStatus>();
  const warmInFlight = new Map<string, Promise<boolean>>();
</script>

<script lang="ts">
  import ArtistLinks from "../../components/ArtistLinks.svelte";
  import { artistLine, watchArtists } from "../../state/track-artists.svelte";
  // Easy Taste view: plays songs one by one and asks "good or not?".
  // "Good" only adds the song to the taste picks (onboarding_tracks), never to
  // Liked Songs. "Not for me" marks it disliked (restorable on the advanced page).
  // Every 5th card is a song from a genre the listener never plays (to learn
  // beyond the usual), every 7th an artist with a few songs ("more" / "less").
  // Upcoming cards are resolved & audio-prewarmed ahead of time (including the
  // very first card before it appears) so playback starts immediately.
  import { onDestroy, onMount } from "svelte";
  import { backend } from "../../api/backend";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { trackKey, type ArtistPage, type DailyMix, type OnboardingCatalogResponse, type TasteProfile, type Track as TrackT } from "../../api/types";
  import Button from "../../components/Button.svelte";
  import Cover from "../../components/Cover.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import Icon from "../../components/Icon.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import PlayGlyph from "../../components/PlayGlyph.svelte";

  const LOOKAHEAD = 6;
  const INITIAL_WARM_CAP_MS = 2200;

  let queue = $state<Card[]>([]);
  let idx = $state(0);
  let rated = $state(0);
  let loading = $state(true);
  let started = $state(false);
  let seekedKey = "";
  let dir = $state<"in" | "good" | "bad" | "skip">("in");
  let destroyed = false;

  // The taste picks as saved; good songs wait in `pending` and are saved together.
  let base: SavedBase = { artists: [], tracks: [], genres: [] };
  let pending: TrackT[] = [];
  let saveTimer: ReturnType<typeof setTimeout> | null = null;

  const card = $derived(queue[idx] ?? null);
  /** Cover size: 216 px on desktop, compact square on phone so the full card fits above the mini-player. */
  let vw = $state(typeof window !== "undefined" ? window.innerWidth : 900);
  const coverSize = $derived(app.compact ? Math.max(164, Math.min(196, Math.round(vw - 170))) : 216);
  /** The song the card plays: the song itself, or the artist's first song. */
  const cardTrack = $derived(!card ? null : card.kind === "song" ? card.track : (card.tracks?.[0] ?? card.seed));
  const cardKey = $derived(card ? (card.kind === "song" ? trackKey(card.track) : `artist:${card.name.toLowerCase()}`) : "");
  const playingKey = $derived(app.player.current ? trackKey(app.player.current) : "");
  const isCardPlaying = $derived(
    !!card && !!playingKey && (card.kind === "song" ? trackKey(card.track) === playingKey : (card.tracks ?? (card.seed ? [card.seed] : [])).some((x) => trackKey(x) === playingKey)),
  );
  const isCardLoading = $derived(started && isCardPlaying && app.loading);
  const cardDur = $derived(isCardPlaying ? (app.player.duration ?? 0) : 0);
  const cardPos = $derived(isCardPlaying ? app.position : 0);
  const cardPct = $derived(cardDur > 0 ? Math.min(100, Math.max(0, (cardPos / cardDur) * 100)) : 0);

  function fmtTime(sec: number): string {
    if (!Number.isFinite(sec) || sec <= 0) return "0:00";
    const s = Math.floor(sec);
    const m = Math.floor(s / 60);
    return `${m}:${String(s % 60).padStart(2, "0")}`;
  }

  function shuffle<T>(arr: T[]): T[] {
    const a = [...arr];
    for (let i = a.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [a[i], a[j]] = [a[j], a[i]];
    }
    return a;
  }

  const low = (x: string) => x.trim().toLowerCase();
  /** Loose genre match ("Indie Rock" ~ "rock"). */
  const sameGenre = (a: string, b: string) => { const x = low(a), y = low(b); return !!x && !!y && (x === y || x.includes(y) || y.includes(x)); };

  function primaryTrack(c: Card): TrackT | null {
    return c.kind === "song" ? c.track : (c.tracks?.[0] ?? c.seed);
  }

  function cardWarmStatus(c: Card): WarmStatus | undefined {
    const tr = primaryTrack(c);
    return tr ? warmState.get(trackKey(tr)) : undefined;
  }

  /** Resolves & prewarms a single track's audio source (deduplicated). */
  function warmTrack(tr: TrackT): Promise<boolean> {
    const k = trackKey(tr);
    const cur = warmState.get(k);
    if (cur === "ready") return Promise.resolve(true);
    if (cur === "failed") return Promise.resolve(false);
    const existing = warmInFlight.get(k);
    if (existing) return existing;
    warmState.set(k, "pending");
    const snap = $state.snapshot(tr) as TrackT;
    const p = backend()
      .call<boolean>("warm_track", { track: snap })
      .then((ok) => {
        const ready = ok !== false;
        warmState.set(k, ready ? "ready" : "failed");
        return ready;
      })
      .catch(() => {
        // Fallback for older backends without warm_track: fire-and-forget hover prefetch.
        void backend().call("prefetch_hover", { track: snap }).catch(() => {});
        warmState.delete(k);
        return true;
      })
      .finally(() => {
        warmInFlight.delete(k);
      });
    warmInFlight.set(k, p);
    return p;
  }

  /** Pre-warms a card (loads artist tracks if needed, then warms its audio source). */
  async function warmCard(c: Card): Promise<boolean> {
    if (c.kind === "artist") {
      if (!c.tracks) await loadArtist(c);
      const tr = c.tracks?.[0] ?? c.seed;
      return tr ? warmTrack(tr) : false;
    }
    return warmTrack(c.track);
  }

  /** Keeps the current card and next LOOKAHEAD-1 cards pre-warmed. */
  function warmWindow(from: number, list: Card[] = queue) {
    for (const c of list.slice(from, from + LOOKAHEAD)) {
      if (c.kind === "artist") {
        if (!c.tracks) void loadArtist(c).then(() => {
          const first = c.tracks?.[0] ?? c.seed;
          if (first) void warmTrack(first);
        });
        else if (c.tracks[0]) void warmTrack(c.tracks[0]);
      } else {
        void warmTrack(c.track);
      }
    }
  }

  /** Races the first few cards so slot 0 is already resolved & buffered before showing. */
  async function prewarmFirst(deck: Card[]): Promise<Card[]> {
    const probeCount = Math.min(4, deck.length);
    if (probeCount === 0) return deck;
    let firstReadyIdx = -1;
    const failedIndices = new Set<number>();

    const winner = new Promise<number>((resolve) => {
      let settled = 0;
      for (let i = 0; i < probeCount; i++) {
        void warmCard(deck[i]).then((ok) => {
          settled += 1;
          if (ok && firstReadyIdx < 0) {
            firstReadyIdx = i;
            resolve(i);
          } else if (!ok) {
            failedIndices.add(i);
            if (settled === probeCount && firstReadyIdx < 0) resolve(-1);
          }
        });
      }
    });

    const timer = new Promise<number>((resolve) => setTimeout(() => resolve(-1), INITIAL_WARM_CAP_MS));
    await Promise.race([winner, timer]);

    const result = [...deck];
    if (firstReadyIdx > 0 && firstReadyIdx < result.length) {
      const [ready] = result.splice(firstReadyIdx, 1);
      result.unshift(ready);
    }
    return result.filter((c, i) => i === 0 || cardWarmStatus(c) !== "failed");
  }

  function saveCache() {
    if (queue.length && idx < queue.length) {
      cachedDeck = { queue: [...queue], idx, rated, base: { ...base }, at: Date.now() };
    } else {
      cachedDeck = null;
    }
  }

  async function build(force = false) {
    if (!force && cachedDeck && Date.now() - cachedDeck.at < DECK_TTL_MS && cachedDeck.idx < cachedDeck.queue.length) {
      queue = cachedDeck.queue;
      idx = cachedDeck.idx;
      rated = cachedDeck.rated;
      base = cachedDeck.base;
      loading = false;
      warmWindow(idx, queue);
      return;
    }

    loading = true;
    idx = 0;
    const [profile, mixes, catalog] = await Promise.all([
      backend().call<TasteProfile>("taste_profile").catch(() => null),
      backend().call<DailyMix[]>("taste_mixes").catch(() => null),
      backend().call<OnboardingCatalogResponse>("taste_onboarding_catalog").catch(() => null),
    ]);
    if (destroyed) return;
    if (profile) {
      base = {
        artists: [...(profile.onboarding_artists ?? [])],
        tracks: [...(profile.onboarding_tracks ?? [])],
        genres: [...(profile.onboarding_genres ?? [])],
      };
    }
    const skip = new Set<string>([
      ...app.library.liked.map(trackKey),
      ...(app.library.disliked_tracks ?? []),
      ...base.tracks.map(trackKey),
      ...pending.map(trackKey),
    ]);
    const known = new Set<string>([...(profile?.liked_artists ?? []).map((a) => low(a.name)), ...(profile?.disliked_artists ?? []).map((a) => low(a.name)), ...base.artists.map(low)]);
    const mine = [...(profile?.top_genres ?? []).slice(0, 6).map((g) => g.name), ...base.genres];
    const avoided = (profile?.avoided_genres ?? []).map((g) => g.name);
    const seen = new Set<string>();
    const take = (tr: TrackT | null | undefined): tr is TrackT => {
      if (!tr?.title?.trim()) return false;
      const k = trackKey(tr);
      if (skip.has(k) || seen.has(k)) return false;
      seen.add(k);
      return true;
    };

    // Songs from genres the listener does not play at all (nor avoids on purpose).
    const outside: TrackT[] = [];
    for (const a of shuffle(catalog?.artists ?? [])) {
      if (!a.genre || known.has(low(a.name)) || mine.some((g) => sameGenre(g, a.genre)) || avoided.some((g) => sameGenre(g, a.genre))) continue;
      if (take(a.sample_track)) outside.push(a.sample_track);
    }

    // Artists to get to know: server suggestions first, then starter artists in the listener's genres.
    const artistCards: Card[] = [];
    const named = new Set<string>();
    const addArtist = (name: string, seed: TrackT | null) => {
      const k = low(name);
      if (!k || known.has(k) || named.has(k)) return;
      named.add(k);
      artistCards.push({ kind: "artist", name, seed, tracks: null });
    };
    for (const r of profile?.collab_recs ?? []) addArtist(r.artist, null);
    for (const a of shuffle(catalog?.artists ?? [])) if (mine.some((g) => sameGenre(g, a.genre))) addArtist(a.name, a.sample_track ?? null);

    const pool: TrackT[] = [
      ...app.home.recs,
      ...(app.home.mixes ?? []).flatMap((m) => m.tracks),
      ...(mixes ?? []).flatMap((m) => m.tracks),
      ...app.home.trending,
      ...(catalog?.tracks ?? []),
      ...(catalog?.artists ?? []).flatMap((a) => (a.sample_track ? [a.sample_track] : [])),
    ];
    const songs = shuffle(pool.filter(take));

    const deck: Card[] = [];
    let o = 0, a = 0, n = 0;
    while (deck.length < 60 && (n < songs.length || o < outside.length || a < artistCards.length)) {
      const slot = deck.length + 1;
      if (slot % 7 === 0 && a < artistCards.length) deck.push(artistCards[a++]);
      else if (slot % 5 === 0 && o < outside.length) deck.push({ kind: "song", track: outside[o++], outside: true });
      else if (n < songs.length) deck.push({ kind: "song", track: songs[n++], outside: false });
      else if (o < outside.length) deck.push({ kind: "song", track: outside[o++], outside: true });
      else deck.push(artistCards[a++]);
    }

    // Pre-warm the first candidates BEFORE showing card 0 so playback starts immediately.
    const readyDeck = await prewarmFirst(deck);
    if (destroyed) return;
    queue = readyDeck;
    loading = false;
    warmWindow(0, readyDeck);
    saveCache();
    if (started) void playCard();
  }

  /** Loads the top songs of an artist card (once). */
  async function loadArtist(c: Extract<Card, { kind: "artist" }>) {
    if (c.tracks) return;
    const page = await backend().call<ArtistPage>("artist", { name: c.name, quiet: true }).catch(() => null);
    const list = (page?.tracks ?? []).filter((x) => x.title?.trim()).slice(0, 3);
    const tracks = list.length ? list : c.seed ? [c.seed] : [];
    c.tracks = tracks;
    const i = queue.indexOf(c);
    if (i >= 0) queue[i] = { ...c, tracks };
  }

  async function playCard() {
    const c = card;
    if (!c) return;
    seekedKey = "";
    if (c.kind === "artist") {
      await loadArtist(c);
      const now = queue[idx];
      if (now?.kind !== "artist" || now.name !== c.name || !now.tracks?.length) return;
      void app.play(now.tracks, 0, t("taste.title"));
      return;
    }
    void app.play([c.track], 0, t("taste.title"));
  }

  function playArtistSong(i: number) {
    if (card?.kind !== "artist" || !card.tracks?.length) return;
    started = true;
    seekedKey = "";
    void app.play(card.tracks, i, t("taste.title"));
  }

  function start() {
    started = true;
    void playCard();
  }

  function seekBar(e: MouseEvent) {
    if (!isCardPlaying || cardDur <= 0) return;
    const el = e.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    const frac = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    void app.seek(frac * cardDur);
  }

  // Jump into the song once it really plays (sound is coming, not while it
  // still loads), and not too far: a far jump makes the stream load again
  // from there. Full songs only, not 30 s previews.
  $effect(() => {
    if (!started || !isCardPlaying || !app.playing || seekedKey === playingKey) return;
    if (app.position < 0.8) return;
    seekedKey = playingKey;
    const dur = app.player.duration ?? 0;
    if (!app.player.preview && dur > 60 && app.position < 5) void app.seek(Math.min(dur * 0.3, 45));
  });

  // Continuously pre-warm current + upcoming cards so every tap plays immediately.
  $effect(() => {
    const cur = idx;
    if (!queue.length) return;
    warmWindow(cur, queue);
  });

  // A song that cannot play (error) or still loads after 12 s: on to the next
  // card with a short note, instead of hanging.
  $effect(() => {
    if (!started || !isCardPlaying) return;
    const key = cardKey;
    if (app.player.status === "error") { stuck(key); return; }
    if (!app.loading) return;
    const id = setTimeout(() => { if (cardKey === key && app.loading) stuck(key); }, 12000);
    return () => clearTimeout(id);
  });

  function stuck(key: string) {
    if (cardKey !== key) return;
    if (cardTrack) warmState.set(trackKey(cardTrack), "failed");
    app.toastInfo(t("taste.rate.unplayable"));
    advance(false, "skip");
  }

  // Artist cards load their songs as soon as they are active.
  $effect(() => {
    const c = card;
    if (c?.kind === "artist" && !c.tracks) void loadArtist(c);
  });

  /** Next card; skips known-unplayable cards and prefers an already-warmed card. */
  function advance(count: boolean, move: "good" | "bad" | "skip" = "skip") {
    const wasPlaying = isCardPlaying;
    if (count) rated += 1;
    dir = move;
    let next = idx + 1;
    // Skip any cards whose pre-warm already confirmed they have no playable source.
    while (next < queue.length && cardWarmStatus(queue[next]) === "failed") {
      next += 1;
    }
    // If the immediate next card is still resolving while a nearby card is already
    // ready, promote the ready card so playback starts without waiting.
    if (next < queue.length && cardWarmStatus(queue[next]) !== "ready") {
      const scanEnd = Math.min(queue.length, next + 5);
      for (let j = next + 1; j < scanEnd; j++) {
        if (cardWarmStatus(queue[j]) === "ready") {
          const swap = queue[j];
          queue[j] = queue[next];
          queue[next] = swap;
          break;
        }
      }
    }
    idx = next;
    saveCache();
    if (!started) return;
    if (idx < queue.length) void playCard();
    else if (wasPlaying) void app.pause();
  }

  function good() {
    if (!card) return;
    if (card.kind === "artist") {
      void backend().call("recommend_feedback", { artist: card.name, preference: 1 }).catch(() => {});
      // Its first song joins the taste picks too.
      const first = card.tracks?.[0] ?? card.seed;
      if (first) { const k = trackKey(first); pending = [first, ...pending.filter((x) => trackKey(x) !== k)]; scheduleSave(); }
      advance(true, "good");
      return;
    }
    const tr = card.track;
    const k = trackKey(tr);
    pending = [tr, ...pending.filter((x) => trackKey(x) !== k)];
    scheduleSave();
    advance(true, "good");
  }

  function bad() {
    if (!card) return;
    if (card.kind === "artist") {
      void backend().call("recommend_feedback", { artist: card.name, preference: -1 }).catch(() => {});
      advance(true, "bad");
      return;
    }
    const tr = $state.snapshot(card.track) as TrackT;
    const k = trackKey(tr);
    const cur = app.library.disliked_tracks ?? [];
    if (!cur.includes(k)) app.library.disliked_tracks = [...cur, k];
    void backend().call("taste_dislike_track", { track: tr, disliked: true }).catch(() => {});
    advance(true, "bad");
  }

  function skipCard() {
    if (card) advance(false, "skip");
  }

  function onKey(e: KeyboardEvent) {
    if (app.compact || loading || !card) return;
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || (e.target as HTMLElement | null)?.isContentEditable) return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === " " && !started) {
      e.preventDefault();
      start();
    } else if (started && (e.key === "ArrowLeft" || e.key === "1")) {
      e.preventDefault();
      bad();
    } else if (started && (e.key === "ArrowRight" || e.key === "2")) {
      e.preventDefault();
      good();
    } else if (started && (e.key === "ArrowDown" || e.key.toLowerCase() === "s")) {
      e.preventDefault();
      skipCard();
    }
  }

  function scheduleSave() {
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void flush(), 4000);
  }

  async function flush() {
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = null;
    if (!pending.length) return;
    const keys = new Set(pending.map(trackKey));
    const tracks = [...pending, ...base.tracks.filter((x) => !keys.has(trackKey(x)))];
    pending = [];
    base = { ...base, tracks };
    saveCache();
    await backend()
      .call("taste_onboarding_save", {
        artists: base.artists,
        tracks: $state.snapshot(tracks),
        genres: base.genres,
        follow_artists: false,
      })
      .catch(() => app.toastProblem(t("taste.toast.save_failed")));
  }

  onMount(() => void build());

  onDestroy(() => {
    destroyed = true;
    saveCache();
    void flush();
    // Leaving the page stops the test song (the rest of the app plays on as usual).
    if (started && app.playing && card && isCardPlaying) void app.pause();
  });
</script>

<svelte:window bind:innerWidth={vw} onkeydown={onKey} />

<div class="rate">
  <div class="intro">
    <div class="it">{t("taste.rate.title")}</div>
    <div class="is">{t("taste.rate.sub")}</div>
  </div>

  {#if loading}
    <div class="card">
      <div class="stage">
        <Skeleton w="{coverSize}px" h={coverSize} radius={10} id="taste-rate-cv" />
        <div class="info">
          <div class="top">
            <Skeleton w="92px" h={22} radius={6} id="taste-rate-tag" />
          </div>
          <div class="meta">
            <Skeleton w="68%" h={24} radius={6} id="taste-rate-ti" />
            <Skeleton w="42%" h={16} radius={6} id="taste-rate-ar" />
          </div>
          <div class="foot">
            <Skeleton w="140px" h={44} radius={10} id="taste-rate-btn" />
          </div>
        </div>
      </div>
    </div>
  {:else if !queue.length}
    <div class="off">
      <EmptyState icon="music-2" title={t("taste.rate.empty.title")} sub={t("taste.rate.empty.sub")} />
      <Button icon="refresh-cw" onclick={() => { app.loadHome(); void build(true); }}>{t("taste.rate.more")}</Button>
    </div>
  {:else if !card}
    <div class="off">
      <EmptyState icon="sparkles" title={t("taste.rate.done.title")} sub={t("taste.rate.done.sub")} />
      <Button icon="refresh-cw" onclick={() => { app.loadHome(); void build(true); }}>{t("taste.rate.more")}</Button>
    </div>
  {:else}
    <div class="card">
      {#key cardKey}
        <div class="stage dir-{dir}">
          <button
            type="button"
            class="cv"
            aria-label={isCardPlaying && app.playing ? t("common.pause") : t("tip.play")}
            onclick={() => (!started ? start() : isCardPlaying ? app.togglePlay() : void playCard())}
          >
            {#if cardTrack}
              <Cover track={cardTrack} size={coverSize} radius={10} />
            {:else}
              <Skeleton w="{coverSize}px" h={coverSize} radius={10} id="taste-rate-artist" />
            {/if}
            <span class="pp" class:show={started && !(isCardPlaying && app.playing)}>
              <PlayGlyph loading={isCardLoading} playing={isCardPlaying && app.playing} size={20} button={48} />
            </span>
          </button>

          <div class="info">
            <div class="top">
              {#if card.kind === "song" && card.outside}
                <span class="tag">
                  <Icon name="sparkles" size={12} color="var(--accent)" />
                  <span>{t("taste.rate.outside")}</span>
                </span>
              {:else if card.kind === "artist"}
                <span class="tag">
                  <Icon name="user" size={12} color="var(--accent)" />
                  <span>{t("taste.rate.artist")}</span>
                </span>
              {/if}
              <span class="count mono">{tf("taste.rate.count", { n: rated })}</span>
            </div>

            <div class="meta">
              {#if card.kind === "song"}
                <div class="ti">{card.track.title}</div>
                <ArtistLinks track={card.track} />
              {:else}
                <div class="ti">{card.name}</div>
                {#if card.tracks?.length}
                  <div class="songs">
                    {#each card.tracks as s, i (trackKey(s))}
                      <button type="button" class="srow" class:on={playingKey === trackKey(s)} onclick={() => playArtistSong(i)}>
                        <Icon name={playingKey === trackKey(s) && app.playing ? "volume-2" : "play"} size={12} color={playingKey === trackKey(s) ? "var(--accent)" : "var(--dim)"} />
                        <span class="trunc">{s.title}</span>
                      </button>
                    {/each}
                  </div>
                {/if}
              {/if}
            </div>

            {#if started}
              <div class="prog">
                <button
                  type="button"
                  class="bar"
                  aria-label={t("tip.play")}
                  disabled={!isCardPlaying || cardDur <= 0}
                  onclick={seekBar}
                >
                  <span class="bar-track">
                    {#if isCardLoading}
                      <span class="bar-load"></span>
                    {:else}
                      <span class="bar-fill" style:width="{cardPct}%"></span>
                    {/if}
                  </span>
                </button>
                <div class="times mono">
                  <span>{fmtTime(cardPos)}</span>
                  <span>{cardDur > 0 ? fmtTime(cardDur) : "–:––"}</span>
                </div>
              </div>
            {/if}

            <div class="foot">
              {#if !started}
                <button type="button" class="act start" onclick={start}>
                  <Icon name="play" size={16} color="#000" />
                  <span>{t("taste.rate.start")}</span>
                </button>
              {:else}
                <div class="acts">
                  <button type="button" class="act bad" onclick={bad}>
                    <Icon name="thumbs-down" size={17} />
                    <span>{card.kind === "artist" ? t("taste.rate.artist_less") : t("taste.rate.bad")}</span>
                  </button>
                  <button type="button" class="act good" onclick={good}>
                    <Icon name="thumbs-up" size={17} color="#000" />
                    <span>{card.kind === "artist" ? t("taste.rate.artist_more") : t("taste.rate.good")}</span>
                  </button>
                  <button type="button" class="act skip" onclick={skipCard}>
                    <Icon name="skip-forward" size={15} />
                    <span>{t("taste.rate.skip")}</span>
                  </button>
                </div>
              {/if}
            </div>
          </div>
        </div>
      {/key}
    </div>
  {/if}
</div>

<style>
  .rate {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
    max-width: 780px;
    width: 100%;
  }
  .intro { display: flex; flex-direction: column; gap: 4px; }
  .it { font-size: var(--lg, 18px); font-weight: 600; color: var(--text); }
  .is { font-size: var(--sm); color: var(--dim); line-height: 1.45; }
  .off { display: flex; flex-direction: column; align-items: flex-start; gap: 14px; }

  .card {
    background: var(--card);
    border-radius: 14px;
    padding: 24px;
    min-width: 0;
    overflow: hidden;
  }

  .stage {
    display: grid;
    grid-template-columns: 216px minmax(0, 1fr);
    gap: 28px;
    align-items: stretch;
    min-width: 0;
    animation: cardin .22s var(--ease) both;
  }
  .stage.dir-good { animation-name: slidegood; }
  .stage.dir-bad { animation-name: slidebad; }
  .stage.dir-skip { animation-name: cardin; }

  @keyframes cardin { from { opacity: 0; transform: translateY(8px); } to { opacity: 1; transform: none; } }
  @keyframes slidegood { from { opacity: 0; transform: translateX(18px); } to { opacity: 1; transform: none; } }
  @keyframes slidebad { from { opacity: 0; transform: translateX(-18px); } to { opacity: 1; transform: none; } }

  .cv {
    position: relative;
    border-radius: 10px;
    display: block;
    align-self: center;
    justify-self: center;
    flex: none;
  }
  .pp {
    position: absolute;
    right: 10px;
    bottom: 10px;
    width: 48px;
    height: 48px;
    border-radius: 50%;
    background: #fff;
    display: grid;
    place-items: center;
    opacity: 0;
    transform: scale(.9);
    transition: opacity .15s var(--ease), transform .15s var(--ease);
  }
  .cv:hover .pp, .pp.show { opacity: 1; transform: none; }

  .info {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 16px;
    min-width: 0;
    min-height: 216px;
  }

  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 24px;
  }
  .tag {
    height: 24px;
    padding: 0 10px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--xs);
    font-weight: 500;
    color: var(--text);
    background: rgba(255, 255, 255, .07);
  }
  .count {
    margin-left: auto;
    height: 24px;
    padding: 0 9px;
    border-radius: 6px;
    background: rgba(255, 255, 255, .05);
    display: inline-flex;
    align-items: center;
    font-size: var(--xs);
    color: var(--dim);
  }

  .meta {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .ti {
    font-size: calc(22px * var(--k));
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1.2;
    color: var(--text);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .ar {
    font-size: calc(14.5px * var(--k));
    color: var(--dim);
    max-width: 100%;
  }

  .prog {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .bar {
    width: 100%;
    padding: 6px 0;
    display: block;
    cursor: pointer;
  }
  .bar:disabled { cursor: default; }
  .bar-track {
    position: relative;
    display: block;
    width: 100%;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, .08);
    overflow: hidden;
  }
  .bar-fill {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--accent);
    transition: width .12s linear;
  }
  .bar-load {
    position: absolute;
    inset: 0;
    width: 38%;
    border-radius: 2px;
    background: var(--accent);
    opacity: .8;
    animation: barload 1.1s var(--ease) infinite;
  }
  @keyframes barload {
    0% { transform: translateX(-100%); }
    100% { transform: translateX(300%); }
  }
  .times {
    display: flex;
    justify-content: space-between;
    font-size: calc(11px * var(--k));
    color: var(--faint);
  }

  .foot {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    flex-wrap: wrap;
  }
  .act {
    height: 44px;
    padding: 0 18px;
    border-radius: 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    font-size: var(--sm);
    font-weight: 600;
    background: #202022;
    color: var(--text);
    transition: background-color .12s ease-out, transform .18s cubic-bezier(.34, 1.56, .64, 1);
  }
  .act:hover { background: #2a2a2e; }
  .act:active { transform: scale(.95); }
  .act.start {
    padding: 0 22px;
    background: var(--text);
    color: #000;
  }
  .act.start:hover { background: #e6e6e6; }
  .act.good {
    background: var(--text);
    color: #000;
  }
  .act.good:hover { background: #e6e6e6; }
  .act.skip {
    margin-left: auto;
    height: 44px;
    padding: 0 14px;
    background: transparent;
    color: var(--dim);
    font-weight: 500;
  }
  .act.skip:hover { background: rgba(255, 255, 255, .06); color: var(--text); }

  .songs {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-top: 6px;
    width: 100%;
  }
  .srow {
    height: 32px;
    padding: 0 10px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--sm);
    color: var(--dim);
    text-align: left;
    min-width: 0;
    transition: background-color .12s ease-out, color .12s ease-out;
  }
  .srow:hover { background: rgba(255, 255, 255, .06); color: var(--text); }
  .srow.on { background: rgba(255, 255, 255, .06); color: var(--text); font-weight: 500; }

  @media (hover: none) {
    .cv:hover .pp:not(.show) { opacity: 0; transform: scale(.9); }
  }

  /* Narrow desktop & phone: stacked card with balanced cover and full-width actions. */
  @media (max-width: 680px) {
    .stage {
      grid-template-columns: minmax(0, 1fr);
      gap: 14px;
    }
    .info { min-height: 0; gap: 12px; }
    .top { justify-content: center; flex-wrap: wrap; }
    .count { margin-left: 0; }
    .meta { align-items: center; text-align: center; }
    .foot { width: 100%; }
    .act.start { width: 100%; }
    .acts { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
    .act.bad { order: 1; }
    .act.good { order: 2; }
    .act.skip { order: 3; grid-column: 1 / -1; margin-left: 0; height: 36px; }
  }

  :global(html.compact) .rate { gap: 10px; max-width: none; }
  :global(html.compact) .card { padding: 16px 14px 12px; }
  :global(html.compact) .stage { grid-template-columns: minmax(0, 1fr); gap: 12px; }
  :global(html.compact) .info { min-height: 0; gap: 10px; }
  :global(html.compact) .top { justify-content: center; flex-wrap: wrap; min-height: 22px; }
  :global(html.compact) .count { margin-left: 0; height: 22px; }
  :global(html.compact) .meta { align-items: center; text-align: center; }
  :global(html.compact) .ti { font-size: calc(18px * var(--k)); }
  :global(html.compact) .ar { font-size: calc(13.5px * var(--k)); }
  :global(html.compact) .prog { gap: 3px; }
  :global(html.compact) .bar { padding: 4px 0; }
  :global(html.compact) .acts { width: 100%; display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  :global(html.compact) .act { height: 46px; padding: 0 10px; border-radius: 12px; font-size: calc(14px * var(--k)); }
  :global(html.compact) .act.start { width: 100%; }
  :global(html.compact) .act.bad { order: 1; }
  :global(html.compact) .act.good { order: 2; }
  :global(html.compact) .act.skip { order: 3; grid-column: 1 / -1; margin-left: 0; height: 36px; }
  :global(html.compact) .act.skip:active { background: rgba(255, 255, 255, .06); }
  :global(html.compact) .srow { height: 38px; }
  :global(html.compact) .off { align-items: stretch; }
</style>

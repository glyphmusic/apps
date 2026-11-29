<script lang="ts">
  // Easy Taste view: plays songs one by one and asks "good or not?".
  // "Good" only adds the song to the taste picks (onboarding_tracks), never to
  // Liked Songs. "Not for me" marks it disliked (restorable on the advanced page).
  // Every 5th card is a song from a genre the listener never plays (to learn
  // beyond the usual), every 7th an artist with a few songs ("more" / "less").
  import { onDestroy, onMount } from "svelte";
  import { backend } from "../../api/backend";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { trackKey, type ArtistPage, type DailyMix, type OnboardingCatalogResponse, type TasteProfile, type Track } from "../../api/types";
  import Button from "../../components/Button.svelte";
  import Cover from "../../components/Cover.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import Icon from "../../components/Icon.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import PlayGlyph from "../../components/PlayGlyph.svelte";

  type Card =
    | { kind: "song"; track: Track; outside: boolean }
    | { kind: "artist"; name: string; seed: Track | null; tracks: Track[] | null };

  let queue = $state<Card[]>([]);
  let idx = $state(0);
  let rated = $state(0);
  let loading = $state(true);
  let started = $state(false);
  let seekedKey = "";

  // The taste picks as saved; good songs wait in `pending` and are saved together.
  let base = { artists: [] as string[], tracks: [] as Track[], genres: [] as string[] };
  let pending: Track[] = [];
  let saveTimer: ReturnType<typeof setTimeout> | null = null;

  const card = $derived(queue[idx] ?? null);
  /** The cover: 180 on a computer, as wide as fits (up to 260) on a phone. */
  let vw = $state(typeof window !== "undefined" ? window.innerWidth : 400);
  const coverSize = $derived(app.compact ? Math.max(180, Math.min(230, Math.round(vw - 150))) : 180);
  /** The song the card plays: the song itself, or the artist's first song. */
  const cardTrack = $derived(!card ? null : card.kind === "song" ? card.track : (card.tracks?.[0] ?? card.seed));
  const cardKey = $derived(card ? (card.kind === "song" ? trackKey(card.track) : `artist:${card.name.toLowerCase()}`) : "");
  const playingKey = $derived(app.player.current ? trackKey(app.player.current) : "");
  const isCardPlaying = $derived(
    !!card && !!playingKey && (card.kind === "song" ? trackKey(card.track) === playingKey : (card.tracks ?? (card.seed ? [card.seed] : [])).some((x) => trackKey(x) === playingKey)),
  );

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

  async function build() {
    loading = true;
    idx = 0;
    const [profile, mixes, catalog] = await Promise.all([
      backend().call<TasteProfile>("taste_profile").catch(() => null),
      backend().call<DailyMix[]>("taste_mixes").catch(() => null),
      backend().call<OnboardingCatalogResponse>("taste_onboarding_catalog").catch(() => null),
    ]);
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
    const take = (tr: Track | null | undefined): tr is Track => {
      if (!tr?.title?.trim()) return false;
      const k = trackKey(tr);
      if (skip.has(k) || seen.has(k)) return false;
      seen.add(k);
      return true;
    };

    // Songs from genres the listener does not play at all (nor avoids on purpose).
    const outside: Track[] = [];
    for (const a of shuffle(catalog?.artists ?? [])) {
      if (!a.genre || known.has(low(a.name)) || mine.some((g) => sameGenre(g, a.genre)) || avoided.some((g) => sameGenre(g, a.genre))) continue;
      if (take(a.sample_track)) outside.push(a.sample_track);
    }

    // Artists to get to know: server suggestions first, then starter artists in the listener's genres.
    const artistCards: Card[] = [];
    const named = new Set<string>();
    const addArtist = (name: string, seed: Track | null) => {
      const k = low(name);
      if (!k || known.has(k) || named.has(k)) return;
      named.add(k);
      artistCards.push({ kind: "artist", name, seed, tracks: null });
    };
    for (const r of profile?.collab_recs ?? []) addArtist(r.artist, null);
    for (const a of shuffle(catalog?.artists ?? [])) if (mine.some((g) => sameGenre(g, a.genre))) addArtist(a.name, a.sample_track ?? null);

    const pool: Track[] = [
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
    queue = deck;
    loading = false;
    if (started) void playCard();
  }

  /** Loads the top songs of an artist card (once). */
  async function loadArtist(c: Extract<Card, { kind: "artist" }>) {
    if (c.tracks) return;
    const page = await backend().call<ArtistPage>("artist", { name: c.name, quiet: true }).catch(() => null);
    const list = (page?.tracks ?? []).filter((x) => x.title?.trim()).slice(0, 3);
    const i = queue.indexOf(c);
    const tracks = list.length ? list : c.seed ? [c.seed] : [];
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
  // The next two cards get their songs looked up now (and an artist card its
  // songs), so they start at once instead of loading after the tap.
  $effect(() => {
    void idx;
    for (const c of queue.slice(idx + 1, idx + 3)) {
      if (c.kind === "artist") { if (!c.tracks) void loadArtist(c); }
      else void backend().call("prefetch_hover", { track: $state.snapshot(c.track) }).catch(() => {});
    }
  });
  $effect(() => {
    const c = queue[idx + 1];
    const first = c?.kind === "artist" ? c.tracks?.[0] : null;
    if (first) void backend().call("prefetch_hover", { track: $state.snapshot(first) }).catch(() => {});
  });
  // A song that cannot play (error) or still loads after 15 s: on to the next
  // card with a short note, instead of hanging.
  $effect(() => {
    if (!started || !isCardPlaying) return;
    const key = cardKey;
    if (app.player.status === "error") { stuck(key); return; }
    if (!app.loading) return;
    const id = setTimeout(() => { if (cardKey === key && app.loading) stuck(key); }, 15000);
    return () => clearTimeout(id);
  });
  function stuck(key: string) {
    if (cardKey !== key) return;
    app.toastInfo(t("taste.rate.unplayable"));
    advance(false);
  }

  // Artist cards load their songs as soon as they are next.
  $effect(() => {
    const c = card;
    if (c?.kind === "artist" && !c.tracks) void loadArtist(c);
  });

  /** Next card; after the last one the old test song stops instead of playing on. */
  function advance(count: boolean) {
    const wasPlaying = isCardPlaying;
    if (count) rated += 1;
    idx += 1;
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
      advance(true);
      return;
    }
    const tr = card.track;
    const k = trackKey(tr);
    pending = [tr, ...pending.filter((x) => trackKey(x) !== k)];
    scheduleSave();
    advance(true);
  }

  function bad() {
    if (!card) return;
    if (card.kind === "artist") {
      void backend().call("recommend_feedback", { artist: card.name, preference: -1 }).catch(() => {});
      advance(true);
      return;
    }
    const tr = $state.snapshot(card.track) as Track;
    const k = trackKey(tr);
    const cur = app.library.disliked_tracks ?? [];
    if (!cur.includes(k)) app.library.disliked_tracks = [...cur, k];
    void backend().call("taste_dislike_track", { track: tr, disliked: true }).catch(() => {});
    advance(true);
  }

  function skipCard() {
    if (card) advance(false);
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
    void flush();
    // Leaving the page stops the test song (the rest of the app plays on as usual).
    if (started && app.playing && card && isCardPlaying) void app.pause();
  });
</script>

<svelte:window bind:innerWidth={vw} />

<div class="rate">
  <div class="intro">
    <div class="it">{t("taste.rate.title")}</div>
    <div class="is">{t("taste.rate.sub")}</div>
  </div>

  {#if loading}
    <div class="card">
      <Skeleton w="{coverSize}px" h={coverSize} radius={12} id="taste-rate" />
    </div>
  {:else if !queue.length}
    <div class="off">
      <EmptyState icon="music-2" title={t("taste.rate.empty.title")} sub={t("taste.rate.empty.sub")} />
      <Button icon="refresh-cw" onclick={() => { app.loadHome(); void build(); }}>{t("taste.rate.more")}</Button>
    </div>
  {:else if !card}
    <div class="off">
      <EmptyState icon="sparkles" title={t("taste.rate.done.title")} sub={t("taste.rate.done.sub")} />
      <Button icon="refresh-cw" onclick={() => { app.loadHome(); void build(); }}>{t("taste.rate.more")}</Button>
    </div>
  {:else}
    <div class="card">
      {#key cardKey}
        <div class="song">
          {#if card.kind === "song" && card.outside}
            <span class="tag">{t("taste.rate.outside")}</span>
          {:else if card.kind === "artist"}
            <span class="tag">{t("taste.rate.artist")}</span>
          {/if}
          <button
            type="button"
            class="cv"
            aria-label={isCardPlaying && app.playing ? t("common.pause") : t("tip.play")}
            onclick={() => (!started ? start() : isCardPlaying ? app.togglePlay() : void playCard())}
          >
            {#if cardTrack}
              <Cover track={cardTrack} size={coverSize} radius={12} />
            {:else}
              <Skeleton w="{coverSize}px" h={coverSize} radius={12} id="taste-rate-artist" />
            {/if}
            <span class="pp" class:show={!started || !(isCardPlaying && app.playing)}>
              <PlayGlyph loading={started && isCardPlaying && app.loading} playing={isCardPlaying && app.playing} size={20} button={46} />
            </span>
          </button>
          <div class="meta">
            {#if card.kind === "song"}
              <div class="ti trunc">{card.track.title}</div>
              <div class="ar trunc">{card.track.artist}</div>
            {:else}
              <div class="ti trunc">{card.name}</div>
              {#if card.tracks?.length}
                <div class="songs">
                  {#each card.tracks as s, i (trackKey(s))}
                    <button type="button" class="srow" class:on={playingKey === trackKey(s)} onclick={() => playArtistSong(i)}>
                      <Icon name={playingKey === trackKey(s) && app.playing ? "volume-2" : "play"} size={12} />
                      <span class="trunc">{s.title}</span>
                    </button>
                  {/each}
                </div>
              {/if}
            {/if}
          </div>
        </div>
      {/key}

      {#if !started}
        <Button kind="pill" icon="play" onclick={start}>{t("taste.rate.start")}</Button>
      {:else}
        <div class="acts">
          <button type="button" class="act bad" onclick={bad}>
            <Icon name="thumbs-down" size={18} />
            <span>{card.kind === "artist" ? t("taste.rate.artist_less") : t("taste.rate.bad")}</span>
          </button>
          <button type="button" class="act skip" onclick={skipCard}>
            <Icon name="skip-forward" size={16} />
            <span>{t("taste.rate.skip")}</span>
          </button>
          <button type="button" class="act good" onclick={good}>
            <Icon name="thumbs-up" size={18} />
            <span>{card.kind === "artist" ? t("taste.rate.artist_more") : t("taste.rate.good")}</span>
          </button>
        </div>
      {/if}

      <div class="count mono">{tf("taste.rate.count", { n: rated })}</div>
    </div>
  {/if}
</div>

<style>
  .rate { display: flex; flex-direction: column; gap: 16px; min-width: 0; }
  .intro { display: flex; flex-direction: column; gap: 4px; }
  .it { font-size: var(--lg, 18px); font-weight: 600; color: var(--text); }
  .is { font-size: var(--sm); color: var(--dim); }
  .off { display: flex; flex-direction: column; align-items: flex-start; gap: 14px; }
  .card {
    background: var(--card);
    border-radius: 12px;
    padding: 28px 20px 18px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 22px;
    min-width: 0;
  }
  .song { display: flex; flex-direction: column; align-items: center; gap: 14px; min-width: 0; max-width: 100%; animation: cardin .22s var(--ease) both; }
  @keyframes cardin { from { opacity: 0; transform: translateY(6px); } to { opacity: 1; transform: none; } }
  .cv { position: relative; border-radius: 12px; display: block; }
  .pp {
    position: absolute;
    right: 10px;
    bottom: 10px;
    width: 46px;
    height: 46px;
    border-radius: 50%;
    background: #fff;
    display: grid;
    place-items: center;
    opacity: 0;
    transform: scale(.9);
    transition: opacity .14s ease-out, transform .14s ease-out;
  }
  .cv:hover .pp, .pp.show { opacity: 1; transform: none; }
  .meta { display: flex; flex-direction: column; align-items: center; gap: 3px; min-width: 0; max-width: min(420px, 80vw); text-align: center; }
  .ti { font-size: var(--md); font-weight: 600; color: var(--text); max-width: 100%; }
  .ar { font-size: var(--sm); color: var(--dim); max-width: 100%; }
  .acts { display: flex; align-items: center; justify-content: center; gap: 10px; flex-wrap: wrap; }
  .act {
    height: 44px;
    padding: 0 18px;
    border-radius: 10px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: var(--sm);
    font-weight: 600;
    background: #202022;
    color: var(--text);
    transition: background-color .12s ease-out, transform .18s cubic-bezier(.34, 1.56, .64, 1);
  }
  .act:hover { background: #2a2a2e; }
  .act:active { transform: scale(.94); }
  .act.skip { height: 36px; padding: 0 14px; background: transparent; color: var(--dim); font-weight: 500; }
  .act.skip:hover { background: rgba(255, 255, 255, .06); color: var(--text); }
  .act.good { background: var(--text); color: #000; }
  .act.good:hover { background: #e6e6e6; }
  .count { font-size: var(--xs); color: var(--faint); }

  @media (hover: none) {
    .cv:hover .pp:not(.show) { opacity: 0; transform: scale(.9); }
  }
  /* Phone: big cover, Not for me / Good side by side across the card, Skip
     as a quiet row under them. */
  :global(html.compact) .rate { gap: 12px; }
  :global(html.compact) .card { padding: 18px 14px 12px; gap: 14px; }
  :global(html.compact) .song { gap: 12px; }
  :global(html.compact) .ti { font-size: calc(17px * var(--k)); }
  :global(html.compact) .ar { font-size: calc(14px * var(--k)); }
  :global(html.compact) .acts { width: 100%; display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  :global(html.compact) .act { height: 50px; justify-content: center; padding: 0 10px; border-radius: 12px; font-size: calc(14px * var(--k)); }
  :global(html.compact) .act.bad { order: 1; }
  :global(html.compact) .act.good { order: 2; }
  :global(html.compact) .act.skip { order: 3; grid-column: 1 / -1; height: 40px; }
  :global(html.compact) .act.skip:active { background: rgba(255, 255, 255, .06); }
  :global(html.compact) .card > :global(.btn.pill) { width: 100%; height: 50px; border-radius: 12px; font-size: calc(14px * var(--k)); }
  :global(html.compact) .srow { height: 40px; }
  :global(html.compact) .off { align-items: stretch; }
  .tag { height: 22px; padding: 0 10px; border-radius: 6px; display: inline-flex; align-items: center; font-size: var(--xs); color: var(--dim); background: rgba(255, 255, 255, .07); }
  .songs { display: flex; flex-direction: column; gap: 2px; margin-top: 8px; width: min(320px, 76vw); }
  .srow { height: 30px; padding: 0 10px; border-radius: 8px; display: flex; align-items: center; gap: 8px; font-size: var(--sm); color: var(--dim); text-align: left; min-width: 0; transition: background-color .12s ease-out, color .12s ease-out; }
  .srow:hover { background: rgba(255, 255, 255, .06); color: var(--text); }
  .srow.on { color: var(--text); }
</style>

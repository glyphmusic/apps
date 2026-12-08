<script lang="ts">
  // First start: instead of a tour of features, the user makes something
  // right away: welcome, with the Glyph server or fully on its own (one
  // choice for search, Taste and YouTube; details later in Settings), pick what you like (taste), your first playlist
  // (name it, tick songs), then speed (full effects or performance mode, the
  // one that suits the device is marked) and colour. When the tour ends the
  // playlist is made and opened. It follows the
  // splash on a fresh install; Settings > About opens it again
  // (`app.onboarding = true`). Arrow keys / Enter go on, Escape skips; on
  // touch screens a sideways swipe turns the page and the sheet is full
  // screen. Closing (skip, finish) fades out over 240 ms and sets
  // `app.onboarding = false`; "Bring my music" opens Settings > Transfer.
  // Card: w min(vw - 48, 640), p 20 (touch: full width, p 16), radius 18,
  // hsla(0,0,.075,.985), gap 18; stage h clamp(vh - 400, 200, 250) (touch:
  // 36 % of vh, 220..330), radius 14, white 3.5 %. Title 22 bold (24 touch),
  // body 14 / 21 white 66 % (15 / 22), min-h 63 (88). Backdrop dim 78 %.
  import { onMount } from "svelte";
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { smoothSize } from "../motion";
  import { decode, fx, revealK, revealRestart } from "../ui.svelte";
  import Icon from "../components/Icon.svelte";
  import Button from "../components/Button.svelte";
  import ModalLayer from "./ModalLayer.svelte";
  import Welcome from "../pages/onboarding/Welcome.svelte";
  import FirstPlaylistPage from "../pages/onboarding/FirstPlaylistPage.svelte";
  import ThemePage from "../pages/onboarding/ThemePage.svelte";
  import SpeedPage from "../pages/onboarding/SpeedPage.svelte";
  import TastePage from "../pages/onboarding/TastePage.svelte";
  import ServerPage from "../pages/onboarding/ServerPage.svelte";
  import ReadyPage from "../pages/onboarding/ReadyPage.svelte";
  import { easeOut, ob, resetTour } from "../pages/onboarding/anim.svelte";
  import { trackKey, type TasteProfile, type Track } from "../api/types";

  const PAGES = ["welcome", "server", "taste", "playlist", "speed", "theme", "ready"] as const;
  const CLOSE = 240;

  let page = $state(0), prev = $state(0), dir = $state(0);
  let now = $state(performance.now());
  let pageAt = $state(performance.now()), shownAt = $state<number | null>(null);
  let closing = $state(0), thenAction = $state<"none" | "migrate" | "guide">("none");
  let vw = $state(innerWidth), vh = $state(innerHeight);
  let swipe: number | null = null;
  let tasteArtists = $state<string[]>([]);
  let tasteTracks = $state<Track[]>([]);
  let tasteGenres = $state<string[]>([]);
  /** What was last sent to Taste, so a changed pick is sent again. */
  let tasteSaved = "";
  let plName = $state("");
  let plTracks = $state<Track[]>([]);
  let plMade = false;

  const still = $derived(fx.reduce);
  const touch = $derived(app.compact);
  const n = PAGES.length;
  const last = $derived(page + 1 === n);
  const titleKey = (p: number) => `onb-title-${p}`;
  const s = $derived(still ? 100 : Math.max(0, (now - pageAt) / 1000));
  const cardW = $derived(touch ? vw : Math.min(vw - 48, 640));
  const pad = $derived(touch ? 16 : 20);
  const stageW = $derived(cardW - pad * 2);
  const key = $derived(PAGES[page]);
  // One stage height for every step (the tallest, for the taste and playlist
  // pickers), so the card never grows or shrinks when you press Next.
  const stageH = $derived(touch ? Math.min(390, Math.max(260, vh * 0.45)) : Math.min(340, Math.max(245, vh - 330)));
  const open = $derived(still ? 1 : shownAt == null ? 0 : easeOut((now - shownAt) / 1000 / 0.32));
  const close = $derived(closing ? (still ? 0 : 1 - easeOut((now - closing) / CLOSE)) : 1);
  const vis = $derived(Math.min(open, close));
  const switchK = $derived(still ? 1 : easeOut(s / 0.3));
  const title = $derived(t(`onboarding.${key}.title`));

  // Runs as soon as the taste step is left (not only at the end), so Taste
  // already builds mixes and Home picks while the rest of the tour is shown.
  function commitTasteIfPicked() {
    if (!tasteArtists.length && !tasteTracks.length && !tasteGenres.length) return;
    const sig = JSON.stringify([tasteArtists, tasteTracks.map((t) => trackKey(t)), tasteGenres]);
    if (sig === tasteSaved) return;
    tasteSaved = sig;
    backend()
      .call("taste_onboarding_save", {
        artists: $state.snapshot(tasteArtists),
        tracks: $state.snapshot(tasteTracks),
        genres: $state.snapshot(tasteGenres),
        follow_artists: false,
      })
      .catch(() => {});
  }

  onMount(() => {
    resetTour(performance.now());
    backend()
      .call<TasteProfile>("taste_profile")
      .then((p) => {
        if (!p) return;
        if (!tasteArtists.length && p.onboarding_artists?.length) tasteArtists = [...p.onboarding_artists];
        if (!tasteTracks.length && p.onboarding_tracks?.length) tasteTracks = [...p.onboarding_tracks];
        if (!tasteGenres.length && p.onboarding_genres?.length) tasteGenres = [...p.onboarding_genres];
      })
      .catch(() => {});
    let raf = 0;
    const tick = () => { now = performance.now(); raf = requestAnimationFrame(tick); };
    raf = requestAnimationFrame(tick);
    const down = (e: KeyboardEvent) => {
      if (closing) return;
      const active = document.activeElement as HTMLElement | null;
      const tag = active?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA") return;
      if (e.key === "Enter" && tag === "BUTTON" && active?.closest(".stage")) return;
      const hit = () => { e.preventDefault(); e.stopImmediatePropagation(); };
      if (e.key === "ArrowRight" || e.key === "Enter") { hit(); next(); }
      else if (e.key === "ArrowLeft") { hit(); back(); }
      else if (e.key === "Escape") { hit(); escape(); }
    };
    addEventListener("keydown", down, true);
    return () => { cancelAnimationFrame(raf); removeEventListener("keydown", down, true); };
  });

  // The tour comes up once the splash is over.
  $effect(() => {
    if (!app.splash && shownAt == null) {
      const t0 = performance.now();
      shownAt = t0; pageAt = t0; ob.lyricsAt = t0;
      revealRestart(titleKey(page));
    }
  });

  // Closed: the tour is over, then what the last page asked for.
  $effect(() => {
    if (closing && now - closing >= (still ? 0 : CLOSE)) {
      const action = thenAction;
      app.onboarding = false;
      if (action === "migrate") app.openSettings("migrate");
      else if (action === "guide") app.openFeatureGuide(0);
    }
  });

  /** Makes the playlist from the playlist step (if it has songs) and opens it. */
  function makePlaylist(open: boolean) {
    if (plMade || !plTracks.length) return;
    plMade = true;
    const name = plName.trim() || t("onboarding.playlist.name_ph");
    app.createPlaylist(name, $state.snapshot(plTracks) as Track[])
      .then((id) => { if (open && id) app.openListView({ kind: "playlist", id }); })
      .catch(() => {});
  }

  /** Keeps the server step's pre-selected "With the Glyph server" choice
   *  consistent across all three parts (search, YouTube, Taste) even when the
   *  user presses Next without clicking the already-selected card. */
  function commitServerChoice() {
    if (app.platform === "web") return;
    const alone = !!app.config.providers.local_search && app.config.taste?.server_collab === false;
    if (!alone && app.config.providers.youtube_mode !== "server") {
      app.setConfig((c) => {
        c.providers.local_search = false;
        c.providers.youtube_mode = "server";
        if (!c.taste) c.taste = { enabled: true, server_collab: true, metadata_enrichment: true };
        else c.taste.server_collab = true;
      });
    }
  }

  function go(to: number) {
    if (to === page || to < 0 || to >= n || closing) return;
    if (PAGES[page] === "server" && to > page) commitServerChoice();
    if (PAGES[page] === "taste") commitTasteIfPicked();
    dir = to > page ? 1 : -1;
    prev = page; page = to; pageAt = performance.now();
    // Coming back replays the page's intro.
    revealRestart(titleKey(to));
  }
  function next() { if (last) finish("none"); else go(page + 1); }
  function back() { if (page > 0) go(page - 1); }
  /** Escape skips the tour; the phones' back gesture goes one page back. */
  function escape() { if (touch && page > 0) back(); else finish("none"); }
  function finish(action: "none" | "migrate" | "guide") {
    if (closing) return;
    commitTasteIfPicked();
    makePlaylist(action === "none");
    closing = performance.now(); thenAction = action;
    backend().call("onboarding_seen").catch(() => {});
  }

  // Phones: a sideways swipe turns the page (a swipe never finishes the tour).
  function pdown(e: PointerEvent) {
    if (!touch) return;
    if ((key === "taste" || key === "playlist") && (e.target as HTMLElement | null)?.closest(".genres, .picked-pills, .list, input, textarea")) {
      swipe = null;
      return;
    }
    swipe = e.clientX;
  }
  function pup(e: PointerEvent) {
    if (!touch || swipe == null) return;
    const d = e.clientX - swipe;
    swipe = null;
    if (d < -56 && page + 1 < n) go(page + 1);
    else if (d > 56) back();
  }
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} />

{#if !app.splash}
  {#snippet art()}
    {#if key === "welcome"}<Welcome {s} h={stageH} />
    {:else if key === "playlist"}<FirstPlaylistPage bind:name={plName} bind:picked={plTracks} artists={tasteArtists} tracks={tasteTracks} {touch} />
    {:else if key === "speed"}<SpeedPage {s} w={stageW} />
    {:else if key === "server"}<ServerPage {s} w={stageW} />
    {:else if key === "taste"}<TastePage bind:selectedArtists={tasteArtists} bind:selectedTracks={tasteTracks} bind:selectedGenres={tasteGenres} />
    {:else if key === "theme"}<ThemePage {s} {still} w={stageW} />
    {:else}<ReadyPage {s} w={stageW} onmigrate={() => finish("migrate")} onguide={() => finish("guide")} />{/if}
  {/snippet}

  {#snippet content()}

    {#key page}
      <div class="block" style:--dir={dir} class:still>
        <div class="stage" style:width="{stageW}px" style:height="{stageH}px">{@render art()}</div>
        <div class="text">
          <div class="title">{decode(title, revealK(titleKey(page), 0.5))}</div>
          <div class="body">{t(`onboarding.${key}.body`)}</div>
        </div>
      </div>
    {/key}

    <div class="foot">
      <div class="dots">
        {#each PAGES as _, i (i)}
          {@const a = i === page ? switchK : i === prev ? 1 - switchK : 0}
          <button class="dotw" aria-label={String(i + 1)} onclick={() => go(i)}>
            <span class="dot" style:width="{6 + 16 * a}px" style:background="color-mix(in srgb, var(--accent) {a * 100}%, rgba(255,255,255,.2))"></span>
          </button>
        {/each}
      </div>
      <div class="btns">
        <!-- Skip sits where Back used to be; the dots, arrow keys and a swipe still go back. -->
        {#if !last}<Button class="skip" onclick={() => finish("none")}>{t("onboarding.skip")}</Button>{/if}
        <Button kind="primary" onclick={next}>{t(last ? "onboarding.start" : "onboarding.next")}<Icon name={last ? "check" : "arrow-right"} size={14} color="rgba(0,0,0,.9)" /></Button>
      </div>
    </div>
  {/snippet}

  {#if touch}
    <div class="sheet" style:background="rgba(5,5,5,{vis})" onpointerdown={pdown} onpointerup={pup} role="presentation">
      <div class="inner" style:opacity={vis} style:padding-left="{pad}px" style:padding-right="{pad}px">{@render content()}</div>
    </div>
  {:else}
    <ModalLayer dim={0.45} blur={16} {vis} z={85} onbackdrop={() => {}}>
      <div class="card" use:smoothSize={{ axis: "y" }} style:width="{cardW}px" style:padding="{pad}px" style:opacity={vis} style:transform="translateY({16 * (1 - vis)}px)" role="dialog">{@render content()}</div>
    </ModalLayer>
  {/if}
{/if}

<style>
  .card { border-radius: 18px; background: rgba(19, 19, 19, .985); display: flex; flex-direction: column; gap: 16px; font-family: var(--font); }
  .sheet { position: fixed; inset: 0; z-index: 85; overflow: hidden; touch-action: pan-y; }
  .inner { height: 100%; display: flex; flex-direction: column; gap: 16px; font-family: var(--font); }
  .block { display: flex; flex-direction: column; gap: 16px; animation: onb-in .36s var(--ease) both; }
  .block.still { animation: none; }
  @keyframes onb-in { from { opacity: 0; transform: translateX(calc(var(--dir) * 36px)); } to { opacity: 1; transform: none; } }
  .stage { position: relative; border-radius: 14px; background: rgba(255, 255, 255, .035); overflow: hidden; max-width: 100%; }
  .text { display: flex; flex-direction: column; gap: 8px; }
  .title { font-size: calc(22px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .96); }
  /* Room for the longest text (3 lines), so the card keeps its height. */
  .body { min-height: 63px; font-size: calc(14px * var(--k)); line-height: 21px; color: rgba(255, 255, 255, .66); }
  .foot { display: flex; align-items: center; justify-content: space-between; }
  .dots { display: flex; align-items: center; }
  .dotw { padding: 8px 3px; }
  .dot { display: block; height: 6px; border-radius: 3px; }
  .btns { display: flex; align-items: center; gap: 8px; }
  /* Phones: clear of the status and navigation bars, big thumb-sized buttons
     across the bottom (Skip | Next, "Bring my music" on its own row above). */
  .sheet .inner { padding-top: calc(10px + var(--safe-top, env(safe-area-inset-top, 0px))); padding-bottom: calc(16px + var(--safe-bottom, env(safe-area-inset-bottom, 0px))); }
  .sheet .foot { margin-top: auto; flex-direction: column; gap: 14px; }
  .sheet .dotw { padding: 10px 4px; }
  .sheet .dot { height: 7px; }
  .sheet .btns { width: 100%; flex-wrap: wrap; gap: 10px; }
  .sheet .btns :global(.btn) { flex: 1; height: 52px; padding: 0 18px; border-radius: 12px; font-size: calc(15.5px * var(--k)); font-weight: 600; gap: 8px; }
  .sheet .btns :global(.btn.primary) { flex: 1.7; }
  .sheet .title { font-size: calc(26px * var(--k)); line-height: 1.15; }
  .sheet .body { min-height: 115px; font-size: calc(15.5px * var(--k)); line-height: 23px; }
</style>

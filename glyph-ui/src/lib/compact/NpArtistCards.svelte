<script lang="ts">
  // Bottom cards of the phone now-playing sheet:
  // - part="about": "About the artist" (above "Next in queue"), full-bleed
  //   main artist banner (photo as fallback, 3:2) with a smooth dark gradient
  //   scrim behind the bottom bar (picture 40, name + verified, fans /
  //   listeners and Follow).
  // - part="credits": artists first, then the people behind the recording.
  import { untrack } from "svelte";
  import { fade } from "svelte/transition";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import Icon from "../components/Icon.svelte";
  import FollowButton from "../pages/lists/FollowButton.svelte";
  import VerifiedBadge from "../pages/lists/VerifiedBadge.svelte";
  import { compactCount } from "../pages/lists/actions";
  import { app } from "../state.svelte";
  import { isArtistInfoLoading, pickArtistBanner } from "../state/artist-cache";
  import { artistLine } from "../state/track-artists.svelte";
  import { creditKey, lookupCredits, songCredits, type SongCredits } from "../api/song-credits";
  import { phone } from "./cstate.svelte";
  import CreditRow from "./CreditRow.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { primaryArtist, type Track } from "../api/types";

  let {
    track,
    onopen,
    part,
    marginTop,
  }: {
    track: Track;
    onopen: () => void;
    part: "about" | "credits";
    marginTop?: number;
  } = $props();

  const main = $derived(primaryArtist(track.artist));
  const credited = $derived({ ...track, artist: artistLine(track) });
  const songKey = $derived(creditKey(credited));
  let loaded = $state.raw<{ key: string; credits: SongCredits } | null>(null);
  const credits = $derived(loaded?.key === songKey ? loaded.credits : songCredits(credited));
  const showAll = $derived(credits.people.length > 3 || credits.people.some(p =>
    p.roles.some(role => role !== "main" && role !== "featured")));
  let card = $state<HTMLDivElement>();
  let loading = $state(false);

  // The player can stay mounted between openings. Only look up songs when
  // the user scrolls near the credits, and discard late results after a skip.
  $effect(() => {
    if (!card || !phone.npOpen || loaded?.key === songKey || app.backendState.kind === "offline" ||
        backend().kind === "demo" || (backend().kind === "tauri" &&
        !app.config.providers.enabled.includes("musicbrainz"))) return;
    const key = songKey;
    const current = untrack(() => credited);
    const abort = new AbortController();
    let timeout: number;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting || abort.signal.aborted) return;
      observer.disconnect();
      loading = true;
      timeout = window.setTimeout(() => { abort.abort(); loading = false; }, 15000);
      lookupCredits(current, abort.signal).then(result => {
        if (abort.signal.aborted || !result) return;
        loaded = { key, credits: result };
        if (phone.songCredits) phone.songCredits.credits = result;
      }).catch(() => { /* Keep the track's own credits when offline or rate limited. */ })
        .finally(() => { clearTimeout(timeout); if (!abort.signal.aborted) loading = false; });
    }, { root: card.closest('[data-part="now-playing-body"]'), rootMargin: "320px 0px" });
    observer.observe(card);
    return () => { observer.disconnect(); clearTimeout(timeout); abort.abort(); loading = false; };
  });

  // Shared reactive artist cache populated in the background as soon as a song
  // plays (and reused if the artist page was opened already).
  const key = $derived(main.trim().toLowerCase());
  const cachedPage = $derived(app.artists[key]);
  const info = $derived(cachedPage?.info ?? null);
  const infoLoading = $derived(
    isArtistInfoLoading(cachedPage, app.isArtistPreloading(main), app.hasArtistPreloadDone(main)),
  );
  $effect(() => {
    const n = main;
    if (n) app.preloadArtist(n);
  });

  // Track any broken image URLs locally so a failed banner falls back cleanly
  // to the portrait (and only then to the song cover), and a failed portrait
  // never leaves a broken <img>.
  let failedUrls = $state<string[]>([]);
  const failedSet = $derived(new Set(failedUrls));
  function markFailed(url: string) {
    if (!failedUrls.includes(url)) failedUrls = [...failedUrls, url];
  }

  // Last-resort song-cover fallback for the banner, only after the real artist
  // lookup has finished with neither usable banner nor portrait.
  const realBanner = $derived(pickArtistBanner(info, true, null, failedSet));
  let coverFallback = $state<string | null>(null);
  let coverFallbackLoading = $state(false);
  $effect(() => {
    coverFallback = null;
    coverFallbackLoading = false;
    if (part !== "about" || infoLoading || realBanner) return;
    const fallbackTrack = cachedPage?.tracks?.[0] ?? track;
    if (!fallbackTrack) return;
    let alive = true;
    coverFallbackLoading = true;
    backend().cover(fallbackTrack).then((u) => {
      if (!alive) return;
      coverFallback = u;
      coverFallbackLoading = false;
    }).catch(() => {
      if (alive) coverFallbackLoading = false;
    });
    return () => { alive = false; };
  });

  const banner = $derived(pickArtistBanner(info, infoLoading, coverFallback, failedSet));
  let bannerOk = $state<string | null>(null);
  let bannerEl: HTMLImageElement | undefined = $state();
  $effect(() => {
    const b = banner;
    if (b && bannerEl?.complete && bannerEl.naturalWidth > 0) {
      bannerOk = b;
      app.markImageWarm(b);
    }
  });
  const bannerReady = $derived(!!banner && (bannerOk === banner || app.isImageWarm(banner)));
  const showBannerSkeleton = $derived(!bannerReady && (infoLoading || coverFallbackLoading || !!banner));
  const usablePhoto = $derived([info?.photo_low, info?.photo_medium, info?.photo].find(url => url && !failedSet.has(url)) ?? null);
  const verified = $derived(info && typeof info.verified === "boolean" ? info.verified : app.isVerifiedArtist(main));
  const stats = $derived.by(() => {
    const parts: string[] = [];
    if (info?.fans && info.fans > 0) parts.push(tf("artist.fans", { n: compactCount(info.fans) }));
    else if (info?.listeners && info.listeners > 0) parts.push(tf("np.listeners", { n: compactCount(info.listeners) }));
    return parts.join(" · ");
  });

  function onPhotoError(url: string) {
    markFailed(url);
    app.dropArtistPhoto(main, url);
  }

  function open(name: string) {
    app.openArtistPage(name);
    onopen();
  }
</script>

{#if part === "about"}
  <div class="card about" transition:fade={{ duration: 180 }} style:margin-top={marginTop !== undefined ? `${marginTop}px` : undefined} onclick={() => open(main)} onkeydown={() => {}} role="button" tabindex="-1">
    {#if banner}
      <!-- Only its own opacity fade: the global blur fade repaints the big
           banner every frame, which stalled the player opening on phones. -->
      <img
        bind:this={bannerEl}
        class="bg no-fade"
        src={banner}
        alt=""
        draggable="false"
        decoding={app.isImageWarm(banner) ? "sync" : "async"}
        class:on={bannerReady}
        onload={() => { bannerOk = banner; app.markImageWarm(banner); }}
        onerror={() => { if (bannerOk === banner) bannerOk = null; markFailed(banner); }}
      />
    {/if}
    {#if showBannerSkeleton}<div class="ph" out:fade={{ duration: 220 }}><Skeleton w="100%" h="100%" radius={0} /></div>{/if}
    <div class="scrim"></div>
    <span class="tag">{t("np.about_artist")}</span>
    <div class="bar">
      {#if usablePhoto}
        <img
          class="av"
          src={usablePhoto}
          alt=""
          draggable="false"
          decoding={app.isImageWarm(usablePhoto) ? "sync" : "async"}
          onload={() => app.markImageWarm(usablePhoto)}
          onerror={() => onPhotoError(usablePhoto)}
        />
      {:else if infoLoading}
        <Skeleton w={40} h={40} radius={20} id="np-av-{key}" />
      {:else}
        <ArtistAvatar name={main} size={40} track={track} />
      {/if}
      <span class="bt">
        <span class="bn"><span class="trunc">{main}</span>{#if verified}<VerifiedBadge size={14} />{/if}</span>
        {#if stats}<span class="bs trunc">{stats}</span>{:else if infoLoading}<Skeleton w="60%" h={12} radius={4} />{/if}
      </span>
      <FollowButton name={main} h={32} pill />
    </div>
  </div>
{:else}
  <div class="card credits" bind:this={card} transition:fade={{ duration: 180 }} style:margin-top={marginTop !== undefined ? `${marginTop}px` : undefined}>
    <div class="ch">
      <b>{t("np.song_info")}</b>
      {#if showAll}
        <button onclick={() => phone.songCredits = { track: credited, credits }}>{t("artist.show_all")}</button>
      {:else if loading}
        <span class="loading" role="status">{t("common.loading")}</span>
      {/if}
    </div>
    {#each credits.people.slice(0, 3) as person (person.name)}
      <CreditRow {person} {open} preview />
    {/each}
    {#if track.album}
      <div class="alb"><Icon name="disc-3" size={15} color="rgba(255,255,255,.55)" /><span class="trunc">{track.album}</span></div>
    {/if}
  </div>
{/if}

<style>
  .card { margin-top: 16px; padding: 16px; border-radius: 12px; background: rgba(255, 255, 255, .07); display: flex; flex-direction: column; gap: 4px; }
  .ch { flex: none; min-height: 36px; display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .ch b { font-size: calc(16px * var(--k)); color: #fff; }
  .ch button { min-height: 36px; text-align: right; color: var(--accent); font-size: var(--sm); font-weight: 600; }
  .ch button:active { opacity: .7; }
  .loading { font-size: var(--sm); color: var(--dim); }
  .alb { margin-top: 4px; display: flex; align-items: center; gap: 8px; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .6); min-width: 0; }
  .about { position: relative; aspect-ratio: 3 / 2; padding: 14px 16px 16px; gap: 0; justify-content: space-between; overflow: hidden; background: #141417; }
  .about:active::after { content: ""; position: absolute; inset: 0; z-index: 2; background: rgba(255, 255, 255, .05); pointer-events: none; }
  .bg { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; opacity: 0; transition: opacity .3s ease-out; }
  .bg.on { opacity: 1; }
  .ph { position: absolute; inset: 0; }
  .scrim {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background:
      linear-gradient(to bottom, rgba(0, 0, 0, .52) 0%, transparent 28%),
      linear-gradient(
        to top,
        rgba(8, 8, 10, .92) 0%,
        rgba(8, 8, 10, .74) 24%,
        rgba(8, 8, 10, .38) 48%,
        rgba(8, 8, 10, .1) 66%,
        transparent 82%
      );
  }
  .av { flex: none; width: 40px; height: 40px; border-radius: 50%; object-fit: cover; display: block; }
  .tag { position: relative; z-index: 1; align-self: flex-start; font-size: calc(13px * var(--k)); font-weight: 700; color: #fff; }
  .bar { position: relative; z-index: 1; display: flex; align-items: center; gap: 12px; }
  .bt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .bn { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: calc(16px * var(--k)); font-weight: 700; color: #fff; }
  .bs { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .72); }
</style>

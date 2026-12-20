<script lang="ts" module>
  let activeClose: (() => void) | null = null;
  function claimHoverCard(close: () => void) {
    if (activeClose && activeClose !== close) activeClose();
    activeClose = close;
  }
  function releaseHoverCard(close: () => void) {
    if (activeClose === close) activeClose = null;
  }
</script>

<script lang="ts">
  // Inline clickable artist name that shows a flat profile preview card on hover.
  // Clicking either the name or the card opens the full artist page.
  import { tick, type Snippet } from "svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import ArtistAvatar from "./ArtistAvatar.svelte";
  import Icon from "./Icon.svelte";
  import Skeleton from "./Skeleton.svelte";
  import VerifiedBadge from "../pages/lists/VerifiedBadge.svelte";
  import FollowButton from "../pages/lists/FollowButton.svelte";
  import { compactCount, isVerified } from "../pages/lists/actions";
  import { isArtistInfoLoading } from "../state/artist-cache";
  import { app } from "../state.svelte";
  import { fx, rowEnter } from "../ui.svelte";
  import { t, tf } from "../i18n.svelte";
  import type { ArtistInfo, Track } from "../api/types";
  import { noArtist } from "../local-here.svelte";

  let {
    name,
    track = null,
    preview = true,
    delay = 150,
    trunc = false,
    asSpan = false,
    class: extraClass = "",
    oncontextmenu,
    children,
  }: {
    name: string;
    track?: Track | null;
    /** Disable hover popover (e.g. on compact/touch views). */
    preview?: boolean;
    /** Hover delay before opening the preview card (ms). */
    delay?: number;
    /** Truncate long artist names with ellipsis inside flex containers. */
    trunc?: boolean;
    /** Render as `<span role="link">` when nested inside a `<button>`. */
    asSpan?: boolean;
    class?: string;
    oncontextmenu?: (e: MouseEvent) => void;
    children?: Snippet;
  } = $props();

  const CARD_W = 288;
  const GAP = 8;
  const PAD = 12;

  let linkEl: HTMLElement | undefined = $state();
  let cardEl: HTMLDivElement | undefined = $state();
  let open = $state(false);
  let left = $state(0);
  let top = $state(0);
  let above = $state(false);
  let failedBanners = $state<string[]>([]);
  let preloading = $state(false);
  let preloadDone = $state(false);
  let openTimer: ReturnType<typeof setTimeout> | undefined;
  let closeTimer: ReturnType<typeof setTimeout> | undefined;

  const targetName = $derived(name.trim());
  const key = $derived(targetName.toLowerCase());
  const page = $derived(app.artists[key]);
  // The last info this card showed stays, even if the cache drops or
  // replaces the page meanwhile (no banner or text vanishing mid-view).
  let keptInfo = $state<ArtistInfo | null>(null);
  const info = $derived(page?.info ?? keptInfo);
  const verified = $derived(Boolean(info?.verified ?? isVerified(targetName)));
  const infoLoading = $derived(isArtistInfoLoading(page, preloading, preloadDone));
  const fans = $derived(info?.fans && info.fans > 0 ? info.fans : null);
  const totalSongs = $derived(info?.total_songs ?? (page?.tracks?.length || null));
  const tags = $derived((info?.tags ?? []).filter((g) => g.trim().length > 0).slice(0, 3));
  const bio = $derived(info?.bio?.trim() || null);
  // One broken link falls back to the next one instead of dropping the banner.
  const banner = $derived([info?.banner_medium, info?.banner_low, info?.banner].find((u) => u && !failedBanners.includes(u)) ?? null);

  const metaLine = $derived.by(() => {
    const parts: string[] = [t("artist.badge")];
    if (fans) parts.push(tf("artist.fans", { n: compactCount(fans) }));
    else if (totalSongs && totalSongs > 0) parts.push(tf("common.n_songs", { n: totalSongs }));
    return parts.join(" · ");
  });

  $effect(() => {
    void key;
    failedBanners = [];
    preloading = false;
    preloadDone = false;
    keptInfo = null;
  });

  $effect(() => {
    const i = page?.info;
    if (i) keptInfo = i;
  });

  // While the card is open its artist stays in the cache.
  $effect(() => {
    if (!open) return;
    const k = key;
    app.holdArtist(k);
    return () => app.releaseArtist(k);
  });

  function preload() {
    if (preloading) return;
    const k = key;
    preloading = true;
    void app.preloadArtist(targetName).finally(() => {
      if (key === k) {
        preloading = false;
        preloadDone = true;
      }
    });
  }

  function clearTimers() {
    clearTimeout(openTimer);
    clearTimeout(closeTimer);
  }

  function closeNow() {
    clearTimers();
    open = false;
    releaseHoverCard(closeNow);
  }

  function place() {
    if (!linkEl) return;
    const r = linkEl.getBoundingClientRect();
    const cardH = cardEl?.offsetHeight || 184;
    const vw = window.innerWidth;
    const scroll = linkEl.closest("#main-scroll")?.getBoundingClientRect();
    const bottom = scroll?.bottom ?? window.innerHeight;
    let x = r.left;
    if (x + CARD_W > vw - PAD) x = vw - CARD_W - PAD;
    if (x < PAD) x = PAD;
    const fitsBelow = r.bottom + GAP + cardH <= bottom - PAD;
    above = !fitsBelow && r.top - GAP - cardH >= PAD;
    // If neither side fits vertically, keep the artist link reachable beside the card.
    if (!fitsBelow && !above) {
      if (r.right + GAP + CARD_W <= vw - PAD) x = r.right + GAP;
      else if (r.left - GAP - CARD_W >= PAD) x = r.left - GAP - CARD_W;
    }
    const y = above ? r.top - GAP - cardH : Math.min(bottom - cardH - PAD, r.bottom + GAP);
    left = Math.round(x);
    top = Math.round(Math.max(PAD, y));
  }

  function onLinkEnter(e: PointerEvent) {
    if (!preview || app.compact || e.pointerType === "touch") return;
    clearTimeout(closeTimer);
    if (open) return;
    clearTimeout(openTimer);
    // Leaving cancels only the popup delay. ArtistState owns the download.
    preload();
    openTimer = setTimeout(async () => {
      // A transient image failure only rules out that URL for this opening.
      failedBanners = [];
      claimHoverCard(closeNow);
      open = true;
      place();
      await tick();
      place();
    }, delay);
  }

  function onLinkLeave(e: PointerEvent) {
    if (e.pointerType === "touch") return;
    clearTimeout(openTimer);
    if (!open) return;
    clearTimeout(closeTimer);
    closeTimer = setTimeout(closeNow, 130);
  }

  function onCardEnter() {
    clearTimeout(closeTimer);
  }

  function onCardLeave() {
    clearTimeout(closeTimer);
    closeTimer = setTimeout(closeNow, 130);
  }

  function openProfile(e: MouseEvent) {
    e.stopPropagation();
    closeNow();
    app.openArtistPage(targetName);
  }

  function playArtist(e: MouseEvent) {
    e.stopPropagation();
    void app.playArtist(targetName);
  }

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return {
      destroy() {
        node.remove();
      },
    };
  }

  $effect(() => {
    if (!open) return;
    const onScroll = () => closeNow();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      closeNow();
      if (!document.querySelector('[aria-modal="true"], [role="menu"]')) e.preventDefault();
    };
    const sc = document.getElementById("main-scroll");
    sc?.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", place, { passive: true });
    window.addEventListener("keydown", onKey, true);
    return () => {
      sc?.removeEventListener("scroll", onScroll);
      window.removeEventListener("resize", place);
      window.removeEventListener("keydown", onKey, true);
    };
  });

  $effect(() => {
    if (!open) return;
    void [banner, bio, tags.length, infoLoading];
    tick().then(place);
  });

  $effect(() => () => closeNow());
</script>

{#if !children && noArtist(name, track)}
  <!-- A song without an artist (local file without tags): no link. -->
{:else if asSpan}
  <span
    class="artist-link {extraClass}"
    class:trunc
    class:active={open}
    role="link"
    tabindex="0"
    bind:this={linkEl}
    onclick={openProfile}
    {oncontextmenu}
    onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); e.stopPropagation(); closeNow(); app.openArtistPage(targetName); } }}
    onpointerenter={onLinkEnter}
    onpointerleave={onLinkLeave}
  >{#if children}{@render children()}{:else}{name}{/if}</span>
{:else}
  <button
    type="button"
    onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") e.stopPropagation(); }}
    class="artist-link {extraClass}"
    class:trunc
    class:active={open}
    bind:this={linkEl}
    onclick={openProfile}
    {oncontextmenu}
    onpointerenter={onLinkEnter}
    onpointerleave={onLinkLeave}
  >{#if children}{@render children()}{:else}{name}{/if}</button>
{/if}

{#if open}
  <div
    use:portal
    bind:this={cardEl}
    class="card"
    style:left="{left}px"
    style:top="{top}px"
    style:width="{CARD_W}px"
    role="dialog"
    aria-label={targetName}
    tabindex="-1"
    onpointerenter={onCardEnter}
    onpointerleave={onCardLeave}
    onclick={openProfile}
    onkeydown={(e) => rowEnter(e, () => app.openArtistPage(targetName))}
    transition:fly={{ y: fx.reduce ? 0 : above ? 5 : -5, duration: fx.reduce ? 0 : 150, easing: cubicOut }}
  >
    {#if banner}
      <div class="banner" aria-hidden="true">
        {#key banner}
          {@const url = banner}
          <img src={url} alt="" decoding="async" onerror={() => open && banner === url && failedBanners.push(url)} />
        {/key}
        <div class="banner-fade"></div>
      </div>
    {/if}

    <div class="body" class:over-banner={!!banner}>
      <div class="head">
        <div class="av-wrap">
          <ArtistAvatar name={targetName} size={52} {track} initials />
        </div>
        <div class="id">
          <div class="name-row">
            <span class="name trunc">{targetName}</span>
            {#if verified}
              <VerifiedBadge size={14} />
            {/if}
          </div>
          <div class="meta trunc">{metaLine}</div>
        </div>
      </div>

      {#if tags.length}
        <div class="tags">
          {#each tags as tag (tag)}
            <span class="tag trunc">{tag}</span>
          {/each}
        </div>
      {/if}

      {#if bio}
        <p class="bio">{bio}</p>
      {:else if infoLoading}
        <div class="sk-lines">
          <Skeleton w="92%" h={10} radius={4} id="ah-bio-1-{key}" />
          <Skeleton w="68%" h={10} radius={4} id="ah-bio-2-{key}" />
        </div>
      {/if}

      <div class="acts">
        <button
          type="button"
          class="play"
          aria-label={t("tip.play")}
          onclick={playArtist}
        >
          <Icon name="play" size={14} color="#0c0c0e" />
        </button>
        <FollowButton name={targetName} h={32} />
      </div>
    </div>
  </div>
{/if}

<style>
  .artist-link {
    display: inline;
    padding: 0;
    margin: 0;
    color: inherit;
    font: inherit;
    line-height: inherit;
    cursor: pointer;
    transition: color .12s ease-out;
  }
  .artist-link.trunc {
    display: inline-block;
    min-width: 0;
    max-width: 100%;
    text-align: left;
  }
  .artist-link:hover,
  .artist-link:focus-visible,
  .artist-link.active {
    color: var(--text);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .card {
    position: fixed;
    z-index: 600;
    border-radius: 12px;
    background: #1b1b20;
    overflow: hidden;
    cursor: pointer;
    color: var(--text);
  }

  .banner {
    position: relative;
    width: 100%;
    height: 62px;
    overflow: hidden;
    background: #141418;
  }
  .banner img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    filter: brightness(.82);
  }
  .banner-fade {
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, rgba(27, 27, 32, .12) 0%, #1b1b20 100%);
  }

  .body {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
  }
  .body.over-banner {
    margin-top: -26px;
    padding-top: 0;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .av-wrap {
    flex: none;
    border-radius: 50%;
    background: #1b1b20;
  }
  .id {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .name {
    font-size: var(--md);
    font-weight: 700;
    color: var(--text);
    min-width: 0;
  }
  .meta {
    font-size: var(--xs);
    color: var(--dim);
  }

  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .tag {
    max-width: 120px;
    padding: 2px 8px;
    border-radius: 6px;
    background: #26262c;
    font-size: var(--xs);
    color: var(--dim);
  }

  .bio {
    margin: 0;
    font-size: var(--xs);
    line-height: 1.45;
    color: var(--dim);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .sk-lines {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 2px 0;
  }

  .acts {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 2px;
  }
  .play {
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--text);
    display: grid;
    place-items: center;
    padding-left: 2px;
    transition: transform .14s var(--ease), background-color .12s ease-out;
  }
  .play:hover {
    transform: scale(1.05);
  }
  .play:active {
    transform: scale(.95);
  }
</style>

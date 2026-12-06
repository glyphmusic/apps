<script lang="ts">
  // Liked songs by one artist: Playlist-style top gradient hero matching
  // ListView's liked view (accent wash, compact 3-line header, unified
  // play/shuffle/filter/sort action bar, and full-width song table).
  import { tick } from "svelte";
  import ArtistAvatar from "../../components/ArtistAvatar.svelte";
  import ArtistHoverLink from "../../components/ArtistHoverLink.svelte";
  import SongRow from "../../components/SongRow.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import Button from "../../components/Button.svelte";
  import Icon from "../../components/Icon.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import SwapText from "../../components/SwapText.svelte";
  import SearchToggle from "../../components/SearchToggle.svelte";
  import RoundPlay from "./RoundPlay.svelte";
  import { app } from "../../state.svelte";
  import { backend } from "../../api/backend";
  import { paletteFromImage, type Rgb } from "../../glow";
  import {
    clearPlaylistScroll,
    playlistScroll,
    registerListNav,
    scrollDomRowIntoView,
    scrollDomRowToCenter,
    triggerPlayingFlash,
  } from "../../state/list-nav.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { listMeta } from "../../fmt";
  import { fuzzyMatchText } from "../../fuzzy";
  import { fx, ink, tip } from "../../ui.svelte";
  import { listSort, listSortDir, playListTracks, playingFrom, removeShown, setListSort, shownTracks, toggleListShuffle } from "./actions";
  import { trackKey, type ListKey } from "../../api/types";

  let { artist }: { artist: string } = $props();
  const l = $derived<ListKey>({ kind: "artist_liked", artist });
  const tracks = $derived(shownTracks(l));
  const sort = $derived(listSort(l));
  const dir = $derived(listSortDir(l));
  const total = $derived(tracks.reduce((s, x) => s + (x.duration_ms ?? 0), 0));

  let lbaW = $state(900);
  const narrow = $derived(lbaW < 540);
  const coverSize = $derived(lbaW >= 740 ? 180 : 144);
  const heroTitleSize = $derived(
    narrow ? "calc(24px * var(--k))"
    : lbaW < 740 ? "calc(clamp(24px, 3.6vw, 32px) * var(--k))"
    : "calc(clamp(28px, 3.4vw, 42px) * var(--k))",
  );

  // Artist photo tint for the hero background, falling back to the first liked track's cover.
  let fetchedTint = $state<{ key: string; rgb: Rgb } | null>(null);
  const artistPhotoUrl = $derived(app.artistPhoto(artist));
  const tintKey = $derived(artistPhotoUrl ? `url:${artistPhotoUrl}` : (tracks[0] ? trackKey(tracks[0]) : ""));
  const tint = $derived<Rgb | null>(tintKey && fetchedTint?.key === tintKey ? fetchedTint.rgb : null);
  $effect(() => {
    const key = tintKey;
    if (!key) return;
    let alive = true;
    const applyFromUrl = async (url: string | null) => {
      if (!alive || !url) return;
      const pal = await paletteFromImage(url);
      if (!alive || !pal) return;
      const c = pal[1] ?? pal[0];
      const maxC = Math.max(c[0], c[1], c[2], 0.01);
      const cap = maxC > 0.72 ? 0.72 / maxC : 1;
      fetchedTint = { key, rgb: [c[0] * cap, c[1] * cap, c[2] * cap] };
    };
    if (artistPhotoUrl) void applyFromUrl(artistPhotoUrl);
    else if (tracks[0]) backend().cover(tracks[0]).then(applyFromUrl);
    return () => { alive = false; };
  });
  const heroTintWash = $derived.by(() => {
    if (!tint) return "";
    const [r, g, b] = tint.map((v) => Math.round(v * 255));
    return `linear-gradient(180deg, rgba(${r}, ${g}, ${b}, .34) 0%, rgba(${r}, ${g}, ${b}, .12) 58%, rgba(${r}, ${g}, ${b}, 0) 100%)`;
  });

  let searchOpen = $state(false);
  let filterQ = $state("");
  const q = $derived(filterQ.trim());
  function clearSearch(close = true) {
    filterQ = "";
    if (close) searchOpen = false;
  }

  const filtered = $derived.by(() => {
    if (!q) return tracks.map((track, idx) => ({ track, idx }));
    const out: { track: typeof tracks[number]; idx: number }[] = [];
    for (let i = 0; i < tracks.length; i++) {
      const tr = tracks[i];
      if (fuzzyMatchText(`${tr.title} ${tr.artist} ${tr.album ?? ""}`, q)) out.push({ track: tr, idx: i });
    }
    return out;
  });
  const visibleTracks = $derived(q ? filtered.map((e) => e.track) : tracks);
  const here = $derived(visibleTracks.length > 0 && playingFrom(visibleTracks));
  function play() { playListTracks(visibleTracks, app.listTitle(l), here); }

  const sortLabel = $derived.by(() => {
    switch (sort) {
      case "title": return t("sort.by_title");
      case "artist": return t("sort.by_artist");
      case "album": return t("sort.by_album");
      case "duration": return t("sort.by_length");
      default: return t("sort.added");
    }
  });
  function sortMenu(e: PointerEvent) {
    e.stopPropagation();
    app.controlMenu = { menu: "sort", x: e.clientX, y: e.clientY };
  }
  function cycleTitleSort() {
    if (sort !== "title" && sort !== "artist") setListSort(l, "title", "asc");
    else if (sort === "title" && dir === "asc") setListSort(l, "title", "desc");
    else if (sort === "title") setListSort(l, "artist", "asc");
    else if (dir === "asc") setListSort(l, "artist", "desc");
    else setListSort(l, "custom", "asc");
  }
  let rowsEl: HTMLDivElement | undefined = $state();
  const playingRowIndex = $derived.by(() => (
    app.player.current ? filtered.findIndex((e) => app.isCurrent(e.track)) : -1
  ));
  const playingUnfilteredIndex = $derived.by(() => (
    app.player.current ? tracks.findIndex((tr) => app.isCurrent(tr)) : -1
  ));
  const hasPlayingInList = $derived(playingRowIndex >= 0 || playingUnfilteredIndex >= 0);

  async function scrollToPlaying() {
    const ck = app.currentKey;
    if (!ck || !hasPlayingInList) return;
    let idx = playingRowIndex;
    if (idx < 0 && q) {
      clearSearch(true);
      await tick();
      idx = playingUnfilteredIndex;
    }
    if (idx < 0) return;
    app.selectedRow = idx;
    scrollDomRowToCenter(rowsEl, idx, { topInset: 64, bottomInset: 36, smooth: !fx.reduce && !fx.still });
    triggerPlayingFlash(ck);
  }

  $effect(() => {
    void [hasPlayingInList, playingRowIndex, tracks.length, lbaW, q];
    const syncMarker = () => {
      playlistScroll.hasPlaying = hasPlayingInList;
      playlistScroll.jump = hasPlayingInList ? scrollToPlaying : null;
      const sc = document.getElementById("main-scroll");
      const rowEl = playingRowIndex >= 0 ? rowsEl?.querySelector<HTMLElement>(`[data-nav-row="${playingRowIndex}"]`) : null;
      if (sc && rowEl && sc.scrollHeight > sc.clientHeight + 1) {
        const top = rowEl.getBoundingClientRect().top - sc.getBoundingClientRect().top + sc.scrollTop;
        playlistScroll.marker = Math.min(1, Math.max(0, (top + (rowEl.offsetHeight || 56) / 2) / sc.scrollHeight));
      } else {
        playlistScroll.marker = null;
      }
    };
    syncMarker();
    const raf = requestAnimationFrame(syncMarker);
    return () => {
      cancelAnimationFrame(raf);
      clearPlaylistScroll();
    };
  });

  $effect(() => {
    return registerListNav({
      count: () => visibleTracks.length,
      play: (i) => {
        const tr = visibleTracks[i];
        if (tr && app.allowed(tr)) app.play(visibleTracks, i, app.listTitle(l));
      },
      remove: (i) => {
        const entry = filtered[i];
        if (entry) removeShown(l, entry.idx);
      },
      scrollTo: (i) => scrollDomRowIntoView(rowsEl, i),
    });
  });

  function toggleColSort(next: "album" | "duration") {
    if (sort !== next) setListSort(l, next, "asc");
    else if (dir === "asc") setListSort(l, next, "desc");
    else setListSort(l, "custom", "asc");
  }
</script>

{#snippet sortArrow(d: "asc" | "desc")}
  <svg class="sarr" width="9" height="6" viewBox="0 0 9 6" aria-hidden="true">
    {#if d === "asc"}<polygon points="4.5,0.5 8.5,5.5 0.5,5.5" />{:else}<polygon points="0.5,0.5 8.5,0.5 4.5,5.5" />{/if}
  </svg>
{/snippet}

<div class="lba" class:narrow bind:clientWidth={lbaW}>
  <header class="hero">
    {#if app.config.ui.list_glow !== false}
      <div class="hero-bg hero-base" class:off={!!tint} data-part="list-glow" aria-hidden="true"></div>
      <div class="hero-bg hero-tint" class:on={!!tint} data-part="list-glow" style:background={heroTintWash || undefined} aria-hidden="true"></div>
    {/if}
    <div class="hero-main" class:narrow>
      <button
        type="button"
        class="art"
        style:width="{coverSize}px"
        style:height="{coverSize}px"
        onclick={() => app.openArtistPage(artist)}
        aria-label={artist}
      >
        <ArtistAvatar name={artist} size={coverSize} track={tracks[0] ?? null} />
        <span class="art-badge" aria-hidden="true">
          <Icon name="heart-fill" size={narrow ? 14 : 16} color="#0a0a0a" />
        </span>
      </button>
      <div class="info">
        <span class="kind" use:ink>
          <Icon name="heart-fill" size={12} color="var(--accent)" />
          <span>{t("library.liked")}</span>
        </span>
        <h1 class="title" style:font-size={heroTitleSize}>
          <ArtistHoverLink name={artist} track={tracks[0] ?? null} delay={180} />
        </h1>
        <div class="sub">
          <span class="meta" use:ink>{listMeta(tracks.length, total, t("search.kind.song"), tf("common.n_songs", { n: tracks.length }))}</span>
        </div>
      </div>
    </div>

    <div class="acts">
      <div class="acts-l">
        {#if tracks.length}
          <RoundPlay size={48} playing={here && app.playing} loading={here && app.loading} onclick={play} />
          <IconButton name="shuffle" size={19} box={38} label={t("tip.shuffle")} color={app.player.shuffle ? "var(--accent)" : undefined} pressed={app.player.shuffle} onclick={() => toggleListShuffle(visibleTracks, app.listTitle(l), here)} />
        {/if}
      </div>
      <div class="acts-r">
        {#if tracks.length}
          <SearchToggle bind:value={filterQ} bind:open={searchOpen} placeholder={t("add.search")} {narrow} />
          <button type="button" class="sort-btn" class:on={sort !== "custom"} use:tip={t("tip.arrow-up-down")} onpointerdown={sortMenu}>
            {#if lbaW >= 440}<SwapText text={sortLabel} />{/if}
            {#if sort !== "custom"}{@render sortArrow(dir)}{/if}
            <Icon name="arrow-up-down" size={15} />
          </button>
        {/if}
      </div>
    </div>
  </header>

  {#if !tracks.length}
    <div class="body-pad"><EmptyState title={t("library.liked.empty")} sub={t("library.liked.empty.sub")} /></div>
  {:else if !filtered.length}
    <div class="body-pad">
      <EmptyState icon="search" title={t("search.none.title")} sub={t("local.none.sub")}>
        <Button onclick={() => clearSearch(true)}>{t("lyrics.timing.reset")}</Button>
      </EmptyState>
    </div>
  {:else}
    {@const titleActive = sort === "title" || sort === "artist"}
    <div class="colhead">
      <button type="button" class="ch ch-num" onclick={() => setListSort(l, "custom", "asc")}>#</button>
      <button type="button" class="ch ch-title" class:on={titleActive} onclick={cycleTitleSort}>
        <span>{sort === "artist" ? t("sort.by_artist") : t("sort.by_title")}</span>
        {#if titleActive}{@render sortArrow(dir)}{/if}
      </button>
      <button type="button" class="ch ch-al" class:on={sort === "album"} onclick={() => toggleColSort("album")}>
        <span>{t("sort.by_album")}</span>
        {#if sort === "album"}{@render sortArrow(dir)}{/if}
      </button>
      <span class="ch-like"></span>
      <button type="button" class="ch ch-du" class:on={sort === "duration"} aria-label={t("sort.by_length")} onclick={() => toggleColSort("duration")}>
        <Icon name="clock" size={14} />
        {#if sort === "duration"}{@render sortArrow(dir)}{/if}
      </button>
      <span class="ch-more"></span>
    </div>
    <div class="rows" bind:this={rowsEl}>
      {#each filtered as entry, i (i)}
        <SongRow tracks={visibleTracks} index={i} fromIndex={entry.idx} number={entry.idx + 1} from={l} context={app.listTitle(l)} selected={app.selectedRow === i} />
      {/each}
    </div>
  {/if}
</div>

<style>
  .lba { display: flex; flex-direction: column; min-width: 0; padding-bottom: 20px; }

  .hero { position: relative; isolation: isolate; margin: -12px calc(-1 * var(--page-x)) 0; padding: 20px var(--page-x) 16px; border-radius: 14px 14px 0 0; display: flex; flex-direction: column; gap: 18px; }
  .hero-bg { position: absolute; inset: 0; border-radius: inherit; pointer-events: none; z-index: 0; transition: opacity .42s ease-out; }
  .hero-base { background: linear-gradient(180deg, rgba(var(--accent-rgb), .24) 0%, rgba(var(--accent-rgb), .08) 58%, rgba(var(--accent-rgb), 0) 100%); }
  .hero-base.off { opacity: 0; }
  .hero-tint { opacity: 0; }
  .hero-tint.on { opacity: 1; }
  .hero-main { position: relative; z-index: 1; display: flex; align-items: flex-end; gap: 22px; min-width: 0; }
  .hero-main.narrow { flex-direction: column; align-items: flex-start; gap: 14px; }
  .art { position: relative; flex: none; display: block; border-radius: 50%; transition: transform .14s var(--ease); }
  .art:hover { transform: scale(1.02); }
  .art:active { transform: scale(.98); }
  .art-badge { position: absolute; right: 4px; bottom: 4px; width: 34px; height: 34px; border-radius: 50%; background: var(--accent); border: 3px solid var(--bg); display: grid; place-items: center; }
  .hero-main.narrow .art-badge { width: 30px; height: 30px; right: 2px; bottom: 2px; }
  .info { flex: 1; display: flex; flex-direction: column; gap: 6px; min-width: 0; padding-bottom: 2px; }
  .kind { display: inline-flex; align-items: center; gap: 6px; font-size: var(--sm); font-weight: 500; line-height: 18px; color: var(--dim); }
  .title { margin: 0; font-weight: 700; line-height: 1.12; letter-spacing: -.02em; color: var(--text); }
  .sub { display: flex; align-items: center; gap: 8px; min-height: 20px; font-size: var(--sm); color: var(--faint); }
  .meta { font-size: var(--sm); color: var(--faint); }

  .acts { position: relative; z-index: 1; display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; min-height: 50px; padding-top: 2px; min-width: 0; }
  .acts-l { display: flex; align-items: center; gap: 8px; }
  .acts-r { display: flex; align-items: center; gap: 8px; margin-left: auto; min-width: 0; }
  .sort-btn { flex: none; display: inline-flex; align-items: center; gap: 7px; height: 32px; padding: 0 10px; border-radius: 8px; font-size: var(--sm); color: var(--dim); transition: background-color .12s ease-out, color .12s; }
  .sort-btn:hover { background: var(--hover); color: var(--text); }
  .sort-btn.on { color: var(--accent); background: rgba(var(--accent-rgb), .12); }

  .colhead { margin-top: 6px; container-type: inline-size; display: flex; align-items: center; gap: 14px; height: 34px; padding: 0 10px; border-bottom: 1px solid rgba(255, 255, 255, .08); font-size: calc(12px * var(--k)); font-weight: 500; color: var(--faint); }
  .ch { display: inline-flex; align-items: center; gap: 6px; text-align: left; color: inherit; transition: color .12s; white-space: nowrap; }
  button.ch:hover, button.ch.on { color: var(--text); }
  .sarr { flex: none; fill: var(--accent); }
  .ch-num { flex: none; width: 26px; justify-content: center; text-align: center; }
  .ch-title { flex: 1; min-width: 0; }
  .ch-al { flex: 0 1 200px; width: 200px; min-width: 0; }
  @container (max-width: 699px) { .ch-al { display: none; } }
  .ch-like { flex: none; width: 29px; }
  .ch-du { flex: none; width: 40px; padding-left: 6px; gap: 4px; }
  .ch-more { flex: none; width: 28px; }
  @container (max-width: 360px) { .ch-num { width: 20px; } .ch-du { display: none; } }
  .rows { display: flex; flex-direction: column; padding-top: 4px; }
  .rows > :global(*) { content-visibility: auto; contain-intrinsic-size: auto 56px; }
  .body-pad { padding-top: 12px; }
</style>

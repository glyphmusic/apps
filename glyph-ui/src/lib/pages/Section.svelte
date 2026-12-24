<script lang="ts" module>
  import type { Rgb } from "../glow";
  const tintCache = new Map<string, Rgb>();
  function rememberTint(key: string, rgb: Rgb) {
    if (tintCache.size > 128) {
      const first = tintCache.keys().next().value;
      if (first !== undefined) tintCache.delete(first);
    }
    tintCache.set(key, rgb);
  }
</script>

<script lang="ts">
  import { artistLine } from "../state/track-artists.svelte";
  // Playlist-style hero + full-width song table for Mixes (Daily Mixes, theme
  // mixes like "Chill Mix") and Home "Show all" sections. Matches ListView's
  // top gradient wash, mosaic artwork, compact 3-line header (kind / title /
  // single metadata line), unified action bar, sticky scroll bar, and SongRow table.
  import { tick } from "svelte";
  import { fade, fly, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import ArtistHoverLink from "../components/ArtistHoverLink.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import MixCover from "../brand/MixCover.svelte";
  import IconButton from "../components/IconButton.svelte";
  import SearchToggle from "../components/SearchToggle.svelte";
  import Cover from "../components/Cover.svelte";
  import { artworkTier } from "../components/artwork";
  import SongRow from "../components/SongRow.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import VirtualRows from "../components/VirtualRows.svelte";
  import RoundPlay from "./lists/RoundPlay.svelte";
  import { playListTracks, toggleListShuffle } from "./lists/actions";
  import { app } from "../state.svelte";
  import {
    clearPlaylistScroll,
    playlistScroll,
    registerListNav,
    scrollVirtualRowIntoView,
    scrollVirtualRowToCenter,
    triggerPlayingFlash,
  } from "../state/list-nav.svelte";
  import { backend } from "../api/backend";
  import { paletteFromImage } from "../glow";
  import { cornerPx } from "../corners";
  import { asciiCoverSrc } from "../ascii-cover.svelte";
  import { listMeta } from "../fmt";
  import { textMatcher } from "../fuzzy";
  import { fx, ink, pageChrome } from "../ui.svelte";
  import { t, tf } from "../i18n.svelte";
  import { primaryArtist, trackKey } from "../api/types";
  import { parseSectionSubtitle } from "./section-subtitle";

  const PITCH = 56;
  const PIN_H = 56;

  import ListCover from "../components/ListCover.svelte";
  import { editRule, ruleTracks, smart } from "../smart-library.svelte";
  const rule = $derived(app.section?.smartRule ? smart.rules.find((r) => r.id === app.section?.smartRule) : null);
  const section = $derived(rule && app.section ? { ...app.section, title: rule.name } : app.section ?? { title: "", icon: "music-2", tracks: [] });
  const tracks = $derived(rule ? ruleTracks(rule) : section.tracks);
  const has = $derived(tracks.length > 0);
  const total = $derived(tracks.reduce((s, x) => s + (x.duration_ms ?? 0), 0));

  let svW = $state(900);
  const narrow = $derived(svW < 540);
  const coverSize = $derived(svW >= 740 ? 180 : 144);
  const showAlbumCol = $derived(svW >= 700);
  const heroTitleSize = $derived(
    narrow ? "calc(24px * var(--k))"
    : svW < 740 ? "calc(clamp(24px, 3.6vw, 32px) * var(--k))"
    : "calc(clamp(28px, 3.4vw, 42px) * var(--k))",
  );

  // Up to 4 distinct cover URLs for the 2x2 mosaic hero cover (mirrors ListCover).
  let mosaicUrls = $state<string[]>([]);
  const artSig = $derived(tracks.slice(0, 10).map(trackKey).join("|"));
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  // Picture size per tile, see ListCover.
  const quarterTier = $derived(artworkTier(coverSize / 2));
  const tallTier = $derived(artworkTier(coverSize));
  $effect(() => {
    void app.coverGeneration;
    void artSig;
    const ds = dataSaver;
    const ts = tracks.slice(0, 12);
    if (ts.length < 2 || rule || section.mix) { mosaicUrls = []; return; }
    const tiers = [tallTier, quarterTier];
    let alive = true;
    const ac = new AbortController();
    const b = backend();
    (async () => {
      const lowOut: string[] = [];
      const lowTracks: typeof ts = [];
      const addLow = (tr: (typeof ts)[number], u: string | null) => {
        if (!alive || !u || lowOut.includes(u) || lowOut.length >= 4) return;
        lowOut.push(u);
        lowTracks.push(tr);
        if (lowOut.length >= 2) mosaicUrls = [...lowOut];
      };
      const askLow = (tr: (typeof ts)[number]) => (b.coverLow ? b.coverLow(tr, ac.signal) : b.cover(tr, ac.signal));
      const first = await Promise.all(ts.slice(0, 4).map(askLow));
      if (!alive) return;
      first.forEach((u, i) => addLow(ts[i], u));
      for (const tr of ts.slice(4)) {
        if (!alive || lowOut.length >= 4) break;
        addLow(tr, await askLow(tr));
      }
      if (alive && lowOut.length < 2) { mosaicUrls = []; return; }
      const tier = tiers[lowOut.length >= 4 ? 1 : 0];
      if (ds || tier === "low") return;
      const upgraded = [...lowOut];
      if (b.coverMedium) {
        await Promise.all(
          lowTracks.map(async (tr, idx) => {
            const med = await b.coverMedium!(tr, ac.signal).catch(() => null);
            if (!alive || !med || med === upgraded[idx]) return;
            upgraded[idx] = med;
            mosaicUrls = [...upgraded];
          }),
        );
      }
      if (!b.coverHigh || (tier === "med" && b.coverMedium)) return;
      await Promise.all(
        lowTracks.map(async (tr, idx) => {
          const high = await b.coverHigh!(tr, ac.signal).catch(() => null);
          if (!alive || !high || high === upgraded[idx]) return;
          upgraded[idx] = high;
          mosaicUrls = [...upgraded];
        }),
      );
    })();
    return () => { alive = false; ac.abort(); };
  });

  // Cover-derived hero gradient tint, cached by first track key.
  let fetchedTint = $state<{ key: string; rgb: Rgb } | null>(null);
  const firstTrack = $derived(tracks[0] ?? null);
  const firstArtKey = $derived(firstTrack ? trackKey(firstTrack) : "");
  const tint = $derived.by<Rgb | null>(() => {
    if (section.mix) return null;
    if (!firstArtKey) return null;
    const hit = tintCache.get(firstArtKey);
    if (hit) return hit;
    return fetchedTint?.key === firstArtKey ? fetchedTint.rgb : null;
  });
  $effect(() => {
    const key = firstArtKey;
    const tr = firstTrack;
    if (!key || !tr || tintCache.has(key)) return;
    let alive = true;
    backend().cover(tr).then(async (url) => {
      if (!alive || !url) return;
      const pal = await paletteFromImage(url);
      if (!alive || !pal) return;
      const c = pal[1] ?? pal[0];
      const maxC = Math.max(c[0], c[1], c[2], 0.01);
      const cap = maxC > 0.72 ? 0.72 / maxC : 1;
      const next: Rgb = [c[0] * cap, c[1] * cap, c[2] * cap];
      rememberTint(key, next);
      fetchedTint = { key, rgb: next };
    });
    return () => { alive = false; };
  });

  const heroBaseWash = $derived.by(() => {
    if (section.accentHue != null) {
      const h = Math.round(section.accentHue);
      return `linear-gradient(180deg, hsla(${h}, 54%, 44%, .30) 0%, hsla(${h}, 54%, 44%, .10) 58%, hsla(${h}, 54%, 44%, 0) 100%)`;
    }
    return "linear-gradient(180deg, rgba(255, 255, 255, .08) 0%, rgba(255, 255, 255, .025) 58%, rgba(255, 255, 255, 0) 100%)";
  });
  const heroTintWash = $derived.by(() => {
    if (!tint) return "";
    const [r, g, b] = tint.map((v) => Math.round(v * 255));
    return `linear-gradient(180deg, rgba(${r}, ${g}, ${b}, .34) 0%, rgba(${r}, ${g}, ${b}, .12) 58%, rgba(${r}, ${g}, ${b}, 0) 100%)`;
  });
  const pinBg = $derived.by(() => {
    if (tint) {
      const [r, g, b] = tint.map((v) => Math.round(14 + v * 46));
      return `rgb(${r}, ${g}, ${b})`;
    }
    if (section.accentHue != null) {
      return `hsl(${Math.round(section.accentHue)}, 28%, 14%)`;
    }
    return "#141417";
  });

  // Compact 3-line header: kind ("Made for you" / tag) -> big title -> single metadata line.
  const kindLine = $derived(section.by || section.tags?.[0] || t("list.kind.playlist"));
  const subSegments = $derived(parseSectionSubtitle(section.subtitle, section.title, tracks));
  function trackForArtist(artistName: string) {
    const k = artistName.trim().toLowerCase();
    return tracks.find((tr) => primaryArtist(tr.artist).trim().toLowerCase() === k) ?? null;
  }

  // Inline fuzzy filter inside the section
  let searchOpen = $state(false);
  let filterQ = $state("");
  const q = $derived(filterQ.trim());
  $effect(() => { void section.title; filterQ = ""; searchOpen = false; });
  function clearSearch(close = true) {
    filterQ = "";
    if (close) searchOpen = false;
  }

  const filteredTracks = $derived.by(() => {
    if (!q) return tracks.map((track, idx) => ({ track, idx }));
    const matches = textMatcher(q);
    const out: { track: typeof tracks[number]; idx: number }[] = [];
    for (let i = 0; i < tracks.length; i++) {
      const tr = tracks[i];
      if (matches(`${tr.title} ${artistLine(tr)} ${tr.album ?? ""}`)) out.push({ track: tr, idx: i });
    }
    return out;
  });
  const visibleTracks = $derived(q ? filteredTracks.map((e) => e.track) : tracks);

  const here = $derived.by(() => {
    const c = app.currentKey;
    return !!c && visibleTracks.some((x) => trackKey(x) === c) && (app.queue.context == null || app.queue.context === section.title);
  });
  function playAll() {
    playListTracks(visibleTracks, section.title, here);
  }
  // Saving again removes the copy, but only while it is unchanged.
  const savedCopy = $derived(!!app.savedMixPlaylist(section.title, tracks));
  const saveAsPlaylist = () => app.toggleMixPlaylist(section.title, tracks, section.mix);

  // Sticky compact bar + column header on scroll
  let actsEl: HTMLDivElement | undefined = $state();
  let colHeadEl: HTMLDivElement | undefined = $state();
  let listEl: HTMLDivElement | undefined = $state();
  let stuck = $state(false);
  let stuckCols = $state(false);
  function syncScroll() {
    const sc = document.getElementById("main-scroll");
    if (!sc || !actsEl || !has) { stuck = false; stuckCols = false; return; }
    const st = sc.getBoundingClientRect().top;
    const nextStuck = actsEl.getBoundingClientRect().bottom <= st + 6;
    stuck = nextStuck;
    stuckCols = nextStuck && !!colHeadEl && colHeadEl.getBoundingClientRect().top <= st + PIN_H;
  }
  $effect(() => {
    const sc = document.getElementById("main-scroll");
    if (!sc) return;
    sc.addEventListener("scroll", syncScroll, { passive: true });
    addEventListener("resize", syncScroll);
    return () => {
      sc.removeEventListener("scroll", syncScroll);
      removeEventListener("resize", syncScroll);
      pageChrome.stickyTop = false;
    };
  });
  $effect(() => { void [tracks.length, q, svW]; tick().then(syncScroll); });
  $effect(() => { pageChrome.stickyTop = stuck; });

  const playingRowIndex = $derived.by(() => (
    app.player.current ? filteredTracks.findIndex((e) => app.isCurrent(e.track)) : -1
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
    scrollVirtualRowToCenter(listEl, idx, PITCH, {
      topInset: 104,
      bottomInset: 36,
      smooth: !fx.reduce && !fx.still,
    });
    triggerPlayingFlash(ck);
  }

  $effect(() => {
    void [hasPlayingInList, playingRowIndex, tracks.length, svW, q];
    const syncMarker = () => {
      playlistScroll.hasPlaying = hasPlayingInList;
      playlistScroll.jump = hasPlayingInList ? scrollToPlaying : null;
    };
    syncMarker();
    const raf = requestAnimationFrame(syncMarker);
    const sc = document.getElementById("main-scroll");
    const ro = sc && typeof ResizeObserver !== "undefined" ? new ResizeObserver(syncMarker) : null;
    if (sc && ro) ro.observe(sc);
    if (listEl && ro) ro.observe(listEl);
    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
      clearPlaylistScroll();
    };
  });

  $effect(() => {
    return registerListNav({
      count: () => visibleTracks.length,
      play: (i) => {
        const tr = visibleTracks[i];
        if (tr && app.allowed(tr)) app.play(visibleTracks, i, section.title);
      },
      scrollTo: (i) => scrollVirtualRowIntoView(listEl, i, PITCH),
    });
  });

  const radius = $derived(Math.min(12, Math.max(8, coverSize * 0.06)));
</script>

{#snippet colHead(pinned: boolean)}
  <div class="colhead" class:pinned class:hidden={!pinned && stuckCols}>
    <span class="ch ch-num">#</span>
    <span class="ch ch-title"><span>{t("sort.by_title")}</span></span>
    {#if showAlbumCol}<span class="ch ch-al"><span>{t("sort.by_album")}</span></span>{/if}
    <span class="ch-like"></span>
    <span class="ch ch-du"><Icon name="clock" size={14} /></span>
    <span class="ch-more"></span>
  </div>
{/snippet}

<div class="sv" class:narrow bind:clientWidth={svW}>
  {#if stuck}
    <div class="pin-anchor" out:fly={{ y: -6, duration: 140, easing: cubicOut }}>
      <div class="pin-bar" style:background={pinBg}>
        <div class="pin-top">
          {#if has}<RoundPlay size={36} playing={here && app.playing} loading={here && app.loading} onclick={playAll} />{/if}
          <span class="pin-title trunc">{section.title}</span>
          <span class="flex1"></span>
          {#if q}
            <button class="pin-chip" transition:fade={{ duration: 140 }} onclick={() => clearSearch(true)}>
              <span class="trunc">{filterQ}</span>
              <Icon name="x" size={12} />
            </button>
          {/if}
        </div>
        {#if stuckCols}
          <div class="pin-cols" transition:slide={{ duration: 140 }}>{@render colHead(true)}</div>
        {/if}
      </div>
    </div>
  {/if}

  <header class="hero">
    {#if app.config.ui.list_glow !== false}
    <div data-part="list-glow" class="hero-bg hero-base" class:off={!!tint} style:background={heroBaseWash} aria-hidden="true"></div>
    <div data-part="list-glow" class="hero-bg hero-tint" class:on={!!tint} style:background={heroTintWash || undefined} aria-hidden="true"></div>
    {/if}

    <div class="hero-main" class:narrow>
      {#if has || rule}
        <div class="art" style:width="{coverSize}px" style:height="{coverSize}px" style:--r={cornerPx(radius)}>
          {#if rule}
            <ListCover list={{ kind: "smart", id: rule.id, cover: rule.cover }} size={coverSize} />
          {:else if section.mix}
            <MixCover size={coverSize} hue={section.accentHue ?? 316} id={section.mix.id} label={section.mix.label} radius={cornerPx(radius)} />
          {:else if mosaicUrls.length >= 2}
            <div class="mo m{Math.min(4, mosaicUrls.length)}">
              {#each mosaicUrls.slice(0, mosaicUrls.length === 3 ? 3 : mosaicUrls.length >= 4 ? 4 : 2) as u, i}
                <img class="q{i}" src={asciiCoverSrc(u, Math.ceil(coverSize / 2)) ?? u} alt="" decoding="async" />
              {/each}
            </div>
          {:else if firstTrack}
            <Cover track={firstTrack} size={coverSize} {radius} />
          {:else}
            <div class="art-ph"><Icon name={section.icon || "sparkles"} size={48} color="rgba(255,255,255,.55)" /></div>
          {/if}
        </div>
      {/if}

      <div class="info">
        <span class="kind" use:ink>{kindLine}</span>
        <h1 class="title" style:font-size={heroTitleSize} use:ink>{section.title}</h1>
        <div class="sub">
          {#if subSegments.length}
            {#each subSegments as seg, i}
              {#if i > 0}<span class="sep">·</span>{/if}
              {#if seg.kind === "artists"}
                <span class="sub-tx">{#each seg.names as artist, j (artist)}{#if j > 0}, {/if}<ArtistHoverLink name={artist} track={trackForArtist(artist)} />{/each}</span>
              {:else}
                <span class="sub-tx">{seg.value}</span>
              {/if}
            {/each}
            {#if has}<span class="sep">·</span>{/if}
          {/if}
          {#if has}
            <span class="meta" use:ink>{listMeta(tracks.length, total, t("search.kind.song"), tf("common.n_songs", { n: tracks.length }))}</span>
          {/if}
        </div>
      </div>
    </div>

    <div class="acts" bind:this={actsEl}>
      <div class="acts-l">
        {#if has}
          <span class="acts-play">
            <RoundPlay size={48} playing={here && app.playing} loading={here && app.loading} onclick={playAll} />
            <IconButton name="shuffle" size={19} box={38} label={t("tip.shuffle")} color={app.player.shuffle ? "var(--accent)" : undefined} pressed={app.player.shuffle} onclick={() => toggleListShuffle(visibleTracks, section.title, here)} />
          </span>
        {/if}
        {#if rule}
          {@const selected = rule}
          <IconButton name="pencil" label={t("list.edit")} onclick={() => editRule(selected)} />
        {/if}
        {#if section.canSavePlaylist && has}
          <Button icon={savedCopy ? "check" : "plus"} onclick={saveAsPlaylist}>{t(savedCopy ? "taste.mix.remove_playlist" : "taste.mix.save_playlist")}</Button>
        {/if}
      </div>

      <div class="acts-r">
        {#if has}
          <SearchToggle bind:value={filterQ} bind:open={searchOpen} placeholder={t("add.search")} {narrow} />
        {/if}
      </div>
    </div>
  </header>

  {#if has && filteredTracks.length}
    <div class="colwrap" bind:this={colHeadEl}>
      {@render colHead(false)}
    </div>
    <div class="rows" bind:this={listEl}>
      <VirtualRows count={filteredTracks.length} pitch={PITCH} overscan={12}>
        {#snippet row(i)}
          {@const entry = filteredTracks[i]}
          <SongRow tracks={visibleTracks} index={i} number={entry.idx + 1} album={showAlbumCol} context={section.title} selected={app.selectedRow === i} />
        {/snippet}
      </VirtualRows>
    </div>
  {:else if has && q}
    <div class="body-pad">
      <EmptyState icon="search" title={t("search.none.title")} sub={t("local.none.sub")}>
        <Button onclick={() => clearSearch(true)}>{t("lyrics.timing.reset")}</Button>
      </EmptyState>
    </div>
  {/if}
</div>

<style>
  .sv { display: flex; flex-direction: column; min-width: 0; padding-bottom: 20px; }

  .pin-anchor { position: sticky; top: 0; z-index: 20; height: 0; overflow: visible; margin: 0 calc(-1 * var(--page-x)); }
  .pin-bar { border-radius: var(--pin-radius); overflow: hidden; box-shadow: 0 12px 30px rgba(0, 0, 0, .55), inset 0 -1px 0 rgba(255, 255, 255, .06); animation: pin-drop .14s var(--ease); }
  @keyframes pin-drop { from { transform: translateY(-6px); } to { transform: none; } }
  .pin-top { height: 56px; padding: 0 var(--page-x); display: flex; align-items: center; gap: 12px; min-width: 0; }
  .pin-title { font-size: calc(18px * var(--k)); font-weight: 700; color: var(--text); min-width: 0; }
  .pin-chip { display: inline-flex; align-items: center; gap: 6px; max-width: 160px; height: 26px; padding: 0 9px; border-radius: 99px; background: #202024; font-size: var(--xs); color: var(--text); }
  .pin-chip:hover { background: #2c2c32; }
  .pin-cols { padding: 0 var(--page-x); border-top: 1px solid rgba(255, 255, 255, .08); }

  /* Playlist-style full-bleed top hero */
  .hero { position: relative; isolation: isolate; margin: -12px calc(-1 * var(--page-x)) 0; padding: 20px var(--page-x) 16px; border-radius: 14px 14px 0 0; display: flex; flex-direction: column; gap: 18px; }
  .hero-bg { position: absolute; inset: 0; border-radius: inherit; pointer-events: none; z-index: 0; transition: opacity .42s ease-out; }
  .hero-base.off { opacity: 0; }
  .hero-tint { opacity: 0; }
  .hero-tint.on { opacity: 1; }
  .hero-main { position: relative; z-index: 1; display: flex; align-items: flex-end; gap: 22px; min-width: 0; }
  .hero-main.narrow { flex-direction: column; align-items: flex-start; gap: 14px; }
  .art { position: relative; flex: none; border-radius: var(--r); overflow: hidden; box-shadow: 0 12px 32px rgba(0, 0, 0, .42); background: var(--card); }
  .art-ph { width: 100%; height: 100%; display: grid; place-items: center; }
  .mo { position: relative; width: 100%; height: 100%; }
  .mo img { position: absolute; object-fit: cover; background: var(--card); }
  .m4 img { width: 50%; height: 50%; }
  .m4 .q0 { left: 0; top: 0; }
  .m4 .q1 { right: 0; top: 0; }
  .m4 .q2 { left: 0; bottom: 0; }
  .m4 .q3 { right: 0; bottom: 0; }
  .m2 img { top: 0; width: 50%; height: 100%; }
  .m2 .q0 { left: 0; }
  .m2 .q1 { right: 0; }
  .m3 .q0 { left: 0; top: 0; width: 50%; height: 100%; }
  .m3 .q1 { right: 0; top: 0; width: 50%; height: 50%; }
  .m3 .q2 { right: 0; bottom: 0; width: 50%; height: 50%; }

  .info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; padding-bottom: 2px; }
  .kind { font-size: var(--sm); font-weight: 500; line-height: 18px; color: var(--dim); }
  .title { margin: 0; font-weight: 700; line-height: 1.22; letter-spacing: -.02em; color: var(--text); overflow: hidden; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow-wrap: anywhere; }
  .sub { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-height: 20px; font-size: var(--sm); color: var(--dim); min-width: 0; }
  .sub-tx { color: var(--dim); }
  .sep { color: var(--faint); }
  .meta { font-size: var(--sm); color: var(--faint); }

  .acts { position: relative; z-index: 1; display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; min-height: 50px; padding-top: 2px; min-width: 0; }
  .acts-l { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; min-width: 0; }
  .acts-play { display: inline-flex; align-items: center; gap: 8px; }
  .acts-r { display: flex; align-items: center; gap: 8px; margin-left: auto; min-width: 0; }

  .colwrap { margin-top: 6px; }
  .colhead { container-type: inline-size; display: flex; align-items: center; gap: 14px; height: 34px; padding: 0 10px; border-bottom: 1px solid rgba(255, 255, 255, .08); font-size: calc(12px * var(--k)); font-weight: 500; color: var(--faint); min-width: 0; }
  .colhead.pinned { border-bottom: 0; }
  .colhead.hidden { visibility: hidden; }
  .ch { display: inline-flex; align-items: center; gap: 6px; text-align: left; color: inherit; white-space: nowrap; }
  .ch-num { flex: none; width: 26px; justify-content: center; text-align: center; }
  .ch-title { flex: 1; min-width: 0; }
  .ch-al { flex: 0 1 200px; width: 200px; min-width: 0; }
  .ch-like { flex: none; width: 29px; }
  .ch-du { flex: none; width: 40px; padding-left: 6px; gap: 4px; }
  .ch-more { flex: none; width: 28px; }
  @container (max-width: 360px) { .ch-num { width: 20px; } .ch-du { display: none; } }

  .rows { display: flex; flex-direction: column; padding-top: 4px; }
  .body-pad { padding-top: 12px; }
</style>

<script lang="ts">
  // Phone view for mixes (Daily Mix, theme mixes) and Home "Show all"
  // sections: same layout as PhoneListView (big centred mosaic cover that
  // shrinks on scroll, title 24 bold, one dim line, actions with 52 px
  // accent play, 60 px song rows), instead of the desktop song table.
  import ArtistHoverLink from "../components/ArtistHoverLink.svelte";
  import Icon from "../components/Icon.svelte";
  import MixCover from "../brand/MixCover.svelte";
  import Cover from "../components/Cover.svelte";
  import { artworkTier } from "../components/artwork";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import DownloadBadge from "../components/DownloadBadge.svelte";
  import VirtualRows from "../components/VirtualRows.svelte";
  import IconAction from "./IconAction.svelte";
  import PhoneSongRow from "./PhoneSongRow.svelte";
  import { app } from "../state.svelte";
  import {
    clearPlaylistScroll,
    playlistScroll,
    scrollVirtualRowToCenter,
    triggerPlayingFlash,
  } from "../state/list-nav.svelte";
  import { fx } from "../ui.svelte";
  import { onWeb } from "../web";
  import { backend } from "../api/backend";
  import { cornerPx } from "../corners";
  import { asciiCoverSrc } from "../ascii-cover.svelte";
  import { t, tf } from "../i18n.svelte";
  import { trackKey, type Track } from "../api/types";
  import { downloadSummary, downloadsView, playListTracks, removeDownloads, toggleListShuffle } from "../pages/lists/actions";
  import { parseSectionSubtitle } from "../pages/section-subtitle";
  import { phone, scrollFx } from "./cstate.svelte";
  import { ensureCoverPalette, getCoverPalette, pickMosaicPalette, rgbCss } from "./cover-palette.svelte";

  let w = $state(390);
  let listEl: HTMLDivElement | undefined = $state();
  import ListCover from "../components/ListCover.svelte";
  import { editRule, ruleTracks, smart } from "../smart-library.svelte";
  const rule = $derived(app.section?.smartRule ? smart.rules.find((r) => r.id === app.section?.smartRule) : null);
  const section = $derived(rule && app.section ? { ...app.section, title: rule.name } : app.section ?? { title: "", icon: "music-2", tracks: [] as Track[] });
  const tracks = $derived(rule ? ruleTracks(rule) : section.tracks);
  const art = $derived(Math.min(280, Math.max(140, w * 0.62)));
  const radius = $derived(Math.min(12, Math.max(6, art * 0.06)));

  // Kind line ("Made for you" / tag) and the mix's artists, then the song count.
  const kindLine = $derived(section.by || section.tags?.[0] || "");
  const subSegments = $derived(parseSectionSubtitle(section.subtitle, section.title, tracks));

  // 2x2 mosaic of distinct covers (like ListCover for playlists).
  let mosaicUrls = $state<string[]>([]);
  const artSig = $derived(tracks.slice(0, 10).map(trackKey).join("|"));
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  // Picture size per tile, see ListCover.
  const quarterTier = $derived(artworkTier(art / 2));
  const tallTier = $derived(artworkTier(art));
  $effect(() => {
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

  // Header tint from the covers, same wash as PhoneListView.
  const coverTracks = $derived(tracks.slice(0, 4));
  $effect(() => { for (const tr of coverTracks) ensureCoverPalette(tr); });
  const headTint = $derived.by(() => {
    const pal = section.mix ? null : coverTracks.length === 1 ? getCoverPalette(coverTracks[0]) : pickMosaicPalette(coverTracks.map((tr) => getCoverPalette(tr)));
    if (pal) {
      // Main cover colour for both layers: the darkest slot gets boosted into
      // strong red on most photos, so every header looked red.
      const main = pal[1];
      const dark = rgbCss([main[0] * .6, main[1] * .6, main[2] * .6]);
      const mid = rgbCss(main);
      return [
        `radial-gradient(ellipse 105% 58% at 50% 38%, rgba(${mid}, .46) 0%, rgba(${dark}, .26) 50%, transparent 82%)`,
        `linear-gradient(180deg, rgba(${dark}, .62) 0%, rgba(${dark}, .52) 48%, rgba(${dark}, .24) 76%, transparent 100%)`,
      ].join(", ");
    }
    if (section.accentHue != null) {
      const h = Math.round(section.accentHue);
      return `linear-gradient(180deg, hsla(${h}, 54%, 30%, .62) 0%, hsla(${h}, 54%, 30%, .30) 60%, transparent 100%)`;
    }
    return "";
  });

  // Cover sinks and fades as the page scrolls (same as PhoneListView).
  const sk = $derived(Math.min(1, phone.scroll / Math.max(1, art)));
  const coverFx = $derived.by(() => {
    if (sk <= 0) return { transform: undefined as string | undefined, opacity: 1 };
    const s = 1 - 0.5 * sk;
    return { transform: `translateY(${(art * 0.5 * sk).toFixed(1)}px) scale(${s.toFixed(4)})`, opacity: Math.min(1, Math.max(0, (1 - sk) * 2)) };
  });

  const here = $derived.by(() => (
    !!app.player.current && tracks.some((x) => app.isCurrent(x)) && (app.queue.context == null || app.queue.context === section.title)
  ));
  const playingIdx = $derived.by(() => (
    app.player.current ? tracks.findIndex((x) => app.isCurrent(x)) : -1
  ));
  const hasPlayingInList = $derived(playingIdx >= 0);

  function scrollToPlaying() {
    const ck = app.currentKey;
    if (!ck || playingIdx < 0) return;
    scrollVirtualRowToCenter(listEl, playingIdx, 60, {
      topInset: 68,
      bottomInset: phone.bottomH + 24,
      smooth: !fx.reduce && !fx.still,
    });
    triggerPlayingFlash(ck);
  }

  $effect(() => {
    void [hasPlayingInList, playingIdx, tracks.length, w];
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
  const downloads = $derived(downloadSummary(tracks));
  const dl = $derived(downloadsView(downloads));
  function play() {
    playListTracks(tracks, section.title, here);
  }
  function shuffle() {
    if (!tracks.length) return;
    toggleListShuffle(tracks, section.title, here);
  }
  // Saving again removes the copy, but only while it is unchanged.
  const savedCopy = $derived(!!app.savedMixPlaylist(section.title, tracks));
  const saveAsPlaylist = () => app.toggleMixPlaylist(section.title, tracks, section.mix);
</script>

<div class="sv" bind:clientWidth={w}>
  {#if app.config.ui.list_glow !== false}
  <div
    class="head-bg"
    data-part="list-glow"
    class:on={!!headTint}
    aria-hidden="true"
    style:height="calc(var(--safe-top, env(safe-area-inset-top, 0px)) + {Math.round(art) + 262}px)"
    style:background={headTint || undefined}
  ></div>
  {/if}

  <div class="head">
    <div class="art">
      <span
        class="cv"
        class:sd={scrollFx}
        style:--art={art}
        style:transform={scrollFx ? undefined : coverFx.transform}
        style:opacity={scrollFx ? undefined : coverFx.opacity}
      >
        <span class="box" style:width="{art}px" style:height="{art}px" style:--r={cornerPx(radius)}>
          {#if rule}
            <ListCover list={{ kind: "smart", id: rule.id, cover: rule.cover }} size={art} />
          {:else if section.mix}
            <MixCover size={art} hue={section.accentHue ?? 316} id={section.mix.id} label={section.mix.label} radius={cornerPx(radius)} />
          {:else if mosaicUrls.length >= 2}
            <span class="mo m{Math.min(4, mosaicUrls.length)}">
              {#each mosaicUrls.slice(0, 4) as u, i}<img class="q{i}" src={asciiCoverSrc(u, Math.ceil(art / 2)) ?? u} alt="" decoding="async" />{/each}
            </span>
          {:else if tracks[0]}
            <Cover track={tracks[0]} size={art} {radius} />
          {:else}
            <span class="ph"><Icon name={section.icon || "sparkles"} size={48} color="rgba(255,255,255,.55)" /></span>
          {/if}
        </span>
      </span>
    </div>
    {#if kindLine}<div class="kind">{kindLine}</div>{/if}
    <h1>{section.title}</h1>
    <div class="n trunc">
      {tf("common.n_songs", { n: tracks.length })}{#each subSegments as seg} · {#if seg.kind === "artists"}{#each seg.names as artist, j (artist)}{#if j > 0}, {/if}<ArtistHoverLink name={artist} preview={false} />{/each}{:else}{seg.value}{/if}{/each}
    </div>
    <div class="acts">
      {#if tracks.length && !onWeb()}
        {#if dl.state === "busy"}
          <button type="button" class="dl-act" aria-label={t("ctx.cancel_downloads")} onclick={() => app.cancelDownloads(tracks)}>
            <DownloadBadge state="busy" progress={dl.progress} size={22} arrow="x" />
          </button>
        {:else if dl.state === "done"}
          <button type="button" class="dl-act" aria-label={t("ctx.remove_downloads")} onclick={() => removeDownloads(tracks)}>
            <DownloadBadge state="done" size={20} />
          </button>
        {:else if app.canDownload}
          <IconAction name="arrow-down-to-line" label={t("tip.download")} onclick={() => app.download(tracks)} oncontextmenu={(e) => app.openDownloadMenu(e, tracks)} />
        {/if}
      {/if}
      {#if rule}
        {@const selected = rule}
        <IconAction name="pencil" label={t("list.edit")} onclick={() => editRule(selected)} />
      {/if}
      {#if section.canSavePlaylist && tracks.length}
        <IconAction name={savedCopy ? "list-checks" : "list-plus"} label={t(savedCopy ? "taste.mix.remove_playlist" : "taste.mix.save_playlist")} onclick={saveAsPlaylist} />
      {/if}
      <span class="flex1"></span>
      {#if tracks.length}
        <IconAction name="shuffle" label={t("tip.shuffle")} color={app.player.shuffle ? "var(--accent)" : "var(--dim)"} pressed={app.player.shuffle} onclick={shuffle} />
        <button class="play" onclick={play} aria-label={t("common.play")}><PlayGlyph loading={here && app.loading} playing={here && app.playing} size={20} button={52} /></button>
      {/if}
    </div>
  </div>

  <div class="rows" bind:this={listEl}>
    <VirtualRows count={tracks.length} pitch={60} overscan={12}>
      {#snippet row(i)}
        <PhoneSongRow {tracks} index={i} context={section.title} />
      {/snippet}
    </VirtualRows>
  </div>
  <div style:height="24px"></div>
</div>

<style>
  /* Starts under the status bar; the back bar above is see-through until scrolled. */
  .sv { position: relative; display: flex; flex-direction: column; gap: 8px; padding-top: var(--safe-top, env(safe-area-inset-top)); }
  .head-bg { position: absolute; top: 0; left: 0; right: 0; z-index: 0; pointer-events: none; opacity: 0; transition: opacity .35s ease-out; }
  .head-bg.on { opacity: 1; }
  .head { position: relative; z-index: 1; display: flex; flex-direction: column; gap: 4px; padding: 0 16px; }
  .art { display: flex; justify-content: center; padding: 60px 0 16px; }
  .cv { display: block; transform-origin: 50% 0; will-change: transform, opacity; }
  .cv.sd { animation: cv-sink linear both; animation-timeline: --page; animation-range: 0px calc(var(--art) * 1px); }
  @keyframes cv-sink {
    0% { transform: none; opacity: 1; }
    50% { opacity: 1; }
    100% { transform: translateY(calc(var(--art) * .5px)) scale(.5); opacity: 0; }
  }
  .box { position: relative; display: block; border-radius: var(--r); overflow: hidden; background: var(--card); box-shadow: 0 12px 32px rgba(0, 0, 0, .42); }
  .ph { width: 100%; height: 100%; display: grid; place-items: center; }
  .mo { position: absolute; inset: 0; }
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
  .kind { font-size: calc(13px * var(--k)); color: var(--dim); }
  h1 { margin: 0; font-size: calc(24px * var(--k)); font-weight: 700; color: var(--text); }
  .n { font-size: calc(13px * var(--k)); color: var(--dim); }
  .acts { margin-top: 8px; display: flex; align-items: center; gap: 4px; }
  .dl-act { flex: none; width: 40px; height: 40px; display: grid; place-items: center; border-radius: 10px; transition: background-color .12s; }
  .dl-act:active { background: rgba(255, 255, 255, .08); }
  .play { flex: none; width: 52px; height: 52px; border-radius: 50%; background: var(--accent); display: grid; place-items: center; }
  .rows { position: relative; z-index: 1; padding: 0 16px; }
  .rows :global(.row) { height: 60px; }
</style>

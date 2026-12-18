<script lang="ts">
  import PluginSlot from "../components/PluginSlot.svelte";
  // compact.rs list_view: big cover (62 % of the width, 140..280) centred,
  // title 24 bold, "n songs" 13 dim, actions (download, shuffle, 52 px
  // accent play), then the song rows (60 px pitch). Above the default resting
  // scroll threshold sits a pull-to-reveal bar with inline search + sort.
  import { decoOf } from "../plugin-songs.svelte";
  import { tick, untrack } from "svelte";
  import { fade, fly, scale, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import ListCover from "../components/ListCover.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import IconAction from "./IconAction.svelte";
  import Icon from "../components/Icon.svelte";
  import DownloadBadge from "../components/DownloadBadge.svelte";
  import PhoneSongRow from "./PhoneSongRow.svelte";
  import VirtualRows from "../components/VirtualRows.svelte";
  import TimelineButton from "../pages/lists/TimelineButton.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import Skeletons from "../pages/search/Skeletons.svelte";
  import { saveLabel, saveSource, saves, updateSaves } from "../playlist-saves.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import {
    clearPlaylistScroll,
    playlistScroll,
    scrollVirtualRowToCenter,
    triggerPlayingFlash,
  } from "../state/list-nav.svelte";
  import { fx } from "../ui.svelte";
  import { onWeb } from "../web";
  import { getLang, t, tf } from "../i18n.svelte";
  import { fmtDay } from "../fmt";
  import PlaylistGuide from "../pages/lists/PlaylistGuide.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { addedBy, avatarOf, collab, loadInfo, openInvite, openPeople, peopleOf, shownAddedBy, shownKey, watchCollab } from "../collab.svelte";
  import { listId, trackKey, type Track } from "../api/types";
  import { albumSkeletonCount, downloadSummary, downloadsView, listSort, openNameDialog, playListTracks, removeDownloads, shownTracks, sortId, toggleListShuffle } from "../pages/lists/actions";
  import { cachedAlbumKind } from "../pages/lists/albumMeta.svelte";
  import { phone, scrollFx, holdCover } from "./cstate.svelte";
  import { REVEAL_BAR_H, REVEAL_TOP_BAR, canRevealOnPull, revealHeight, revealOpacity, revealSettleScroll, revealSnapTarget } from "./list-reveal";
  import { paletteFromColor } from "../glow";
  import { themeColors } from "../theme";
  import { ensureCoverPalette, ensureUrlPalette, getCoverPalette, getUrlPalette, pickMosaicPalette, rgbCss } from "./cover-palette.svelte";

  const readMainH = () => (typeof document !== "undefined" ? document.getElementById("main-scroll")?.clientHeight || 0 : 0);

  let w = $state(390);
  let mainH = $state(readMainH() || 760);
  let filterQ = $state("");
  let searchFocused = $state(false);
  let searchInput: HTMLInputElement | undefined = $state();
  let lvEl: HTMLDivElement | undefined = $state();
  let listEl: HTMLDivElement | undefined = $state();

  const l = $derived(app.openList!);
  const lKey = $derived(listId(l));
  const tracks = $derived(shownTracks(l));
  const q = $derived(filterQ.trim().toLowerCase());
  const visibleTracks = $derived<Track[]>(
    q
      ? tracks.filter((tr) => !decoOf(tr)?.hide && (tr.title.toLowerCase().includes(q) || tr.artist.toLowerCase().includes(q) || (tr.album ?? "").toLowerCase().includes(q)))
      : tracks.some((tr) => decoOf(tr)?.hide) ? tracks.filter((tr) => !decoOf(tr)?.hide) : tracks,
  );
  const albumLoading = $derived(l.kind === "album" && !!l.loading && !tracks.length);
  const skCount = $derived(albumSkeletonCount(l, l.kind === "album" ? cachedAlbumKind(l.title, l.artist) : undefined));
  const isArtistLiked = $derived(l.kind === "artist_liked");
  const art = $derived(
    isArtistLiked
      ? Math.round(Math.min(200, Math.max(132, w * 0.48)))
      : Math.min(280, Math.max(140, w * 0.62)),
  );

  // Select mode (Liked Songs, own playlists): tap rows, then remove them together.
  const pickable = $derived(app.canPick(l));
  // Add to library, next to download: a shared playlist is copied into the
  // library, an album or online playlist is saved (heart) like on desktop.
  const saveable = $derived(l.kind === "album" && !app.sharedPreview);
  async function addShared() {
    const sp = app.sharedPreview;
    if (!sp) return;
    const id = await backend().call<string | null>("share_save", { code: sp.code, link: sp.link || null, author: sp.author });
    app.sharedPreview = null;
    if (id) app.openListView({ kind: "playlist", id });
  }
  const pickMode = $derived(app.isPicking(l));
  const pickedN = $derived(pickMode ? tracks.filter((x) => app.isPicked(x)).length : 0);
  const allPicked = $derived(pickMode && pickedN === tracks.length && tracks.length > 0);
  const pickedTracks = $derived(pickMode ? app.pickedTracksOf(tracks) : []);
  function pickQueue() { if (!pickedTracks.length) return; app.queueAdd(pickedTracks, false); app.stopPicking(); }
  function pickDownload() { if (!pickedTracks.length) return; app.download(pickedTracks); app.stopPicking(); }
  function pickPlaylist(e: MouseEvent) {
    if (!pickedTracks.length) return;
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, tracks: [...pickedTracks], from: { list: l, index: -1 } });
  }
  const noArt = $derived(l.kind === "liked" || l.kind === "recent" || l.kind === "downloads");

  // Top header tint derived from the artist photo, playlist/album cover (custom image, single cover, or 2x2 mosaic).
  const ownPlaylist = $derived(l.kind === "playlist" ? app.playlist(l.id) : undefined);
  const source = $derived(saveSource(l, ownPlaylist, !!app.account, app.publicPlaylistIds));
  const saveCount = $derived(source ? saves[source] : undefined);
  $effect(() => { if (source) void updateSaves([source]); });
  // Made together: owner, the people who edit it, who added each song.
  const member = $derived(ownPlaylist?.collab?.role === "member");
  const mine = $derived(!!ownPlaylist && !member);
  $effect(() => {
    if (!ownPlaylist || !app.account || ownPlaylist.local_only) return;
    const id = ownPlaylist.id;
    const ci = collab.info[id];
    const live = !!ownPlaylist.collab || !!ci?.members.length || !!ci?.pending?.length || !!ci?.link;
    if (live) return watchCollab(id, 30_000);
    void loadInfo(id, true);
  });
  const cinfo = $derived(ownPlaylist ? collab.info[ownPlaylist.id] : null);
  // A playlist made together, seen on someone's profile: everyone who edits it.
  const shownPeople = $derived(l.kind === "album" && l.artist.startsWith("@") ? (collab.shown[shownKey(l.artist, l.title)] ?? []) : []);
  const people = $derived(
    ownPlaylist && app.account && !ownPlaylist.local_only ? peopleOf(ownPlaylist, cinfo) : shownPeople.length > 1 ? shownPeople : [],
  );
  const shared = $derived(!!cinfo?.members.length);
  const peopleLabel = $derived(
    people.length > 1 ? tf("collab.people", { name: people[0].handle, n: people.length - 1 }) : (people[0]?.handle ?? ""),
  );
  const customCover = $derived(ownPlaylist?.cover ?? null);
  const artistPhotoUrl = $derived(l.kind === "artist_liked" ? app.artistPhoto(l.artist) : null);
  const mosaicList = $derived(l.kind === "playlist" || (l.kind === "album" && l.artist.startsWith("@")));
  const coverTracks = $derived.by(() => {
    if (noArt || customCover || artistPhotoUrl) return [] as Track[];
    if (l.kind === "artist_liked") return tracks[0] ? [tracks[0]] : [];
    if (l.kind === "album" && !mosaicList) {
      const first = l.cover ?? tracks[0];
      return first ? [first] : [];
    }
    return tracks.slice(0, 4);
  });
  $effect(() => {
    if (noArt) return;
    if (artistPhotoUrl) {
      ensureUrlPalette(artistPhotoUrl, lKey);
      return;
    }
    if (customCover) {
      ensureUrlPalette(customCover, lKey);
      return;
    }
    for (const tr of coverTracks) ensureCoverPalette(tr);
  });
  const accentPal = $derived(paletteFromColor(themeColors(app.config?.visuals.theme ?? "glyph").accent));
  const headPal = $derived.by(() => {
    // No cover (Liked songs, Downloads, Recent, an empty playlist): tint
    // from the theme accent, like their tiles.
    if (noArt) return accentPal;
    if (artistPhotoUrl) return getUrlPalette(artistPhotoUrl) ?? accentPal;
    if (customCover) return getUrlPalette(customCover);
    if (!coverTracks.length) return accentPal;
    if (coverTracks.length === 1) return getCoverPalette(coverTracks[0]);
    return pickMosaicPalette(coverTracks.map((tr) => getCoverPalette(tr)));
  });
  const headTint = $derived.by(() => {
    if (!headPal) return "";
    // Main cover colour for both layers: the darkest slot gets boosted into
    // strong red on most photos, so every header looked red.
    const main = headPal[1];
    const dark = rgbCss([main[0] * .6, main[1] * .6, main[2] * .6]);
    const mid = rgbCss(main);
    // No big cover: the glow sits higher, behind the title.
    const cy = noArt ? (hasRevealBar ? 30 : 18) : hasRevealBar ? 48 : 38;
    return [
      `radial-gradient(ellipse 105% 58% at 50% ${cy}%, rgba(${mid}, .46) 0%, rgba(${dark}, .26) 50%, transparent 82%)`,
      `linear-gradient(180deg, rgba(${dark}, .62) 0%, rgba(${dark}, .52) 48%, rgba(${dark}, .24) 76%, transparent 100%)`,
    ].join(", ");
  });

  // Pull-to-reveal search + sort bar above the resting threshold.
  const hasRevealBar = $derived(!pickMode && !albumLoading && (tracks.length > 0 || q.length > 0));
  const barH = $derived(revealHeight(hasRevealBar, noArt));
  // Keep the hidden bar outside the native scroll range. Only a gesture
  // starting at the top can include it, so momentum stops at the list itself.
  let revealEnabled = $state(false);
  const revealH = $derived(revealEnabled ? barH : 0);
  let beforeRangeChange: number | null = null;
  const canSort = $derived(!!sortId(l));
  const sort = $derived(listSort(l));
  const keepOpen = $derived(searchFocused || q.length > 0 || app.controlMenu?.menu === "sort");
  let settledKey = $state("");
  let settledRevealH = $state(0);
  const revealSettled = $derived(settledKey === lKey && settledRevealH === revealH);
  const barOpacity = $derived(keepOpen ? 1 : !revealSettled ? 0 : revealOpacity(phone.scroll, revealH));

  /** Cover shrink starts only once scrolled past the resting threshold (`revealH`). */
  const effScroll = $derived(Math.max(0, phone.scroll - revealH));
  const sk = $derived(Math.min(1, effScroll / Math.max(1, art)));
  const coverFx = $derived.by(() => {
    if (sk <= 0) return { transform: undefined as string | undefined, opacity: 1 };
    const s = 1 - 0.5 * sk;
    return { transform: `translateY(${(art * 0.5 * sk).toFixed(1)}px) scale(${s.toFixed(4)})`, opacity: Math.min(1, Math.max(0, (1 - sk) * 2)) };
  });

  $effect.pre(() => {
    phone.listRevealH = revealH;
  });
  $effect(() => () => {
    phone.listRevealH = 0;
  });

  // Reset filter & place the scroll container at the resting threshold on list
  // open or whenever the reveal bar appears/changes height (e.g. async track load).
  $effect(() => {
    const key = lKey;
    const targetH = revealH;
    const prevKey = untrack(() => settledKey);
    const prevH = untrack(() => settledRevealH);
    const isNewList = key !== prevKey;
    if (isNewList) {
      untrack(() => {
        filterQ = "";
        searchFocused = false;
      });
    }
    const sc = document.getElementById("main-scroll");
    const restoredScrollTop = isNewList ? untrack(() => app.consumePendingScroll()) : null;
    if (!sc) {
      settledKey = key;
      settledRevealH = targetH;
      return;
    }
    const nextScroll = revealSettleScroll({
      isNewList,
      prevRevealH: prevH,
      nextRevealH: targetH,
      currentScrollTop: beforeRangeChange ?? sc.scrollTop,
      restoredScrollTop,
    });
    beforeRangeChange = null;
    if (nextScroll == null) return;

    let cancelled = false;
    let raf = 0;
    let timer = 0;
    let ro: ResizeObserver | null = null;
    const finish = () => {
      settledKey = key;
      settledRevealH = targetH;
    };
    const apply = (): boolean => {
      if (cancelled) return true;
      const ch = sc.clientHeight;
      if (ch && ch !== untrack(() => mainH)) {
        mainH = ch;
        if (lvEl && targetH > 0) {
          lvEl.style.minHeight = `${Math.max(0, Math.ceil(ch) - untrack(() => tailOffset) + targetH + 1)}px`;
        }
      }
      sc.scrollTop = nextScroll;
      phone.scroll = sc.scrollTop;
      return nextScroll <= 0 || sc.scrollTop >= nextScroll - 1;
    };

    if (apply()) {
      finish();
      return;
    }

    const detach = () => {
      clearTimeout(timer);
      timer = 0;
      ro?.disconnect();
      ro = null;
      sc.removeEventListener("touchstart", onUserScroll);
      sc.removeEventListener("wheel", onUserScroll);
      sc.removeEventListener("pointerdown", onUserScroll);
    };
    const onUserScroll = () => {
      cancelled = true;
      cancelAnimationFrame(raf);
      raf = 0;
      finish();
      detach();
    };
    const retry = () => {
      if (cancelled) return;
      if (apply()) {
        detach();
        finish();
      }
    };
    sc.addEventListener("touchstart", onUserScroll, { passive: true });
    sc.addEventListener("wheel", onUserScroll, { passive: true });
    sc.addEventListener("pointerdown", onUserScroll, { passive: true });
    if (typeof ResizeObserver !== "undefined") {
      ro = new ResizeObserver(retry);
      ro.observe(sc);
      if (lvEl) ro.observe(lvEl);
    }
    timer = window.setTimeout(() => {
      if (cancelled) return;
      apply();
      detach();
      finish();
    }, 1200);

    void tick().then(() => {
      if (cancelled) return;
      if (apply()) {
        detach();
        finish();
        return;
      }
      raf = requestAnimationFrame(() => {
        raf = 0;
        if (cancelled) return;
        if (apply() || restoredScrollTop == null) {
          detach();
          finish();
        }
      });
    });

    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
      detach();
    };
  });

  $effect(() => {
    void lKey;
    return () => app.stopPicking();
  });

  function setRevealRange(sc: HTMLElement, enabled: boolean, initialDelta = 0) {
    if (revealEnabled === enabled || !hasRevealBar) return;
    // Shrinking the scroll range can clamp scrollTop at the bottom before
    // the layout effect runs. Anchor to the position before the change.
    beforeRangeChange = sc.scrollTop + initialDelta;
    revealEnabled = enabled;
  }

  async function showFocusedBar() {
    const sc = document.getElementById("main-scroll");
    if (!sc) return;
    // Keyboard focus can reach the controls before the first pull.
    setRevealRange(sc, true);
    await tick();
    if (sc.scrollTop > 0 && lvEl?.contains(document.activeElement)) {
      sc.scrollTo({ top: 0, behavior: fx.reduce || fx.still ? "instant" : "smooth" });
    }
  }

  // Decide once per gesture, before the browser starts scrolling.
  $effect(() => {
    const sc = document.getElementById("main-scroll");
    if (!sc) return;
    const syncH = () => { mainH = sc.clientHeight || mainH; };
    syncH();
    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(syncH) : null;
    ro?.observe(sc);

    let touching = false;
    let settleTimer = 0;
    let lastWheel = -Infinity;

    const snap = () => {
      clearTimeout(settleTimer);
      settleTimer = 0;
      if (touching || !revealSettled) return;
      const target = revealSnapTarget({
        scrollTop: sc.scrollTop,
        revealH,
        keepOpen,
      });
      if (target != null) {
        sc.scrollTo({ top: target, behavior: fx.reduce || fx.still ? "instant" : "smooth" });
      }
    };

    const onStart = (event: TouchEvent) => {
      if (event.touches.length !== 1) return;
      touching = true;
      clearTimeout(settleTimer);
      setRevealRange(sc, canRevealOnPull(sc.scrollTop, revealH, keepOpen));
    };
    const onWheel = (event: WheelEvent) => {
      if (event.ctrlKey || !event.deltaY || !hasRevealBar) return;
      // Momentum events belong to the same wheel/trackpad gesture.
      const first = event.timeStamp - lastWheel > 180;
      lastWheel = event.timeStamp;
      if (!first) return;
      const enabled = canRevealOnPull(sc.scrollTop, revealH, keepOpen);
      if (!revealH && enabled && event.deltaY < 0 && event.cancelable) {
        // The first wheel step would hit the old scroll boundary.
        event.preventDefault();
        setRevealRange(sc, true, event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? event.deltaY : -barH);
      } else {
        setRevealRange(sc, enabled);
      }
    };
    const onEnd = (event: TouchEvent) => {
      if (!touching || event.touches.length) return;
      touching = false;
      if (!revealH) return;
      clearTimeout(settleTimer);
      settleTimer = window.setTimeout(snap, 90);
    };
    const onScroll = () => {
      if (touching || !revealH) return;
      clearTimeout(settleTimer);
      settleTimer = window.setTimeout(snap, 140);
    };

    sc.addEventListener("touchstart", onStart, { passive: true });
    sc.addEventListener("touchend", onEnd, { passive: true });
    sc.addEventListener("touchcancel", onEnd, { passive: true });
    sc.addEventListener("wheel", onWheel, { passive: false });
    sc.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      clearTimeout(settleTimer);
      ro?.disconnect();
      sc.removeEventListener("touchstart", onStart);
      sc.removeEventListener("touchend", onEnd);
      sc.removeEventListener("touchcancel", onEnd);
      sc.removeEventListener("wheel", onWheel);
      sc.removeEventListener("scroll", onScroll);
    };
  });

  function openSortMenu(e: MouseEvent) {
    e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    app.ctx = null;
    app.controlMenu = { menu: "sort", x: r.right, y: r.bottom + 6 };
  }

  function clearSearch() {
    filterQ = "";
    searchInput?.focus();
  }

  const here = $derived(app.player.current ? visibleTracks.some((x) => app.isCurrent(x)) : false);
  const playingVisibleIdx = $derived.by(() => (
    app.player.current ? visibleTracks.findIndex((x) => app.isCurrent(x)) : -1
  ));
  const playingUnfilteredIdx = $derived.by(() => (
    app.player.current ? tracks.findIndex((x) => app.isCurrent(x)) : -1
  ));
  const hasPlayingInList = $derived(playingVisibleIdx >= 0 || playingUnfilteredIdx >= 0);

  function centerRow(idx: number) {
    return scrollVirtualRowToCenter(listEl, idx, 60, {
      topInset: 68,
      bottomInset: phone.bottomH + 24,
      minScrollTop: revealH,
      smooth: !fx.reduce && !fx.still,
    });
  }

  async function scrollToPlaying() {
    const ck = app.currentKey;
    if (!ck || !hasPlayingInList) return;
    let idx = playingVisibleIdx;
    if (idx < 0 && q) {
      filterQ = "";
      await tick();
      idx = playingUnfilteredIdx;
    }
    if (idx < 0) return;
    centerRow(idx);
    triggerPlayingFlash(ck);
  }

  $effect(() => {
    void [hasPlayingInList, playingVisibleIdx, visibleTracks.length, w, mainH, revealH, q, albumLoading];
    const syncMarker = () => {
      playlistScroll.hasPlaying = hasPlayingInList;
      playlistScroll.jump = hasPlayingInList ? scrollToPlaying : null;
      playlistScroll.entries = ownPlaylist ? {
        id: ownPlaylist.id,
        visible: () => visibleTracks,
        clearFilter: () => { filterQ = ""; },
        center: centerRow,
      } : null;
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
    playListTracks(visibleTracks, app.listTitle(l), here);
  }
  function shuffle() {
    if (!visibleTracks.length) return;
    toggleListShuffle(visibleTracks, app.listTitle(l), here);
  }
  const emptySub = $derived(
    l.kind === "liked" || l.kind === "artist_liked" ? t("library.liked.empty.sub")
    : l.kind === "recent" ? t("library.recent.empty.sub")
    : l.kind === "downloads" ? t("library.downloads.empty.sub")
    : t("mobile.list.empty"),
  );
  const tailOffset = $derived(app.player.current ? 150 : 78);
</script>

{#if ownPlaylist && !ownPlaylist.owner && !app.sharedPreview && !pickMode}<PlaylistGuide phone />{/if}
<div
  class="lv" data-part="list" data-kind={l.kind}
  bind:this={lvEl}
  bind:clientWidth={w}
  style:min-height={revealH > 0 ? `${Math.max(0, Math.ceil(mainH) - tailOffset + revealH + 1)}px` : undefined}
>
  {#if app.config.ui.list_glow !== false}
  <div
    class="head-bg"
    data-part="list-glow"
    class:on={!!headTint}
    aria-hidden="true"
    style:top="{revealH - barH}px"
    style:height="calc(var(--safe-top, env(safe-area-inset-top, 0px)) + {barH + (noArt ? 300 : Math.round(art) + 210)}px)"
    style:background={headTint || undefined}
  ></div>
  {/if}
  {#if hasRevealBar}
    <div
      class="reveal-slot"
      style:margin-top="{revealH - barH}px"
      style:height="{REVEAL_TOP_BAR + REVEAL_BAR_H}px"
      style:padding-top="{REVEAL_TOP_BAR}px"
    >
      <div
        class="reveal-bar"
        style:opacity={barOpacity}
        style:pointer-events={barOpacity > 0.15 ? "auto" : "none"}
      >
        <div class="msearch" class:focused={searchFocused}>
          <Icon name="search" size={15} color="var(--dim)" />
          <input
            bind:this={searchInput}
            bind:value={filterQ}
            placeholder={t("add.search")}
            spellcheck="false"
            onfocus={() => {
              searchFocused = true;
              void showFocusedBar();
            }}
            onblur={() => (searchFocused = false)}
          />
          {#if filterQ}
            <button type="button" class="mclr" transition:scale={{ duration: 120, start: 0.7 }} aria-label={t("tip.x")} onpointerdown={(e) => e.preventDefault()} onclick={clearSearch}>
              <Icon name="x" size={13} color="var(--dim)" />
            </button>
          {/if}
        </div>
        {#if canSort}
          <button
            type="button"
            class="msort"
            class:on={sort !== "custom"}
            aria-label={t("sort.title")}
            onfocus={showFocusedBar}
            onclick={openSortMenu}
          >
            <Icon name="arrow-up-down" size={15} />
            <span>{t("sort.title")}</span>
          </button>
        {/if}
      </div>
    </div>
  {/if}

  <div class="head" data-part="list-header" class:no-art={noArt} class:has-reveal={hasRevealBar}>
    {#if !noArt}
      {#if l.kind === "artist_liked"}
        {@const artistName = l.artist}
        <button type="button" data-part="list-cover" class="art edit" onclick={() => app.openArtistPage(artistName)} aria-label={artistName}>
          <span class="cv artist-cv" class:sd={scrollFx} style:--art={art} style:--rev={revealH} style:transform={scrollFx ? undefined : coverFx.transform} style:opacity={scrollFx ? undefined : coverFx.opacity}>
            <ArtistAvatar name={artistName} size={art} track={tracks[0] ?? null} />
            <span class="artist-badge" aria-hidden="true"><Icon name="heart-fill" size={16} color="#0a0a0a" /></span>
          </span>
        </button>
      {:else}
        {#snippet cover()}<span use:holdCover={{ label: app.listTitle(l), list: l }} class="cv" class:sd={scrollFx} style:--art={art} style:--rev={revealH} style:transform={scrollFx ? undefined : coverFx.transform} style:opacity={scrollFx ? undefined : coverFx.opacity}><ListCover list={l} size={art} /></span>{/snippet}
        {#if l.kind === "playlist"}
          <button data-part="list-cover" class="art edit" onclick={() => openNameDialog([], l.id)} aria-label={t("list.edit")}>{@render cover()}</button>
        {:else}
          <div data-part="list-cover" class="art">{@render cover()}</div>
        {/if}
      {/if}
    {/if}
    {#snippet created()}{#if saveCount != null}{" · "}{saveLabel(saveCount)}{/if}{#if ownPlaylist?.created_at}<span class="dt">{" · "}<span data-guide="pl-date">{tf("list.created", { date: fmtDay(ownPlaylist.created_at, getLang()) })}</span></span>{/if}{/snippet}
    {#snippet smallActs()}
      {#if app.sharedPreview}
        <IconAction name="circle-plus" label={t("list.add_shared")} onclick={addShared} />
      {:else if saveable}
        {@const saved = app.isSavedAlbum(l)}
        <IconAction name={saved ? "heart-fill" : "heart"} label={t(saved ? "ctx.unsave" : "ctx.save")} color={saved ? "var(--accent)" : "var(--text)"} pressed={saved} onclick={() => app.toggleSaveAlbum(l)} />
      {/if}
      {#if tracks.length && !onWeb()}
        {#if dl.state === "busy"}
          <button type="button" class="dl-act" aria-label={t("ctx.cancel_downloads")} onclick={() => app.cancelDownloads(tracks)}>
            <DownloadBadge state="busy" progress={dl.progress} size={22} arrow="x" />
          </button>
        {:else if l.kind !== "downloads"}
          {#if dl.state === "done"}
            <button type="button" class="dl-act" aria-label={t("ctx.remove_downloads")} onclick={() => removeDownloads(tracks)}>
              <DownloadBadge state="done" size={20} />
            </button>
          {:else}
            <IconAction name="arrow-down-to-line" label={t("tip.download")} onclick={() => app.download(tracks)} oncontextmenu={(e) => app.openDownloadMenu(e, tracks)} />
          {/if}
        {/if}
      {/if}
      {#if l.kind === "recent" && !q && app.config.stats.enabled}<TimelineButton />{/if}
      {#if l.kind === "playlist"}<IconAction name="pencil" label={t("list.edit")} onclick={() => openNameDialog([], l.id)} />{/if}
      {#if ownPlaylist && !q && tracks.length}
        <IconAction name="activity" label={t("doctor.title")} onclick={() => app.playlistCheckId = ownPlaylist.id} />
      {/if}
      {#if pickable && tracks.length}<IconAction name="list-checks" label={t("pick.select")} onclick={() => app.startPicking(l)} />{/if}
    {/snippet}
    {#snippet playActs()}
      {#if visibleTracks.length}
        <IconAction name="shuffle" label={t("tip.shuffle")} color={app.player.shuffle ? "var(--accent)" : "var(--dim)"} pressed={app.player.shuffle} onclick={shuffle} />
        <button data-control="play" class="play" onclick={play} aria-label={t(here && app.playing ? "common.pause" : "common.play")}><PlayGlyph loading={here && app.loading} playing={here && app.playing} size={20} button={52} /></button>
      {/if}
    {/snippet}
    {#if noArt}
      <!-- No cover: title left, shuffle + play right on the same height, the
           small actions under the song count, so no row stands half empty. -->
      <div class="trow">
        <div class="tw">
          <h1 data-part="list-title">{app.listTitle(l)}</h1>
          <div data-part="list-meta" class="n">
            {#if albumLoading && l.kind === "album"}
              {l.artist}
            {:else}
              {tracks.length === 1 ? `1 ${t("search.kind.song")}` : tf("common.n_songs", { n: tracks.length })}{@render created()}
            {/if}
          </div>
          {#if !pickMode}<div class="acts mini">{@render smallActs()}</div>{/if}
        </div>
        {#if !pickMode}<div class="pacts">{@render playActs()}</div>{/if}
      </div>
    {:else}
    {#if l.kind === "artist_liked"}
      {@const artistName = l.artist}
      <div class="kind"><Icon name="heart-fill" size={12} color="var(--accent)" /><span>{t("library.liked")}</span></div>
      <h1 data-part="list-title"><button type="button" class="artist-h1" onclick={() => app.openArtistPage(artistName)}>{artistName}</button></h1>
    {:else}
      <h1 data-part="list-title">{app.listTitle(l)}</h1>
    {/if}
    {#if people.length}
      <div class="people">
        {#if mine && ownPlaylist}
          <button class="plus" aria-label={t("collab.invite")} onclick={() => openInvite(ownPlaylist.id)}><Icon name="plus" size={16} /></button>
        {/if}
        <button class="avs" class:after={mine} aria-label={t("collab.people_tip")} onclick={(e) => openPeople(e, people)}>
          {#each people.slice(0, 3) as p, i (p.handle)}
            <span class="av" style:z-index={3 - i}><Avatar src={avatarOf(p)} size={32} /></span>
          {/each}
        </button>
        <button class="pname trunc" onclick={(e) => openPeople(e, people)}>{peopleLabel}</button>
      </div>
    {/if}
    <div data-part="list-meta" class="n">
      {#if albumLoading && l.kind === "album"}
        {l.artist}
      {:else}
        {tracks.length === 1 ? `1 ${t("search.kind.song")}` : tf("common.n_songs", { n: tracks.length })}{@render created()}
      {/if}
    </div>
    {#if ownPlaylist?.description}<p class="desc">{ownPlaylist.description}</p>{/if}
    {#if !pickMode}
    <div class="acts" data-part="list-actions">
      {@render smallActs()}
      <span class="flex1"></span>
      {@render playActs()}
    </div>
    {/if}
    {/if}
  </div>
  {#if pickMode}
    <div class="picks" transition:slide={{ duration: 180, easing: cubicOut }}>
      <div class="pickbar" role="toolbar">
        <button class="pk x" aria-label={t("pick.done")} onclick={() => app.stopPicking()}><Icon name="x" size={18} /></button>
        <span class="pick-n" aria-live="polite">
          {#if pickedN}
            {#key pickedN}<span class="num mono">{pickedN}</span>{/key}
            <span class="of trunc">{tf("pick.of_n", { n: tracks.length })}</span>
          {:else}
            <span class="hint trunc">{t("pick.hint")}</span>
          {/if}
        </span>
        <button class="pk all" onclick={() => app.pickAll(tracks)}>{t(allPicked ? "pick.none" : "pick.all")}</button>
      </div>
    </div>
    {#if l.kind === "liked" && !pickedN}
      <div class="pick-more" transition:fade={{ duration: 140 }}>
        <button class="chip" onclick={() => app.clearLiked()}><Icon name="trash-2" size={15} />{t("liked.clear")}</button>
      </div>
    {/if}
    <!-- What to do with the picked songs: a bar over the mini player, in
         thumb reach (it used to be only "Remove", up top). -->
    {#if pickedN}
    <div class="pick-acts" role="toolbar" aria-label={tf("pick.n", { n: pickedN })} style:bottom="{phone.bottomH + 8}px" transition:fly={{ y: 24, duration: 220, easing: cubicOut }}>
      <button class="pa" onclick={pickQueue}><Icon name="list-plus" size={20} /><span>{t("pick.queue_short")}</span></button>
      <button class="pa" onclick={pickPlaylist}><Icon name="list-music" size={20} /><span>{t("pick.playlist")}</span></button>
      {#if !onWeb() && l.kind !== "downloads"}
        <button class="pa" onclick={pickDownload}><Icon name="arrow-down-to-line" size={20} /><span>{t("pick.download")}</span></button>
      {/if}
      <button class="pa danger" onclick={() => app.removePicked(l)}><Icon name="trash-2" size={20} /><span>{t("pick.remove")}</span></button>
    </div>
    {/if}
  {/if}
  <PluginSlot place="list" />
  <SkeletonSwap loading={albumLoading}>
    {#snippet skeleton()}
      <div class="rows"><Skeletons kind="rows" n={skCount} prefix="album" /></div>
    {/snippet}
    {#if !tracks.length}
      <p class="empty">{emptySub}</p>
    {:else if !visibleTracks.length && q}
      <div class="fempty">
        <p class="empty">{t("search.none.title")}</p>
        <button type="button" class="chip" onclick={() => (filterQ = "")}>{t("lyrics.timing.reset")}</button>
      </div>
    {:else}
      <div data-part="list-rows" class="rows" bind:this={listEl}>
        <VirtualRows count={visibleTracks.length} pitch={60} overscan={12}>
          {#snippet row(i)}
            <PhoneSongRow tracks={visibleTracks} index={i} from={l.kind === "album" ? null : l} context={app.listTitle(l)} by={shared ? addedBy(ownPlaylist, cinfo, visibleTracks[i]) : l.kind === "album" && l.artist.startsWith("@") ? shownAddedBy(l.artist, l.title, visibleTracks[i]) : null} />
          {/snippet}
        </VirtualRows>
      </div>
    {/if}
  </SkeletonSwap>
  {#if pickMode}<div class="pick-room" aria-hidden="true"></div>{/if}
  <div style:height="24px"></div>
</div>

<style>
  /* Starts under the status bar (the bar above is see-through until scrolled). */
  .lv { position: relative; display: flex; flex-direction: column; gap: 8px; padding-top: var(--safe-top, env(safe-area-inset-top)); overflow-anchor: none; }
  .head-bg { position: absolute; top: 0; left: 0; right: 0; z-index: 0; pointer-events: none; opacity: 0; transition: opacity .35s ease-out; }
  .head-bg.on { opacity: 1; }
  /* The margin must change with scrollTop, even under the global reduced motion rule.
     A transition here can move a different control under the finger before touchend. */
  .reveal-slot { position: relative; z-index: 1; flex: none; margin-bottom: -8px; display: flex; align-items: flex-end; transition-property: none; }
  .reveal-bar { width: 100%; height: 56px; padding: 4px 16px 16px; display: flex; align-items: center; gap: 8px; transition: opacity .08s linear; }
  .msearch {
    flex: 1; min-width: 0; height: 36px; padding: 0 6px 0 11px; border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .08); display: flex; align-items: center; gap: 8px;
    transition: background-color .14s ease-out;
  }
  .msearch.focused { background: rgba(255, 255, 255, .13); }
  .msearch input { flex: 1; min-width: 0; height: 100%; background: none; border: 0; padding: 0; outline: none; font-size: calc(14px * var(--k)); color: var(--text); }
  .msearch input::placeholder { color: var(--faint); }
  .mclr { flex: none; width: 24px; height: 24px; border-radius: var(--corner-control); display: grid; place-items: center; }
  .mclr:active { background: rgba(255, 255, 255, .12); }
  .msort {
    flex: none; height: 36px; padding: 0 12px; border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .08); display: inline-flex; align-items: center; gap: 6px;
    font-size: calc(13px * var(--k)); font-weight: 500; color: var(--text); white-space: nowrap;
    transition: background-color .14s ease-out, color .14s ease-out;
  }
  .msort:active { background: rgba(255, 255, 255, .14); }
  .msort.on { color: var(--accent); background: rgba(var(--accent-rgb), .14); }
  .head { position: relative; z-index: 1; display: flex; flex-direction: column; gap: 4px; padding: 0 16px; }
  .head.no-art { padding-top: 56px; }
  .trow { display: flex; align-items: center; gap: 12px; }
  .tw { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .acts.mini { margin-top: 4px; margin-left: -10px; }
  .acts.mini:empty { display: none; }
  .pacts { flex: none; display: flex; align-items: center; gap: 4px; }
  .head.no-art.has-reveal { padding-top: 8px; }
  .art { display: flex; justify-content: center; padding: 20px 0 16px; }
  .art.edit { align-self: center; transition: transform .14s var(--ease); }
  .art.edit:active { transform: scale(.98); }
  .cv { display: block; transform-origin: 50% 0; will-change: transform, opacity; }
  .artist-cv { position: relative; }
  .artist-badge { position: absolute; right: 4px; bottom: 4px; width: 34px; height: 34px; border-radius: var(--corner-sm); background: var(--accent); border: 3px solid var(--bg); display: grid; place-items: center; }
  .kind { display: inline-flex; align-items: center; gap: 6px; font-size: calc(13px * var(--k)); font-weight: 500; color: var(--dim); }
  .artist-h1 { text-align: left; font: inherit; color: inherit; }
  .artist-h1:active { opacity: .75; }
  /* Same effect as coverFx, run by the browser along the page scroll past --rev. */
  .cv.sd { animation: cv-sink linear both; animation-timeline: --page; animation-range: calc(var(--rev, 0) * 1px) calc((var(--rev, 0) + var(--art)) * 1px); }
  @keyframes cv-sink {
    0% { transform: none; opacity: 1; }
    50% { opacity: 1; }
    100% { transform: translateY(calc(var(--art) * .5px)) scale(.5); opacity: 0; }
  }
  h1 { margin: 0; font-size: calc(24px * var(--k)); font-weight: 700; color: var(--text); }
  .n { font-size: calc(13px * var(--k)); color: var(--dim); }
  /* Owner, people who edit it and the invite button (round, overlapping). */
  .people { display: flex; align-items: center; gap: 10px; min-width: 0; margin: 4px 0 2px; animation: fade-in .25s var(--ease) both; }
  .plus { flex: none; width: 32px; height: 32px; box-sizing: border-box; border-radius: 50%; display: grid; place-items: center; background: rgba(255, 255, 255, .12); border: 2px solid rgba(0, 0, 0, .6); color: var(--text); position: relative; z-index: 4; transition: transform .12s var(--ease); }
  .plus:active { transform: scale(.92); }
  .avs { flex: none; display: inline-flex; align-items: center; }
  .avs.after { margin-left: -14px; }
  .av { display: inline-flex; position: relative; }
  .av + .av { margin-left: -10px; }
  .pname { min-width: 0; font-size: calc(14px * var(--k)); font-weight: 600; color: var(--text); text-align: left; }
  .desc { margin: 4px 0 0; font-size: calc(13px * var(--k)); line-height: 1.4; color: var(--dim); overflow: hidden; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow-wrap: anywhere; }
  .acts { margin-top: 8px; display: flex; align-items: center; gap: 4px; }
  @media (max-width: 307px) {
    .lv[data-kind="playlist"] .acts { margin-inline: -8px; gap: 0; }
  }
  .dl-act { flex: none; width: 40px; height: 40px; display: grid; place-items: center; border-radius: var(--corner-control); transition: background-color .12s; }
  .dl-act:active { background: rgba(255, 255, 255, .08); }
  .play { flex: none; width: 52px; height: 52px; border-radius: 50%; background: var(--accent); display: grid; place-items: center; }
  /* Stays under the top bar while the rows scroll. */
  .picks { position: sticky; top: calc(52px + var(--safe-top, env(safe-area-inset-top))); z-index: 3; padding: 0 16px; display: flex; flex-direction: column; }
  .pickbar { margin-top: 4px; height: 52px; padding: 0 6px; display: flex; align-items: center; gap: 4px; border-radius: var(--corner-md); background: #161618; }
  .pick-n { flex: 1; min-width: 0; padding: 0 4px; display: flex; align-items: baseline; gap: 6px; font-size: calc(14px * var(--k)); color: rgba(255, 255, 255, .72); white-space: nowrap; }
  .num { flex: none; font-size: calc(18px * var(--k)); font-weight: 700; color: var(--accent); display: inline-block; animation: pick-pop .22s var(--ease); }
  .hint { color: var(--dim); font-size: calc(13.5px * var(--k)); }
  .pk.x { width: 40px; padding: 0; justify-content: center; }
  .pk.all { height: 34px; background: rgba(255, 255, 255, .07); font-size: calc(13.5px * var(--k)); }
  @keyframes pick-pop { from { transform: scale(.7); } 60% { transform: scale(1.12); } to { transform: none; } }
  .pick-acts { position: fixed; left: 12px; right: 12px; z-index: 6; height: 62px; padding: 0 4px; display: flex; align-items: stretch; border-radius: var(--corner-control); background: #1c1c1f; }
  @keyframes pick-up { from { transform: translateY(24px); opacity: 0; } to { transform: none; opacity: 1; } }
  .pa { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 3px; border-radius: var(--corner-control); font-size: calc(11.5px * var(--k)); line-height: 13px; color: rgba(255, 255, 255, .88); text-align: center; transition: opacity .15s; }
  .pa span { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 0 2px; }
  .pa:active { background: rgba(255, 255, 255, .08); }
  .pa:disabled { opacity: .35; }
  .pa.danger { color: var(--danger); }
  .pick-room { height: 78px; }
  .pk { flex: none; height: 40px; padding: 0 12px; display: inline-flex; align-items: center; gap: 6px; border-radius: var(--corner-control); font-size: calc(14px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .85); }
  .pk:active { background: rgba(255, 255, 255, .08); }
  .pick-more { padding: 8px 16px 2px; display: flex; flex-wrap: wrap; gap: 8px; }
  .chip { height: 36px; padding: 0 12px 0 10px; display: inline-flex; align-items: center; gap: 6px; border-radius: var(--corner-sm); font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .8); background: rgba(255, 255, 255, .07); }
  .chip:active { background: rgba(255, 255, 255, .13); }
  .empty { position: relative; z-index: 1; margin: 0; padding: 8px 16px 0; font-size: calc(14px * var(--k)); color: var(--dim); }
  .fempty { position: relative; z-index: 1; display: flex; flex-direction: column; align-items: flex-start; gap: 10px; padding: 4px 16px 0; }
  .fempty .empty { padding: 0; }
  .rows { position: relative; z-index: 1; padding: 0 16px; }
  .rows :global(.row) { height: 60px; }
</style>

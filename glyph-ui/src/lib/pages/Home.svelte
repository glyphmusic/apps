<script lang="ts">
  // views.rs home: page column gap 24 (greeting heading, home cards, then
  // sections with gap 10): Recently played (songs and artists, newest
  // first, 12), New from artists you follow, Recommended, Glyph Charts. "Show
  // all" opens the full list (Recent) or a Section page. Empty parts are
  // left out (no greeting/cards for a new library, no empty Recently
  // played). While the feeds load: ASCII skeleton cards.
  import SectionTitle from "../components/SectionTitle.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import HomeCards from "./home/HomeCards.svelte";
  import HomeSection from "./home/HomeSection.svelte";
  import LookBlock from "./home/LookBlock.svelte";
  import Community from "./home/Community.svelte";
  import Personalized from "./home/Personalized.svelte";
  import HScroll from "./home/HScroll.svelte";
  import SongCard from "./home/SongCard.svelte";
  import ArtistCard from "./home/ArtistCard.svelte";
  import ListCard from "./home/ListCard.svelte";
  import ReleaseCard from "./home/ReleaseCard.svelte";
  import MixCard from "./home/MixCard.svelte";
  import CardSkeleton from "./home/CardSkeleton.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  import { app } from "../state.svelte";
  import { iconOv } from "../icon-overrides.svelte";
  import { onWeb } from "../web";
  import { dismissInstallBanner, openInstallSheet, pwa, triggerNativeInstall } from "../pwa.svelte";
  import { t } from "../i18n.svelte";
  import type { HomeFeed } from "../state/types";
  import { uniqBy } from "../fmt";
  import { listId, trackKey, type ListKey, type Track } from "../api/types";
  import { slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { leave } from "../motion";
  import { fx } from "../ui.svelte";
  import { hideHomeReleases, isReleaseHidden } from "../notifications.svelte";
  import type { Snippet } from "svelte";
  import MusicBrowse from "./MusicBrowse.svelte";
  import { glass } from "../glass/glass.svelte";
  import { homeSections } from "./home/sections.svelte";
  import { provideShelves } from "./home/card-fill.svelte";
  import { setTab } from "../settings/settings.svelte";

  provideShelves();

  const music = $derived(glass.musicStyle && !app.compact);
  const parts = $derived(music
    ? homeSections.visible.filter(part => !["greeting", "new_releases", "recs"].includes(part))
    : homeSections.visible);
  const showPlayed = $derived(parts.includes("charts") && homeSections.sources.includes("community_played"));
  const showLiked = $derived(parts.includes("charts") && homeSections.sources.includes("community_liked"));

  function customize() {
    app.openSettings("appearance");
    setTab("appearance", 1);
  }

  type HomeRecentEntry =
    | { kind: "song"; track: Track; key: string }
    | { kind: "artist"; name: string; track: Track | null; key: string }
    | { kind: "list"; list: ListKey; key: string };

  function validList(l: ListKey): boolean {
    if (l.kind === "recent") return false;
    if (l.kind === "playlist") return !!app.playlist(l.id);
    if (l.kind === "artist_liked") return app.listTracks(l).length > 0;
    if (l.kind === "mix") return app.listTracks(l).length > 0;
    return true;
  }

  // Collapse songs played from a list/playlist into that list's card while
  // keeping standalone songs (search, home, radio) and artist entries visible.
  const recent = $derived.by<HomeRecentEntry[]>(() => {
    const out: HomeRecentEntry[] = [];
    const seenLists = new Set<string>();
    const seenArtists = new Set<string>();
    const seenSongs = new Set<string>();
    for (const r of app.library.recent) {
      if (r.kind === "list") {
        if (!validList(r.list)) continue;
        const id = listId(r.list);
        if (seenLists.has(id)) continue;
        seenLists.add(id);
        out.push({ kind: "list", list: r.list, key: `l:${id}` });
      } else if (r.kind === "artist") {
        const ak = r.name.trim().toLowerCase();
        if (!ak || seenArtists.has(ak)) continue;
        seenArtists.add(ak);
        out.push({ kind: "artist", name: r.name, track: r.track ?? null, key: `a:${ak}` });
      } else if (r.kind === "song") {
        if (r.from && validList(r.from)) {
          const id = listId(r.from);
          if (seenLists.has(id)) continue;
          seenLists.add(id);
          out.push({ kind: "list", list: r.from, key: `l:${id}` });
        } else {
          const sk = trackKey(r.track);
          if (seenSongs.has(sk)) continue;
          seenSongs.add(sk);
          out.push({ kind: "song", track: r.track, key: `s:${sk}` });
        }
      }
      if (out.length >= 12) break;
    }
    return out;
  });
  // The tallest card decides how high the row is (a playlist adds its date).
  // It is there from the start, so filling the row does not move the page.
  const tallest = $derived.by(() => {
    const lines = (it: HomeRecentEntry) => it.kind === "song" ? 0
      : it.kind === "list" && it.list.kind === "playlist" && app.playlist(it.list.id)?.created_at ? 2 : 1;
    return recent.reduce((max, it, i) => (lines(it) > lines(recent[max]) ? i : max), 0);
  });
  const firstRecent = (n: number) => n > tallest ? recent.slice(0, n) : [...recent.slice(0, n), recent[tallest]];
  /** Recently played songs only (what a click on a song plays from). */
  // A new library (no likes, playlists, albums or history) shows no greeting,
  // no quick cards and no "Recently played": only what is actually there.
  const hasLibrary = $derived(
    app.library.liked.length > 0 || app.library.playlists.length > 0 || app.library.saved_albums.length > 0 || recent.length > 0,
  );
  const recentSongs = $derived(app.library.recent.flatMap((r) => (r.kind === "song" ? [r.track] : [])));
  // Settings > Playback > Content "Song suggestions" off: no Recommended row.
  const showRecs = $derived(app.config.ui.recommendations !== false);
  const tasteOn = $derived(app.config.taste?.enabled !== false);
  const recs = $derived(showRecs ? uniqBy(app.home.recs.filter((x) => app.allowed(x)), trackKey) : []);
  const mixes = $derived(showRecs && tasteOn ? (app.home.mixes ?? []).filter((m) => m.tracks.length > 0) : []);
  const trending = $derived(uniqBy(app.home.trending.filter((x) => app.allowed(x)), trackKey));
  const communityLiked = $derived(uniqBy((app.home.community_liked ?? []).filter((x) => app.allowed(x)), trackKey));
  const hot = $derived(uniqBy((app.home.community_hot ?? []).filter((x) => app.allowed(x)), trackKey));
  const communityPlayed = $derived(uniqBy((app.home.community_played ?? []).filter((x) => app.allowed(x)), trackKey));
  const releases = $derived(uniqBy(app.home.new_releases, (r) => r.id).filter((r) => !isReleaseHidden(r)));
  const loading = $derived(app.home.loading && !recs.length && !hot.length && !mixes.length && !communityLiked.length && !communityPlayed.length);
  // The charts arrive before the recommendations: their placeholder stays.
  const recsLoading = $derived(app.home.loading && !recs.length);
  // Only evaluated for a look that asks for native Home blocks. Keep these
  // tracks in the app, using the same filtered feeds as the built-in shelves.
  const feeds = $derived({
    mix: mixes[0]?.tracks ?? [], recs, recent: recentSongs, liked: app.library.liked,
    trending, community_played: communityPlayed, community_liked: communityLiked,
  });

  function playRecent(tr: Track) {
    const k = trackKey(tr);
    app.play(recentSongs, Math.max(0, recentSongs.findIndex((x) => trackKey(x) === k)));
  }
  // Fold the section gap with the row, leaving the shelf free to reach the page edge.
  function foldReleases(node: HTMLElement) {
    const height = node.offsetHeight;
    const gap = parseFloat(getComputedStyle(node.parentElement!).rowGap) || 0;
    return {
      duration: fx.reduce ? 0 : 240,
      easing: cubicOut,
      css: (k: number) => `height:${height * k}px; margin-bottom:${(k - 1) * gap}px; opacity:${k}; overflow-y:clip`,
    };
  }
  const showAll = (title: string, icon: string, tracks: typeof recs, feed: HomeFeed) => () => app.openSection({ title, icon, tracks, feed });
  const showInstallBanner = $derived(onWeb() && app.compact && !pwa.installed && !pwa.bannerDismissed);
  async function installFromBanner() {
    if (pwa.canPrompt) {
      const res = await triggerNativeInstall();
      if (res === "accepted") { app.toast(t("web.pwa.installed_toast")); return; }
      if (res === "dismissed") return;
    }
    openInstallSheet();
  }
</script>

<div class="home" data-part="home">
  {#if showInstallBanner}
    <div class="pwa-banner" transition:slide={{ duration: 200 }}>
      <img class="pwa-ic" src="{import.meta.env.BASE_URL}apple-touch-icon.png" alt="Glyph" width="40" height="40" />
      <div class="pwa-tx">
        <b class="trunc">{t(pwa.ios ? "web.pwa.banner.title_ios" : "web.pwa.banner.title")}</b>
        <span class="trunc">{t(pwa.ios ? "web.pwa.banner.sub_ios" : "web.pwa.banner.sub")}</span>
      </div>
      <button class="pwa-go" onclick={installFromBanner}>{t(pwa.ios ? "web.pwa.banner.add" : "web.pwa.banner.install")}</button>
      <button class="pwa-x" onclick={dismissInstallBanner} aria-label={t("tip.x")}><Icon name="x" size={15} /></button>
    </div>
  {/if}
  {#if music}<MusicBrowse home />{/if}
  <PluginSlot place="home.top" />
  {#key app.account?.handle}
    <Community hot={showPlayed ? hot : []} played={showPlayed ? communityPlayed : []} liked={showLiked ? communityLiked : []}
      showArtists={showPlayed} showPeople={parts.includes("people")} {sections} />
  {/key}
  {#snippet sections(charts: Snippet, people: Snippet)}
    {#each parts as part (part)}
      {@const block = homeSections.blocks.get(part)}
      {#if block}
        <LookBlock {block} {feeds} mix={mixes[0]} />
      {:else if part === "greeting"}
        <!-- Phones: the greeting sits in the compact header (views.rs TOUCH). -->
        {#if !app.compact && hasLibrary}<SectionTitle heading title={t("home.greeting")} />{/if}
      {:else if part === "cards"}
        {#if hasLibrary}<HomeCards />{/if}
      {:else if part === "recent"}
        {#if recent.length}
          <HomeSection section={part} icon="disc-3" title={t("home.recent")} accent={t("home.recent.hl")} more={() => app.openListView({ kind: "recent" })}>
            <HScroll total={recent.length}>
              {#snippet children(n)}
                {#each firstRecent(n) as it, i (it.key)}
                  {#if it.kind === "song"}
                    <SongCard track={it.track} onplay={() => playRecent(it.track)} from={{ list: { kind: "recent" }, index: i }} />
                  {:else if it.kind === "artist"}
                    <ArtistCard name={it.name} track={it.track} />
                  {:else if it.kind === "list"}
                    <ListCard list={it.list} />
                  {/if}
                {/each}
              {/snippet}
            </HScroll>
          </HomeSection>
        {/if}
      {:else if part === "new_releases"}
        {#if releases.length}
          <div transition:foldReleases>
            <HomeSection section={part} icon="sparkles" title={t("home.new_releases")} accent={t("home.new_releases.hl")}>
              {#snippet actions()}
                <IconButton name="x" size={22} box={app.compact ? 44 : 36} label={t("home.hide_releases")}
                  onclick={() => hideHomeReleases(releases)} />
              {/snippet}
              <HScroll total={releases.length}>
                {#snippet children(n)}{#each releases.slice(0, n) as r (r.id)}<div class="rel" out:leave={{ duration: fx.reduce ? 0 : 240, axis: "x" }}><ReleaseCard release={r} /></div>{/each}{/snippet}
              </HScroll>
            </HomeSection>
          </div>
        {/if}
      {:else if part === "mixes"}
        {#if mixes.length && !loading}
          <HomeSection section={part} icon="sparkles" title={t("taste.home.mixes")} accent={t("home.for_you")} more={() => app.navigate("taste")} moreLabel={t("taste.title")}>
            <HScroll total={mixes.length}>
              {#snippet children(n)}{#each mixes.slice(0, n) as mix, i (mix.id)}<MixCard {mix} n={i + 1} />{/each}{/snippet}
            </HScroll>
          </HomeSection>
        {/if}
      {:else if part === "personalized"}
        {#if showRecs && tasteOn}
          <Personalized recent={recentSongs} candidates={[...recs, ...mixes.flatMap((m) => m.tracks)]}
            popular={[...hot, ...trending, ...communityPlayed, ...communityLiked]} />
        {/if}
      {:else if part === "recs"}
        {#if showRecs && (recsLoading || recs.length)}
          <SkeletonSwap loading={recsLoading}>
            {#snippet skeleton()}
              <HomeSection section={part} icon={iconOv.style === "filled" ? "heart-fill" : "heart"} title={t("home.recs")} accent={t("home.for_you")}>
                <HScroll>{#each Array(7) as _, i}<CardSkeleton id="home-recs" {i} />{/each}</HScroll>
              </HomeSection>
            {/snippet}
            <HomeSection section={part} icon={iconOv.style === "filled" ? "heart-fill" : "heart"} title={t("home.recs")} accent={t("home.for_you")} more={showAll(t("home.recs"), iconOv.style === "filled" ? "heart-fill" : "heart", recs, "recs")}>
              <HScroll total={recs.length}>
                {#snippet children(n)}{#each recs.slice(0, n) as tr, i (trackKey(tr))}<SongCard track={tr} onplay={() => app.play(recs, i)} />{/each}{/snippet}
              </HScroll>
            </HomeSection>
          </SkeletonSwap>
        {/if}
      {:else if part === "charts"}
        {@render charts()}
      {:else if part === "people"}
        {@render people()}
      {/if}
    {/each}
  {/snippet}
  <PluginSlot place="home.bottom" />
  <button class="customize" onclick={customize}>
    <Icon name="sliders-horizontal" size={18} color="currentColor" />
    {t("home.customize")}
  </button>
</div>

<style>
  .customize { display: flex; align-items: center; align-self: center; gap: 8px; padding: 0 14px; min-height: 44px;
    color: var(--dim); font-size: var(--sm); font-weight: 600; border-radius: 10px; }
  .customize:hover, .customize:focus-visible { color: var(--text); background: var(--hover); }
  .rel { flex: none; display: flex; }
  .home { display: flex; flex-direction: column; gap: 24px; min-width: 0; }
  .home > :global(.hd) + :global(*) { margin-top: -10px; }
  :global(html.compact) .home { gap: 20px; }
  .pwa-banner {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 10px 10px 10px 12px;
    border-radius: 12px;
    background: rgba(255, 255, 255, .07);
  }
  .pwa-ic { flex: none; width: 40px; height: 40px; border-radius: 10px; background: #050505; }
  .pwa-tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .pwa-tx b { font-size: calc(13.5px * var(--k)); font-weight: 600; color: #fff; }
  .pwa-tx span { font-size: calc(12px * var(--k)); color: var(--dim); }
  .pwa-go {
    flex: none;
    height: 32px;
    padding: 0 13px;
    border-radius: 8px;
    background: var(--accent);
    color: #000;
    font-size: calc(12.5px * var(--k));
    font-weight: 600;
    white-space: nowrap;
    transition: opacity .12s, transform .14s var(--ease);
  }
  .pwa-go:active { opacity: .85; transform: scale(.95); }
  .pwa-x {
    flex: none;
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--faint);
  }
  .pwa-x:active { background: rgba(255, 255, 255, .1); color: #fff; }
</style>

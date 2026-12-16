<script lang="ts">
  // The page for `app.view` (ui/mod.rs main match). Every page switch fades
  // the new page in; the scroll frame fades out at its edges (fade_edges).
  import { untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { isRevisit } from "../revisit";
  import { app } from "../state.svelte";
  import { retainPlayer } from "../player-retention.svelte";
  import { restoreScrollPosition } from "../state/list-nav.svelte";
  import { listId } from "../api/types";
  import { t } from "../i18n.svelte";
  import { fadeEdges, fx, pageChrome } from "../ui.svelte";
  import ErrorCard from "../components/ErrorCard.svelte";
  import OverlayScrollbar from "./OverlayScrollbar.svelte";
  import MusicBrowse from "../pages/MusicBrowse.svelte";
  import Home from "../pages/Home.svelte";
  import Search from "../pages/Search.svelte";
  import Library from "../pages/Library.svelte";
  import ListView from "../pages/ListView.svelte";
  import Artist from "../pages/Artist.svelte";
  import Profile from "../pages/Profile.svelte";
  import Section from "../pages/Section.svelte";
  import Releases from "../pages/Releases.svelte";
  import Similar from "../pages/Similar.svelte";
  import Stats from "../pages/Stats.svelte";
  import Taste from "../pages/Taste.svelte";
  import Server from "../pages/Server.svelte";
  import Local from "../pages/Local.svelte";
  import NowPlaying from "../pages/NowPlaying.svelte";
  import PluginPage from "../pages/PluginPage.svelte";
  import Notifications from "../pages/Notifications.svelte";

  const pages = { home: Home, new: MusicBrowse, radio: MusicBrowse, search: Search, library: Library, list: ListView, artist: Artist, profile: Profile, section: Section, releases: Releases, similar: Similar, stats: Stats, taste: Taste, local: Local, now_playing: NowPlaying, server: Server, notifications: Notifications, plugin: PluginPage };
  // Keep the existing Home cards only for a direct round trip through
  // Now Playing. Detail pages depend on route data cleared on navigation.
  const playing = $derived(app.view === "now_playing");
  const keepPlayer = retainPlayer(() => playing && !app.compact);
  let homeMounted = $state(false);
  $effect(() => {
    if (!playing) homeMounted = app.view === "home";
  });
  const keepHome = $derived(playing && !app.compact && homeMounted && app.history.at(-1)?.view === "home");
  const page = $derived(keepHome ? "home" : app.view);
  const key = $derived(JSON.stringify([page, app.openList ? listId(app.openList) : null, app.openArtist, app.openProfile, app.section?.title, app.openPlugin]));
  const Current = $derived(pages[page]);
  let scroller: HTMLDivElement | undefined = $state();
  let pageHeight = $state(800);
  $effect(() => {
    void key;
    void app.libraryTab;
    const compact = app.compact;
    const sc = scroller;
    if (compact || playing || !sc) return;
    return untrack(() => {
      const target = app.consumePendingScroll();
      if (target != null && target > 0) return restoreScrollPosition(sc, target);
      sc.scrollTo(0, 0);
    });
  });
  // A page that throws while drawing shows a card; the rest of the app keeps working.
  function report(e: unknown) { console.error("[page]", e); }
  // Readable details: one header line, then the stack with long origins,
  // dev-server cache tags and Svelte's internal frames cut away.
  function errText(e: unknown) {
    if (!(e instanceof Error)) return String(e);
    const head = `${e.name}: ${e.message}`;
    const frames = (e.stack ?? "").split("\n").map((l) => l.trim()).filter((l) => l && l !== head && !l.includes("node_modules"))
      .map((l) => l.replace(/https?:\/\/[^/\s)]+\/(?:web\/)?/g, "").replace(/\?t=\d+/g, "").replace(/\$\.add_svelte_meta\.componentTag\s*/g, ""));
    return [head, ...frames].join("\n");
  }
</script>

{#snippet broken(e: unknown, reset: () => void)}
  <div class="broken">
    <ErrorCard compact title={t("error.page.title")} body={t("error.page.body")} detail={errText(e)} code="GX-WEB-004" onretry={reset} onback={app.history.length ? () => app.back() : undefined} />
  </div>
{/snippet}

{#if playing || keepPlayer()}
  <div class="fill" class:parked={!playing} inert={!playing} data-part="page-frame" class:enter={playing && !fx.reduce}><svelte:boundary onerror={report}><NowPlaying />{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary></div>
{/if}
{#if !playing || keepHome}
  <div class="frame" class:parked={playing} inert={playing} data-part="page-frame">
    <div class="scroll page-scroll" data-part="page-scroll" bind:this={scroller} bind:clientHeight={pageHeight} id={app.compact || playing ? undefined : "main-scroll"} use:fadeEdges={{ top: pageChrome.stickyTop ? 0 : 28, bottom: app.view === "list" && pageHeight < 540 ? 16 : 52, active: !app.compact && !playing }}>
      {#key key + app.localPageRevision}<div class="pg" data-part="page-content" class:revisit={isRevisit(key)} in:fade={{ duration: app.compact ? 0 : 200 }}><svelte:boundary onerror={report}><Current />{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary></div>{/key}
    </div>
    {#if !app.compact}
      <OverlayScrollbar el={scroller} />
    {/if}
  </div>
{/if}

<style>
  .broken { min-height: 60vh; min-width: 0; display: grid; grid-template-columns: minmax(0, 1fr); place-items: center; padding: 24px; }
  /* Phones: the frame scrolls, not the page, so the card is centred in the
     part of the frame not covered by the tab bar (and mini player). */
  :global(html.compact .main:has(.broken)) { container-type: size; }
  :global(html.compact) .broken { min-height: calc(100cqh - 2 * var(--page-top) - 58px - var(--safe-bottom, env(safe-area-inset-bottom))); padding: 0; }
  :global(html.compact .main:has(.with-mini)) .broken { min-height: calc(100cqh - 2 * var(--page-top) - 124px - var(--safe-bottom, env(safe-area-inset-bottom))); }
  /* A broken page fills the whole page area, so the card sits in its middle. */
  .pg:has(> .broken), .fill:has(> .broken) { display: flex; flex-direction: column; }
  .pg > :global(.broken), .fill > :global(.broken) { flex: 1; }
  .fill, .frame { position: relative; width: 100%; height: 100%; }
  .fill.enter { animation: player-in .2s ease-out; }
  @keyframes player-in { from { opacity: 0; } }
  .parked { position: absolute; inset: 0; visibility: hidden; content-visibility: hidden; }
  .page-scroll { position: absolute; inset: 0; scrollbar-width: none; -ms-overflow-style: none; }
  .page-scroll::-webkit-scrollbar { display: none; width: 0; height: 0; }
  .pg { min-height: 100%; padding: var(--page-top) var(--page-x) calc(var(--gap) * 3); }
</style>

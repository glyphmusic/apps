<script lang="ts">
  // The page for `app.view` (ui/mod.rs main match). Every page switch fades
  // the new page in; the scroll frame fades out at its edges (fade_edges).
  import { untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { app } from "../state.svelte";
  import { playlistScroll, restoreScrollPosition } from "../state/list-nav.svelte";
  import { listId } from "../api/types";
  import { t } from "../i18n.svelte";
  import { fadeEdges, pageChrome } from "../ui.svelte";
  import ErrorCard from "../components/ErrorCard.svelte";
  import OverlayScrollbar from "./OverlayScrollbar.svelte";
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

  const pages = { home: Home, search: Search, library: Library, list: ListView, artist: Artist, profile: Profile, section: Section, releases: Releases, similar: Similar, stats: Stats, taste: Taste, local: Local, now_playing: NowPlaying, server: Server, plugin: PluginPage };
  const key = $derived(JSON.stringify([app.view, app.openList ? listId(app.openList) : null, app.openArtist, app.openProfile, app.section?.title, app.openPlugin]));
  const Current = $derived(pages[app.view]);
  let scroller: HTMLDivElement | undefined = $state();
  $effect(() => {
    void key;
    void app.libraryTab;
    const compact = app.compact;
    const sc = scroller;
    if (compact || !sc) return;
    return untrack(() => {
      const target = app.consumePendingScroll();
      if (target != null && target > 0) return restoreScrollPosition(sc, target);
      sc.scrollTo(0, 0);
    });
  });
  // A page that throws while drawing shows a card; the rest of the app keeps working.
  function report(e: unknown) { console.error("[page]", e); }
  function errText(e: unknown) { return e instanceof Error ? `${e.name}: ${e.message}
${e.stack ?? ""}`.trim() : String(e); }
</script>

{#snippet broken(e: unknown, reset: () => void)}
  <div class="broken">
    <ErrorCard compact title={t("error.page.title")} body={t("error.page.body")} detail={errText(e)} code="GX-WEB-004" onretry={reset} onback={app.history.length ? () => app.back() : undefined} />
  </div>
{/snippet}

{#if app.view === "now_playing"}
  {#key key}<div class="fill" in:fade={{ duration: 200 }}><svelte:boundary onerror={report}><Current />{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary></div>{/key}
{:else}
  <div class="frame">
    <div class="scroll page-scroll" bind:this={scroller} id={app.compact ? undefined : "main-scroll"} use:fadeEdges={{ top: pageChrome.stickyTop ? 0 : 28, bottom: 52, active: !app.compact }}>
      {#key key}<div class="pg" in:fade={{ duration: app.compact ? 0 : 200 }}><svelte:boundary onerror={report}><Current />{#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}</svelte:boundary></div>{/key}
    </div>
    {#if !app.compact}
      <OverlayScrollbar
        el={scroller}
        framed={app.view === "list" || app.view === "section"}
        marker={app.view === "list" || app.view === "section" ? playlistScroll.marker : null}
        markerLabel={t("list.scroll_to_playing")}
        onmarkerclick={() => playlistScroll.jump?.()}
      />
    {/if}
  </div>
{/if}

<style>
  .broken { min-height: 60vh; display: grid; place-items: center; padding: 24px; }
  .fill, .frame { position: relative; width: 100%; height: 100%; }
  .page-scroll { position: absolute; inset: 0; scrollbar-width: none; -ms-overflow-style: none; }
  .page-scroll::-webkit-scrollbar { display: none; width: 0; height: 0; }
  .pg { min-height: 100%; padding: var(--page-top) var(--page-x) calc(var(--gap) * 3); }
</style>

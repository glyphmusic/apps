<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  // compact.rs search_bar + search_recent: idle, the "Search" header with the
  // full-width field under it; while typing a back arrow + the field. Without
  // a query: recent searches (or recently played), 64 px rows, 52 px art.
  // "plugins": pages and commands of running plugins matching the query, in
  // the same rows (the desktop shows them in the quick search); long press: Hide.
  import { fade, slide } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import Cover from "../components/Cover.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import SearchField from "../shell/SearchField.svelte";
  import Header from "./Header.svelte";
  import IconAction from "./IconAction.svelte";
  import { app } from "../state.svelte";
  import { phone } from "./cstate.svelte";
  import { t } from "../i18n.svelte";
  import { pickHistory } from "../pages/search/history-actions";
  import { profileHandle } from "../pages/search/history-filter";
  import type { SearchItem } from "../api/types";
  import { matchPluginItems, partMenu } from "../settings/plugin-parts.svelte";
  import PrivateSearchPill from "../components/PrivateSearchPill.svelte";
  let { part, bg = 0 }: { part: "bar" | "recent" | "plugins"; bg?: number } = $props();
  // The "Plugins" filter lists all that match; "All" shows the best few on top.
  const pluginItems = $derived(part === "plugins" ? (app.searchFilter === "plugins" ? matchPluginItems(app.searchQuery, 100, true) : matchPluginItems(app.searchQuery)) : []);
  const active = $derived(app.searchFocused || app.searchQuery.trim() !== "");
  const history = $derived(app.library.search_history.length > 0);
  const items = $derived<SearchItem[]>(history ? app.library.search_history : app.library.recent.flatMap((r): SearchItem[] => (r.kind === "song" ? [{ kind: "song", track: r.track }] : r.kind === "artist" ? [{ kind: "artist", name: r.name, track: r.track }] : [])).slice(0, 12));
  // Scrolled down: the profile picture and title slide away, only the
  // field stays on top. Comes back near the top. Only when the list is long
  // enough to stay scrolled once the header is gone (no flicker).
  let hdGone = $state(false);
  $effect(() => {
    const y = phone.scroll;
    if (!hdGone && y > 40) {
      const m = document.getElementById("main-scroll");
      if (!m || m.scrollHeight - m.clientHeight > 140) hdGone = true;
    } else if (hdGone && y < 8) hdGone = false;
  });
  function itemMenu(e: MouseEvent, it: SearchItem) {
    if (it.kind === "song") { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: it.track }); }
    else if (it.kind === "artist") { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: it.track ?? null, artist: it.name }); }
  }
</script>

{#if part === "bar"}
  <div style:background="rgba(10, 10, 10, {bg})">
    {#if !active}
      <div class="hdw" class:gone={hdGone} transition:slide={{ duration: 180 }}><div><Header title={t("nav.search")} /></div></div>
    {/if}
    <!-- Keep one SearchField mounted across active transitions so focusing it on tap never unmounts the input. -->
    <div class:bar={active} class:field={!active} class:up={!active && hdGone}>
      {#if active}
        <span transition:fade={{ duration: 140 }}><IconAction name="arrow-left" onclick={() => { app.setQuery(""); app.searchFocused = false; (document.activeElement as HTMLElement)?.blur(); }} /></span>
      {/if}
      <div class:flex1={active}><SearchField width={null} /></div>
    </div>
  </div>
{:else if part === "plugins"}
  {#each pluginItems as it (it.plugin + "/" + it.part)}
    <div class="it" onclick={it.run} oncontextmenu={(e) => partMenu(e, it.plugin, it.part, it.label)} onkeydown={() => {}} role="button" tabindex="-1">
      <span class="ph"><Icon name={it.icon} size={22} color="rgba(255,255,255,.6)" /></span>
      <span class="tx">
        <span class="t trunc">{it.label}</span>
        <span class="s trunc">{it.sub}</span>
      </span>
    </div>
  {/each}
{:else if !items.length}
  <div class="hrow"><PrivateSearchPill big /></div>
  <p class="hint">{t("search.empty.sub")}</p>
{:else}
  <div class="hrow"><h2>{history ? t("search.history") : t("search.recently_played")}</h2><PrivateSearchPill big /></div>
  {#each items as it, i}
    <div data-part="search-recent" class="it" onclick={() => pickHistory(it)} oncontextmenu={(e) => itemMenu(e, it)} onkeydown={() => {}} role="button" tabindex="-1">
      {#if it.kind === "song"}<Cover track={it.track} size={52} radius={4} />
      {:else if it.kind === "artist"}<ArtistAvatar name={it.name} track={it.track} size={52} iconSize={22} />
      {:else}<span class="ph"><Icon name={profileHandle(it) ? "user-round" : "search"} size={22} color="rgba(255,255,255,.6)" /></span>{/if}
      <span class="tx">
        <span class="t trunc">{it.kind === "song" ? it.track.title : it.kind === "artist" ? it.name : it.text}</span>
        <span class="s trunc" use:watchArtists={it.kind === "song" ? it.track : null}>{it.kind === "song" ? `${t("search.kind.song")} • ${artistLine(it.track)}` : it.kind === "artist" ? t("search.kind.artist") : profileHandle(it) ? t("search.kind.profile") : t("search.kind.query")}</span>
      </span>
      {#if history}<button class="x" aria-label={t("tip.x")} onclick={(e) => { e.stopPropagation(); app.removeSearchHistory(i); }}><Icon name="x" size={20} color="var(--dim)" /></button>{/if}
    </div>
  {/each}
{/if}

<style>
  .hdw { display: grid; grid-template-rows: 1fr; transition: grid-template-rows .22s var(--ease), opacity .18s var(--ease); }
  .hdw > div { min-height: 0; overflow: hidden; }
  .hdw.gone { grid-template-rows: 0fr; opacity: 0; pointer-events: none; }
  .bar { flex: none; height: 60px; padding: 0 16px 0 4px; display: flex; align-items: center; gap: 4px; }
  .field { padding: 0 16px 8px; transition: padding-top .22s var(--ease); }
  .field.up { padding-top: 8px; }
  .hint { margin: 0; padding-top: 24px; font-size: calc(14px * var(--k)); color: var(--dim); }
  .hrow { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .hrow > :global(.pp) { margin-left: auto; margin-bottom: 6px; }
  h2 { margin: 0; padding-bottom: 6px; font-size: calc(18px * var(--k)); font-weight: 700; color: var(--text); }
  .it { height: 64px; margin: 0 -8px; padding: 0 8px; display: flex; align-items: center; gap: 12px; border-radius: 8px; transition: background-color .12s var(--ease), transform .16s var(--ease); }
  .it:active { background: rgba(255, 255, 255, .05); transform: scale(.98); }
  .ph { flex: none; width: 52px; height: 52px; border-radius: 4px; background: rgba(255, 255, 255, .08); display: grid; place-items: center; }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .t { font-size: calc(15px * var(--k)); color: var(--text); }
  .s { font-size: calc(12.5px * var(--k)); color: var(--dim); }
  .x { flex: none; width: 40px; height: 40px; border-radius: 10px; display: grid; place-items: center; }
</style>

<script lang="ts">
  // ui/local.rs view() + body() + crumbs(): "Local files", the music folders
  // on this computer by folder, artist, album or as one list of songs. Files
  // play where they are; nothing is copied or uploaded.
  //  page: gap 16; back pill; head (round play 44 + heading + info line
  //  mono 11.5 faint; bordered actions: shuffle / rescan / add folder, h 32,
  //  px 14, radius 8); tabs (chips: folders / artists / albums / songs) with
  //  a 240 x 32 filter field; crumbs ("Folders > Music > Album", the last
  //  one semibold); body: empty state with "add folder" (no folders), the
  //  folder rows (each with a remove x), subfolders + songs, artists,
  //  albums (cover 40) or songs (rows 56, virtualised).
  import { onMount } from "svelte";
  import { fade, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { ink } from "../ui.svelte";
  import Button from "../components/Button.svelte";
  import Chip from "../components/Chip.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import Cover from "../components/Cover.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import RoundPlay from "./lists/RoundPlay.svelte";
  import SongRow from "../components/SongRow.svelte";
  import { tip } from "../ui.svelte";
  import EntryRow from "./local/EntryRow.svelte";
  import VirtualRows from "../components/VirtualRows.svelte";
  import {
    addFolder, displayName, emptyPage, local, LOCAL_ALBUMS, LOCAL_ARTISTS, LOCAL_FOLDERS, LOCAL_SONGS, openAlbum, openArtist, openDir, openLocal, pageArgs, playLocal,
    localPageMenu, removeFolder, rescan, roots, setTab, shortcutMenu, shortcutName, shortcutOf, up, type LocalPage,
  } from "./local/local.svelte";
  import { listShuffleAction } from "./lists/shuffle-action";

  let page = $state<LocalPage>(emptyPage());
  let loaded = $state(false);
  let tick = $state(0);
  let query = $state(local.query);
  // Phone: the search field opens with the magnifier at the top (stays open while it holds text).
  let searchOpen = $state(local.query !== "");
  let searchEl = $state<HTMLInputElement | undefined>();
  function toggleSearch() {
    if (searchOpen) { searchOpen = false; query = ""; }
    else { searchOpen = true; requestAnimationFrame(() => searchEl?.focus()); }
  }
  let lastLocalQuery = local.query;
  const rs = $derived(roots());
  const filtered = $derived(local.query.trim() !== "");

  onMount(() => {
    openLocal();
    // While a scan runs the page asks again for the progress.
    const id = setInterval(() => { if (local.scanning) tick++; }, 700);
    // Back from another app (a file manager, a download): look for new songs.
    const back = () => { if (!document.hidden && roots().length) rescan(); };
    document.addEventListener("visibilitychange", back);
    return () => { clearInterval(id); document.removeEventListener("visibilitychange", back); };
  });

  $effect(() => {
    void app.pageRefresh;
    void [local.tab, local.dir, local.artist, local.album, local.query, local.gen, local.scanning, tick, JSON.stringify(rs)];
    let alive = true;
    backend().call<LocalPage>("local_page", pageArgs()).then((p) => { if (alive && p) { page = p; loaded = true; } });
    return () => { alive = false; };
  });

  // Keep the input field aligned when URL navigation updates `local.query`.
  $effect(() => {
    const lq = local.query;
    if (lq !== lastLocalQuery) { lastLocalQuery = lq; query = lq; }
  });

  // The filter is applied a moment after typing.
  $effect(() => {
    const q = query;
    const id = setTimeout(() => { lastLocalQuery = q; local.query = q; }, 150);
    return () => clearTimeout(id);
  });

  // Back to the top when the tab, folder, artist or album changes.
  $effect(() => {
    void [local.tab, local.dir, local.artist, local.album];
    document.getElementById("main-scroll")?.scrollTo(0, 0);
  });

  const hasSongs = $derived(page.total > 0);
  const here = $derived(!!app.player.current?.id.startsWith("file:"));
  const nSongs = (n: number) => tf("common.n_songs", { n });
  /** "7 folders · 45 songs", or only the songs when there is no subfolder. */
  const dirSub = (d: { count: number; folders?: number }) =>
    d.folders ? `${d.folders === 1 ? t("local.one_folder") : tf("local.n_folders", { n: d.folders })} · ${nSongs(d.count)}` : nSongs(d.count);
  const info = $derived(
    page.progress ? tf("local.scanning", { done: page.progress[0], total: page.progress[1] })
      : local.scanning ? t("local.scanning_start")
        : tf("local.info", { n: page.total, folders: rs.length }),
  );

  const TABS: [number, string][] = [[LOCAL_FOLDERS, "local.tab.folders"], [LOCAL_ARTISTS, "local.tab.artists"], [LOCAL_ALBUMS, "local.tab.albums"], [LOCAL_SONGS, "local.tab.songs"]];

  /** "Folders > Music > Album" (folders tab), "Artists > Name", "Albums > Title". */
  const crumbs = $derived.by((): { label: string; go: (() => void) | null }[] | null => {
    if (local.tab === LOCAL_FOLDERS) {
      const dir = local.dir;
      if (!dir) return null;
      const out: { label: string; go: (() => void) | null }[] = [{ label: t("local.tab.folders"), go: () => openDir(null) }];
      const root = rs.find((r) => dir.startsWith(r));
      if (root) {
        let cur = root;
        out.push({ label: displayName(cur), go: () => openDir(root) });
        for (const part of dir.slice(root.length).split(/[\\/]/).filter(Boolean)) {
          cur = `${cur.replace(/[\\/]+$/, "")}/${part}`;
          const target = cur;
          out.push({ label: part, go: () => openDir(target) });
        }
      }
      return out;
    }
    if (local.tab === LOCAL_ARTISTS && local.artist) return [{ label: t("local.tab.artists"), go: () => openArtist(null) }, { label: local.artist, go: null }];
    if (local.tab === LOCAL_ALBUMS && local.album) return [{ label: t("local.tab.albums"), go: () => openAlbum(null) }, { label: `${local.album[0]} · ${local.album[1]}`, go: null }];
    return null;
  });

  let pgW = $state(900);
  const narrow = $derived(pgW < 540);
  const heroTitleSize = $derived(
    narrow ? "calc(24px * var(--k))"
    : pgW < 740 ? "calc(clamp(24px, 3.6vw, 32px) * var(--k))"
    : "calc(clamp(28px, 3.4vw, 42px) * var(--k))",
  );

  /** The search field grows open (height, width from the left, fade) and closes the same way. */
  function expand(node: HTMLElement) {
    const h = node.offsetHeight;
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    return {
      duration: still ? 0 : 240,
      easing: cubicOut,
      css: (k: number) => `height: ${k * h}px; opacity: ${k}; transform: scaleX(${0.6 + 0.4 * k}); transform-origin: left center; overflow: hidden;`,
    };
  }

  function playPause() { if (here) app.togglePlay(); else playLocal(app.player.shuffle); }
  function toggleShuffle() {
    const action = listShuffleAction(here, app.player.shuffle);
    if (action === "turn_off") app.setShuffle(false);
    else if (action === "turn_on") app.setShuffle(true);
    else playLocal(true);
  }
</script>

<div class="pg" role="region" aria-label={t("local.title")} bind:clientWidth={pgW} oncontextmenu={localPageMenu}>
  <!-- Phone: the top bar already shows "Local files" (like Your taste), so no card and no big title. -->
  <header class="hero" class:flat={app.compact}>
    {#if !app.compact}<div class="hero-bg" aria-hidden="true"></div>{/if}
    {#if !app.compact || rs.length}
    <div class="hinfo">
      {#if !app.compact}
        <span class="kind" use:ink>{t("nav.library")}</span>
        <h1 class="title" style:font-size={heroTitleSize} use:ink>{t("local.title")}</h1>
      {/if}
      {#if rs.length}<div class="info" use:ink>{info}</div>{/if}
    </div>
    {/if}
    {#if rs.length}
    <div class="acts">
      <div class="acts-l">
        {#if hasSongs}
          <RoundPlay size={48} playing={here && app.playing} loading={here && app.loading} onclick={playPause} />
          <IconButton name="shuffle" size={19} box={38} label={t("local.shuffle")} color={app.player.shuffle ? "var(--accent)" : undefined} pressed={app.player.shuffle} onclick={toggleShuffle} />
        {/if}
        {#if narrow}
          {#if hasSongs}<IconButton name="search" size={19} box={38} label={t("local.search")} pressed={searchOpen} color={searchOpen ? "var(--accent)" : undefined} onclick={toggleSearch} />{/if}
          <IconButton name="folder-plus" size={19} box={38} label={t("local.add")} onclick={addFolder} />
        {:else}
          <button class="act" class:busy={local.scanning} onclick={rescan}><Icon name="refresh-cw" size={14} color="rgba(255,255,255,.9)" />{t("local.rescan")}</button>
          <button class="act" onclick={addFolder}><Icon name="folder-plus" size={14} color="rgba(255,255,255,.9)" />{t("local.add")}</button>
        {/if}
      </div>
    </div>
    {/if}
  </header>

  {#if rs.length}
  <div class="tabs">
    <div class="chips">
      {#each TABS as [k, key] (k)}<Chip on={local.tab === k} onclick={() => setTab(k)}>{t(key)}</Chip>{/each}
    </div>
    {#if hasSongs && (!narrow || searchOpen)}
      <label class="field" transition:expand>
        <Icon name="search" size={14} color="rgba(255,255,255,.5)" />
        <input bind:this={searchEl} bind:value={query} placeholder={t("local.search")} spellcheck="false" />
      </label>
    {/if}
  </div>
  {/if}

  {#if crumbs}
    <div class="crumbs" transition:slide={{ duration: 160 }}>
      <IconButton name="arrow-left" size={14} color="var(--dim)" label={t("common.back")} onclick={() => up()} />
      {#each crumbs as c, i (i)}
        <span class="crumb">
          {#if i > 0}<Icon name="chevron-right" size={13} color="var(--faint)" />{/if}
          {#if c.go && i + 1 < crumbs.length}
            <button class="cl" onclick={c.go}>{c.label}</button>
          {:else}
            <span class="cl last">{c.label}</span>
          {/if}
        </span>
      {/each}
      <!-- Play in a folder takes only its own songs; this adds the subfolders. -->
      {#if local.tab === LOCAL_FOLDERS && page.dirs.length && page.tracks.length}
        <span class="deep" transition:fade={{ duration: 140 }}><Chip on={local.deep} onclick={() => (local.deep = !local.deep)}>{t("local.deep")}</Chip></span>
      {/if}
    </div>
  {/if}

  <div class="body">
    {#if !rs.length}
      <div class="empty">
        <EmptyState icon="music-2" title={t("local.empty.title")} sub={t("local.empty.sub")} />
        <Button kind="primary" onclick={addFolder}>{t("local.add")}</Button>
      </div>
    {:else if !loaded}
      <div class="load" use:ink>{t("local.scanning_start")}</div>
    {:else if local.tab === LOCAL_FOLDERS && local.dir == null}
      <!-- The music folders themselves; each can be removed again. -->
      <div class="list">
        {#each page.dirs as d, i (d.path)}
          {@const sc = shortcutOf(d.path)}
          <EntryRow icon={sc?.icon ?? "folder"} name={sc ? shortcutName(sc) : d.name || displayName(d.path)} sub={narrow ? dirSub(d) : `${dirSub(d)} · ${d.path}`} delay={Math.min(i, 8) * 30} onclick={() => openDir(d.path)} onmenu={(e) => shortcutMenu(e, d.path)}>
            {#snippet extra()}
              <span use:tip={t("local.remove")} class="rm"><IconButton name="x" size={14} color="var(--dim)" notip label={t("local.remove")} onclick={(e) => { e.stopPropagation(); removeFolder(d.path); }} /></span>
            {/snippet}
          </EntryRow>
        {/each}
        {#if !narrow}<div class="note" use:ink>{t("local.note")}</div>{/if}
      </div>
    {:else if local.tab === LOCAL_FOLDERS}
      {#if !page.dirs.length && !page.tracks.length}
        {#if filtered}<EmptyState icon="music-2" title={t("local.none.title")} sub={t("local.none.sub")} />
        {:else}<EmptyState icon="music-2" title={t("local.folder_empty.title")} sub={t("local.folder_empty.sub")} />{/if}
      {:else}
        <div class="list">
          {#each page.dirs as d, i (d.path)}
            {@const sc = shortcutOf(d.path)}
            <EntryRow icon={sc?.icon ?? "folder"} name={sc ? shortcutName(sc) : d.name || displayName(d.path)} sub={dirSub(d)} delay={Math.min(i, 8) * 30} onclick={() => openDir(d.path)} onmenu={(e) => shortcutMenu(e, d.path)} />
          {/each}
        </div>
        <VirtualRows count={page.tracks.length}>
          {#snippet row(i)}<SongRow tracks={page.tracks} index={i} context={t("local.title")} />{/snippet}
        </VirtualRows>
      {/if}
    {:else if local.tab === LOCAL_ARTISTS && local.artist == null}
      {#if !page.artists.length}
        <EmptyState icon="music-2" title={t("local.none.title")} sub={t("local.none.sub")} />
      {:else}
        <VirtualRows count={page.artists.length}>
          {#snippet row(i)}<EntryRow icon="user-round" name={page.artists[i].name} sub={nSongs(page.artists[i].count)} onclick={() => openArtist(page.artists[i].name)} />{/snippet}
        </VirtualRows>
      {/if}
    {:else if local.tab === LOCAL_ALBUMS && local.album == null}
      {#if !page.albums.length}
        <EmptyState icon="music-2" title={t("local.none.title")} sub={t("local.none.sub")} />
      {:else}
        <VirtualRows count={page.albums.length}>
          {#snippet row(i)}
            {@const a = page.albums[i]}
            <EntryRow name={a.title} sub="{a.artist} · {nSongs(a.count)}" onclick={() => openAlbum([a.title, a.artist])}>
              {#snippet art()}<Cover track={a.cover} size={40} />{/snippet}
            </EntryRow>
          {/snippet}
        </VirtualRows>
      {/if}
    {:else if !page.tracks.length}
      {#if filtered || local.scanning}<EmptyState icon="music-2" title={t("local.none.title")} sub={t("local.none.sub")} />
      {:else}<EmptyState icon="music-2" title={t("local.no_songs.title")} sub={t("local.no_songs.sub")} />{/if}
    {:else}
      <VirtualRows count={page.tracks.length}>
        {#snippet row(i)}<SongRow tracks={page.tracks} index={i} context={t("local.title")} />{/snippet}
      </VirtualRows>
    {/if}
  </div>
</div>

<style>
  .pg { display: flex; flex-direction: column; gap: 16px; min-width: 0; padding-bottom: 20px; }
  .hero { position: relative; isolation: isolate; margin: -12px calc(-1 * var(--page-x)) 0; padding: 20px var(--page-x) 14px; border-radius: var(--corner-md) var(--corner-md) 0 0; display: flex; flex-direction: column; gap: 18px; }
  .hero.flat { margin: 0; padding: 0; border-radius: 0; gap: 12px; }
  .hero-bg { position: absolute; inset: 0; border-radius: inherit; pointer-events: none; z-index: 0; background: linear-gradient(180deg, rgba(255, 255, 255, .09) 0%, rgba(255, 255, 255, .025) 58%, rgba(255, 255, 255, 0) 100%); }
  .hinfo { position: relative; z-index: 1; display: flex; flex-direction: column; gap: 6px; min-width: 0; }
  .kind { font-size: var(--sm); font-weight: 500; line-height: 18px; color: var(--dim); }
  .title { margin: 0; font-weight: 700; line-height: 1.12; letter-spacing: -.02em; color: var(--text); }
  .info { font-size: var(--sm); color: var(--faint); }
  .acts { position: relative; z-index: 1; display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; min-height: 50px; padding-top: 2px; }
  .acts-l { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  /* action: h 32, px 14, radius 8, solid dark surface, sm, white 90 % */
  .act { display: flex; align-items: center; gap: 6px; height: 32px; padding: 0 14px; border-radius: var(--corner-control); background: #222226; font-size: var(--sm); color: rgba(255, 255, 255, .9); transition: background-color .12s ease-out, opacity .15s; }
  .act:hover { background: #28282d; }
  .act.busy { opacity: .5; }
  .tabs { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 10px; }
  .chips { display: flex; gap: 8px; min-width: 0; max-width: 100%; overflow-x: auto; scrollbar-width: none; }
  .chips::-webkit-scrollbar { display: none; }
  .field { display: flex; align-items: center; gap: 8px; width: 240px; height: 32px; padding: 0 10px; border-radius: var(--corner-control); background: #1c1c1f; font-size: var(--sm); transition: border-color .15s; }
  .field:focus-within { border-color: rgba(255, 255, 255, .2); }
  @media (max-width: 540px) { .field { width: 100%; } }
  .field input { flex: 1; min-width: 0; background: none; border: 0; padding: 0; outline: none; font-size: var(--sm); }
  .field input::placeholder { color: rgba(255, 255, 255, .4); }
  .crumbs { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
  .deep { margin-left: auto; }
  .crumb { display: flex; align-items: center; gap: 4px; }
  .cl { padding: 0 4px; border-radius: var(--corner-control); font-size: var(--sm); color: var(--dim); transition: color .12s; }
  button.cl:hover { color: var(--text); }
  .cl.last { font-weight: 600; color: var(--text); }
  .body { display: flex; flex-direction: column; }
  .empty { display: flex; flex-direction: column; align-items: flex-start; gap: 14px; }
  .list { display: flex; flex-direction: column; }
  .rm { display: inline-flex; }
  .note { padding-top: 12px; font-size: var(--xs); color: var(--faint); }
  .load { padding: 24px 0; font-size: var(--sm); color: var(--dim); }
</style>

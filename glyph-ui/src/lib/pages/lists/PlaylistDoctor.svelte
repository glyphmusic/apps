<script lang="ts">
  import ArtistLinks from "../../components/ArtistLinks.svelte";
  import { artistLine, watchArtists } from "../../state/track-artists.svelte";
  import { tick, untrack } from "svelte";
  import { dialogFocus } from "../../dialog-focus";
  import { glassFade } from "../../glass/transitions";
  import type { Playlist, Track } from "../../api/types";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { fx, tip } from "../../ui.svelte";
  import { revealPlaylistEntry } from "../../state/list-nav.svelte";
  import { decoOf } from "../../plugin-songs.svelte";
  import { backend } from "../../api/backend";
  import { checkUnavailable, isUnavailable } from "../../unavailable.svelte";
  import { drag, sheetIn, sheetOut, shouldClose } from "../../compact/cstate.svelte";
  import ModalLayer from "../../overlays/ModalLayer.svelte";
  import Icon from "../../components/Icon.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import Button from "../../components/Button.svelte";
  import ListCover from "../../components/ListCover.svelte";
  import { netDown } from "../../net.svelte";
  import { inspectPlaylist, type Finding } from "./doctor";
  import { CheckFeedback } from "./doctor-feedback.svelte";
  import { checkScope, rememberSheet, restoreSheet, sheetPosition } from "./doctor-position";

  let { playlist, sidebar = false }: { playlist: Playlist; sidebar?: boolean } = $props();
  let panel = $state<HTMLElement>();
  let pull = $state(0);
  let results = $state<HTMLDivElement>();
  let removing = $state(false);
  let expanded = $state<string | null>(null);
  const actionSize = $derived(sidebar ? 32 : 48);
  const findings = $derived(inspectPlaylist(playlist.tracks, isUnavailable));
  const online = $derived(!playlist.local_only && !netDown() && !app.config.storage.data_saver
    && app.config.taste?.enabled !== false && app.config.taste?.server_collab !== false
    && !/^(off|direct)$/i.test(app.config.server_url.trim()) && backend().kind !== "demo"
    && !!globalThis.crypto?.subtle);
  const scope = $derived(checkScope(app.config.server_url, app.account?.handle, playlist.id));
  const feedback = $derived(new CheckFeedback(scope, online, !!app.account));
  const hidden = $derived(findings.filter(item => feedback.hidden.has(item.occurrence)));
  const items = $derived(findings.filter(item => !feedback.hidden.has(item.occurrence))
    .sort((a, b) => feedback.rank(b) - feedback.rank(a)));
  const saved = untrack(() => sidebar ? undefined : sheetPosition(scope));
  let limit = $state(saved?.limit ?? 10);
  let showHidden = $state(saved?.showHidden ?? false);
  let resuming = $state(!!saved);
  let jumped: number | undefined;
  let failed = $state<string | null>(null);

  function stopResume() { resuming = false; }

  // Capture the rendered playlist before its parent clears the selection.
  $effect(() => {
    if (sidebar || !panel || !results) return;
    const dialog = panel, list = results, key = scope, rows = findings;
    const remember = () => rememberSheet(key, list, rows, limit, showHidden, jumped);
    dialog.addEventListener("outrostart", remember);
    return () => dialog.removeEventListener("outrostart", remember);
  });

  // Feedback and availability can reorder the results after the first paint.
  // Keep the anchor in view until the listener takes over.
  $effect.pre(() => {
    if (!resuming || !saved?.occurrence) return;
    const index = items.findIndex(item => item.occurrence === saved.occurrence);
    if (index >= limit) limit += 20 * Math.ceil((index + 1 - limit) / 20);
  });
  $effect(() => {
    if (!resuming || !saved || !results) return;
    void items;
    void hidden;
    restoreSheet(results, saved, findings);
  });

  $effect(() => {
    const current = feedback;
    void current.load(findings, () => current === feedback && app.playlistCheckId === playlist.id);
  });

  async function reveal(item: Finding) {
    expanded = null;
    const found = await revealPlaylistEntry(playlist, item.index, item.track);
    if (found && !sidebar && app.playlistCheckId === playlist.id) {
      jumped = item.index;
      close();
    }
  }

  async function rate(item: Finding, vote: number) {
    expanded = null;
    failed = null;
    try { await feedback.rate(item, vote); }
    catch { failed = item.key; }
  }

  function hide(item: Finding, row: number) {
    expanded = null;
    feedback.hide(item, true);
    void focusResult(row);
  }

  async function restore(item: Finding) {
    feedback.hide(item, false);
    const row = items.indexOf(item);
    limit = Math.max(limit, row + 1);
    if (!hidden.length) showHidden = false;
    await focusResult(row, true);
  }

  function close() {
    app.playlistCheckId = null;
    if (sidebar) document.querySelector<HTMLElement>('[data-control="playlist-check"]')?.focus({ preventScroll: true });
  }
  function positionActions(menu: HTMLElement) {
    const trigger = menu.previousElementSibling!.querySelector<HTMLElement>('[data-control="check-more"]')!;
    const rect = trigger.getBoundingClientRect();
    menu.showPopover();
    const below = innerHeight - rect.bottom - 14;
    const above = rect.top - 14;
    const up = below < menu.offsetHeight && above > below;
    menu.style.maxHeight = Math.max(0, up ? above : below) + "px";
    menu.style.right = Math.max(8, innerWidth - rect.right) + "px";
    menu.style.top = (up ? rect.top - menu.offsetHeight - 6 : rect.bottom + 6) + "px";
    const dismiss = () => { expanded = null; };
    const outside = (event: Event) => {
      if (!menu.contains(event.target as Node) && !trigger.contains(event.target as Node)) dismiss();
    };
    const controller = new AbortController();
    const options = { capture: true, signal: controller.signal };
    document.addEventListener("pointerdown", outside, options);
    document.addEventListener("focusin", outside, options);
    document.addEventListener("scroll", outside, options);
    window.addEventListener("resize", dismiss, options);
    return { destroy: () => controller.abort() };
  }
  function dismissActions(event: KeyboardEvent) {
    if (event.key !== "Escape" || !expanded || !panel?.contains(event.target as Node)) return;
    event.preventDefault();
    panel.querySelector<HTMLElement>('[data-control="check-more"][aria-pressed="true"]')?.focus();
    expanded = null;
  }
  // When an action disappears, continue at the next result or the dialog itself.
  async function focusResult(row: number, scroll = false) {
    await tick();
    if (!panel?.isConnected || app.playlistCheckId !== playlist.id) return;
    const buttons = panel.querySelectorAll<HTMLButtonElement>('.issue .jump');
    (buttons[row] ?? buttons[row - 1] ?? panel.querySelector<HTMLButtonElement>(".hidden-toggle button") ?? panel).focus({ preventScroll: !scroll });
  }
  function showMore() {
    const firstNew = limit;
    limit += 20;
    void focusResult(firstNew);
  }

  $effect(() => {
    if (app.config.storage.data_saver || app.config.taste?.server_collab === false || playlist.local_only) return;
    const rows = playlist.tracks;
    let i = 0;
    const timer = setInterval(() => {
      rows.slice(i, i + 75).forEach(checkUnavailable);
      i += 75;
      if (i >= rows.length) clearInterval(timer);
    }, 350);
    return () => clearInterval(timer);
  });

  async function remove(track: Track, index: number, row: number) {
    const list = { kind: "playlist" as const, id: playlist.id };
    if (removing || app.playlist(list.id)?.tracks[index] !== track) return;
    expanded = null;
    const name = playlist.name;
    removing = true;
    try {
      await app.removeFromList(list, index);
      app.toast(tf("toast.removed_from", { name }) + " · " + track.title, "ok", {
        label: t("toast.undo"), run: () => backend().call("list_insert", { list, index, track }),
      });
    } catch (e) { app.toastProblem(String(e)); }
    finally {
      removing = false;
      if (document.activeElement === document.body) void focusResult(row);
    }
  }
</script>

<svelte:window onkeydowncapture={dismissActions} />

{#snippet result(item: Finding)}
  <button class="jump" data-finding={sidebar ? undefined : item.index} type="button" disabled={!!decoOf(item.track)?.hide}
    use:tip={sidebar ? t("doctor.jump") : undefined}
    aria-label={`${t("doctor.jump")} · ${item.index + 1} · ${item.track.title} · ${artistLine(item.track)} · ${t("doctor." + item.issue)}`}
    onclick={() => reveal(item)}>
    <span class="mono">{item.index + 1}</span>
    <span class="song" id="playlist-check-song-{item.index}">
      <strong class="trunc">{item.track.title}</strong>
      <ArtistLinks track={item.track} />
      <span class="reason">{t("doctor." + item.issue)}</span>
    </span>
  </button>
{/snippet}

{#snippet content()}
  <header>
    {#if !sidebar}<ListCover list={{ kind: "playlist", id: playlist.id }} size={42} />{/if}
    <div class="title">
      <h2 id="playlist-check-title">{t("doctor.title")}</h2>
      {#if !sidebar}<span class="trunc">{playlist.name}</span>{/if}
    </div>
    <IconButton name="x" size={sidebar ? 16 : 18} box={actionSize} label={t("common.close")} notip={!sidebar} onclick={close} />
  </header>
  <div class="results scroll" bind:this={results}>
    {#each items.slice(0, limit) as item, row (item.occurrence)}
      {@const tr = item.track}
      {@const scopeLabel = t(feedback.shares(item) ? "doctor.shared" : "doctor.local")}
      <div class="issue" role="group" aria-labelledby="playlist-check-song-{item.index}">
        {@render result(item)}
        <div class="song-actions">
          {#each [1, -1] as vote}
            {@const selected = feedback.mine(item) === vote}
            <IconButton name={vote === 1 ? "thumbs-up" : "thumbs-down"} size={16} box={actionSize}
              label={t(vote === 1 ? "doctor.helpful" : "doctor.unhelpful") + " · " + scopeLabel} notip={!sidebar}
              pressed={selected} color={selected ? "var(--accent)" : "var(--dim)"}
              disabled={feedback.busy.has(item.key)} onclick={() => rate(item, vote)} />
          {/each}
          <IconButton name="ellipsis-vertical" control="check-more" size={16} box={actionSize}
            label={t("tip.ellipsis-vertical")} notip={!sidebar} pressed={expanded === item.occurrence}
            onclick={() => expanded = expanded === item.occurrence ? null : item.occurrence} />
        </div>
        {#if expanded === item.occurrence}
          <div class="options" popover="manual" use:positionActions>
            <Button kind="text" icon="eye-off" onclick={() => hide(item, row)}>{t("ctx.hide")}</Button>
            <Button kind="text" icon="search" onclick={() => { close(); app.searchFor(tr.artist + " " + tr.title); }}>{t("nav.search")}</Button>
            <Button kind="text" class="remove" icon="trash-2" disabled={removing} onclick={() => remove(tr, item.index, row)}>{t("ctx.remove")}</Button>
          </div>
        {/if}
        {#if failed === item.key}<span class="failed" role="alert">{t("doctor.failed")}</span>{/if}
      </div>
    {:else}
      {#if !hidden.length}
        <div class="ok" role="status"><Icon name="check" size={23} color="var(--accent)" />{t("doctor.ok")}</div>
      {/if}
    {/each}
    {#if items.length > limit}<Button kind="text" onclick={showMore}>{t("artist.more")}</Button>{/if}
    {#if hidden.length}
      <div class="hidden-toggle">
        <Button kind="text" icon={showHidden ? "chevron-down" : "chevron-right"} onclick={() => showHidden = !showHidden}>
          {tf("doctor.hidden", { count: hidden.length })}
        </Button>
      </div>
      {#if showHidden}
        {#each hidden as item (item.occurrence)}
          <div class="restorable">
            {@render result(item)}
            <Button kind="text" icon="eye" onclick={() => restore(item)}>{t("doctor.restore")}</Button>
          </div>
        {/each}
      {/if}
    {/if}
  </div>
{/snippet}

{#if sidebar}
  <section class="panel sidebar" data-part="playlist-check" aria-labelledby="playlist-check-title" tabindex="-1" bind:this={panel}>
    {@render content()}
  </section>
{:else}
  <div class="mobile" transition:glassFade|global={{ duration: fx.reduce ? 0 : 160 }}>
    <ModalLayer z={80} onbackdrop={close}>
      <div class="panel" data-part="dialog" role="dialog" aria-modal="true" aria-labelledby="playlist-check-title" tabindex="-1"
        bind:this={panel} use:dialogFocus class:settle={pull === 0} style:transform={pull ? `translateY(${pull}px)` : undefined}
        in:sheetIn|global out:sheetOut|global
        onpointerdowncapture={stopResume} onwheelcapture={stopResume} onkeydowncapture={stopResume}
        use:drag={{
          axis: "y", onlyAtTop: () => true,
          move: (_, dy) => pull = Math.max(0, dy),
          end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) close(); else pull = 0; },
        }}>
        <div class="grab"><span class="handle"></span></div>
        {@render content()}
      </div>
    </ModalLayer>
  </div>
{/if}

<style>
  .panel {
    display: flex; flex-direction: column;
    background: #161616; color: var(--dim); font-size: var(--sm);
  }
  .sidebar {
    width: 100%; height: 100%; padding: 16px 8px 8px; border-radius: 12px;
    background: rgba(12, 12, 12, .94); overflow: hidden;
  }
  .sidebar h2 { font-weight: 600; }
  .sidebar header { padding-bottom: 8px; }
  .sidebar .song { font-size: var(--xs); }
  .sidebar strong { font-size: var(--sm); }
  .mobile { --titlebar-h: 0px; }
  .mobile .panel {
    align-self: flex-end; width: min(100%, var(--sheet-max)); border-radius: 16px 16px 0 0;
    max-height: min(86%, 100% - var(--safe-top, env(safe-area-inset-top)) - 12px);
    padding: 0 8px max(12px, var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px));
  }
  .mobile header { touch-action: none; }
  .mobile .panel.settle { transition: transform .24s var(--ease); }
  .grab { flex: none; padding-top: 10px; touch-action: none; }
  .handle { display: block; width: 36px; height: 4px; background: var(--ghost); border-radius: 2px; margin: 0 auto 10px; }
  header, .restorable, .song-actions, .ok { display: flex; align-items: center; }
  header { flex: none; gap: 12px; padding: 0 8px 12px; }
  .title, .song { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  h2 { margin: 0; font-size: var(--lg); color: var(--text); overflow-wrap: anywhere; }
  .results { min-height: 0; }
  .issue { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; }
  .jump {
    flex: 1; min-width: 0; display: flex; align-items: center; text-align: left;
    padding: 10px 4px 10px 8px; border-radius: 8px;
  }
  .jump:disabled { cursor: default; }
  .issue, .restorable { position: relative; isolation: isolate; padding-right: 8px; }
  /* The highlight spans the whole row, action buttons included. */
  .issue::before, .restorable::before {
    content: ""; position: absolute; inset: 0; z-index: -1; border-radius: 8px;
    pointer-events: none; transition: background-color .15s ease-out;
  }
  @media (hover: hover) { :is(.issue, .restorable):has(> .jump:enabled):hover::before { background: var(--hover); } }
  :is(.issue, .restorable):has(> .jump:enabled:active)::before { background: var(--active); }
  .restorable .reason { color: var(--dim); }
  .song-actions :global(button[aria-pressed="true"]) { background: var(--hover); }
  .options {
    position: fixed; inset: auto; margin: 0; width: min(250px, 100vw - 16px); overflow: auto;
    padding: 4px; border: 0; background: #1f1f1f; border-radius: 10px; box-shadow: 0 6px 24px #0006;
  }
  .options :global(.btn) { width: 100%; justify-content: flex-start; text-align: left; gap: 10px; }
  .options :global(.btn.remove) { color: var(--danger); }
  .failed { grid-column: 1 / -1; color: var(--danger); padding-bottom: 6px; }
  .hidden-toggle :global(.btn), .results > :global(.btn) { width: 100%; }
  .restorable :global(.btn) { max-width: 46%; }
  .mono { min-width: 2ch; margin-right: 8px; text-align: right; font-size: var(--xs); }
  strong { color: var(--text); font-weight: 600; font-size: var(--md); }
  .reason { color: var(--accent); overflow-wrap: anywhere; }
  .ok { justify-content: center; gap: 9px; padding: 18px 10px; border-radius: 10px; background: var(--hover); color: var(--text); font-size: var(--md); }
  .results :global(.btn) { min-height: 36px; white-space: normal; overflow-wrap: anywhere; }
  .mobile .results :global(.btn) { min-height: 48px; }
  .panel :global(button:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }
</style>

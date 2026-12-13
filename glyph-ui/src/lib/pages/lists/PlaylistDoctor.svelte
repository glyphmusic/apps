<script lang="ts">
  import { tick } from "svelte";
  import { dialogFocus } from "../../dialog-focus";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import type { Playlist, Track } from "../../api/types";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { fx } from "../../ui.svelte";
  import { backend } from "../../api/backend";
  import { checkUnavailable, isUnavailable } from "../../unavailable.svelte";
  import { drag, sheetIn, sheetOut, shouldClose } from "../../compact/cstate.svelte";
  import ModalLayer from "../../overlays/ModalLayer.svelte";
  import Icon from "../../components/Icon.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import Button from "../../components/Button.svelte";
  import ListCover from "../../components/ListCover.svelte";
  import { inspectPlaylist } from "./doctor";

  let { playlist }: { playlist: Playlist } = $props();
  let panel: HTMLDivElement;
  let pull = $state(0);
  let limit = $state(10);
  let removing = $state(false);
  const items = $derived(inspectPlaylist(playlist.tracks, isUnavailable));
  const actionSize = $derived(app.compact ? 48 : 36);

  function close() { app.playlistCheckId = null; }
  function enter(node: HTMLElement) {
    return app.compact ? sheetIn(node) : scale(node, { start: .97, duration: fx.reduce ? 0 : 180, easing: cubicOut });
  }
  function leave(node: HTMLElement) {
    return app.compact ? sheetOut(node) : scale(node, { start: .97, duration: fx.reduce ? 0 : 140, easing: cubicOut });
  }
  // When an action disappears, continue at the next result or the dialog itself.
  async function focusResult(row: number) {
    await tick();
    if (!panel?.isConnected || app.playlistCheckId !== playlist.id) return;
    const buttons = panel.querySelectorAll<HTMLButtonElement>(".issue button:first-of-type");
    (buttons[row] ?? panel).focus({ preventScroll: true });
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

{#snippet heading()}
  <header>
    <ListCover list={{ kind: "playlist", id: playlist.id }} size={42} />
    <div class="title">
      <h2 id="playlist-check-title">{t("doctor.title")}</h2>
      <span class="trunc">{playlist.name}</span>
    </div>
    <IconButton name="x" size={18} box={actionSize} label={t("common.close")} notip={app.compact} onclick={close} />
  </header>
{/snippet}

<div class:mobile={app.compact} transition:fade|global={{ duration: fx.reduce ? 0 : 160 }}>
  <ModalLayer z={80} onbackdrop={close}>
    <div class="panel" data-part="dialog" role="dialog" aria-modal="true" aria-labelledby="playlist-check-title" tabindex="-1"
      bind:this={panel} use:dialogFocus class:settle={pull === 0} style:transform={pull ? `translateY(${pull}px)` : undefined}
      in:enter|global out:leave|global
      use:drag={{
        axis: "y", onlyAtTop: () => app.compact,
        move: (_, dy) => pull = Math.max(0, dy),
        end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) close(); else pull = 0; },
      }}>
      {#if app.compact}
        <div class="grab">
          <span class="handle"></span>
          {@render heading()}
        </div>
      {:else}
        {@render heading()}
      {/if}
      <div class="results scroll">
        {#each items.slice(0, limit) as item, row (item.index)}
          {@const tr = item.track}
          <div class="issue" role="group" aria-labelledby="playlist-check-song-{item.index}">
            <span class="mono">{item.index + 1}</span>
            <div class="song" id="playlist-check-song-{item.index}">
              <strong class="trunc">{tr.title}</strong>
              <span class="trunc">{tr.artist}</span>
              <span class="reason">{t("doctor." + item.issue)}</span>
            </div>
            <IconButton name="search" size={18} box={actionSize} label={t("nav.search")} notip={app.compact}
              onclick={() => { close(); app.searchFor(tr.artist + " " + tr.title); }} />
            <IconButton name="trash-2" size={18} box={actionSize} label={t("ctx.remove")} notip={app.compact}
              disabled={removing} onclick={() => remove(tr, item.index, row)} />
          </div>
        {:else}
          <div class="ok" role="status"><Icon name="check" size={23} color="var(--accent)" />{t("doctor.ok")}</div>
        {/each}
        {#if items.length > limit}<Button kind="text" onclick={showMore}>{t("artist.more")}</Button>{/if}
      </div>
    </div>
  </ModalLayer>
</div>

<style>
  .panel {
    display: flex; flex-direction: column; width: min(480px, 100vw - 32px); max-height: min(620px, 100% - 32px);
    padding: 18px 10px 12px; border-radius: 14px; background: #161616; color: var(--dim); font-size: var(--sm);
  }
  .mobile { --titlebar-h: 0px; }
  .mobile .panel {
    align-self: flex-end; width: min(100%, var(--sheet-max)); border-radius: 16px 16px 0 0;
    max-height: min(86%, 100% - var(--safe-top, env(safe-area-inset-top)) - 12px);
    padding: 0 8px max(12px, var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px));
  }
  .mobile .panel.settle { transition: transform .24s var(--ease); }
  .grab { flex: none; padding-top: 10px; touch-action: none; }
  .handle { display: block; width: 36px; height: 4px; background: var(--ghost); border-radius: 2px; margin: 0 auto 10px; }
  header, .issue, .ok { display: flex; align-items: center; }
  header { flex: none; gap: 12px; padding: 0 0 12px 8px; }
  .title, .song { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  h2 { margin: 0; font-size: var(--lg); color: var(--text); overflow-wrap: anywhere; }
  .results { min-height: 0; }
  .issue { padding: 9px 0 9px 8px; }
  .issue + .issue { border-top: 1px solid var(--hover); }
  .mono { min-width: 2ch; margin-right: 12px; text-align: right; font-size: var(--xs); }
  strong { color: var(--text); font-weight: 600; font-size: var(--md); }
  .reason { color: var(--accent); overflow-wrap: anywhere; }
  .ok { justify-content: center; gap: 9px; padding: 18px 10px; border-radius: 10px; background: var(--hover); color: var(--text); font-size: var(--md); }
  .results :global(.btn) { width: 100%; min-height: 40px; }
  .mobile .results :global(.btn) { min-height: 48px; }
  .panel :global(button:focus-visible) { outline: 2px solid var(--accent); outline-offset: -2px; }
</style>

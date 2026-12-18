<script lang="ts">
  // Multi-select action bar for ListView (queue, playlist, download, remove).
  import Button from "../../components/Button.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import Select from "../../settings/Select.svelte";
  import { app } from "../../state.svelte";
  import { onWeb } from "../../web";
  import { t, tf } from "../../i18n.svelte";
  import { isDownloading } from "./actions";
  import { smoothSize } from "../../motion";
  import { fade } from "svelte/transition";
  import type { ListKey, Track } from "../../api/types";

  let {
    list,
    tracks,
    canRemove = false,
  }: {
    list: ListKey;
    tracks: Track[];
    canRemove?: boolean;
  } = $props();

  const pickedTracks = $derived(app.pickedTracksOf(tracks));
  const pickedN = $derived(pickedTracks.length);
  const pickedBusy = $derived(pickedTracks.filter(isDownloading));
  const allPicked = $derived(tracks.length > 0 && pickedN === tracks.length);

  const playlistOptions = $derived.by(() => {
    const opts: { value?: string; label?: string; icon?: string; sep?: boolean }[] = [
      { value: "__new__", label: t("library.playlist.new"), icon: "plus" },
    ];
    const others = app.library.playlists.filter((p) => !(list.kind === "playlist" && list.id === p.id));
    if (others.length) {
      opts.push({ sep: true });
      for (const p of others) opts.push({ value: p.id, label: p.name, icon: "list-music" });
    }
    return opts;
  });

  function addPickedToQueue() {
    if (!pickedN) return;
    app.queueAdd(pickedTracks, false);
    app.stopPicking();
  }

  function addPickedToPlaylist(id: string | null) {
    if (!id || !pickedN) return;
    if (id === "__new__") {
      app.nameDialog = { tracks: [...pickedTracks], rename: null, initial: "" };
      app.stopPicking();
      return;
    }
    app.addToPlaylist(id, pickedTracks);
    app.stopPicking();
  }

  function downloadPicked() {
    if (!pickedN) return;
    app.download(pickedTracks);
    app.stopPicking();
  }

  function cancelPickedDownloads() {
    if (!pickedBusy.length) return;
    app.cancelDownloads(pickedBusy);
    app.stopPicking();
  }
</script>

<!-- Left: close, how many are picked, select all. Right: what to do with
     them, all as labelled buttons of one kind; with nothing picked a short
     hint (and, in Liked Songs, "Clear Liked Songs") instead of greyed-out
     buttons. -->
<div class="pickbar" role="toolbar" aria-label={t("pick.select")}>
  <IconButton name="x" size={16} box={32} label={t("pick.done")} onclick={() => app.stopPicking()} />
  <span class="pick-n" class:zero={!pickedN} aria-live="polite">
    {#if pickedN}
      {#key pickedN}<span class="num mono">{pickedN}</span>{/key}
      <span class="of">{tf("pick.of_n", { n: tracks.length })}</span>
    {:else}
      <span class="hint">{t("pick.hint")}</span>
    {/if}
  </span>
  <button type="button" class="all" onclick={() => app.pickAll(tracks)}>{t(allPicked ? "pick.none" : "pick.all")}</button>
  <span class="flex1"></span>
  <div class="pacts" use:smoothSize={{ axis: "x" }}>
    {#if pickedN}
      <div class="grp" in:fade={{ duration: 140 }}>
        <Button icon="list-plus" onclick={addPickedToQueue}>{t("pick.queue_short")}</Button>
        <span class="pl-sel">
          <Select value={null as string | null} label={t("pick.playlist")} options={playlistOptions} onpick={addPickedToPlaylist} />
        </span>
        {#if !onWeb() && list.kind !== "downloads"}
          {#if pickedBusy.length}
            <Button kind="danger" icon="x" onclick={cancelPickedDownloads}>{t(pickedBusy.length === 1 ? "ctx.cancel_download" : "ctx.cancel_downloads")}</Button>
          {:else}
            <Button icon="arrow-down-to-line" onclick={downloadPicked}>{t("pick.download")}</Button>
          {/if}
        {/if}
        {#if canRemove}
          <span class="sep" aria-hidden="true"></span>
          <Button kind="danger" icon="trash-2" onclick={() => app.removePicked(list)}>{t("pick.remove")}</Button>
        {/if}
      </div>
    {:else if list.kind === "liked"}
      <div class="grp" in:fade={{ duration: 140 }}>
        <Button kind="text" icon="trash-2" onclick={() => app.clearLiked()}>{t("liked.clear")}</Button>
      </div>
    {/if}
  </div>
</div>

<style>
  .pickbar {
    position: sticky;
    top: 0;
    z-index: 4;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 10px;
    margin: 10px 0 0;
    padding: 8px 10px 8px 8px;
    border-radius: var(--corner-md);
    background: #161618;
  }
  /* The count is the biggest thing in the bar: how many songs the buttons on the right will touch. */
  .pick-n { display: inline-flex; align-items: baseline; gap: 6px; padding: 0 2px; min-width: 0; }
  .num { font-size: calc(17px * var(--k)); font-weight: 700; color: var(--accent); display: inline-block; animation: pick-pop .22s var(--ease); }
  .of { font-size: var(--md); color: rgba(255, 255, 255, .72); }
  .hint { font-size: var(--md); color: var(--dim); }
  @keyframes pick-pop { from { transform: scale(.7); } 60% { transform: scale(1.12); } to { transform: none; } }
  .all { height: 28px; padding: 0 10px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .06); font-size: var(--sm); font-weight: 500; color: rgba(255, 255, 255, .8); transition: background-color .12s, color .12s; }
  .all:hover { background: rgba(255, 255, 255, .11); color: #fff; }
  /* The actions stay on one line: while the width animates in (or the bar is
     narrow) the group must never break into a second row. If the bar is too
     narrow, the whole group moves below the count, and on very small screens
     it scrolls sideways instead of wrapping. */
  .pacts { display: flex; align-items: center; flex-shrink: 0; max-width: 100%; overflow-x: auto; scrollbar-width: none; }
  .pacts::-webkit-scrollbar { display: none; }
  .grp { display: flex; align-items: center; flex-wrap: nowrap; gap: 6px; white-space: nowrap; }
  .grp > :global(*) { flex-shrink: 0; }
  .sep { width: 1px; height: 18px; margin: 0 2px; background: rgba(255, 255, 255, .1); }
</style>

<script lang="ts">
  import type { Playlist, Track } from "../../api/types";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { backend } from "../../api/backend";
  import { checkUnavailable, isUnavailable } from "../../unavailable.svelte";
  import Icon from "../../components/Icon.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import Button from "../../components/Button.svelte";
  import { inspectPlaylist } from "./doctor";

  let { playlist }: { playlist: Playlist } = $props();
  let open = $state(false);
  let limit = $state(10);
  const items = $derived(open ? inspectPlaylist(playlist.tracks, isUnavailable) : []);
  $effect(() => {
    if (!open || app.config.storage.data_saver || app.config.taste?.server_collab === false || playlist.local_only) return;
    const rows = playlist.tracks;
    let i = 0;
    const timer = setInterval(() => {
      rows.slice(i, i + 75).forEach(checkUnavailable);
      i += 75;
      if (i >= rows.length) clearInterval(timer);
    }, 350);
    return () => clearInterval(timer);
  });

  async function remove(track: Track, index: number) {
    const list = { kind: "playlist" as const, id: playlist.id };
    if (app.playlist(list.id)?.tracks[index] !== track) return;
    try {
      await app.removeFromList(list, index);
      app.toast(tf("toast.removed_from", { name: playlist.name }) + " · " + track.title, "ok", {
        label: t("toast.undo"), run: () => backend().call("list_insert", { list, index, track }),
      });
    } catch (e) { app.toastProblem(String(e)); }
  }
</script>

<section>
  <button class="toggle" aria-expanded={open} onclick={() => open = !open}>
    <Icon name="activity" size={14} color="var(--accent)" />{t("doctor.title")}
    <Icon name={open ? "chevron-up" : "chevron-down"} size={14} />
  </button>
  {#if open}
    {#each items.slice(0, limit) as item (item.index)}
      <div class="issue">
        <span class="mono">{item.index + 1}</span>
        <div class="song"><strong class="trunc">{item.track.title} · {item.track.artist}</strong>
          <span>{t("doctor." + item.issue)}</span>
        </div>
        <IconButton name="search" label={t("nav.search")} onclick={() => app.searchFor(item.track.artist + " " + item.track.title)} />
        <IconButton name="trash-2" label={t("ctx.remove")} onclick={() => remove(item.track, item.index)} />
      </div>
    {:else}
      <p>{t("doctor.ok")}</p>
    {/each}
    {#if items.length > limit}<Button kind="text" onclick={() => limit += 20}>{t("artist.more")}</Button>{/if}
  {/if}
</section>

<style>
  section { font-size: var(--sm); color: var(--dim); margin: 0 0 8px; }
  .toggle, .issue { display: flex; align-items: center; gap: 8px; }
  .toggle { border-radius: 8px; padding: 8px 10px; }
  .toggle:hover { background: var(--hover); }
  .issue { padding: 8px 10px; background: #ffffff06; }
  .song { flex: 1; min-width: 0; display: grid; gap: 2px; }
  strong { color: var(--text); font-weight: 500; }
  p { padding: 0 10px; }
</style>

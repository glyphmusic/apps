<script lang="ts">
  import PlaylistDate from "../../components/PlaylistDate.svelte";
  import ListCover from "../../components/ListCover.svelte";
  import CardPlay from "./CardPlay.svelte";
  import CardSave from "./CardSave.svelte";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import type { ListKey } from "../../api/types";

  let { list }: { list: ListKey } = $props();
  const title = $derived(list.kind === "artist_liked" ? list.artist : app.listTitle(list));
  const tracks = $derived(app.listTracks(list));
  const sub = $derived.by(() => {
    switch (list.kind) {
      case "liked":
      case "downloads":
        return tf("common.n_songs", { n: tracks.length });
      case "playlist":
        return `${t("list.kind.playlist")} · ${tf("common.n_songs", { n: tracks.length })}`;
      case "album":
        return list.artist ? `${t("list.kind.album")} · ${list.artist}` : t("list.kind.album");
      case "artist_liked":
        return `${t("library.liked")} · ${tracks.length === 1 ? `1 ${t("search.kind.song")}` : tf("common.n_songs", { n: tracks.length })}`;
      case "mix":
        return t("search.mix.by");
      default:
        return "";
    }
  });

  // Only albums can be saved here; your playlists, Liked Songs and downloads are already yours.
  const savable = $derived(list.kind === "album" && !list.artist.startsWith("@"));
  const here = $derived(!!app.player.current && app.queue.context === app.listTitle(list));

  function open() {
    if (list.kind === "album" && !list.artist.startsWith("@")) {
      app.openAlbum(list.title, list.artist, list.tracks ?? [], list.cover ?? tracks[0] ?? null);
    } else {
      app.openListView(list);
    }
  }
  function play() {
    if (tracks.length) app.play(tracks, 0, app.listTitle(list), list);
    else if (list.kind === "album" && !list.artist.startsWith("@")) return app.playAlbum(list.title, list.artist);
  }
  function menu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, list });
  }
</script>

<div data-part="list-card" class="card" onclick={open} oncontextmenu={menu} onkeydown={(e) => e.key === "Enter" && open()} role="button" tabindex="-1">
  <div data-part="card-art" class="art">
    <ListCover {list} size={176} />
    {#if savable}<CardSave on={app.isSavedAlbum(list)} onclick={() => app.toggleSaveAlbum(list)} label={t(app.isSavedAlbum(list) ? "ctx.unsave" : "ctx.save")} />{/if}
    <CardPlay {here} onplay={play} />
  </div>
  <div data-part="card-title" class="t trunc">{title}</div>
  {#if sub}<div data-part="card-subtitle" class="a trunc">{sub}</div>{/if}
  {#if list.kind === "playlist" && app.playlist(list.id)?.created_at}
    <div data-part="card-subtitle" class="a trunc"><PlaylistDate value={app.playlist(list.id)?.created_at} separate={false} /></div>
  {/if}
</div>

<style>
  .card { flex: none; width: 192px; padding: 8px; border-radius: 10px; display: flex; flex-direction: column; gap: 4px; cursor: pointer; transition: background-color .24s ease-out; }
  .card:hover { background: rgba(255, 255, 255, .05); transition-duration: .12s; }
  .art { position: relative; width: 176px; height: 176px; }
  .card:hover .art :global(.artist-badge) { opacity: 0; transform: scale(.85); }
  .t { padding-top: 4px; font-size: var(--md); font-weight: 500; }
  .a { font-size: var(--sm); color: var(--dim); }
</style>

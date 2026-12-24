<script lang="ts" module>
  import type { LazyLoader } from "../lazy.svelte";
  const loadQueue: LazyLoader = () => import("./QueuePanel.svelte");
  const loadAddSongs: LazyLoader = () => import("./AddSongsPanel.svelte");
  const loadConnect: LazyLoader = () => import("./ConnectPanel.svelte");
  const loadDoctor: LazyLoader<any> = () => import("../pages/lists/PlaylistDoctor.svelte");
</script>

<script lang="ts">
  // Playlist tools, Connect and the queue share the resizable side panel.
  import { glassFade } from "../glass/transitions";
  import { app } from "../state.svelte";
  import Lazy from "../components/Lazy.svelte";
  const checked = $derived(app.playlistCheckId ? app.playlist(app.playlistCheckId) : undefined);
  const which = $derived(app.showDevices ? "devices" : app.showQueue ? "queue" : app.addSongsOpen ? "add" : "check");
</script>

<div class="wrap">
  {#key which}
    <div class="p" data-part="side-panel-content" in:glassFade={{ duration: 180, delay: 30 }} out:glassFade={{ duration: 140 }}>
      {#if which === "add"}
        <Lazy load={loadAddSongs} />
      {:else if which === "devices"}
        <Lazy load={loadConnect} />
      {:else if which === "queue"}
        <Lazy load={loadQueue} />
      {:else if checked}
        {#key checked.id}<Lazy load={loadDoctor} props={{ playlist: checked, sidebar: true }} />{/key}
      {/if}
    </div>
  {/key}
</div>

<style>
  .wrap { position: relative; width: 100%; height: 100%; }
  .p { position: absolute; inset: 0; }
</style>

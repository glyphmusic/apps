<script lang="ts">
  // Playlist tools, Connect and the queue share the resizable side panel.
  import { fade } from "svelte/transition";
  import { app } from "../state.svelte";
  import QueuePanel from "./QueuePanel.svelte";
  import AddSongsPanel from "./AddSongsPanel.svelte";
  import ConnectPanel from "./ConnectPanel.svelte";
  import PlaylistDoctor from "../pages/lists/PlaylistDoctor.svelte";
  const checked = $derived(app.playlistCheckId ? app.playlist(app.playlistCheckId) : undefined);
  const which = $derived(app.showDevices ? "devices" : app.showQueue ? "queue" : app.addSongsOpen ? "add" : "check");
</script>

<div class="wrap">
  {#key which}
    <div class="p" data-part="side-panel-content" in:fade={{ duration: 180, delay: 30 }} out:fade={{ duration: 140 }}>
      {#if which === "add"}
        <AddSongsPanel />
      {:else if which === "devices"}
        <ConnectPanel />
      {:else if which === "queue"}
        <QueuePanel />
      {:else if checked}
        {#key checked.id}<PlaylistDoctor playlist={checked} sidebar />{/key}
      {/if}
    </div>
  {/key}
</div>

<style>
  .wrap { position: relative; width: 100%; height: 100%; }
  .p { position: absolute; inset: 0; }
</style>

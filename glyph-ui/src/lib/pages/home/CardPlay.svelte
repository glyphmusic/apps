<script lang="ts">
  // Round white play button that shows on card hover (bottom right of the
  // 176 px cover). The card must have the class "card"; the parent of this
  // button must be position: relative. While the card's music loads or plays
  // (`here`) it stays visible and pauses / resumes.
  import PlayGlyph from "../../components/PlayGlyph.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  let { onplay, here = false }: { onplay: () => unknown; here?: boolean } = $props();

  // Songs still being fetched (album / artist), before the player knows them.
  let busy = $state(false);
  const loading = $derived(busy || (here && app.loading));
  const playing = $derived(here && app.playing);

  async function click(e: MouseEvent) {
    e.stopPropagation();
    if (busy) return;
    if (here) return void app.togglePlay();
    busy = true;
    try { await onplay(); } finally { busy = false; }
  }
</script>

<button
  type="button"
  class="play"
  class:on={here || busy}
  class:tri={!loading && !playing}
  onclick={click}
  aria-label={t(playing ? "common.pause" : "tip.play")}
>
  <PlayGlyph {loading} {playing} size={16} button={36} color="#000" />
</button>

<style>
  .play {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: #fff;
    /* Stands out on light covers too. */
    box-shadow: 0 0 0 1px rgba(0, 0, 0, .12), 0 4px 12px rgba(0, 0, 0, .4);
    display: grid;
    place-items: center;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity .18s ease-out, transform .18s var(--ease);
  }
   .tri { padding-left: 2px; }
  :global(.card:hover) .play, .play:focus-visible, .play.on { opacity: 1; transform: none; }
  .play:active { transform: scale(.93); }
</style>

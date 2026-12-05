<script lang="ts">
  // Round white play button that shows on card hover (bottom right of the
  // 176 px cover). The card must have the class "card"; the parent of this
  // button must be position: relative.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";
  let { onplay }: { onplay: () => void } = $props();
</script>

<button
  type="button"
  class="play"
  onclick={(e) => { e.stopPropagation(); onplay(); }}
  aria-label={t("tip.play")}
>
  <Icon name="play" size={16} color="#000" />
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
    padding-left: 2px;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity .18s ease-out, transform .18s var(--ease);
  }
  :global(.card:hover) .play, .play:focus-visible { opacity: 1; transform: none; }
  .play:active { transform: scale(.93); }
</style>

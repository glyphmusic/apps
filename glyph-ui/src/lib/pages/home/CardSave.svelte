<script lang="ts">
  // Small "add to library" button left of the card's play button (CardPlay):
  // a quiet dark glass circle that slides out from behind play on card hover,
  // just after it, and tucks back in first. `on` = already in the library
  // (pink filled icon). The card must have the class "card"; the parent of
  // this button must be position: relative.
  import Icon from "../../components/Icon.svelte";
  let {
    on,
    onclick,
    label,
    icon = "heart",
    onIcon = "heart-fill",
  }: { on: boolean; onclick: () => unknown; label: string; icon?: string; onIcon?: string } = $props();
</script>

<button
  type="button"
  class="save"
  class:on
  onclick={(e) => { e.stopPropagation(); void onclick(); }}
  aria-label={label}
  aria-pressed={on}
>
  <Icon name={on ? onIcon : icon} size={15} color={on ? "var(--accent)" : "#fff"} />
</button>

<style>
  .save {
    position: absolute; right: 50px; bottom: 11px; width: 30px; height: 30px; border-radius: 50%;
    background: rgba(0, 0, 0, .38); backdrop-filter: blur(8px); -webkit-backdrop-filter: blur(8px);
    display: grid; place-items: center;
    /* Leaving: the mirror of coming in. It slides back toward play and is
       gone before it reaches it, in the same time the play button fades. */
    opacity: 0; transform: translateX(10px) translateY(4px) scale(.88);
    transition: opacity .14s cubic-bezier(.4, 0, 1, 1), transform .18s cubic-bezier(.4, 0, .6, 1), background-color .14s ease-out;
  }
  .save :global(.ic) { opacity: .88; transition: opacity .14s ease-out; }
  .save:hover { background: rgba(0, 0, 0, .55); }
  .save:hover :global(.ic), .save.on :global(.ic) { opacity: 1; }
  :global(.card:hover) .save, .save:focus-visible {
    opacity: 1; transform: none;
    transition: opacity .22s ease-out .06s, transform .32s var(--ease-spring) .06s, background-color .14s ease-out;
  }
  .save:active { transform: scale(.9); transition-duration: .09s; transition-delay: 0s; }
</style>

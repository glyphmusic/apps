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
  // Bumped on every click: restarts the icon pop (0.7 -> 1.18 -> 1, like
  // ToggleButton); turning it on also sends out a soft accent ring.
  let pops = $state(0);
  let ring = $state(false);
</script>

<button
  type="button"
  class="save"
  class:on
  onclick={(e) => { e.stopPropagation(); ring = !on; pops++; void onclick(); }}
  aria-label={label}
  aria-pressed={on}
>
  {#key pops}
    <span class="ico" class:pop={pops > 0}>
      <Icon name={on ? onIcon : icon} size={15} color={on ? "var(--accent)" : "#fff"} />
    </span>
    {#if ring && pops > 0}<span class="ring" aria-hidden="true"></span>{/if}
  {/key}
</button>

<style>
  .save {
    position: absolute; right: 50px; bottom: 11px; width: 30px; height: 30px; border-radius: 50%;
    background: rgba(0, 0, 0, .38);
    display: grid; place-items: center;
    /* WebView2 draws the blurred backdrop as a rounded square while it moves;
       the clip keeps the whole button a true circle. */
    clip-path: circle(50%); overflow: hidden; isolation: isolate;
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
  /* Only on the card under the pointer: a blur costs a layer even while hidden. */
  @media (hover: hover) {
    :global(.card:hover) .save { -webkit-backdrop-filter: blur(8px); backdrop-filter: blur(8px); }
  }
  .save:active { transform: scale(.9); transition-duration: .09s; transition-delay: 0s; }
  .save > * { grid-area: 1 / 1; }
  .ico { display: grid; place-items: center; }
  .ico.pop { animation: save-pop .42s cubic-bezier(.22, 1, .36, 1); }
  .ring {
    width: 100%; height: 100%; border-radius: 50%; pointer-events: none;
    box-shadow: inset 0 0 0 2px var(--accent);
    animation: save-ring .5s cubic-bezier(.22, 1, .36, 1) forwards;
  }
  @keyframes save-pop {
    0% { transform: scale(.7); }
    45% { transform: scale(1.18); }
    100% { transform: scale(1); }
  }
  @keyframes save-ring {
    0% { opacity: .9; transform: scale(.4); }
    100% { opacity: 0; transform: scale(1); }
  }
  @media (prefers-reduced-motion: reduce) {
    .ico.pop, .ring { animation: none; }
    .ring { display: none; }
  }
</style>

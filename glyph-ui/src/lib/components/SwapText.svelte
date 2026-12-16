<script lang="ts">
  // A short label that animates when it changes (sort and picker buttons):
  // the old text slides up and out, the new one slides up in, and the width
  // follows smoothly instead of jumping.
  import { cubicOut } from "svelte/easing";

  let { text, wrap = false }: { text: string; wrap?: boolean } = $props();

  let box: HTMLSpanElement | undefined = $state();
  let from = 0;

  // Old width, read before the new text lands.
  $effect.pre(() => {
    void text;
    from = box ? box.getBoundingClientRect().width : 0;
  });

  const still = () =>
    !!document.querySelector(".reduce-motion");

  function enter(node: HTMLElement) {
    if (!box || !from || still()) return { duration: 0 };
    const to = node.getBoundingClientRect().width;
    if (Math.abs(to - from) > 0.5) {
      box.animate([{ width: `${from}px` }, { width: `${to}px` }], { duration: 280, easing: "cubic-bezier(.22, 1, .36, 1)" });
    }
    return { duration: 280, easing: cubicOut, css: (k: number) => `opacity:${k}; transform:translateY(${(1 - k) * 9}px)` };
  }
  function leave(_node: HTMLElement) {
    if (still()) return { duration: 0 };
    return { duration: 200, easing: cubicOut, css: (k: number) => `opacity:${k}; transform:translateY(${-(1 - k) * 9}px)` };
  }
</script>

<span class="sw" class:wrap bind:this={box}>
  {#key text}
    <span class="t" in:enter out:leave>{text}</span>
  {/key}
</span>

<style>
  /* Never cut short with "...": the full label always shows. */
  .sw { flex: none; display: inline-grid; align-items: center; overflow: hidden; vertical-align: middle; }
  .t { grid-area: 1 / 1; justify-self: start; white-space: nowrap; }
  /* Tight spots (headings, small buttons): may shrink, then the text breaks
     onto a second line instead of being cut. */
  .sw.wrap { flex: 0 1 auto; min-width: 0; max-width: 100%; }
  .sw.wrap .t { max-width: 100%; white-space: normal; overflow-wrap: anywhere; }
</style>

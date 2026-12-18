<script lang="ts">
  // A short label that animates when it changes (sort and picker buttons):
  // the old text slides up and out, the new one slides up in, and the width
  // follows smoothly instead of jumping. `wrap`: a text that does not fit
  // breaks into lines; it is never cut off with dots.
  import { cubicOut } from "svelte/easing";

  let { text, wrap = false }: { text: string; wrap?: boolean } = $props();

  let box: HTMLSpanElement | undefined = $state();
  let from = 0;
  let last: string | undefined;

  // Keep a text's line breaks while the box around it grows or shrinks.
  function pin(node: HTMLElement, width: number) {
    node.style.width = `${Math.ceil(width)}px`;
    node.style.maxWidth = "none";
  }

  // Old width, read before the new text lands.
  $effect.pre(() => {
    // Reruns with the same text too (new options array): nothing leaves then.
    if (text === last) return;
    last = text;
    from = box ? box.getBoundingClientRect().width : 0;
    const old = box?.lastElementChild as HTMLElement | null | undefined;
    if (old) pin(old, old.getBoundingClientRect().width);
  });

  const still = () =>
    !!document.querySelector(".reduce-motion");

  function enter(node: HTMLElement) {
    if (!box || !from || still()) return { duration: 0 };
    const to = node.getBoundingClientRect().width;
    if (Math.abs(to - from) > 0.5) {
      pin(node, to);
      const grow = box.animate([{ width: `${from}px` }, { width: `${to}px` }], { duration: 280, easing: "cubic-bezier(.22, 1, .36, 1)" });
      grow.onfinish = () => { node.style.width = node.style.maxWidth = ""; };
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
  .sw { flex: none; display: inline-grid; align-items: center; overflow: hidden; vertical-align: middle; }
  .t { grid-area: 1 / 1; justify-self: start; white-space: nowrap; }
  .sw.wrap { flex: 0 1 auto; min-width: 0; max-width: 100%; }
  .sw.wrap .t { max-width: 100%; white-space: normal; overflow-wrap: anywhere; }
</style>

<script lang="ts">
  // Search icon that grows into a small filter box (lists, library, sections)
  // and shrinks back into the icon when closed.
  import { tick } from "svelte";
  import { fade } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";
  import { t } from "../i18n.svelte";

  let {
    value = $bindable(""),
    open = $bindable(false),
    placeholder,
    narrow = false,
    size = 17,
    box = 36,
  }: { value?: string; open?: boolean; placeholder: string; narrow?: boolean; size?: number; box?: number } = $props();

  let input: HTMLInputElement | undefined = $state();

  function show() {
    open = true;
    tick().then(() => input?.focus());
  }
  export function focus() {
    show();
  }
  function close() {
    value = "";
    open = false;
  }
  function grow(node: HTMLElement, { duration = 240 } = {}) {
    const w = node.offsetWidth;
    return {
      duration,
      easing: cubicOut,
      css: (k: number) => `width:${box + (w - box) * k}px; opacity:${0.25 + 0.75 * k}; overflow:hidden`,
    };
  }
</script>

<div data-part="local-search" class="qslot">
  {#if open || value}
    <div data-part="local-search-field" class="qbox" class:narrow in:grow out:grow={{ duration: 180 }}>
      <span class="qico"><Icon name="search" size={14} color="var(--dim)" /></span>
      <input
        bind:this={input}
        bind:value
        {placeholder}
        spellcheck="false"
        onkeydown={(e) => {
          if (e.key === "Escape") { e.stopPropagation(); close(); }
        }}
      />
      <button type="button" class="qclr" aria-label={t("tip.x")} onclick={close}>
        <Icon name="x" size={13} color="var(--dim)" />
      </button>
    </div>
  {:else}
    <span class="qbtn" in:fade={{ duration: 160, delay: 90 }} out:fade={{ duration: 100 }}>
      <IconButton name="search" {size} {box} label={placeholder} onclick={show} />
    </span>
  {/if}
</div>

<style>
  /* Box and icon share one cell, so the box shrinks right into the icon. */
  .qslot { display: grid; justify-items: end; align-items: center; }
  .qslot > * { grid-area: 1 / 1; }
  .qbtn { display: flex; }
  .qbox { display: flex; align-items: center; gap: 8px; width: 204px; height: 32px; padding: 0 5px 0 10px; border-radius: var(--corner-md); background: #1a1a1d; box-shadow: inset 0 0 0 1px transparent; transition: background-color .14s, box-shadow .2s var(--ease); }
  .qbox.narrow { width: 156px; }
  .qbox:focus-within { background: #242428; box-shadow: inset 0 0 0 1px rgba(255, 255, 255, .08); }
  .qico { flex: none; display: flex; animation: q-spin .42s var(--ease); }
  @keyframes q-spin { from { transform: rotate(-90deg) scale(.6); } to { transform: none; } }
  .qbox input { flex: 1; min-width: 0; background: none; border: 0; padding: 0; outline: none; font-size: var(--sm); color: var(--text); animation: rise-in .3s var(--ease) 60ms backwards; }
  .qbox input::placeholder { color: var(--faint); }
  .qclr { flex: none; width: 22px; height: 22px; border-radius: var(--corner-sm); display: grid; place-items: center; transition: background-color .12s, transform .12s var(--ease); animation: pop .26s var(--ease) 80ms backwards; }
  .qclr:hover { background: rgba(255, 255, 255, .1); }
  .qclr:active { transform: scale(.85); }
  .qclr :global(svg) { transition: transform .2s var(--ease); }
  .qclr:hover :global(svg) { transform: rotate(90deg); }
</style>

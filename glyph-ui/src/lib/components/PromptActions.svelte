<script lang="ts">
  import type { Snippet } from "svelte";
  import Check from "../settings/Check.svelte";

  let { label, checked, onchange, hint, children }: {
    label?: string;
    checked: boolean;
    onchange: (checked: boolean) => void;
    hint?: string;
    children: Snippet;
  } = $props();
</script>

<div class="actions">
  {#if label}
    <label>
      <input type="checkbox" {checked} onchange={(e) => onchange(e.currentTarget.checked)} />
      <Check on={checked} />
      <span>{label}{#if hint}<small>{hint}</small>{/if}</span>
    </label>
  {/if}
  <div class="buttons">{@render children()}</div>
</div>

<style>
  .actions, .buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .buttons { margin-left: auto; justify-content: flex-end; max-width: 100%; }
  label {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    font-size: var(--sm);
    color: var(--dim);
    cursor: pointer;
    border-radius: var(--corner-sm);
  }
  input { position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; cursor: inherit; }
  label:hover { color: var(--text); }
  label:has(input:focus-visible) { outline: 2px solid var(--text); outline-offset: 3px; }
  small { display: block; margin-top: 2px; font-size: calc(12px * var(--k)); line-height: 1.35; }
</style>

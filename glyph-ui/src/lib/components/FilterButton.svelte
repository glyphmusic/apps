<script lang="ts" generics="T extends string">
  // The list pages' sort button, for any one-of-many filter: shows the chosen
  // one and opens the same menu (a bottom sheet on phones).
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import Icon from "./Icon.svelte";
  import SwapText from "./SwapText.svelte";

  let { value, options, onpick, title }: { value: T; options: { value: T; label: string; icon: string }[]; onpick: (v: T) => void; title?: string } = $props();
  const label = $derived(options.find((o) => o.value === value)?.label ?? "");

  function open(e: MouseEvent) {
    e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    app.ctx = null;
    app.controlMenu = {
      menu: "pick",
      // The button's middle: ControlMenu finds the button there and opens beside it.
      x: r.left + r.width / 2,
      y: r.top + r.height / 2,
      title: title ?? t("admin.filter.title"),
      options: options.map((o) => ({ icon: o.icon, label: o.label, on: o.value === value, run: () => onpick(o.value) })),
    };
  }
</script>

<button type="button" class="sort-btn" data-glass-control class:on={value !== options[0]?.value} onclick={open}>
  <SwapText text={label} />
  <Icon name="arrow-up-down" size={15} />
</button>

<style>
  .sort-btn { flex: none; display: inline-flex; align-items: center; gap: 7px; height: 32px; padding: 0 10px; border-radius: 8px; font-size: var(--sm); color: var(--dim); transition: background-color .12s ease-out, color .12s; }
  .sort-btn:hover { background: var(--hover); color: var(--text); }
  .sort-btn.on { color: var(--accent); background: rgba(var(--accent-rgb), .12); }
</style>

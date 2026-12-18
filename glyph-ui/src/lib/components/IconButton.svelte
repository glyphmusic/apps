<script lang="ts">
  // widgets/buttons.rs icon_button: box = icon size + 14, radius 8, hover 6 %, active 10 %.
  import Icon from "./Icon.svelte";
  import { holdMenu, press, tip } from "../ui.svelte";
  import { tipFor } from "../i18n.svelte";
  let {
    control, name, size = 16, color = "var(--dim)", label, ariaLabel, box, onclick, oncontextmenu, onpointerdown, notip = false, class: cls = "", disabled = false, pressed, hold = false,
  }: {
    control?: string; name: string; size?: number; color?: string; label?: string; ariaLabel?: string; box?: number; notip?: boolean; class?: string; disabled?: boolean; pressed?: boolean;
    /** Press and hold (touch) runs `oncontextmenu` too. */
    hold?: boolean;
    onclick?: (e: MouseEvent) => void; oncontextmenu?: (e: MouseEvent) => void; onpointerdown?: (e: PointerEvent) => void;
  } = $props();
  const b = $derived(box ?? size + 14);
  const text = $derived(label ?? tipFor(name));
  const nudge = $derived(name === "skip-back" ? "nudge-l" : name === "skip-forward" ? "nudge-r" : "");
</script>

<button data-control={control} class="ib {nudge} {cls}" style:width="{b}px" style:height="{b}px" style:color={color} use:press use:tip={notip ? undefined : text} aria-label={ariaLabel ?? text ?? name} aria-pressed={pressed} {onclick} {oncontextmenu} {onpointerdown} {disabled} use:holdMenu={hold ? oncontextmenu : undefined}>
  <Icon {name} {size} />
</button>

<style>
  .ib { flex: none; display: grid; place-items: center; border-radius: var(--corner-control); transition: background-color .12s ease-out, color .15s ease-out; }
  .ib:hover { background: var(--hover); }
  .ib:active { background: var(--active); }
  .ib:disabled { opacity: .4; pointer-events: none; }
  .ib :global(.ic) { transition: transform .26s var(--ease-spring); }
  .ib:global(.pressing) :global(.ic) { transform: scale(.86); transition-duration: .09s; transition-timing-function: var(--ease); }
  .ib.nudge-l:global(.pressing) :global(.ic) { transform: translateX(-4.5px) scale(.9); transition-duration: .09s; transition-timing-function: var(--ease); }
  .ib.nudge-r:global(.pressing) :global(.ic) { transform: translateX(4.5px) scale(.9); transition-duration: .09s; transition-timing-function: var(--ease); }
</style>

<script lang="ts">
  // compact.rs icon_action: 40 px round touch target, 22 px icon in text
  // colour, white 8 % while pressed.
  import Icon from "../components/Icon.svelte";
  import { holdMenu, press } from "../ui.svelte";
  // `oncontextmenu`: right-click, and press and hold on the phone.
  let { name, onclick, oncontextmenu, label = name, bg, size = 22, color = "var(--text)", pressed }: { name: string; onclick?: (e: MouseEvent) => void; oncontextmenu?: (e: MouseEvent) => void; label?: string; bg?: string; size?: number; color?: string; pressed?: boolean } = $props();
</script>

<button class="ia" aria-label={label} aria-pressed={pressed} {onclick} {oncontextmenu} use:press use:holdMenu={oncontextmenu} style:background={bg} style:color={color}><Icon {name} {size} /></button>

<style>
  .ia { flex: none; width: 40px; height: 40px; display: grid; place-items: center; border-radius: var(--corner-control); transition: background-color .12s, color .15s ease-out, transform .26s var(--ease-spring); }
  .ia:active { background: rgba(255, 255, 255, .08) !important; }
  .ia:global(.pressing) { transform: scale(.87); transition-duration: .09s; transition-timing-function: var(--ease); }
</style>

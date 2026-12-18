<script lang="ts">
  // lists/rows.rs hero_icon: borderless 36 px icon action, radius 8, 18 px
  // icon white 85 %, hover white 10 %.
  // `loading`: the same turning arc as the play button while the action runs.
  import PlayGlyph from "../../components/PlayGlyph.svelte";
  import { tip } from "../../ui.svelte";
  import { tipFor } from "../../i18n.svelte";
  let { name, color = "rgba(255,255,255,.85)", pressed, loading = false, onclick, onpointerdown }: { name: string; color?: string; pressed?: boolean; loading?: boolean; onclick?: (e: MouseEvent) => void; onpointerdown?: (e: PointerEvent) => void } = $props();
</script>

<button class="hi" style:color={color} use:tip={tipFor(name)} aria-label={tipFor(name) ?? name} aria-pressed={pressed} aria-busy={loading || undefined} {onclick} {onpointerdown}><PlayGlyph {loading} icon={name} size={18} button={32} color="currentColor" /></button>

<style>
  .hi { flex: none; width: 36px; height: 36px; display: grid; place-items: center; border-radius: var(--corner-control); transition: background-color .12s ease-out, color .15s ease-out; }
  .hi:hover { background: rgba(255, 255, 255, .1); }
</style>

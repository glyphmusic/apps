<script lang="ts">
  // compact.rs icon_action: 40 px round touch target, 22 px icon in text
  // colour, white 8 % while pressed.
  import Icon from "../components/Icon.svelte";
  let { name, onclick, label = name, bg, size = 22, color = "var(--text)", pressed }: { name: string; onclick?: (e: MouseEvent) => void; label?: string; bg?: string; size?: number; color?: string; pressed?: boolean } = $props();
</script>

<button class="ia" aria-label={label} aria-pressed={pressed} {onclick} style:background={bg} style:color={color}><Icon {name} {size} /></button>

<style>
  .ia { flex: none; width: 40px; height: 40px; display: grid; place-items: center; border-radius: 10px; transition: background-color .12s, color .15s ease-out; }
  .ia:active { background: rgba(255, 255, 255, .08) !important; }
</style>

<script lang="ts">
  // Private listening choices inside a menu flyout or bottom sheet (same
  // look as SleepBody): a caption, the next song, the lengths and "off".
  import Icon from "../../components/Icon.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { sleepLabel } from "../sleep.svelte";
  import { PRIVATE_MINUTES, privateStatusText, setPrivate } from "../private.svelte";
  import Sep from "./Sep.svelte";

  let { onpick }: { onpick?: () => void } = $props();
  const p = $derived(app.privateListen);
  const caption = $derived(privateStatusText());
  const iconSize = $derived(app.compact ? 18 : 15);
  const checkSize = $derived(app.compact ? 16 : 14);
  function pick(v: number | "song" | "always" | null) { onpick?.(); setPrivate(v); }
</script>

<div class="cap">{caption}</div>
<button class="row" class:on={!!p?.nextSong} role="menuitemradio" aria-checked={!!p?.nextSong} onclick={() => pick("song")}>
  <Icon name="music-2" size={iconSize} color={p?.nextSong ? "var(--accent)" : "rgba(255,255,255,.7)"} />
  <span class="lb trunc">{t("private.next_song")}</span>
  {#if p?.nextSong}<Icon name="check" size={checkSize} color="var(--accent)" />{/if}
</button>
<button class="row" class:on={!!p?.indefinite} role="menuitemradio" aria-checked={!!p?.indefinite} onclick={() => pick("always")}>
  <Icon name="eye-off" size={iconSize} color={p?.indefinite ? "var(--accent)" : "rgba(255,255,255,.7)"} />
  <span class="lb trunc">{t("private.always")}</span>
  {#if p?.indefinite}<Icon name="check" size={checkSize} color="var(--accent)" />{/if}
</button>
{#each PRIVATE_MINUTES as mins (mins)}
  {@const on = p?.mins === mins}
  <button class="row" class:on role="menuitemradio" aria-checked={on} onclick={() => pick(mins)}>
    <Icon name="timer" size={iconSize} color={on ? "var(--accent)" : "rgba(255,255,255,.7)"} />
    <span class="lb trunc">{sleepLabel(mins)}</span>
    {#if on}<Icon name="check" size={checkSize} color="var(--accent)" />{/if}
  </button>
{/each}
{#if p}
  <Sep />
  <button class="row" role="menuitem" onclick={() => pick(null)}>
    <Icon name="x" size={iconSize} color="rgba(255,255,255,.7)" />
    <span class="lb trunc">{t("private.off")}</span>
  </button>
{/if}

<style>
  .cap { padding: 6px 10px 2px; font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .45); }
  .row { flex: none; width: 100%; height: var(--mi-h, 32px); padding: 0 var(--mi-px, 10px); border-radius: var(--mi-r, 6px); display: flex; align-items: center; gap: var(--mi-gap, 10px); text-align: left; font-size: var(--mi-fs, 13px); color: rgba(255, 255, 255, .88); cursor: pointer; transition: background-color .12s ease-out, color .12s ease-out, transform .16s var(--ease); }
  .row:hover { background: rgba(255, 255, 255, .07); }
  .row:active { background: rgba(255, 255, 255, .1); transform: scale(.975); }
  .lb { flex: 1; min-width: 0; }
</style>

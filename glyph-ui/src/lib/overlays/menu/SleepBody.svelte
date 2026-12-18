<script lang="ts">
  // Sleep timer choices inside a menu flyout or bottom sheet: a caption with
  // the time left, the lengths, "end of this song" and "off". The chosen one
  // is pink with a check (same as ControlMenu's sleep menu).
  import Icon from "../../components/Icon.svelte";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { SLEEP_MINUTES, setSleep, sleepCountdown, sleepLabel } from "../sleep.svelte";
  import Sep from "./Sep.svelte";

  let { onpick }: { onpick?: () => void } = $props();
  const s = $derived(app.sleep);
  const caption = $derived.by(() => {
    void app.secondClock;
    return s?.endOfSong ? t("sleep.status.song") : s?.until ? tf("sleep.status.left", { time: sleepCountdown(s.until - Date.now()) }) : t("sleep.title");
  });
  const iconSize = $derived(app.compact ? 18 : 15);
  const checkSize = $derived(app.compact ? 16 : 14);
  function pick(v: number | "song" | null) { onpick?.(); setSleep(v); }
</script>

<div class="cap">{caption}</div>
{#each SLEEP_MINUTES as mins (mins)}
  {@const on = s?.mins === mins}
  <button class="row" class:on role="menuitemradio" aria-checked={on} onclick={() => pick(mins)}>
    <Icon name="timer" size={iconSize} color={on ? "var(--accent)" : "rgba(255,255,255,.7)"} />
    <span class="lb trunc">{sleepLabel(mins)}</span>
    {#if on}<Icon name="check" size={checkSize} color="var(--accent)" />{/if}
  </button>
{/each}
<button class="row" class:on={!!s?.endOfSong} role="menuitemradio" aria-checked={!!s?.endOfSong} onclick={() => pick("song")}>
  <Icon name="music-2" size={iconSize} color={s?.endOfSong ? "var(--accent)" : "rgba(255,255,255,.7)"} />
  <span class="lb trunc">{t("sleep.end_of_song")}</span>
  {#if s?.endOfSong}<Icon name="check" size={checkSize} color="var(--accent)" />{/if}
</button>
{#if s}
  <Sep />
  <button class="row" role="menuitem" onclick={() => pick(null)}>
    <Icon name="x" size={iconSize} color="rgba(255,255,255,.7)" />
    <span class="lb trunc">{t("sleep.off")}</span>
  </button>
{/if}

<style>
  .cap { padding: 6px 10px 2px; font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .45); }
  .row { flex: none; width: 100%; height: var(--mi-h, 32px); padding: 0 var(--mi-px, 10px); border-radius: var(--corner-control); display: flex; align-items: center; gap: var(--mi-gap, 10px); text-align: left; font-size: var(--mi-fs, 13px); color: rgba(255, 255, 255, .88); cursor: pointer; transition: background-color .12s ease-out, color .12s ease-out, transform .16s var(--ease); }
  .row:hover { background: rgba(255, 255, 255, .07); }
  .row:active { background: rgba(255, 255, 255, .1); transform: scale(.975); }
  .lb { flex: 1; min-width: 0; }
</style>

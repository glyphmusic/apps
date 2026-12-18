<script lang="ts">
  // Small flat pill next to "Recently played" / "Recent searches" in the
  // search dropdown and the phone search page: turns on private listening for
  // the next song (this search is not saved, the song played from it counts
  // nowhere). Pink fill while on; tapping again turns it off.
  import Icon from "./Icon.svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { setPrivate } from "../overlays/private.svelte";

  let { big = false, onpick }: { big?: boolean; onpick?: () => void } = $props();
  const on = $derived(app.privateListen != null);
</script>

<button class="pp" class:on class:big type="button" aria-pressed={on}
  onpointerdown={(e) => e.preventDefault()}
  onclick={(e) => { e.stopPropagation(); setPrivate(on ? null : "song", true); onpick?.(); }}>
  <Icon name="eye-off" size={big ? 15 : 13} />
  <span>{t("private.search")}</span>
</button>

<style>
  .pp { flex: none; display: inline-flex; align-items: center; gap: 6px; height: 24px; padding: 0 10px 0 8px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .06); color: rgba(255, 255, 255, .6); font-size: calc(11.5px * var(--k)); font-weight: 500; cursor: pointer; transition: background-color .18s var(--ease), color .18s var(--ease), transform .12s; }
  .pp:hover { background: rgba(255, 255, 255, .1); color: rgba(255, 255, 255, .85); }
  .pp:active { transform: scale(.95); }
  .pp.on { background: color-mix(in srgb, var(--accent) 18%, transparent); color: var(--accent); }
  .pp.big { height: 30px; padding: 0 12px 0 10px; font-size: calc(13px * var(--k)); }
</style>

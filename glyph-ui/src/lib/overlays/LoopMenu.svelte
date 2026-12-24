<script lang="ts">
  // Right-click menu of a seek bar: sets the A and B ends of the loop at the
  // clicked time, saves the section for the song or clears it.
  import { liquid } from "../glass/glass.svelte";
  import { fade } from "svelte/transition";
  import { glassFly } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Icon from "../components/Icon.svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { fmtTime } from "../fmt";

  let { x, y, at, onclose }: { x: number; y: number; at: number; onclose: () => void } = $props();
  const cur = $derived(app.player.current);

  function set(kind: "a" | "b" | "clear") {
    // Read the clicked time before closing: the parent drops `at` on close.
    const t0 = at;
    onclose();
    if (kind === "clear") { void app.clearLoop(); return; }
    if (!app.duration) return;
    const saved = app.loopSaved(cur);
    if (kind === "a") {
      const b = app.player.loop_b;
      void app.setLoop(b != null ? Math.min(t0, b) : t0, b != null ? Math.max(t0, b) : null);
    } else {
      const a = app.player.loop_a;
      void app.setLoop(a != null ? Math.min(a, t0) : null, a != null ? Math.max(a, t0) : t0);
    }
    // A saved section follows the new ends.
    if (saved && cur) app.saveLoop(cur, true, true);
  }
  function onWinKey(e: KeyboardEvent) {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onclose(); }
  }
</script>

<svelte:window onkeydowncapture={onWinKey} />

<div
  class="bm-back"
  transition:fade={{ duration: 110 }}
  onpointerdown={(e) => { e.stopPropagation(); e.preventDefault(); }}
  onclick={onclose}
  oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); onclose(); }}
  role="presentation"
></div>
<div
  class="bm ink-light"
  role="menu"
  tabindex="-1"
  data-part="menu" use:liquid={"panel"}
  in:glassFly={{ y: 6, duration: 140, easing: cubicOut }}
  out:glassFly={{ y: 6, duration: 110, easing: cubicOut }}
  style:left="{Math.min(window.innerWidth - 236, Math.max(8, x))}px"
  style:bottom="{Math.max(12, window.innerHeight - Math.max(48, y) + 6)}px"
  onclick={(e) => e.stopPropagation()}
  onkeydown={(e) => e.stopPropagation()}
>
  <button type="button" class="bmi" role="menuitem" onclick={() => set("a")}>
    <Icon name="repeat" size={15} color={app.player.loop_a != null ? "var(--accent)" : undefined} />
    <span class="bml">{t("sp.keys.loop_start")}</span>
    {#if app.player.loop_a != null}<span class="bmt mono">{fmtTime(app.player.loop_a)}</span>{/if}
  </button>
  <button type="button" class="bmi" role="menuitem" onclick={() => set("b")}>
    <Icon name="repeat" size={15} color={app.player.loop_b != null ? "var(--accent)" : undefined} />
    <span class="bml">{t("sp.keys.loop_end")}</span>
    {#if app.player.loop_b != null}<span class="bmt mono">{fmtTime(app.player.loop_b)}</span>{/if}
  </button>
  {#if cur && app.player.loop_a != null && app.player.loop_b != null}
    {@const saved = app.loopSaved(cur)}
    <button type="button" class="bmi" role="menuitemcheckbox" aria-checked={saved} onclick={() => { onclose(); app.saveLoop(cur, !saved); }}>
      <Icon name="pin" size={15} color={saved ? "var(--accent)" : undefined} />
      <span class="bml">{t("loop.save")}</span>
      <span class="bmc">{#if saved}<Icon name="check" size={14} color="var(--accent)" />{/if}</span>
    </button>
  {/if}
  {#if app.player.loop_a != null || app.player.loop_b != null}
    <div class="bm-sep"></div>
    <button type="button" class="bmi" role="menuitem" onclick={() => set("clear")}>
      <Icon name="x" size={15} />
      <span class="bml">{t("sp.keys.loop_clear")}</span>
    </button>
  {/if}
</div>

<style>
  .bm-back { position: fixed; inset: 0; z-index: 90; }
  .bm {
    position: fixed;
    z-index: 91;
    min-width: 224px;
    padding: 5px;
    border-radius: 10px;
    background: #1f1f1f;
    box-shadow: 0 12px 32px rgba(0, 0, 0, .58);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .bmi {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: calc(13px * var(--k));
    color: rgba(255, 255, 255, .88);
    white-space: nowrap;
    transition: background-color .12s ease-out, color .12s ease-out;
  }
  .bmi:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .bml { flex: 1; text-align: left; }
  .bmt { flex: none; font-size: calc(11px * var(--k)); color: var(--accent); }
  .bmc { width: 16px; display: grid; place-items: center; flex: none; }
  .bm-sep { height: 1px; margin: 3px 6px; background: rgba(255, 255, 255, .08); }
</style>

<script lang="ts">
  // A-B loop section on a seek bar: the band and the two ends, which can be
  // dragged. Place it inside the seek bar's positioned wrapper. While dragging
  // only this preview moves; the loop is set once on release, so late player
  // events can not make the end jump back.
  import { fade, fly } from "svelte/transition";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { fmtTime } from "../fmt";
  import { haptic } from "../ui.svelte";

  let { touch = false }: { touch?: boolean } = $props();

  let host: HTMLSpanElement | undefined = $state();
  let drag = $state<{ end: "a" | "b"; at: number; id: number } | null>(null);
  const dur = $derived(app.duration ?? 0);
  const a = $derived(drag?.end === "a" ? drag.at : (app.player.loop_a ?? null));
  const b = $derived(drag?.end === "b" ? drag.at : (app.player.loop_b ?? null));
  const pct = (v: number) => Math.min(100, Math.max(0, (v / dur) * 100));
  const aPct = $derived(dur && a != null ? pct(a) : null);
  const bPct = $derived(dur && b != null ? pct(b) : null);

  function timeAt(e: PointerEvent) {
    const r = host!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * dur;
  }
  function down(end: "a" | "b") {
    return (e: PointerEvent) => {
      if (!host || !dur || (e.pointerType === "mouse" && e.button !== 0)) return;
      e.preventDefault();
      e.stopPropagation();
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      const at = end === "a" ? app.player.loop_a : app.player.loop_b;
      if (at == null) return;
      drag = { end, at, id: e.pointerId };
      haptic("tick");
    };
  }
  function move(e: PointerEvent) {
    if (!drag || drag.id !== e.pointerId) return;
    e.stopPropagation();
    const f = timeAt(e);
    // Keep the ends at least one second apart and in order.
    const oa = app.player.loop_a, ob = app.player.loop_b;
    const at = drag.end === "a" ? Math.min(f, ob != null ? ob - 1 : dur) : Math.max(f, oa != null ? oa + 1 : 0);
    drag = { ...drag, at: Math.min(dur, Math.max(0, at)) };
  }
  function up(e: PointerEvent) {
    if (!drag || drag.id !== e.pointerId) return;
    e.stopPropagation();
    const d = drag;
    drag = null;
    const cur = app.player.current;
    const saved = app.loopSaved(cur);
    if (d.end === "a") void app.setLoop(d.at, app.player.loop_b ?? null);
    else void app.setLoop(app.player.loop_a ?? null, d.at);
    if (saved && cur) app.saveLoop(cur, true, true);
  }
  function cancel() { drag = null; }
</script>

<span class="lp" class:touch bind:this={host} aria-hidden={aPct == null}>
  {#if aPct != null && bPct != null}
    <span class="band" transition:fade={{ duration: 140 }} style:left="{aPct}%" style:width="{Math.max(0, bPct - aPct)}%"></span>
  {/if}
  {#each [["a", aPct], ["b", bPct]] as const as [end, p] (end)}
    {#if p != null}
      <span
        class="h"
        class:on={drag?.end === end}
        transition:fade={{ duration: 140 }}
        style:left="{p}%"
        onpointerdown={down(end)}
        onpointermove={move}
        onpointerup={up}
        onpointercancel={cancel}
        oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); }}
        role="slider"
        tabindex="-1"
        aria-label={t(end === "a" ? "sp.keys.loop_start" : "sp.keys.loop_end")}
        aria-valuemin={0}
        aria-valuemax={Math.round(dur)}
        aria-valuenow={Math.round((end === "a" ? a : b) ?? 0)}
        aria-valuetext={fmtTime((end === "a" ? a : b) ?? 0)}
      ><i></i></span>
      {#if drag?.end === end}
        <span class="lbl mono" transition:fly={{ y: 4, duration: 120 }} style:left="{p}%">{fmtTime(drag.at)}</span>
      {/if}
    {/if}
  {/each}
</span>

<style>
  .lp { position: absolute; inset: 0; pointer-events: none; }
  .band { position: absolute; top: 50%; height: 6px; margin-top: -3px; border-radius: var(--corner-sm); background: color-mix(in srgb, var(--accent) 32%, transparent); }
  .h { position: absolute; top: 50%; width: 14px; height: 22px; margin: -11px 0 0 -7px; display: grid; place-items: center; cursor: ew-resize; pointer-events: auto; touch-action: none; }
  .h i { width: 2px; height: 12px; border-radius: var(--corner-sm); background: var(--accent); transition: width .12s ease-out, height .12s ease-out; }
  .h:hover i, .h.on i { width: 4px; height: 18px; }
  .touch .h { width: 24px; height: 40px; margin: -20px 0 0 -12px; }
  .touch .h::before { content: ""; position: absolute; inset: 0 -6px; }
  .touch .h i { width: 3px; height: 14px; }
  .touch .h.on i { width: 5px; height: 22px; }
  .lbl { position: absolute; bottom: calc(50% + 14px); transform: translateX(-50%); height: 19px; padding: 0 6px; border-radius: var(--corner-sm); background: rgba(31, 31, 31, .98); color: rgba(255, 255, 255, .95); font-size: calc(11px * var(--k)); line-height: 19px; white-space: nowrap; z-index: 5; }
</style>

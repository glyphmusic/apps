<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../../state.svelte";
  import { fx } from "../../ui.svelte";
  import Decode from "../../components/Decode.svelte";

  let { page, count, dir, title, titleKey, body, stageH, stageW, art, actions, go, status, disabled = false, prev = -1, switchK = 1 }: {
    page: number; count: number; dir: number; title: string; titleKey?: string; body: string;
    stageH: number; stageW?: number; art: Snippet; actions: Snippet; go: (page: number) => void;
    status?: Snippet; disabled?: boolean; prev?: number; switchK?: number;
  } = $props();
</script>

<div class="content" class:touch={app.compact}>
  {#key page}
    <div class="block" class:quick={!titleKey} style:--dir={dir} class:still={fx.reduce}>
      <div class="stage" style:width={stageW ? stageW + "px" : "100%"} style:height="{stageH}px">{@render art()}</div>
      <div class="text">
        <div class="title" role="heading" aria-level="2" aria-label={title}><Decode text={title} key={titleKey} dur={0.5} /></div>
        <div class="body">{body}{@render status?.()}</div>
      </div>
    </div>
  {/key}
  <div class="foot">
    <div class="dots">
      {#each Array(count) as _, i (i)}
        {@const a = i === page ? switchK : i === prev ? 1 - switchK : 0}
        <button class="dotw" {disabled} aria-label={String(i + 1)} aria-current={i === page ? "step" : undefined} onclick={() => go(i)}>
          <span class="dot" class:smooth={prev < 0 && !fx.reduce} style:width="{6 + 16 * a}px" style:background="color-mix(in srgb, var(--accent) {a * 100}%, rgba(255,255,255,.2))"></span>
        </button>
      {/each}
    </div>
    <div class="btns">{@render actions()}</div>
  </div>
</div>

<style>
  .content { display: flex; flex-direction: column; gap: 16px; flex: 1 0 auto; min-width: 0; }
  .dot.smooth { transition: width .3s var(--ease), background-color .3s var(--ease); }

  .block { display: flex; flex-direction: column; gap: 16px; animation: onb-in .36s var(--ease) both; }
  .block.quick { animation: step-in .21s var(--ease) both; }
  @keyframes step-in { from { opacity: .78; transform: translateX(calc(var(--dir) * 12px)); } to { opacity: 1; transform: none; } }
  .block.still { animation: none; }
  @keyframes onb-in { from { opacity: 0; transform: translateX(calc(var(--dir) * 36px)); } to { opacity: 1; transform: none; } }
  .stage { position: relative; border-radius: var(--corner-md); background: rgba(255, 255, 255, .035); overflow: hidden; max-width: 100%; }
  .text { display: flex; flex-direction: column; gap: 8px; }
  .title { font-size: calc(22px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .96); }
  /* Room for the longest text (3 lines), so the card keeps its height. */
  .body { min-height: 63px; font-size: calc(14px * var(--k)); line-height: 21px; color: rgba(255, 255, 255, .66); }
  .foot { display: flex; align-items: center; justify-content: space-between; }
  .dots { display: flex; align-items: center; }
  .dotw { padding: 8px 3px; }
  .dot { display: block; height: 6px; border-radius: 999px; }
  .btns { display: flex; align-items: center; gap: 8px; }
  /* Phones: clear of the status and navigation bars, big thumb-sized buttons
     across the bottom (Skip | Next, "Bring my music" on its own row above). */
  .touch .foot { margin-top: auto; flex-direction: column; gap: 14px; }
  .touch .dotw { padding: 10px 4px; }
  .touch .dot { height: 7px; }
  .touch .btns { width: 100%; flex-wrap: wrap; gap: 10px; }
  .touch .btns :global(.btn) { flex: 1; height: 52px; padding: 0 18px; border-radius: var(--corner-control); font-size: calc(15.5px * var(--k)); font-weight: 600; gap: 8px; }
  .touch .btns :global(.btn.primary) { flex: 1.7; }
  .touch .title { font-size: calc(26px * var(--k)); line-height: 1.15; }
  .touch .body { min-height: 115px; font-size: calc(15.5px * var(--k)); line-height: 23px; }
</style>

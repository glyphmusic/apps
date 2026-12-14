<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../i18n.svelte";
  import Button from "./Button.svelte";

  let { count, preview, expanded = $bindable(false), moreLabel, row }: {
    count: number; preview: number; expanded?: boolean; moreLabel: string; row: Snippet<[number]>;
  } = $props();

  // Mount the remaining artwork on first open, then keep it for the closing transition.
  let opened = $state(false);
  $effect(() => {
    if (expanded) opened = true;
  });
</script>

{#each Array(Math.min(count, preview)) as _, i (i)}
  {@render row(i)}
{/each}
{#if count > preview}
  <div class="pop-peek" class:expanded>
    <div class="peek-row" aria-hidden={!expanded} inert={!expanded}>
      {@render row(preview)}
    </div>
    <div class="peek-btn" aria-hidden={expanded} inert={expanded}>
      <Button onclick={() => (expanded = true)}>{moreLabel}</Button>
    </div>
  </div>
  <div class="pop-more" class:open={expanded} aria-hidden={!expanded} inert={!expanded}>
    <div class="pop-more-in">
      {#if opened || expanded}
        {#each Array(count - preview - 1) as _, j (j)}
          <div class="extra-row" style:--i={Math.min(j, 4)}>
            {@render row(preview + 1 + j)}
          </div>
        {/each}
      {/if}
      <div class="all">
        <Button onclick={() => (expanded = false)}>{t("artist.show_less")}</Button>
      </div>
    </div>
  </div>
{/if}

<style>
  @property --peek-top { syntax: "<number>"; inherits: true; initial-value: 0.65; }
  @property --peek-mid { syntax: "<number>"; inherits: true; initial-value: 0.28; }
  @property --peek-bot { syntax: "<number>"; inherits: true; initial-value: 0; }
  .pop-peek { position: relative; min-width: 0; }
  .peek-row {
    --peek-top: 0.65;
    --peek-mid: 0.28;
    --peek-bot: 0;
    pointer-events: none;
    user-select: none;
    -webkit-mask-image: linear-gradient(to bottom, rgba(0, 0, 0, var(--peek-top)) 0%, rgba(0, 0, 0, var(--peek-mid)) 48%, rgba(0, 0, 0, var(--peek-bot)) 94%);
    mask-image: linear-gradient(to bottom, rgba(0, 0, 0, var(--peek-top)) 0%, rgba(0, 0, 0, var(--peek-mid)) 48%, rgba(0, 0, 0, var(--peek-bot)) 94%);
    transition: --peek-top .32s var(--ease), --peek-mid .32s var(--ease), --peek-bot .32s var(--ease);
  }
  .pop-peek.expanded .peek-row {
    --peek-top: 1;
    --peek-mid: 1;
    --peek-bot: 1;
    pointer-events: auto;
    user-select: auto;
  }
  .peek-btn {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: opacity .22s ease-out .08s, transform .28s var(--ease) .08s;
  }
  .pop-peek.expanded .peek-btn {
    opacity: 0;
    transform: scale(.92);
    pointer-events: none;
    transition: opacity .16s ease-out, transform .2s var(--ease);
  }
  .pop-more {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    transition: grid-template-rows .34s var(--ease), opacity .24s ease-out;
  }
  .pop-more.open {
    grid-template-rows: 1fr;
    opacity: 1;
    transition: grid-template-rows .38s var(--ease), opacity .28s ease-out;
  }
  .pop-more-in {
    overflow: hidden;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .extra-row {
    min-width: 0;
    opacity: 0;
    transform: translateY(-6px);
    transition: opacity .2s ease-out, transform .26s var(--ease);
  }
  .pop-more.open .extra-row {
    opacity: 1;
    transform: none;
    transition: opacity .26s ease-out, transform .34s var(--ease);
    transition-delay: calc(var(--i, 0) * 32ms);
  }
  .all {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 8px 0 4px;
    opacity: 0;
    transform: translateY(-4px);
    transition: opacity .18s ease-out, transform .22s var(--ease);
  }
  .pop-more.open .all {
    opacity: 1;
    transform: none;
    transition: opacity .26s ease-out .1s, transform .32s var(--ease) .1s;
  }
  :global(html.compact) .peek-btn :global(.btn), :global(html.compact) .all :global(.btn) { min-height: 40px; }
</style>

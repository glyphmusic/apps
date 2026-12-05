<script lang="ts">
  // Song rows that show `collapsed` songs, then a faded peek row with
  // "Show more"; open, up to `max` songs and "Show less". Same look and
  // motion as the artist page's popular songs (Artist.svelte pop-*).
  import type { Track } from "../../api/types";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import Button from "../../components/Button.svelte";
  import SongRow from "../../components/SongRow.svelte";
  import PhoneSongRow from "../../compact/PhoneSongRow.svelte";

  let { tracks, context, collapsed = 6, max = 10 }: { tracks: Track[]; context: string; collapsed?: number; max?: number } = $props();

  let open = $state(false);
  $effect(() => { void context; open = false; });
  const list = $derived(tracks.slice(0, max));
  const baseCount = $derived(Math.min(collapsed, list.length));
  const hasMore = $derived(list.length > collapsed);
  const extra = $derived(list.slice(collapsed + 1));
  const compact = $derived(app.compact);
</script>

{#snippet row(i: number)}
  {#if compact}
    <PhoneSongRow tracks={list} index={i} {context} number={i + 1} />
  {:else}
    <SongRow tracks={list} index={i} {context} />
  {/if}
{/snippet}

<div class="rows rise-list">
  {#each list.slice(0, baseCount) as _, i (i)}{@render row(i)}{/each}
  {#if hasMore}
    <div class="pop-peek" class:expanded={open}>
      <div class="peek-row" aria-hidden={!open} inert={!open}>{@render row(collapsed)}</div>
      <div class="peek-btn" aria-hidden={open} inert={open}>
        <Button onclick={() => (open = true)}>{t("artist.show_more_n")}</Button>
      </div>
    </div>
    <div class="pop-more" class:open aria-hidden={!open} inert={!open}>
      <div class="pop-more-in">
        {#each extra as _, j (j)}
          <div class="extra-row" style:--i={j}>{@render row(collapsed + 1 + j)}</div>
        {/each}
        <div class="all"><Button onclick={() => (open = false)}>{t("artist.show_less")}</Button></div>
      </div>
    </div>
  {/if}
</div>

<style>
  .rows { display: flex; flex-direction: column; min-width: 0; }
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
  .pop-more-in { overflow: hidden; min-height: 0; display: flex; flex-direction: column; }
  .extra-row { min-width: 0; opacity: 0; transform: translateY(-6px); transition: opacity .2s ease-out, transform .26s var(--ease); }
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
  .pop-more.open .all { opacity: 1; transform: none; transition: opacity .26s ease-out .1s, transform .32s var(--ease) .1s; }
</style>

<script lang="ts">
  // compact.rs header: profile picture (opens the drawer, as a swipe right
  // does; both mirrored when the user put it on the right) + page title 22 bold + actions on the right. h 60, px 16, gap 12.
  import type { Snippet } from "svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "../components/Icon.svelte";
  import { app } from "../state.svelte";
  import { phone, drag, SWIPE_ACT } from "./cstate.svelte";
  import { onMount } from "svelte";
  import { statusMark, watchStatus } from "../glyph-status.svelte";
  import { sendStatusReport } from "../play-mode.svelte";
  import { sideRight } from "../layout.svelte";
  import TitleIndicators from "../shell/TitleIndicators.svelte";
  import TitlePopover from "../shell/TitlePopover.svelte";
  import type { TitlePop } from "../shell/indicators.svelte";
  let pop = $state<TitlePop | null>(null);
  let { title, actions, titleGone = false }: { title?: string; actions?: Snippet; titleGone?: boolean } = $props();
  const mark = $derived(statusMark());
  $effect(() => { if (titleGone) pop = null; });
  // Settings > Appearance can put the picture (and the drawer) on the right.
  const right = $derived(sideRight());
  onMount(() => watchStatus());
  $effect(() => sendStatusReport());
</script>

<header class="hd" class:right use:drag={{ axis: "x", end: (dx) => (right ? -dx : dx) > SWIPE_ACT && (phone.drawerOpen = true) }}>
  <button class="pfp" data-guide="mobile-drawer" onclick={() => (phone.drawerOpen = true)} aria-label="Profile"><Avatar size={40} />{#if app.update}<span class="up"><Icon name="arrow-up" size={10} color="#000" /></span>{/if}{#if mark}<span class="gs {mark}"><Icon name={mark === "info" ? "info" : "circle-alert"} size={12} color="#000" /></span>{/if}</button>
  {#if title}
    <div class="heading flex1">
      <h1 data-part="heading" class="t trunc" class:gone={titleGone}>{title}</h1>
    </div>
  {:else}<span class="flex1"></span>{/if}
  {#if !titleGone}<TitleIndicators bind:pop mobile />{/if}
  {#if actions}{@render actions()}{/if}
</header>
{#if pop && !titleGone}
  <TitlePopover kind={pop.kind} anchor={pop.anchor} onclose={() => (pop = null)} />
{/if}

<style>
  .hd { flex: none; height: 60px; padding: 0 16px; display: flex; align-items: center; gap: 12px; touch-action: pan-y; }
  .pfp { flex: none; border-radius: 50%; position: relative; }
  .hd.right .pfp { order: 1; }
  @media (max-width: 420px) {
    .hd:has(:global(.indicator)) { gap: 6px; }
    .hd:has(:global(.indicator + .indicator)) { gap: 2px; }
  }
  /* A new version is out: a small round mark on the picture's top right. */
  .up { position: absolute; top: -2px; right: -2px; width: 16px; height: 16px; border-radius: var(--corner-sm); display: grid; place-items: center; background: var(--accent); box-shadow: 0 0 0 2px var(--bg, #000); }
  /* A part of Glyph is down or the owner posted a note: a round mark on the bottom right (the drawer says what). */
  .gs { position: absolute; bottom: -2px; right: -2px; width: 16px; height: 16px; border-radius: var(--corner-sm); display: grid; place-items: center; box-shadow: 0 0 0 2px var(--bg, #000); }
  .gs.down { background: var(--danger); }
  .gs.issue { background: var(--warn); }
  .gs.info { background: var(--accent); }
  .heading { container-type: inline-size; }
  .t { margin: 0; font-size: calc(22px * var(--k)); font-weight: 700; color: var(--text); transition: opacity .18s ease-out; }
  @container (max-width: 160px) {
    .t { font-size: clamp(13px, 15cqi, 18px); white-space: normal; line-height: 1.15; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }
  }
  @container (max-width: 72px) { .t { visibility: hidden; } }
  .t.gone { opacity: 0; }
</style>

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
  let { title, actions, titleGone = false }: { title?: string; actions?: Snippet; titleGone?: boolean } = $props();
  const mark = $derived(statusMark());
  // Settings > Appearance can put the picture (and the drawer) on the right.
  const right = $derived(sideRight());
  onMount(() => watchStatus());
  $effect(() => sendStatusReport());
</script>

<header class="hd" class:right use:drag={{ axis: "x", end: (dx) => (right ? -dx : dx) > SWIPE_ACT && (phone.drawerOpen = true) }}>
  <button class="pfp" data-guide="mobile-drawer" onclick={() => (phone.drawerOpen = true)} aria-label="Profile"><Avatar size={40} />{#if app.update}<span class="up"><Icon name="arrow-up" size={10} color="#000" /></span>{/if}{#if mark}<span class="gs {mark}"><Icon name={mark === "info" ? "info" : "circle-alert"} size={12} color="#000" /></span>{/if}</button>
  {#if title}<h1 data-part="heading" class="t trunc" class:gone={titleGone}>{title}</h1>{:else}<span class="flex1"></span>{/if}
  {#if actions}{@render actions()}{/if}
</header>

<style>
  .hd { flex: none; height: 60px; padding: 0 16px; display: flex; align-items: center; gap: 12px; touch-action: pan-y; }
  .pfp { flex: none; border-radius: 50%; position: relative; }
  .hd.right .pfp { order: 1; }
  /* A new version is out: a small round mark on the picture's top right. */
  .up { position: absolute; top: -2px; right: -2px; width: 16px; height: 16px; border-radius: 5px; display: grid; place-items: center; background: var(--accent); box-shadow: 0 0 0 2px var(--bg, #000); }
  /* A part of Glyph is down or the owner posted a note: a round mark on the bottom right (the drawer says what). */
  .gs { position: absolute; bottom: -2px; right: -2px; width: 16px; height: 16px; border-radius: 5px; display: grid; place-items: center; box-shadow: 0 0 0 2px var(--bg, #000); }
  .gs.down { background: var(--danger); }
  .gs.issue { background: var(--warn); }
  .gs.info { background: var(--accent); }
  .t { flex: 1; margin: 0; font-size: calc(22px * var(--k)); font-weight: 700; color: var(--text); transition: opacity .18s ease-out; }
  .t.gone { opacity: 0; }
</style>

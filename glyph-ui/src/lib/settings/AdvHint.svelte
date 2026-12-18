<script lang="ts">
  // The "More options" fold of a settings page. Bar: a row with a chevron at
  // the bottom of the page; a click opens or shuts this page's fold and the
  // extra rows (children, if any, right under it) grow in. Pill: a small
  // "More options" chip inside a card that opens the fold. `global` (bar or
  // pill) turns on the Advanced switch instead, for extras that live on
  // advanced sub-tabs (the Sources tab). Hidden while the switch is on: then
  // every extra row shows anyway.
  import { setContext, type Snippet } from "svelte";
  import { slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "../components/Icon.svelte";
  import { t } from "../i18n.svelte";
  import { app } from "../state.svelte";
  import { adv, advGrow, folds, setAdvanced, setFold } from "./advanced.svelte";

  let {
    variant = "bar",
    label,
    global = false,
    children,
  }: {
    variant?: "bar" | "pill";
    label?: string;
    global?: boolean;
    children?: Snippet;
  } = $props();

  // The fold's own state only: flipping the Advanced switch swaps the whole
  // fold for the plain rows at once, so it never shows half open on the way.
  const open = $derived(!global && folds[app.settingsPage] === true);
  // Groups inside the open fold drop their own card: the fold is the card.
  setContext("adv-fold", () => !adv.on);
  const reduce = () => document.documentElement.classList.contains("reduce-motion");

  // Right under a card of rows, the bar joins it: one card, a hairline
  // between (the page's gap is taken back, the card's lower corners squared).
  function attach(node: HTMLElement) {
    const prev = node.previousElementSibling as HTMLElement | null;
    let card: HTMLElement | null = null;
    if (prev?.matches(".rows.card")) card = prev;
    else if (prev?.lastElementChild?.matches(".rows.card")) card = prev.lastElementChild as HTMLElement;
    if (!card || !card.offsetHeight || !node.parentElement) return;
    const gap = parseFloat(getComputedStyle(node.parentElement).rowGap) || 0;
    node.style.marginTop = `${-gap}px`;
    node.classList.add("joined");
  }

  // Opening: the rows are laid out at full height at once (no height
  // animation, which costs a layout every frame), fade and drop in a little,
  // and the page scrolls smoothly so they come into view, keeping the bar
  // itself on screen.
  function foldIn(node: HTMLElement) {
    const fold = node.parentElement!;
    let sc: HTMLElement | null = fold.parentElement;
    while (sc && !/(auto|scroll)/.test(getComputedStyle(sc).overflowY)) sc = sc.parentElement;
    if (sc) {
      const box = sc.getBoundingClientRect();
      const r = fold.getBoundingClientRect();
      const pad = 22;
      const want = Math.min(r.bottom + pad - box.bottom, r.top - box.top - pad);
      if (want > 0) sc.scrollBy({ top: want, behavior: reduce() ? "auto" : "smooth" });
    }
    if (reduce()) return { duration: 0 };
    return { duration: 240, easing: cubicOut, css: (t: number) => `opacity:${t};transform:translateY(${(1 - t) * -6}px)` };
  }
</script>

{#if adv.on}
  {#if children}<div class="plain">{@render children()}</div>{/if}
{:else if variant === "pill"}
  {#if !open}
    <button type="button" class="pill" onclick={() => (global ? setAdvanced(true) : setFold(true))} transition:advGrow={{ axis: "x" }}>
      <Icon name="sliders-horizontal" size={12} color="rgba(255,255,255,.65)" />
      <span>{label ?? t("settings.advanced.pill")}</span>
    </button>
  {/if}
{:else if global}
  <button type="button" class="bar global-bar" use:attach onclick={() => setAdvanced(true)} transition:advGrow>
    <span class="chev"><Icon name="chevron-right" size={14} color="rgba(255,255,255,.55)" /></span>
    <span class="tx">{label ?? t("settings.advanced.pill")}</span>
  </button>
{:else}
  <div class="fold" class:open use:attach>
    <button type="button" class="bar" class:open aria-expanded={open} onclick={() => setFold(!open)}>
      <span class="chev"><Icon name="chevron-right" size={14} color="rgba(255,255,255,.55)" /></span>
      <span class="tx">{label ?? t("settings.advanced.pill")}</span>
    </button>
    {#if open && children}
      <div class="body" in:foldIn out:slide={{ duration: reduce() ? 0 : 200, easing: cubicOut }}>
        {@render children()}
      </div>
    {/if}
  </div>
{/if}

<style>
  .pill {
    height: 24px;
    padding: 0 8px;
    border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .06);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: calc(11.5px * var(--k));
    font-weight: 500;
    color: rgba(255, 255, 255, .68);
    transition: background-color .15s ease-out, color .15s ease-out;
  }
  .pill:hover { background: rgba(255, 255, 255, .12); color: #fff; }
  .pill:active { transform: scale(.97); }

  /* The fold is one card, shut or open: the bar never has a fill of its own
     (no square corners can show), the card brightens on hover while shut. */
  .fold { display: flex; flex-direction: column; margin-top: 8px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .035); transition: background-color .15s ease-out; }
  .fold:not(.open):has(.bar:hover) { background: rgba(255, 255, 255, .07); }
  .fold:not(.open):has(.bar:active) { background: rgba(255, 255, 255, .09); }
  .bar {
    width: 100%;
    min-height: 38px;
    padding: 8px 12px;
    border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .035);
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    transition: background-color .15s ease-out;
  }
  .bar:hover { background: rgba(255, 255, 255, .07); }
  .bar:active { background: rgba(255, 255, 255, .09); }
  .fold .bar, .fold .bar:hover, .fold .bar:active { min-height: 42px; padding: 8px 16px; border-radius: var(--corner-md); background: none; }
  .global-bar { margin-top: 8px; }
  .fold:global(.joined), .global-bar:global(.joined) { border-radius: 0 0 var(--corner-md) var(--corner-md); border-top: 1px solid rgba(255, 255, 255, .06); }
  .fold:global(.joined) .bar { border-radius: 0 0 var(--corner-md) var(--corner-md); }
  .fold.open:global(.joined) .bar { border-radius: 0; }
  /* The card above squares its lower corners for as long as the bar sits
     right under it (pure CSS, so it holds through re-renders). */
  :global(.rows.card.card:has(+ .joined)), :global(*:has(+ .joined) > .rows.card.card:last-child) { border-bottom-left-radius: 0; border-bottom-right-radius: 0; }
  .chev { flex: none; display: grid; place-items: center; transition: transform .2s var(--ease, ease-out); }
  .bar.open .chev { transform: rotate(90deg); }
  .tx {
    flex: 1;
    min-width: 0;
    font-size: calc(13px * var(--k));
    font-weight: 500;
    color: rgba(255, 255, 255, .7);
    transition: color .15s ease-out;
  }
  .bar:hover .tx, .bar.open .tx { color: rgba(255, 255, 255, .92); }
  .body { display: flex; flex-direction: column; padding: 0 16px 6px; border-top: 1px solid rgba(255, 255, 255, .06); }
  /* Everything in the open fold sits flat in its one card, hairlines between. */
  .body > :global(* + *) { border-top: 1px solid rgba(255, 255, 255, .06); }
  /* Advanced switch on: the extras are ordinary page parts, spaced like them. */
  .plain { display: flex; flex-direction: column; gap: 14px; margin-top: 14px; }
</style>

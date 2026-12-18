<script lang="ts" generics="T extends string | number | null">
  // Portaled to document.body so ancestor transforms / overflow never displace it.
  import { glassActive, liquid } from "../glass/glass.svelte";
  import { comboPopup } from "../glass/combo";
  import { onDestroy, tick } from "svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "../components/Icon.svelte";
  import SwapText from "../components/SwapText.svelte";
  import ListCover from "../components/ListCover.svelte";
  import { fadeEdges, fx } from "../ui.svelte";
  import OverlayScrollbar from "../shell/OverlayScrollbar.svelte";
  import type { ListKey } from "../api/types";

  type SubOpt<V> = { value?: V; label?: string; sub?: string; icon?: string; list?: ListKey; sep?: boolean };
  type Opt<V> = SubOpt<V> & { children?: SubOpt<V>[] };

  let { value, options, onpick, label, heading = false }: { heading?: boolean; value: T; options: Opt<T>[]; onpick: (v: T) => void; label?: string } = $props();
  let open = $state(false);
  let openSub = $state<number | null>(null);
  let drillSub = $state<number | null>(null);
  let wrap: HTMLDivElement | undefined = $state();
  let btn: HTMLButtonElement | undefined = $state();
  let listEl: HTMLDivElement | undefined = $state();
  let scrollEl: HTMLDivElement | undefined = $state();
  let subScrollEl: HTMLDivElement | undefined = $state();
  let subEl: HTMLDivElement | undefined = $state();
  let rowEls: Record<number, HTMLButtonElement | undefined> = {};
  let pos = $state<{ top?: number; bottom?: number; right: number; width?: number; maxH: number; up: boolean }>({ top: 0, right: 0, maxH: 400, up: false });
  let subTop = $state(0);
  let subFlip = $state(false);

  function findSelected(opts: Opt<T>[]): { label: string } | undefined {
    for (const o of opts) {
      if (o.sep) continue;
      if (o.children) {
        const hit = findSelected(o.children);
        if (hit) return hit;
      } else if (o.value === value && o.label != null) {
        return { label: o.label };
      }
    }
    return undefined;
  }
  function hasSelected(opts: SubOpt<T>[]): boolean {
    return findSelected(opts) !== undefined;
  }

  const shown = $derived(label ?? findSelected(options)?.label ?? String(value ?? ""));
  const combo = $derived(glassActive());
  const overlay = $derived(combo || (heading && pos.width != null));
  const picker = $derived(!label || hasSelected(options));
  const subOpt = $derived(openSub != null ? options[openSub] : undefined);
  const subItems = $derived(subOpt && !subOpt.sep && subOpt.children ? subOpt.children : null);
  const drillOpt = $derived(drillSub != null ? options[drillSub] : undefined);
  const drillItems = $derived(drillOpt && !drillOpt.sep && drillOpt.children ? drillOpt.children : null);

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return {
      destroy() {
        if (btn) btn.style.opacity = "";
        node.remove();
      },
    };
  }

  function openFlyout(i: number) {
    if (innerWidth < 540) return;
    openSub = i;
    const row = rowEls[i];
    if (!row || !listEl) return;
    const rr = row.getBoundingClientRect();
    const lr = listEl.getBoundingClientRect();
    subFlip = innerWidth - lr.right < 260 && lr.left >= 240;
    subTop = rr.top - lr.top - (combo ? 8 : 4);
  }

  $effect(() => {
    if (openSub == null || !subEl || !listEl) return;
    const sr = subEl.getBoundingClientRect();
    const overBottom = sr.bottom - (innerHeight - 8);
    if (overBottom > 0) subTop = Math.max(8 - listEl.getBoundingClientRect().top, subTop - overBottom);
  });

  function expand(node: HTMLElement) {
    if (combo && btn) return comboPopup(node, btn, fx.reduce);
    return fly(node, { y: pos.up ? 6 : -6, duration: heading && fx.reduce ? 0 : 140, easing: cubicOut });
  }

  // widgets/menu.rs opens on press. Keep the pointer captured so releasing
  // over the first row after an ordinary tap cannot select it by accident.
  let start: PointerEvent | undefined;
  let hovered: HTMLButtonElement | undefined;
  function press(e: PointerEvent) {
    if (!combo || !e.isPrimary || e.button !== 0 || !btn) return;
    btn.setPointerCapture(e.pointerId);
    start = e;
    toggle();
  }
  function slide(e: PointerEvent) {
    if (!start || e.pointerId !== start.pointerId) return;
    hovered?.removeAttribute("data-sliding");
    hovered = undefined;
    if (!open || Math.hypot(e.clientX - start.clientX, e.clientY - start.clientY) <= 12) return;
    const row = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLButtonElement>("button.opt");
    if (row && (listEl?.contains(row) || subEl?.contains(row))) {
      hovered = row;
      hovered.dataset.sliding = "";
    }
  }
  function release(e: PointerEvent) {
    if (!start || e.pointerId !== start.pointerId) return;
    slide(e);
    const row = hovered;
    start = undefined;
    hovered?.removeAttribute("data-sliding");
    hovered = undefined;
    if (e.type === "pointercancel") return close();
    if (row && Number(getComputedStyle(row.parentElement!).opacity) > .6) row.click();
  }
  // Mobile WebViews hit-test a second, synthetic click after touchend.
  // The freshly expanded menu can already be under the finger by then.
  function touchEnd(e: TouchEvent) {
    if (combo && e.cancelable) e.preventDefault();
  }

  function toggle() {
    if (open) return close();
    const mobile = heading && document.documentElement.classList.contains("compact");
    const r = (mobile && !combo ? btn!.closest("h2") ?? btn! : btn!).getBoundingClientRect();
    const section = mobile ? btn!.closest("section")?.getBoundingClientRect() : undefined;
    const dock = mobile ? document.querySelector('[data-part="mobile-dock"]')?.getBoundingClientRect() : undefined;
    const page = mobile ? btn!.closest("#main-scroll")?.getBoundingClientRect() : undefined;
    const spaceBelow = (dock?.top || innerHeight) - (combo ? r.top + 8 : r.bottom + 16);
    const spaceAbove = (combo ? r.bottom - 8 : r.top - 16) - (page?.top ?? 0);
    const needed = combo || heading ? options.length * (mobile ? 46 : 38) + 16 : 180;
    const up = spaceBelow < needed && spaceAbove > spaceBelow;
    const menuWidth = heading || options.some(o => o.list || o.sub || o.children) ? 256 : picker ? 190 : 230;
    const width = section ? Math.min(section.width, 360, innerWidth - 32)
      : combo ? Math.min(Math.max(menuWidth, r.width), innerWidth - 16) : undefined;
    const edge = section && width ? section.left + width
      : combo && width ? (r.left + r.width / 2 > innerWidth / 2 ? r.right : r.left + width)
      : heading ? r.left + 240 : r.right;
    const right = Math.max(8, Math.min(innerWidth - edge, innerWidth - (width ?? 240) - 8));
    pos = {
      up, right, width,
      maxH: Math.max(heading ? 44 : 120, (up ? spaceAbove : spaceBelow) - (combo ? 0 : 6)),
      ...(up ? { bottom: innerHeight - (combo ? r.bottom : r.top - 6) } : { top: combo ? r.top : r.bottom + 6 }),
    };
    openSub = null;
    drillSub = null;
    open = true;
    if (heading || combo) void tick().then(() => {
      if (!open) return;
      const selected = listEl?.querySelector<HTMLButtonElement>('[aria-selected="true"]');
      selected?.focus({ preventScroll: true });
      selected?.scrollIntoView({ block: "nearest", behavior: "instant" });
    });
    addEventListener("pointerdown", away, true);
    addEventListener("keydown", key, true);
    addEventListener("resize", close);
    addEventListener("scroll", scrolled, true);
  }
  function close() {
    start = undefined;
    hovered?.removeAttribute("data-sliding");
    hovered = undefined;
    open = false;
    openSub = null;
    drillSub = null;
    removeEventListener("pointerdown", away, true);
    removeEventListener("keydown", key, true);
    removeEventListener("resize", close);
    removeEventListener("scroll", scrolled, true);
  }
  function scrolled(e: Event) {
    const t = e.target as Node;
    if (!listEl?.contains(t) && !subEl?.contains(t)) close();
  }
  function away(e: PointerEvent) {
    const t = e.target as Node;
    if (!wrap?.contains(t) && !listEl?.contains(t) && !subEl?.contains(t)) close();
  }
  // Escape shuts the list, not the settings behind it.
  function key(e: KeyboardEvent) {
    if (e.key === "Escape" || ((heading || combo) && e.key === "Tab")) {
      if (e.key === "Escape") { e.stopImmediatePropagation(); e.preventDefault(); }
      close();
      if (heading || combo) btn?.focus({ preventScroll: true });
    } else if ((heading || combo) && listEl && ["ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) {
      e.stopImmediatePropagation();
      e.preventDefault();
      const items = Array.from((subEl ?? listEl).querySelectorAll<HTMLButtonElement>("button.opt"));
      const i = items.findIndex((item) => item === document.activeElement);
      const next = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1
        : i < 0 ? (e.key === "ArrowDown" ? 0 : items.length - 1)
        : (i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
      items[next]?.focus();
    }
  }
  onDestroy(close);
</script>

{#snippet renderOption(o: Opt<T>, i: number, inSub: boolean)}
  {#if o.sep}
    <div class="sep"></div>
  {:else if o.children}
    {@const active = hasSelected(o.children)}
    {@const subOpenNow = openSub === i}
    <button
      class="opt"
      class:on={active || subOpenNow}
      bind:this={rowEls[i]}
      role="menuitem"
      aria-haspopup="menu"
      aria-expanded={subOpenNow || drillSub === i}
      onpointerenter={() => openFlyout(i)}
      onclick={() => { if (innerWidth < 540) drillSub = i; else openFlyout(i); }}
    >
      <span class="opt-l">
        {#if o.icon}<Icon name={o.icon} size={combo ? 18 : 14} color="currentColor" />{/if}
        <span class="trunc">{o.label}</span>
      </span>
      <span class="opt-r">
        {#if active}<span class="dot"></span>{/if}
        <Icon name="chevron-right" size={14} color="rgba(255,255,255,.45)" />
      </span>
    </button>
  {:else}
    {@const selected = o.value === value}
    <button
      class="opt"
      class:rich={!!(o.list || o.sub)}
      class:on={selected}
      role="option"
      aria-selected={selected}
      onpointerenter={() => { if (!inSub) openSub = null; }}
      onclick={() => { if (o.value !== undefined) { close(); if (heading || combo) btn?.focus({ preventScroll: true }); onpick(o.value); } }}
    >
      <span class="opt-l">
        {#if o.list}
          <ListCover list={o.list} size={28} />
        {:else if o.icon}
          <Icon name={o.icon} size={combo ? 18 : heading ? 21 : 14} color="currentColor" />
        {/if}
        {#if o.sub}
          <span class="opt-tx">
            <span class="opt-nm trunc">{o.label}</span>
            <span class="opt-sub trunc">{o.sub}</span>
          </span>
        {:else}
          <span class="trunc">{o.label}</span>
        {/if}
      </span>
      {#if selected}<Icon name="check" size={combo ? 16 : heading ? 20 : 14} color={heading || combo ? "currentColor" : "#fff"} />{/if}
    </button>
  {/if}
{/snippet}

<div class="sel" class:heading class:combo class:picker bind:this={wrap}>
  <button class="btn" data-glass-control={!heading || undefined} class:open bind:this={btn}
    onpointerdown={press} onpointermove={slide} onpointerup={release} onpointercancel={release} ontouchend={touchEnd}
    onclick={(e) => { if (!combo || !e.detail) toggle(); }}
    aria-haspopup="listbox" aria-expanded={open}>
    {#if combo}
      <SwapText text={shown} wrap />
      {#if picker}
        <svg class="chevrons" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M8 9.5 L12 5.5 L16 9.5 M8 14.5 L12 18.5 L16 14.5"/>
        </svg>
      {/if}
    {:else if heading}
      <SwapText text={shown} wrap />
      <span class="arrow"><Icon name="chevron-down" size={20} color="currentColor" /></span>
    {:else}
      <SwapText text={shown} wrap />
      <Icon name="chevron-down" size={14} color="rgba(255,255,255,.6)" />
    {/if}
  </button>
  {#if open}
    <div
      class="list-wrap" class:heading class:combo
      use:portal
      style:top={pos.top != null ? `${pos.top}px` : undefined}
      style:bottom={pos.bottom != null ? `${pos.bottom}px` : undefined}
      style:right="{pos.right}px"
      style:width={pos.width ? `${pos.width}px` : undefined}
      transition:expand
    >
      <div class="list" role="listbox" use:liquid={"panel"} bind:this={listEl}>
        <div class="list-in scroll" class:overlay bind:this={scrollEl} use:fadeEdges={{ top: 10, bottom: 10, minOverflow: 8 }} style:max-height="{pos.maxH}px">
          {#if drillItems && drillOpt && !drillOpt.sep}
            <button class="opt back" onclick={() => (drillSub = null)}>
              <span class="opt-l">
                <Icon name="chevron-left" size={14} color="rgba(255,255,255,.6)" />
                <span class="trunc">{drillOpt.label}</span>
              </span>
            </button>
            <div class="sep"></div>
            {#each drillItems as child, ci (`d-${ci}`)}
              {@render renderOption(child, ci, true)}
            {/each}
          {:else}
            {#each options as o, i (`o-${i}`)}
              {@render renderOption(o, i, false)}
            {/each}
          {/if}
        </div>
        {#if overlay}
          <OverlayScrollbar el={scrollEl} compact top={8} bottom={8} />
        {/if}
      </div>

      {#if subItems}
        <div
          class="sub-list"
          class:flip={subFlip}
          bind:this={subEl}
          role="menu"
          style:top="{subTop}px"
          transition:fly={{ x: subFlip ? 6 : -6, duration: combo && fx.reduce ? 0 : 120, easing: cubicOut }}
        >
          <div class="sub-box" use:liquid={"panel"}>
            <div class="list-in scroll" class:overlay={combo} bind:this={subScrollEl} use:fadeEdges={{ top: 10, bottom: 10, minOverflow: 8 }}>
              {#each subItems as child, ci (`s-${ci}`)}
                {@render renderOption(child, ci, true)}
              {/each}
            </div>
            {#if combo}
              <OverlayScrollbar el={subScrollEl} compact top={8} bottom={8} />
            {/if}
          </div>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .sel { position: relative; max-width: 100%; }
  .btn { min-height: 34px; padding: 0 10px 0 12px; text-align: left; display: flex; align-items: center; gap: 8px; max-width: 100%; border-radius: var(--corner-control); background: #1e1e20; font-size: calc(13.5px * var(--k)); color: #fff; transition: background-color .12s ease-out; }
  .btn:hover, .btn.open { background: #2a2a2e; }
  .list-wrap { position: fixed; z-index: 70; min-width: 240px; }
  .list { border-radius: var(--corner-md); background: #1f1f1f; overflow: hidden; }
  .sub-list { position: absolute; left: calc(100% + 6px); width: 256px; z-index: 1; }
  .sub-list::before { content: ""; position: absolute; inset: 0 -8px; z-index: -1; }
  .sub-list.flip { left: auto; right: calc(100% + 6px); }
  .sub-box { border-radius: var(--corner-md); background: #1f1f1f; overflow: hidden; }
  .sub-box .list-in { max-height: min(340px, calc(100vh - 24px)); }
  .list-in { padding: 4px; display: flex; flex-direction: column; gap: 2px; }
  .list-in.overlay { scrollbar-width: none; }
  .list-in.overlay::-webkit-scrollbar { display: none; }
  .sep { flex: none; height: 1px; margin: 4px 6px; background: rgba(255, 255, 255, .07); }
  .opt { flex: none; width: 100%; height: 36px; padding: 0 10px; display: flex; align-items: center; justify-content: space-between; gap: 12px; border-radius: var(--corner-control); font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .7); transition: background-color .12s, color .12s; text-align: left; }
  .opt.rich { height: auto; min-height: 40px; padding: 5px 10px; }
  .opt.back { color: #fff; font-weight: 500; }
  .opt-l { flex: 1; min-width: 0; display: flex; align-items: center; gap: 9px; }
  .opt-r { flex: none; display: flex; align-items: center; gap: 6px; }
  .dot { width: 5px; height: 5px; border-radius: 50%; background: #fff; }
  .opt-tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .opt-nm { font-size: calc(13px * var(--k)); color: inherit; font-weight: 500; }
  .opt-sub { font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .5); }
  .opt:hover { background: rgba(255, 255, 255, .05); color: #fff; }
  .opt.on { background: rgba(255, 255, 255, .08); color: #fff; }
  .heading.sel { min-width: 0; }
  .heading .btn { font: inherit; letter-spacing: inherit; color: var(--accent); background: transparent;
    height: auto; min-height: 34px; padding: 0; gap: 4px; transition: color .16s; }
  .heading .btn:hover { color: color-mix(in srgb, var(--accent), var(--text) 16%); }
  .arrow { display: flex; flex: none; transition: transform .18s var(--ease); }
  .open .arrow { transform: rotate(180deg); }
  .heading.list-wrap { width: min(240px, calc(100vw - 16px)); min-width: 0; }
  .heading .list { position: relative; }
  .overlay:has(+ :global(.osb.show)) .opt { padding-right: 24px; }
  .overlay + :global(.osb.compact.show) { width: 20px; opacity: 1; }
  .overlay + :global(.osb.compact:not(.active):not(.held):not(.scrolling) .thumb) { width: 4px; background: rgba(255,255,255,.42); }
  .heading .opt:focus-visible { background: var(--active); }
  .heading .opt.on { background: transparent; color: var(--accent); font-weight: 600; }
  :global(html.compact) .heading .btn { min-height: 44px; margin-block: -4px; }
  :global(html.compact) .heading .opt { height: auto; min-height: 44px; padding: 6px 12px; font-size: var(--md); }
  :global(html.compact) .heading .opt-l > .trunc { white-space: normal; overflow-wrap: anywhere; }
  :global(html.compact) .heading .list-in { overscroll-behavior: contain; }
  @media (hover: none) {
    .heading .opt:not(.on):hover { background: transparent; color: rgba(255,255,255,.7); }
    .heading .opt:active { background: var(--active); }
  }

  /* Showcase Menus & Pickers, widgets/menu.rs. A ComboBox reserves
     space for its chevrons. Action-only MenuButtons hug their label. */
  .sel.combo .btn { touch-action: none; }
  .sel.combo .btn.open { opacity: 0; }
  .sel.combo:not(.heading) .btn {
    min-height: 36px; height: auto; padding: 8px 15px;
    font-size: calc(14px * var(--k)); font-weight: 600; text-align: left;
  }
  :global([data-part="settings"]) .sel.combo.picker { width: 190px; }
  .sel.combo.picker:not(.heading) .btn {
    min-width: min(190px, 100%); justify-content: space-between; padding-right: 11px;
  }
  .combo .chevrons { flex: none; opacity: .65; }
  .combo.list-wrap { min-width: 0; }
  .combo .list-in { padding: 8px; overscroll-behavior: contain; }
  .combo .opt {
    min-height: 36px; height: auto; padding: 7px 12px; border-radius: var(--corner-control);
    font-size: calc(14px * var(--k)); font-weight: 500; color: var(--text); background: transparent;
  }
  .combo .opt-l { gap: 12px; }
  .combo .opt-l > .trunc { white-space: normal; overflow-wrap: anywhere; }
  .combo .opt:is(:focus-visible, :hover, :global([data-sliding]), [aria-expanded="true"]) { background: var(--rg-fill); }
  .combo.heading .opt.on { color: var(--text); font-weight: 500; }
  :global(html.compact) .combo .opt { min-height: 44px; }
</style>

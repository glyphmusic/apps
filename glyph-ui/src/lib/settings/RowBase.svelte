<script lang="ts">
  // settings.rs row_full: label (14 medium white) + an (i) that explains it
  // on hover, an optional live status line (12.5, white 55 %) left, control
  // right (gap 8). py 14, gap 24. Phones (narrow): the control wraps under
  // the label only when the two would collide. A row picked in the settings
  // search lights up (accent 14 %) for FLASH_S and scrolls into view.
  import type { Snippet } from "svelte";
  import { slide } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import { tip } from "../ui.svelte";
  import { sui, inlineTips } from "./settings.svelte";
  let { label, info, status, statusColor, leading, children }: { label: string; info?: string | null; status?: string | null; statusColor?: string; leading?: Snippet; children?: Snippet } = $props();
  let el: HTMLDivElement | undefined = $state();
  const lit = $derived(sui.flash != null && sui.flash.label === label);
  // Phones have no hover: the explanation sits under the label (two lines,
  // a tap shows all of it) instead of behind an (i). On desktop, clicking
  // the row or its (i) expands the description inline.
  let more = $state(false);
  let open = $state(false);
  const expandable = $derived(!!info && !inlineTips());
  function onRowClick(e: MouseEvent) {
    if (!expandable) return;
    if (window.getSelection()?.toString()) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest(".c, a, button, input, select, textarea, [role='switch'], [role='slider']")) return;
    open = !open;
  }
  $effect(() => { if (lit && el) el.scrollIntoView({ block: "center", behavior: "smooth" }); });
  // The control fell under the label (narrow window): it then starts on the
  // left under the label instead of hanging alone at the right edge.
  let ctl: HTMLDivElement | undefined = $state();
  let wrapped = $state(false);
  $effect(() => {
    if (!el || !ctl) return;
    const row = el, c = ctl;
    const lead = row.firstElementChild as HTMLElement;
    const check = () => { wrapped = c.offsetTop >= lead.offsetTop + lead.offsetHeight; };
    const ro = new ResizeObserver(check);
    ro.observe(row);
    check();
    return () => ro.disconnect();
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="row" class:lit class:expandable class:wrapped bind:this={el} onclick={onRowClick}>
  <div class="lead-row">
    {#if leading}<div class="lead">{@render leading()}</div>{/if}
    <div class="l">
      <div class="lt">
        <span class="lab">{label}</span>
        {#if expandable}
          <button
            type="button"
            class="info"
            class:open
            aria-expanded={open}
            aria-label={label}
            use:tip={{ label: open ? undefined : info ?? undefined, wrap: true }}
            onclick={(e) => { e.stopPropagation(); open = !open; }}
          >
            <Icon name="info" size={13} color={open ? "rgba(255,255,255,.82)" : "rgba(255,255,255,.42)"} />
          </button>
        {/if}
      </div>
      {#if info && inlineTips()}
        <button class="desc" class:more onclick={() => (more = !more)} aria-expanded={more}>{info}</button>
      {:else if expandable && open}
        <div class="desc-exp" transition:slide={{ duration: 160 }}>{info}</div>
      {/if}
      {#if status}<div class="st" transition:slide={{ duration: 160 }} style:color={statusColor}>{status}</div>{/if}
    </div>
  </div>
  {#if children}<div class="c" bind:this={ctl}>{@render children()}</div>{/if}
</div>

<style>
  .row { position: relative; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 24px; padding: 14px 0; border-radius: var(--corner-control); }
  .row.lit { margin: 0 -10px; padding: 14px 10px; animation: flash 1.8s linear forwards; }
  @keyframes flash { 0%, 39% { background: rgba(var(--accent-rgb, 255, 95, 210), .14); } 100% { background: rgba(var(--accent-rgb, 255, 95, 210), 0); } }
  .lead-row { display: flex; align-items: center; gap: 12px; min-width: 0; flex: 1 1 200px; }
  .row.expandable .lead-row { cursor: pointer; }
  .row.expandable .lead-row:hover .info { background: rgba(255, 255, 255, .08); }
  .lead { flex: none; display: flex; align-items: center; }
  .l { display: flex; flex-direction: column; gap: 3px; min-width: 0; flex: 1; }
  .lt { display: flex; align-items: center; gap: 6px; }
  .lab { min-width: 0; font-size: calc(14px * var(--k)); font-weight: 500; color: #fff; }
  .info { position: relative; flex: none; width: 18px; height: 18px; border-radius: var(--corner-control); padding: 0; display: grid; place-items: center; cursor: pointer; transition: background-color .12s; }
  .info:hover, .info.open { background: rgba(255, 255, 255, .10); }
  .info::after { content: ""; position: absolute; inset: -10px; }
  .desc { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; margin-top: 2px; padding: 0; text-align: left; font: 400 calc(13px * var(--k))/18px var(--font); color: rgba(255, 255, 255, .55); }
  .desc.more { -webkit-line-clamp: unset; line-clamp: unset; }
  .desc-exp { margin-top: 2px; font: 400 calc(13px * var(--k))/18px var(--font); color: rgba(255, 255, 255, .58); user-select: text; }
  .st { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); overflow-wrap: anywhere; }
  .c { display: flex; flex-wrap: wrap; justify-content: flex-end; align-items: center; gap: 8px; flex: none; max-width: 100%; margin-left: auto; }
  .row.wrapped .c { margin-left: 0; justify-content: flex-start; }
</style>

<script lang="ts">
  // Flat dark surface card for visual settings previews. Registers its label
  // (and any extra labels) with PluginHost and highlights + scrolls into view
  // when picked from the settings search.
  import { getContext, onMount, setContext, type Snippet } from "svelte";
  import { slide } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import { tip } from "../ui.svelte";
  import { sui, inlineTips } from "./settings.svelte";
  import { hiddenLabels, pl } from "./plugins-state.svelte";
  import { advGrow, hiddenAdvancedLabels } from "./advanced.svelte";
  import { t } from "../i18n.svelte";
  import type { PluginHost } from "./host";
  import PluginSection from "./PluginSection.svelte";

  let {
    label,
    info,
    extraLabels = [],
    dim = false,
    alwaysVisible = false,
    right,
    children,
  }: {
    label: string;
    info?: string | null;
    extraLabels?: string[];
    dim?: boolean;
    alwaysVisible?: boolean;
    right?: Snippet;
    children: Snippet;
  } = $props();

  // Phones: the explanation under the label (two lines, a tap shows all).
  // Desktop: clicking the header or its (i) expands the description inline.
  // Rows inside sit flat on this card.
  setContext("settings-card", true);
  let more = $state(false);
  let open = $state(false);
  const expandable = $derived(!!info && !inlineTips());
  const host = getContext<PluginHost | undefined>("plugin-host");
  let el: HTMLDivElement | undefined = $state();

  // Inside an open "More options" fold the fold already is the card.
  const inFold = getContext<(() => boolean) | undefined>("adv-fold");
  const flat = $derived(inFold?.() ?? false);
  const allLabels = $derived([label, ...extraLabels]);
  const hidden = $derived(!alwaysVisible && (hiddenLabels().has(label) || hiddenAdvancedLabels().has(label)));
  const lit = $derived(sui.flash != null && allLabels.includes(sui.flash.label));
  const after = $derived(
    host
      ? pl.ui.sections.filter((s) => s.page === host.page && s.after && allLabels.includes(t(s.after)))
      : [],
  );

  $effect(() => {
    if (lit && el) el.scrollIntoView({ block: "center", behavior: "smooth" });
  });

  onMount(() => {
    if (!host) return;
    for (const l of allLabels) host.labels.add(l);
    return () => { for (const l of allLabels) host.labels.delete(l); };
  });
</script>

{#if !hidden}
  <div class="vcard" class:lit class:dim class:flat bind:this={el} transition:advGrow>
    <div class="head">
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="lt" class:expandable onclick={() => { if (expandable) open = !open; }}>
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
      {#if right}<div class="hr">{@render right()}</div>{/if}
    </div>
    {#if info && inlineTips()}
      <button class="desc" class:more onclick={() => (more = !more)} aria-expanded={more}>{info}</button>
    {:else if expandable && open}
      <div class="desc-exp" transition:slide={{ duration: 160 }}>{info}</div>
    {/if}
    <div class="body">{@render children()}</div>
  </div>
  {#each after as s (s.plugin + s.title + s.after)}<PluginSection section={s} named />{/each}
{/if}

<style>
  .vcard {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 18px;
    border-radius: var(--corner-md);
    background: rgba(255, 255, 255, .035);
    transition: opacity .2s ease-out;
  }
  .vcard.dim { opacity: .45; }
  .vcard.flat { padding: 16px 0; border-radius: 0; background: none; }
  .vcard.flat.lit { animation-name: vflash-flat; }
  @keyframes vflash-flat {
    0%, 39% { background: rgba(var(--accent-rgb, 255, 95, 210), .14); }
    100% { background: rgba(var(--accent-rgb, 255, 95, 210), 0); }
  }
  .vcard.lit { animation: vflash 1.8s linear forwards; }
  @keyframes vflash {
    0%, 39% { background: rgba(var(--accent-rgb, 255, 95, 210), .14); }
    100% { background: rgba(255, 255, 255, .035); }
  }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .lt { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .lt.expandable { cursor: pointer; }
  .lt.expandable:hover .info { background: rgba(255, 255, 255, .08); }
  .lab { font-size: calc(14px * var(--k)); font-weight: 500; color: #fff; }
  .info { position: relative; flex: none; width: 18px; height: 18px; border-radius: var(--corner-control); padding: 0; display: grid; place-items: center; cursor: pointer; transition: background-color .12s; }
  .info:hover, .info.open { background: rgba(255, 255, 255, .10); }
  .info::after { content: ""; position: absolute; inset: -10px; }
  .desc { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; margin-top: 2px; padding: 0; text-align: left; font: 400 calc(13px * var(--k))/18px var(--font); color: rgba(255, 255, 255, .55); }
  .desc.more { -webkit-line-clamp: unset; line-clamp: unset; }
  .desc-exp { margin-top: 2px; font: 400 calc(13px * var(--k))/18px var(--font); color: rgba(255, 255, 255, .58); user-select: text; }
  .vcard > .desc, .vcard > .desc-exp { margin-top: -10px; }
  .hr { display: flex; align-items: center; gap: 8px; }
  .body { display: flex; flex-direction: column; gap: 14px; }
  /* Nothing inside (Liquid Glass off): no leftover gap under the header. */
  .body:empty { display: none; }
</style>

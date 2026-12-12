<script lang="ts">
  // One place where running plugins show their own HTML (`ui.slot`,
  // plugin-slots.svelte.ts). Each plugin's content sits in a locked frame:
  // sandboxed with an empty origin (it can't reach Glyph's page, storage or
  // account), a content policy that loads nothing from outside and runs only
  // Glyph's bridge. The bridge reports the content's height (the frame grows
  // with it, up to the place's limit) and presses on `data-action` elements,
  // which go to the plugin. Flat and borderless, like the page around it.
  import { fade } from "svelte/transition";
  import { slotAction, slotDoc, slotsIn } from "../plugin-slots.svelte";
  import { activity } from "../window-activity.svelte";
  import { tf } from "../i18n.svelte";
  import type { PluginSlot } from "../settings/types";

  /** `plugin`: only that plugin's slot (its own page and settings page). */
  let { place, plugin }: { place: string; plugin?: string } = $props();

  const list = $derived(slotsIn(place, plugin));
  const key = (s: PluginSlot) => `${s.plugin}/${s.id}`;
  const frames = $state<Record<string, HTMLIFrameElement | undefined>>({});
  let heights = $state<Record<string, number>>({});

  // Sandboxed documents have separate animation timelines. Send only the
  // pause flag, including when a plugin replaces its frame while inactive.
  function syncMotion(frame: HTMLIFrameElement | undefined) {
    frame?.contentWindow?.postMessage({ glyphSlot: 1, type: "motion", paused: activity.hidden || !activity.focused }, "*");
  }
  $effect(() => {
    for (const frame of Object.values(frames)) syncMotion(frame);
  });

  function onMessage(e: MessageEvent) {
    const d = e.data as { glyphSlot?: number; type?: string; height?: number; action?: unknown; value?: unknown; values?: unknown } | null;
    if (!d || typeof d !== "object" || d.glyphSlot !== 1 || !e.source) return;
    // Only the frame's own window counts; never anything else on the page.
    const s = list.find((x) => frames[key(x)]?.contentWindow === e.source);
    if (!s) return;
    if (d.type === "size" && typeof d.height === "number" && Number.isFinite(d.height)) {
      heights[key(s)] = Math.max(0, Math.min(s.max_height, Math.round(d.height)));
    } else if (d.type === "action" && typeof d.action === "string" && d.action) {
      const values = d.values && typeof d.values === "object" && !Array.isArray(d.values) ? (d.values as Record<string, unknown>) : {};
      slotAction(s, { action: d.action.slice(0, 40), value: typeof d.value === "string" ? d.value.slice(0, 500) : "", values });
    }
  }
</script>

<svelte:window onmessage={onMessage} />

{#if list.length}
  <div class="slots" data-part="plugin-slot" data-place={place} transition:fade={{ duration: 160 }}>
    {#each list as s (key(s))}
      <iframe
        bind:this={frames[key(s)]}
        onload={() => syncMotion(frames[key(s)])}
        class="slot"
        data-plugin={s.plugin} data-slot={s.id}
        class:empty={!heights[key(s)]}
        title={s.title || tf("plugins.slot.label", { name: s.plugin_name })}
        sandbox="allow-scripts"
        referrerpolicy="no-referrer"
        srcdoc={slotDoc(s.html ?? "")}
        style:height="{heights[key(s)] || 1}px"
      ></iframe>
    {/each}
  </div>
{/if}

<style>
  .slots { display: flex; flex-direction: column; gap: var(--gap); min-width: 0; }
  .slot { display: block; width: 100%; border: 0; background: transparent; color-scheme: inherit; transition: height .2s var(--ease); }
  /* Not measured yet: 1 px and see-through, never hidden (a hidden frame is never laid out). */
  .slot.empty { opacity: 0; }
</style>

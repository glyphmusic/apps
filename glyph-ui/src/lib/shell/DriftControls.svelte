<script lang="ts">
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t } from "../i18n.svelte";

  const choices = ["stay", "deep", "switch", "surprise"] as const;
  let active = $state<string | null>(null);
  let busy = $state(false);
  let request = 0;
  $effect(() => {
    const queue = app.queue;
    if (!app.config.taste?.enabled || !app.config.taste.drift_radio || !queue.context || !app.player.current) {
      active = null;
      return;
    }
    let stale = false;
    const id = ++request;
    backend().call<string | null>("drift_control", { mode: "status" }).then((mode) => {
      if (!stale && id === request) active = mode;
    }).catch(() => { if (!stale) active = null; });
    return () => { stale = true; };
  });

  async function pick(choice: typeof choices[number]) {
    if (busy) return;
    busy = true;
    const id = ++request;
    try {
      const mode = active === choice ? "auto" : choice;
      const next = await backend().call<string | null>("drift_control", { mode });
      if (!next) app.toast(t("toast.radio_empty"), "info");
      else if (request === id) active = next;
    } finally { busy = false; }
  }
</script>

{#if active}
  <div class="drift-controls" role="group" aria-label="Glyph Drift">
    {#each choices as choice}
      <button type="button" class:active={active === choice} disabled={busy}
        aria-pressed={choice === "stay" || choice === "deep" ? active === choice : undefined}
        onclick={() => pick(choice)}>{t(`drift.${choice}`)}</button>
    {/each}
  </div>
{/if}

<style>
  .drift-controls { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 5px; padding: 8px 0 2px; }
  button {
    background: color-mix(in srgb, currentColor 7%, transparent);
    color: var(--text); padding: 7px; border-radius: var(--corner-control); font-size: var(--sm);
    font-weight: 550; overflow-wrap: anywhere; min-height: 32px;
  }
  button:hover, button.active { color: var(--accent); background: color-mix(in srgb, var(--accent) 15%, transparent); }
  button:disabled { opacity: 0.6; }
  @media (pointer: coarse) {
    .drift-controls { padding: 8px 12px; }
    button { min-height: 42px; }
  }
</style>

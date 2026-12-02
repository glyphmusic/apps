<script lang="ts">
  // Calm indicator shown whenever a settings card or page is simplified in
  // Simple mode: tells the user more granular controls exist in Advanced
  // settings and lets them reveal them in one click.
  import Icon from "../components/Icon.svelte";
  import { t } from "../i18n.svelte";
  import { adv, advGrow, setAdvanced } from "./advanced.svelte";

  let {
    variant = "bar",
    label,
  }: {
    variant?: "bar" | "pill";
    label?: string;
  } = $props();
</script>

{#if !adv.on}
  {#if variant === "pill"}
    <button type="button" class="pill" onclick={() => setAdvanced(true)} transition:advGrow={{ axis: "x" }}>
      <Icon name="sliders-horizontal" size={12} color="rgba(255,255,255,.65)" />
      <span>{label ?? t("settings.advanced.pill")}</span>
    </button>
  {:else}
    <button type="button" class="bar" onclick={() => setAdvanced(true)} transition:advGrow>
      <span class="ic"><Icon name="sliders-horizontal" size={14} color="rgba(255,255,255,.65)" /></span>
      <span class="tx">{label ?? t("settings.advanced.hint")}</span>
      <Icon name="chevron-right" size={14} color="rgba(255,255,255,.38)" />
    </button>
  {/if}
{/if}

<style>
  .pill {
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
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

  .bar {
    width: 100%;
    min-height: 38px;
    padding: 8px 12px;
    margin-top: 8px;
    border-radius: 10px;
    background: rgba(255, 255, 255, .035);
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    transition: background-color .15s ease-out, color .15s ease-out;
  }
  .bar:hover { background: rgba(255, 255, 255, .07); }
  .bar:active { background: rgba(255, 255, 255, .09); }
  .ic { flex: none; display: grid; place-items: center; }
  .tx {
    flex: 1;
    min-width: 0;
    font-size: calc(12.5px * var(--k));
    color: rgba(255, 255, 255, .58);
    transition: color .15s ease-out;
  }
  .bar:hover .tx { color: rgba(255, 255, 255, .88); }
</style>

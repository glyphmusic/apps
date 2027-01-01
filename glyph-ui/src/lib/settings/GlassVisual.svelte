<script lang="ts">
  import { glass, glassPaused, limits, presets, systemGlass, type Parameter } from "../glass/glass.svelte";
  import { canRefract } from "../glass/lens";
  import { t } from "../i18n.svelte";
  import ThinBar from "../components/ThinBar.svelte";
  import Segmented from "./Segmented.svelte";
  import VisualCard from "./VisualCard.svelte";
  import Tog from "./Tog.svelte";

  const paused = $derived(glassPaused());
  const profiles = Object.keys(presets) as (keyof typeof presets)[];
  const controls = (Object.keys(limits) as Parameter[]).filter(k => systemGlass ? k === "tint" || k === "liquidity" : k !== "refraction" || canRefract);
  // Changing the material keeps the user's preferred motion and vice versa.
  const profile = $derived(profiles.find(name => controls.every(k => k === "liquidity" || glass[k] === presets[name][k])) ?? null);
  const title = $derived(t("glass.title"));
  const label = (key: Parameter) => t(key === "blur" ? "bg.blur" : `glass.${key}`);
  const step = (key: Parameter) => key === "saturation" ? 0.01 : key === "blur" ? 0.1 : 1;
  function format(key: Parameter, n: number) {
    if (key === "saturation") return `${Math.round(n * 100)}%`;
    if (key === "blur" || key === "refraction") return `${n} px`;
    return `${n}%`;
  }
</script>

<VisualCard alwaysVisible label={title} extraLabels={[t("glass.liquidity")]} info={t("glass.desc")}>
  {#snippet right()}
    <Tog on={glass.enabled} label={title} onchange={(on) => glass.enabled = on} />
  {/snippet}
  {#if glass.enabled && paused}
    <div class="hint">{t("glass.paused")}</div>
  {:else if glass.enabled}
    <Segmented stretch value={profile} options={profiles.map(value => ({ value, label: t(`glass.${value}`) }))}
      onpick={name => Object.assign(glass, presets[name])} />
    <div class="controls">
      {#each controls as key}
        {@const max = limits[key]}
        {@const value = format(key, glass[key])}
        <div class="line">
          <span>{label(key)}</span>
          <span class="mono">{value}</span>
          <div class="slider">
            <ThinBar width="100%" ariaLabel={label(key)} valueText={value} value={glass[key] / max}
              step={step(key) / max} onpick={f => glass[key] = Number((Math.round(f * max / step(key)) * step(key)).toFixed(2))} />
          </div>
        </div>
      {/each}
    </div>
  {/if}
</VisualCard>

<style>
  .hint { color: var(--dim); font-size: var(--sm); }
  .controls { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr)); gap: 10px 24px; }
  .line { display: grid; grid-template-columns: 1fr auto; align-items: center; gap: 3px 6px; font-size: var(--sm); }
  .mono { color: var(--dim); font-size: var(--xs); }
  .slider { grid-column: 1 / -1; padding: 0; }
</style>

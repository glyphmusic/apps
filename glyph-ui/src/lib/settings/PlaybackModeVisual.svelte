<script lang="ts">
  // Simplified Playback > General mode picker (shown when Advanced settings are
  // off): one central choice between Glyph server and This device that sets
  // search routing, YouTube playback and server-backed taste together.
  import { t, tf } from "../i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import VisualCard from "./VisualCard.svelte";
  import AdvHint from "./AdvHint.svelte";
  import { isMobile } from "./util";
  import { PLAY_PARTS, partLocal, playMode, setPlayMode } from "../play-mode.svelte";

  const touch = $derived(isMobile());
  const mode = $derived(playMode());
  const pick = setPlayMode;
  // A mix (set one by one under Advanced): shown as a third, picked card so
  // the picker never looks like nothing is chosen.
  const localParts = $derived(PLAY_PARTS.filter(partLocal).map((p) => t(`mode.part.${p}`)).join(", "));

  const OPTIONS = ["server", "device"] as const;
</script>

<VisualCard label={t("sp.playback.mode")} info={t("sp.playback.mode.desc")}>
  {#snippet right()}
    <div class="hr-pills">
      <AdvHint variant="pill" global />
    </div>
  {/snippet}
  <div class="grid" class:three={mode === "custom"} role="radiogroup" aria-label={t("sp.playback.mode")}>
    {#each OPTIONS as opt (opt)}
      {@const on = mode === opt}
      {@const accent = on ? "var(--accent)" : "rgba(255,255,255,.55)"}
      {@const ink = on ? "rgba(255,255,255,.85)" : "rgba(255,255,255,.42)"}
      <button class="opt" class:on role="radio" aria-checked={on} onclick={() => pick(opt)}>
        <div class="stage" aria-hidden="true">
          <div class="flow">
            <span class="node">
              <Icon name={touch ? "smartphone" : "monitor"} size={14} color={opt === "device" ? accent : ink} />
            </span>
            <span class="line"></span>
            {#if opt === "server"}
              <span class="node main">
                <Icon name="server" size={15} color={accent} />
              </span>
              <span class="line dashed"></span>
            {/if}
            <span class="node">
              <Icon name="audio-lines" size={14} color={accent} />
            </span>
          </div>
        </div>
        <div class="meta">
          <span class="lbl">{t(`sp.playback.mode.${opt}`)}</span>
          <span class="hint">{t(`sp.playback.mode.${opt}.hint`)}</span>
        </div>
      </button>
    {/each}
    {#if mode === "custom"}
      <button class="opt on mixed" role="radio" aria-checked="true">
        <div class="stage" aria-hidden="true">
          <div class="flow">
            <span class="node"><Icon name={touch ? "smartphone" : "monitor"} size={14} color="var(--accent)" /></span>
            <span class="line"></span>
            <span class="node main"><Icon name="sliders-horizontal" size={15} color="var(--accent)" /></span>
            <span class="line dashed"></span>
            <span class="node"><Icon name="server" size={14} color="var(--accent)" /></span>
          </div>
        </div>
        <div class="meta">
          <span class="lbl">{t("mode.mixed")}</span>
          <span class="hint">{tf("mode.mixed.hint", { parts: localParts })}</span>
        </div>
      </button>
    {/if}
  </div>
</VisualCard>

<style>
  .hr-pills { display: flex; align-items: center; gap: 6px; }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 12px;
  }
  /* The mix card takes its own full row under the two choices. */
  .grid.three .opt.mixed { grid-column: 1 / -1; }
  .opt {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-radius: var(--corner-control);
    background: #0b0b0b;
    border: 0;
    text-align: left;
    min-width: 0;
    transition: background-color .15s ease-out, transform .15s var(--ease);
  }
  .opt:hover { background: #18181b; }
  /* No outlines: the picked card is the lighter one. */
  .opt.on { background: #26262b; }
  .opt:active { transform: scale(.985); }

  .stage {
    width: 100%;
    height: 60px;
    border-radius: var(--corner-md);
    background: #050505;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0 12px;
  }
  .flow {
    width: 100%;
    max-width: 168px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .node {
    width: 28px;
    height: 28px;
    border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .06);
    display: grid;
    place-items: center;
    flex: none;
  }
  .opt.on .node { background: rgba(255, 255, 255, .1); }
  .opt.on .node.main { background: color-mix(in srgb, var(--accent) 22%, #181818); }

  .line {
    flex: 1;
    height: 2px;
    border-radius: 999px;
    background: rgba(255, 255, 255, .18);
  }
  .opt.on .line { background: var(--accent); opacity: .75; }
  .line.dashed {
    background: repeating-linear-gradient(90deg, rgba(255, 255, 255, .24) 0 4px, transparent 4px 7px);
  }
  .opt.on .line.dashed {
    background: repeating-linear-gradient(90deg, var(--accent) 0 4px, transparent 4px 7px);
    opacity: .75;
  }

  .meta { display: flex; flex-direction: column; gap: 2px; }
  .lbl { font-size: calc(13px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .78); }
  .opt.on .lbl { color: #fff; font-weight: 600; }
  .hint { font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .48); line-height: 1.35; }
  .opt.on .hint { color: rgba(255, 255, 255, .68); }

  @media (max-width: 340px) {
    .grid { grid-template-columns: 1fr; }
  }
</style>

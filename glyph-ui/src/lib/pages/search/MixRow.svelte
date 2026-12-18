<script lang="ts">
  // A mix made for the user in the search results (Daily Mix, "Hip-Hop
  // Mix"): row like the album rows (gap 14, px 10, py 6, radius 8), 44 px
  // brand mix cover (lib/brand/MixCover), title, "Made for you" as the
  // creator line, "Mix" chip. Click opens the mix; play button starts it.
  import Chip from "../../components/Chip.svelte";
  import Icon from "../../components/Icon.svelte";
  import MixCover from "../../brand/MixCover.svelte";
  import Decode from "../../components/Decode.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import type { DailyMix } from "../../api/types";

  let { mix }: { mix: DailyMix } = $props();

  const by = $derived(t("search.mix.by"));

  const open = () => app.openMix(mix);

  function play(e: MouseEvent) {
    e.stopPropagation();
    if (mix.tracks.length) app.play(mix.tracks, 0, mix.title, app.mixKey(mix));
  }
</script>

<div data-part="search-mix" class="mrow" onclick={open} onkeydown={(e) => e.key === "Enter" && open()} role="button" tabindex="-1">
  <div data-part="card-art" class="art" style:--hue={mix.accent_hue}>
    <MixCover size={44} hue={mix.accent_hue} id={mix.id} radius={6} />
  </div>
  <div class="gt">
    <div data-part="card-title" class="g1 trunc"><Decode text={mix.title} key="search:mix:{mix.id}" /></div>
    <div data-part="card-subtitle" class="g2 trunc">{by}{mix.subtitle ? ` • ${mix.subtitle}` : ""}</div>
  </div>
  <Chip kind="kind">{t("search.kind.mix")}</Chip>
  <button type="button" class="pl" onclick={play} aria-label={t("tip.play")}>
    <Icon name="play" size={16} color="var(--text)" />
  </button>
</div>

<style>
  .mrow { display: flex; align-items: center; gap: 14px; padding: 6px 10px 6px 6px; border-radius: var(--corner-control); cursor: pointer; transition: background-color .24s ease-out; }
  .mrow:hover:not(:has(.pl:hover, .pl:active)) { background: var(--card); transition-duration: .12s; }
  .mrow:active:not(:has(.pl:active)) { background: rgba(255, 255, 255, .08); transition-duration: .08s; }
  :global(html.compact) .mrow { padding: 6px 4px; }
  .art { flex: none; width: 44px; height: 44px; border-radius: var(--corner-md); overflow: hidden; display: grid; place-items: center; background: hsl(var(--hue, 328) 28% 16%); }
  .gt { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .g1 { font-size: var(--md); }
  .g2 { font-size: var(--sm); color: var(--dim); }
  .pl { flex: none; width: 34px; height: 34px; border-radius: 50%; display: grid; place-items: center; padding-left: 2px; transition: background-color .12s; }
  .pl:hover { background: rgba(255, 255, 255, .08); }
  .pl:active { background: rgba(255, 255, 255, .14); }
</style>

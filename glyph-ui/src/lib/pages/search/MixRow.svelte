<script lang="ts">
  // A mix made for the user in the search results (Daily Mix, "Hip-Hop
  // Mix"): row like the album rows (gap 14, px 10, py 6, radius 8), 44 px
  // 2x2 mosaic of the mix's songs on its hue, title, "Made for you" as the
  // creator line, "Mix" chip. Click opens the mix; play button starts it.
  import Cover from "../../components/Cover.svelte";
  import Chip from "../../components/Chip.svelte";
  import Icon from "../../components/Icon.svelte";
  import Decode from "../../components/Decode.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import type { DailyMix } from "../../api/types";

  let { mix }: { mix: DailyMix } = $props();

  const tiles = $derived.by(() => {
    const out: typeof mix.tracks = [];
    const seen = new Set<string>();
    for (const tr of mix.tracks) {
      const key = tr.cover_url || `${tr.artist}|${tr.album}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(tr);
      if (out.length === 4) return out;
    }
    for (const tr of mix.tracks) {
      if (out.length === 4) break;
      if (!out.includes(tr)) out.push(tr);
    }
    return out;
  });
  const by = $derived(t("search.mix.by"));

  function open() {
    app.openSection({
      title: mix.title,
      icon: mix.kind === "time" ? "clock" : mix.kind === "weekly" ? "calendar" : mix.kind === "genre" ? "disc-3" : "sparkles",
      tracks: mix.tracks,
      subtitle: mix.subtitle,
      tags: mix.tags,
      by,
      accentHue: mix.accent_hue,
      canSavePlaylist: true,
    });
  }

  function play(e: MouseEvent) {
    e.stopPropagation();
    if (mix.tracks.length) app.play(mix.tracks, 0, mix.title);
  }
</script>

<div class="mrow" onclick={open} onkeydown={(e) => e.key === "Enter" && open()} role="button" tabindex="-1">
  <div class="art" style:--hue={mix.accent_hue}>
    {#if tiles.length >= 4}
      <div class="mosaic">
        {#each tiles as tr, i (`${tr.id}-${i}`)}
          <Cover track={tr} size={22} radius={0} />
        {/each}
      </div>
    {:else if tiles.length}
      <Cover track={tiles[0]} size={44} radius={6} />
    {:else}
      <Icon name="sparkles" size={20} color="rgba(255,255,255,.6)" />
    {/if}
  </div>
  <div class="gt">
    <div class="g1 trunc"><Decode text={mix.title} key="search:mix:{mix.id}" /></div>
    <div class="g2 trunc">{by}{mix.subtitle ? ` • ${mix.subtitle}` : ""}</div>
  </div>
  <Chip kind="kind">{t("search.kind.mix")}</Chip>
  <button type="button" class="pl" onclick={play} aria-label={t("tip.play")}>
    <Icon name="play" size={16} color="var(--text)" />
  </button>
</div>

<style>
  .mrow { display: flex; align-items: center; gap: 14px; padding: 6px 10px; border-radius: 8px; cursor: pointer; transition: background-color .24s ease-out; }
  .mrow:hover:not(:has(.pl:hover, .pl:active)) { background: var(--card); transition-duration: .12s; }
  .mrow:active:not(:has(.pl:active)) { background: rgba(255, 255, 255, .08); transition-duration: .08s; }
  :global(html.compact) .mrow { padding: 6px 4px; }
  .art { flex: none; width: 44px; height: 44px; border-radius: 6px; overflow: hidden; display: grid; place-items: center; background: hsl(var(--hue, 328) 28% 16%); }
  .mosaic { width: 44px; height: 44px; display: grid; grid-template-columns: 22px 22px; grid-template-rows: 22px 22px; }
  .gt { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .g1 { font-size: var(--md); }
  .g2 { font-size: var(--sm); color: var(--dim); }
  .pl { flex: none; width: 34px; height: 34px; border-radius: 50%; display: grid; place-items: center; padding-left: 2px; transition: background-color .12s; }
  .pl:hover { background: rgba(255, 255, 255, .08); }
  .pl:active { background: rgba(255, 255, 255, .14); }
</style>

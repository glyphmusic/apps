<script lang="ts">
  import type { HomeBlock } from "../../layout.svelte";
  import { app } from "../../state.svelte";
  import { getLang, t } from "../../i18n.svelte";
  import { trackKey, type DailyMix, type Track } from "../../api/types";
  import { isUnavailable } from "../../unavailable.svelte";
  import { net, netDown } from "../../net.svelte";
  import Cover from "../../components/Cover.svelte";
  import Icon from "../../components/Icon.svelte";
  import PlayGlyph from "../../components/PlayGlyph.svelte";
  import SongRow from "../../components/SongRow.svelte";
  import PhoneSongRow from "../../compact/PhoneSongRow.svelte";
  import HomeSection from "./HomeSection.svelte";
  import SongCard from "./SongCard.svelte";
  import HScroll from "./HScroll.svelte";

  type Source = Exclude<HomeBlock["source"], "auto">;
  let { block, feeds, mix }: {
    block: HomeBlock; feeds: Record<Source, Track[]>; mix?: DailyMix;
  } = $props();
  const labels = {
    mix: "taste.home.mixes", recs: "home.recs", recent: "home.recent", liked: "library.liked",
    trending: "home.trending", community_played: "home.community_played", community_liked: "home.community_liked",
  };
  const selection = $derived.by(() => {
    const sources: Source[] = block.source === "auto" ? ["mix", "recs", "liked", "recent", "trending"] : [block.source];
    const limit = block.limit ?? 12;
    for (const source of sources) {
      const tracks: Track[] = [];
      const seen = new Set<string>();
      for (const tr of feeds[source]) {
        const key = trackKey(tr);
        if (seen.has(key) || !app.allowed(tr)) continue;
        if (!app.isDownloaded(tr) && (netDown() ? !net.keys.has(key) : isUnavailable(tr))) continue;
        seen.add(key);
        tracks.push(tr);
        if (tracks.length === limit) break;
      }
      if (tracks.length) return { source, tracks };
    }
    return null;
  });
  const tracks = $derived(selection?.tracks ?? []);
  const title = $derived.by(() => {
    const v = block.title;
    const custom = typeof v === "string" ? v : v?.[getLang()] ?? v?.en ?? Object.values(v ?? {})[0];
    if (custom?.trim()) return custom;
    if (selection?.source === "mix" && mix) return mix.title;
    return selection ? t(labels[selection.source]) : "";
  });
  const context = $derived(title.replace(/\s+/g, " ").trim());
  const here = $derived(app.queue.context === context && tracks.some((track) => app.isCurrent(track)));
  function show() {
    app.openSection({ title: context, icon: "music-2", tracks });
  }
</script>

{#if tracks.length}
  <section class="block" data-part="home-block" data-block={block.id} data-style={block.style}>
    {#if block.style === "hero"}
      <div class="hero" data-part="hero">
        <div class="art" data-part="hero-art" aria-hidden="true"><Cover track={tracks[0]} size={420} radius={0} /></div>
        <h1 data-part="hero-title">{title}</h1>
        <div class="actions" data-part="hero-actions">
          <button type="button" class="play" data-control="play" onclick={() => here ? app.togglePlay() : app.play(tracks, 0, context)}>
            <PlayGlyph loading={here && app.loading} playing={here && app.playing} size={16} button={24} color="currentColor" />
            {t(here && app.playing ? "common.pause" : "common.play")}
          </button>
          <button type="button" aria-label={t("home.show_all")} data-control="open" onclick={show}>
            <Icon name="list-music" size={19} />
          </button>
        </div>
      </div>
    {:else}
      <HomeSection icon="music-2" {title} more={show}>
        {#if block.style === "cards"}
          <HScroll total={tracks.length}>
            {#snippet children(n)}
              {#each tracks.slice(0, n) as track, index (trackKey(track))}
                <SongCard {track} onplay={() => app.play(tracks, index, context)} />
              {/each}
            {/snippet}
          </HScroll>
        {:else}
          <div class="rows" data-part="block-rows">
            {#each tracks as track, index (trackKey(track))}
              {#if app.compact}<PhoneSongRow {tracks} {index} {context} />
              {:else}<SongRow {tracks} {index} {context} album={false} />{/if}
            {/each}
          </div>
        {/if}
      </HomeSection>
    {/if}
  </section>
{/if}

<style>
  .block { min-width: 0; container-type: inline-size; }
  .hero { isolation: isolate; position: relative; display: flex; flex-direction: column; justify-content: center;
    gap: 24px; min-height: clamp(200px, 24cqw, 328px); overflow: hidden; border-radius: 16px;
    padding: clamp(18px, 4cqw, 52px); color: #fff; background: #101013; }
  .art { position: absolute; inset: 0; display: grid; place-content: center; z-index: -2; pointer-events: none;
    transform: scale(1.25); filter: blur(40px) saturate(1.4); opacity: .8; }
  .art > :global(*) { width: max(110cqw, 420px) !important; height: max(110cqw, 420px) !important; }
  .hero::after { content: ""; position: absolute; inset: 0; z-index: -1;
    background: linear-gradient(100deg, #090a0de6, #090a0d33); }
  h1 { font-size: clamp(34px, 6cqw, 80px); line-height: 1; letter-spacing: -.05em; margin: 0;
    font-weight: 800; white-space: pre-line; overflow-wrap: anywhere; text-wrap: balance; }
  .actions { display: flex; gap: 10px; }
  button { height: 44px; min-width: 44px; display: inline-flex; gap: 10px; align-items: center; justify-content: center;
    background: rgb(255 255 255 / .15); border-radius: 12px; font-size: var(--md); font-weight: 600; }
  button:hover { filter: brightness(1.12); }
  .play { padding: 0 24px; background: var(--accent); color: #090909; }
  .rows { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(320px, 100%), 1fr)); gap: 4px 16px; }
</style>

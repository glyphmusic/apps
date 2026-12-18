<script lang="ts">
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { cachedCover } from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import { isReleaseHidden } from "../notifications.svelte";
  import { homeSections } from "../pages/home/sections.svelte";
  import type { Track } from "../api/types";

  let { id }: { id: string } = $props();
  const block = $derived(homeSections.blocks.get(id));
  const kind = $derived(block?.style === "rows" ? "charts" : block?.source ?? id);
  // Fill missing artwork with local illustrations, including on an empty library.
  const covers = $derived.by(() => {
    let tracks: Track[] = [];
    switch (kind) {
      case "new_releases":
        tracks = app.home.new_releases.filter((r) => !isReleaseHidden(r)).slice(0, 5).map((r) => ({
          id: r.id, source: "deezer", artist: r.artist, title: r.title, cover_url: r.cover_url ?? undefined,
        }));
        break;
      case "cards": case "liked": tracks = app.library.liked; break;
      case "recent": tracks = app.library.recent.slice(0, 12).flatMap((r) => r.kind === "song" ? [r.track] : []); break;
      case "recs": if (app.config.ui.recommendations !== false) tracks = app.home.recs; break;
      case "trending": tracks = app.home.trending; break;
      case "charts": tracks = app.home.community_hot?.length ? app.home.community_hot : app.home.community_played ?? []; break;
    }
    return [...new Set(tracks.slice(0, 12).filter((tr) => app.allowed(tr)).map(cachedCover).filter(Boolean))];
  });
  const offset = $derived(id.length + id.charCodeAt(0));
</script>

{#snippet art(i: number)}
  <span class="art a{(i + offset) % 8}">
    {#if covers[i]}<img src={covers[i]} alt="" draggable="false" />{/if}
  </span>
{/snippet}

<div class="preview" aria-hidden="true">
  {#if kind === "greeting"}
    <div class="welcome">
      <Icon name="house" size={14} color="var(--accent)" />
      <strong class="trunc">{t("home.greeting")}</strong>
      <Icon name="bell" size={12} color="var(--dim)" />
      <Icon name="monitor-speaker" size={12} color="var(--dim)" />
    </div>
  {:else if kind === "cards"}
    <div class="quick">
      {#each [0, 1, 2, 3] as i}
        <div class="tile">
          {#if i === 0}<span class="heart"><Icon name="heart-fill" size={10} color="white" /></span>
          {:else}{@render art(i - 1)}{/if}
          <span class="lines"></span>
        </div>
      {/each}
    </div>
  {:else if kind === "charts" || kind === "people"}
    <div class="list">
      {#each [0, 1] as i}
        <div class="line">
          {#if kind === "charts"}
            <b>{i + 1}</b>{@render art(i)}<span class="lines"></span>
            <span class="fans"><i></i><i></i><i></i></span>
          {:else}
            <span class="person"><Icon name="user-round" size={13} color="#fff" /></span>
            <span class="lines"></span>
            <span class="follow"><Icon name={i ? "plus" : "check"} size={10} color="currentColor" /></span>
          {/if}
        </div>
      {/each}
    </div>
  {:else}
    <div class="shelf">
      {#if kind === "personalized"}
        <span class="picker">{t("shelf.repeat")} <Icon name="chevron-down" size={11} color="currentColor" /></span>
      {/if}
      <div class="albums" class:small={kind === "personalized"}>
        {#each [0, 1, 2, 3, 4] as i}
          <div class="album" class:round={kind === "recent" && i === 1}>
            {#if kind === "mixes" || kind === "mix"}
              <span class="mix" style:--hue={app.home.mixes?.[i]?.accent_hue ?? [236, 167, 327, 30, 197][i]}>
                <Icon name="audio-lines" size={16} color="currentColor" />
                <b>0{i + 1}</b>
              </span>
            {:else}
              {@render art(i)}
            {/if}
            <span class="lines"></span>
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .preview { flex: none; width: min(100%, 220px); height: 60px; padding: 6px 9px; display: grid; align-items: center;
    border-radius: var(--corner-md); background: #0a0a0c; overflow: hidden; pointer-events: none; color: #fff; font-size: 10px; }
  .welcome, .line, .tile, .fans, .picker, .albums { display: flex; align-items: center; }
  .welcome { gap: 7px; min-width: 0; height: 60px; margin: -6px -9px; padding: 0 10px;
    background: radial-gradient(ellipse at 30% 110%, color-mix(in srgb, var(--accent) 25%, transparent), transparent 78%); }
  .welcome strong { flex: 1; font-size: 11px; }
  .quick { display: grid; grid-template-columns: repeat(2, 1fr); gap: 4px; }
  .tile { height: 22px; background: #242428; border-radius: var(--corner-sm); overflow: hidden; gap: 6px; }
  .heart, .person, .follow { display: grid; place-items: center; }
  .heart { height: 22px; width: 22px; background: linear-gradient(140deg, #7d31ff, #ce95da); }
  .list { display: grid; gap: 5px; }
  .line { height: 21px; gap: 7px; }
  .line b { color: #aaa; width: 8px; text-align: center; }
  .line .lines { width: 40%; }
  .line + .line .lines { width: 30%; }
  .fans, .follow { margin-left: auto; }
  .fans i { width: 13px; height: 13px; border-radius: 100%; background: #eb9263; border: 1px solid #111; margin-left: -4px; }
  .fans i:nth-child(2) { background: #93cbb6; }
  .fans i:last-child { background: #9272bc; }
  .person { width: 21px; height: 21px; border-radius: 50%; background: linear-gradient(150deg,#539589,#155d60); }
  .line + .line .person { background: linear-gradient(150deg,#cf8654,#ae3965); }
  .follow { width: 35px; border-radius: var(--corner-sm); height: 14px; background: #282828; }
  .line + .line .follow { background: white; color: black; }
  .shelf { min-width: 0; }
  .picker { font-weight: 700; font-size: 9px; color: var(--accent); margin-bottom: 3px; gap: 2px; }
  .albums { gap: 6px; justify-content: space-between; }
  .album { flex: 1; min-width: 0; max-width: 37px; display: grid; gap: 3px; }
  .art, .mix { display: block; position: relative; width: 21px; aspect-ratio: 1; border-radius: var(--corner-sm); overflow: hidden; }
  .album .art, .album .mix { width: 100%; }
  .round .art { border-radius: 50%; }
  .small .album { max-width: 30px; }
  .small .lines { display: none; }
  .lines { display: grid; gap: 3px; width: 65%; }
  .lines::before, .lines::after { content: ""; height: 3px; border-radius: 999px; background: #bbb; }
  .lines::after { width: 62%; height: 2px; background: #666; }
  .album:nth-child(even) .lines { width: 90%; }
  .mix { display: grid; align-content: space-between; padding: 3px; color: hsl(var(--hue) 80% 75%);
    background: linear-gradient(155deg,hsl(var(--hue) 65% 30%),hsl(var(--hue) 80% 9%)); }
  .mix b { line-height: 1; color: #fff; }
  img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .a0 { background: radial-gradient(circle at 64% 35%,#fff5b4 12%,transparent 13%),linear-gradient(165deg,#c6523d,#feae72 58%,#712634 59%,#250f2b); }
  .a1 { background: repeating-radial-gradient(ellipse at bottom left,#22244b 0 6%,#6e75b4 7% 9%,#dfbba5 10% 12%); }
  .a2 { background: radial-gradient(ellipse at 50% 95%,#1d2528 42%,transparent 44%),linear-gradient(35deg,#85aaa7,#f3e4c2); }
  .a3 { background: linear-gradient(120deg,#14100d 35%,transparent 36% 58%,#25201c 59%),linear-gradient(#ff7238,#fbdb84); }
  .a4 { background: radial-gradient(circle at 65% 70%,#ffe4a6,transparent 30%),linear-gradient(50deg,#d3577c,#763681,#242052); }
  .a5 { background: repeating-linear-gradient(45deg,#d2baba 0 8%,#ad1d39 9% 12%); }
  .a6 { background: radial-gradient(circle,#172e4a 8%,#8cdae3 9% 32%,#0f5672 33% 40%,#072941 41%); }
  .a7 { background: linear-gradient(140deg,transparent 33%,#2b453e 34% 50%,transparent 51%),linear-gradient(35deg,#08282b 40%,#e0bc99 41%); }
</style>

<script lang="ts">
  // Flat Daily Mix card for Home ("Made for you"): 192 px wide like SongCard,
  // 176 px brand cover (docs/BRAND.md): dot field in the mix hue, the ASCII
  // mark top left, a big lowercase label (what is in the mix) bottom left, hover play
  // button. Clicking opens the full mix; play button starts it at once.
  import CardPlay from "./CardPlay.svelte";
  import CardSave from "./CardSave.svelte";
  import MixCover from "../../brand/MixCover.svelte";
  import Cover from "../../components/Cover.svelte";
  import { layout } from "../../layout.svelte";
  import { mixLabel } from "../../brand/mix-cover";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import type { DailyMix } from "../../api/types";

  let { mix, n }: { mix: DailyMix; n?: number } = $props();
  const art = $derived(layout.shell.mix_art === "track" ? mix.tracks.find((tr) => app.allowed(tr)) : null);

  const ART = 176;

  // Cover label: what is in the mix (genre, mood, time of day, first
  // artist); the mix's own name sits under the cover.
  const label = $derived(mixLabel(mix));


  const here = $derived(!!app.player.current && app.queue.context === mix.title);

  const openMix = () => app.openMix(mix);

  // Saved = an unchanged copy of the mix is in the library (same name and
  // songs); tapping again removes it. A copy the user changed is left alone.
  const saved = $derived(!!app.savedMixPlaylist(mix.title, mix.tracks));
  const saveMix = () => app.toggleMixPlaylist(mix.title, mix.tracks, { id: mix.id, label });

  function playMix() {
    if (mix.tracks.length) app.play(mix.tracks, 0, mix.title, app.mixKey(mix));
  }
</script>

<div
  class="card" data-part="mix-card" data-index={n} style:--mix-hue={mix.accent_hue}
  onclick={openMix}
  onkeydown={(e) => e.key === "Enter" && openMix()}
  role="button"
  tabindex="-1"
>
  <div class="art" data-part="card-art">
    {#if art}
      <div class="photo" data-part="mix-art"><Cover size={ART} track={art} radius={0} /></div>
      <span class="caption" data-part="mix-label" data-index={n} data-label={t("search.kind.mix")}>{label}</span>
    {:else}
      <MixCover size={ART} hue={mix.accent_hue} id={mix.id} {label} />
    {/if}
    <CardSave on={saved} onclick={saveMix} label={t(saved ? "taste.mix.remove_playlist" : "taste.mix.save_playlist")} />
    <CardPlay {here} onplay={playMix} />
  </div>
  <div class="t trunc" data-part="card-title">{mix.title}</div>
  <div class="sub trunc" data-part="card-subtitle">{mix.subtitle}</div>
</div>

<style>
  .card {
    flex: none;
    width: 192px;
    padding: 8px;
    border-radius: var(--corner-md);
    display: flex;
    flex-direction: column;
    gap: 4px;
    cursor: pointer;
    transition: background-color .24s ease-out;
  }
  .card:hover { background: rgba(255, 255, 255, .05); transition-duration: .12s; }
  .art {
    position: relative;
    width: 176px;
    height: 176px;
    border-radius: var(--corner-md);
    overflow: hidden;
  }
  .photo { height: 100%; background: hsl(var(--mix-hue) 52% 24%); }
  .caption { position: absolute; inset: auto 0 0; padding: 48px 12px 12px; pointer-events: none;
    background: linear-gradient(transparent, #000c); font-size: 19px; font-weight: 720; color: white; overflow-wrap: anywhere; }
  .card:hover .caption { opacity: 0; }
  .t { padding-top: 4px; font-size: var(--md); font-weight: 600; color: var(--text); }
  .sub { font-size: var(--sm); color: var(--dim); }
</style>

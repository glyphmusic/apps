<script lang="ts">
  // Flat Daily Mix card for Home ("Made for you"): 192 px wide like SongCard,
  // 176 px brand cover (docs/BRAND.md): dot field in the mix hue, the ASCII
  // mark top left, a big lowercase label ("mix 1") bottom left, hover play
  // button. Clicking opens the full mix; play button starts it at once.
  import Icon from "../../components/Icon.svelte";
  import MixCover from "../../brand/MixCover.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import type { DailyMix } from "../../api/types";

  let { mix, n }: { mix: DailyMix; n?: number } = $props();

  const ART = 176;

  // Cover label: "mix 1", "mix 2", ... by place in the row (or the number
  // at the end of the title); the mix's own name sits under the cover.
  const label = $derived(`mix ${n ?? /(\d+)\s*$/.exec(mix.title)?.[1] ?? 1}`);


  function openMix() {
    app.openSection({
      title: mix.title,
      icon: mix.kind === "time" ? "clock" : mix.kind === "weekly" ? "calendar" : mix.kind === "discovery" || mix.kind === "intent" ? "sparkles" : "disc-3",
      tracks: mix.tracks,
      subtitle: mix.subtitle,
      tags: mix.tags,
      by: t("search.mix.by"),
      accentHue: mix.accent_hue,
      mix: { id: mix.id, label },
      canSavePlaylist: true,
    });
  }

  function playMix(e: MouseEvent) {
    e.stopPropagation();
    if (mix.tracks.length) app.play(mix.tracks, 0, mix.title);
  }
</script>

<div
  class="card"
  onclick={openMix}
  onkeydown={(e) => e.key === "Enter" && openMix()}
  role="button"
  tabindex="-1"
>
  <div class="art">
    <MixCover size={ART} hue={mix.accent_hue} id={mix.id} {label} />
    <button
      type="button"
      class="play"
      onclick={playMix}
      aria-label={t("tip.play")}
    >
      <Icon name="play" size={16} color="#000" />
    </button>
  </div>
  <div class="t trunc">{mix.title}</div>
  <div class="sub trunc">{mix.subtitle}</div>
</div>

<style>
  .card {
    flex: none;
    width: 192px;
    padding: 8px;
    border-radius: 10px;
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
    border-radius: 8px;
    overflow: hidden;
  }
  .play {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: #fff;
    display: grid;
    place-items: center;
    padding-left: 2px;
    opacity: 0;
    transform: translateY(4px);
    transition: opacity .18s ease-out, transform .18s var(--ease);
  }
  .card:hover .play, .play:focus-visible { opacity: 1; transform: none; }
  .play:active { transform: scale(.93); }
  .t { padding-top: 4px; font-size: var(--md); font-weight: 600; color: var(--text); }
  .sub { font-size: var(--sm); color: var(--dim); }
</style>

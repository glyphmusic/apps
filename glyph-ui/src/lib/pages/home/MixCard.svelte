<script lang="ts">
  // Flat Daily Mix card for Home ("Made for you"): 192 px wide like SongCard,
  // 176 px brand cover (docs/BRAND.md): dot field in the mix hue, the ASCII
  // mark top left, a big lowercase label (what is in the mix) bottom left, hover play
  // button. Clicking opens the full mix; play button starts it at once.
  import CardPlay from "./CardPlay.svelte";
  import CardSave from "./CardSave.svelte";
  import MixCover from "../../brand/MixCover.svelte";
  import { mixLabel } from "../../brand/mix-cover";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import type { DailyMix } from "../../api/types";

  let { mix }: { mix: DailyMix; n?: number } = $props();

  const ART = 176;

  // Cover label: what is in the mix (genre, mood, time of day, first
  // artist); the mix's own name sits under the cover.
  const label = $derived(mixLabel(mix));


  const here = $derived(!!app.player.current && app.queue.context === mix.title);

  const openMix = () => app.openMix(mix);

  // Saved = a playlist of the mix's name exists (saving makes a copy; it is
  // never deleted from here).
  const saved = $derived(app.library.playlists.some((p) => p.name === mix.title));
  async function saveMix() {
    if (saved || !mix.tracks.length) return;
    await app.createPlaylist(mix.title, mix.tracks);
    app.toast(t("taste.mix.saved_playlist"), "ok");
  }

  function playMix() {
    if (mix.tracks.length) app.play(mix.tracks, 0, mix.title, app.mixKey(mix));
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
    <CardSave on={saved} onclick={saveMix} label={t(saved ? "taste.mix.saved_playlist" : "taste.mix.save_playlist")} />
    <CardPlay {here} onplay={playMix} />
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
  .t { padding-top: 4px; font-size: var(--md); font-weight: 600; color: var(--text); }
  .sub { font-size: var(--sm); color: var(--dim); }
</style>

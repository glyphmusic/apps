<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  // Desktop player and tab bar from showcase/src/pages/player.rs.
  import PlayerBar from "../shell/PlayerBar.svelte";
  import TabBar from "../compact/TabBar.svelte";
  import Cover from "../components/Cover.svelte";
  import IconButton from "../components/IconButton.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import { app } from "../state.svelte";
  import { press, tip } from "../ui.svelte";
  import { t } from "../i18n.svelte";
  import { liquid } from "./glass.svelte";

  let { wide, onsearch }: { wide: boolean; onsearch: () => void } = $props();
  const track = $derived(app.player.current);
</script>

<div class="dock ink-light" class:wide data-part="music-dock">
  {#if wide}
    {#if track}<PlayerBar music />{/if}
  {:else if track}
    <div class="player" data-part="player-bar" use:liquid>
      <button class="open" data-part="player-open" onclick={() => app.navigate("now_playing")}
        oncontextmenu={e => { e.preventDefault(); app.openCtx({ x: e.clientX, y: e.clientY, track }); }}>
        <Cover {track} size={38} radius={9} />
        <span class="meta">
          <strong class="trunc" data-part="player-title">{track.title}</strong>
          <span class="artist trunc" data-part="player-artist" use:watchArtists={track}>{artistLine(track)}</span>
        </span>
      </button>
      <div class="acts">
        <IconButton control="prev" name="rg-backward" size={22} box={42} color="var(--text)" label={t("ctl.previous")} onclick={() => app.previous()} />
        <button data-control="play" class="play" use:press use:tip={t(app.playing ? "common.pause" : "common.play")} onclick={() => app.togglePlay()} aria-label={t(app.playing ? "common.pause" : "common.play")}>
          <i><PlayGlyph loading={app.loading} playing={app.playing} icon={app.playing ? "rg-pause" : "rg-play"} size={22} button={42} color="var(--text)" /></i>
        </button>
        <IconButton control="next" name="rg-forward" size={22} box={42} color="var(--text)" label={t("ctl.next")} onclick={() => app.next()} />
      </div>
    </div>
  {/if}
  {#if !wide}<TabBar music {onsearch} />{/if}
</div>

<style>
  .dock { position: absolute; z-index: 12; inset: auto 12px 16px; display: flex; flex-direction: column; align-items: center; gap: 12px; pointer-events: none; }
  .dock > :global(*) { pointer-events: auto; }
  .player { position: relative; display: flex; align-items: center; width: min(100%, 452px); height: 60px; padding: 0 14px; border-radius: 30px; background: #1c1c1e; }
  .open { flex: 1; min-width: 0; height: 100%; display: flex; gap: 12px; align-items: center; text-align: left; padding-right: 10px; }
  .meta { display: flex; flex-direction: column; min-width: 0; font-size: calc(14px * var(--k)); }
  .meta strong { font-weight: 600; }
  .artist { color: var(--dim); font-size: calc(12px * var(--k)); }
  .acts { flex: none; display: flex; gap: 4px; }
  .acts :global(button) { width: 42px; height: 42px; display: grid; place-items: center; border-radius: 50%; }
  .play:hover { background-color: var(--hover); }
  .play i { display: grid; }
</style>

<script lang="ts">
  import { artistCredits, type Track } from "../api/types";
  import { noArtist } from "../local-here.svelte";
  import { app } from "../state.svelte";
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  import ArtistHoverLink from "./ArtistHoverLink.svelte";
  import Decode from "./Decode.svelte";

  let {
    track, albumArtist, delay, preview = true, asSpan = false, reveal, class: extraClass = "",
  }: {
    track: Track | null;
    /** Album credits belong to the release, even when a sample track is supplied. */
    albumArtist?: string;
    delay?: number;
    preview?: boolean;
    asSpan?: boolean;
    reveal?: string;
    class?: string;
  } = $props();

  const song = $derived(albumArtist == null ? track : null);
  const line = $derived(albumArtist ?? (song ? artistLine(song) : ""));
  const credits = $derived(artistCredits(line));

  function menu(e: MouseEvent, artist: string) {
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist });
  }
</script>

{#if !noArtist(line, track)}
  <span class="byline trunc {extraClass}" use:watchArtists={song}>
    {#each credits as { name, separator } (name)}
      {separator}<ArtistHoverLink {name} {track} {delay} {preview} {asSpan} oncontextmenu={(e) => menu(e, name)}>{#if reveal}<Decode text={name} key={reveal} />{:else}{name}{/if}</ArtistHoverLink>
    {/each}
  </span>
{/if}

<style>
  .byline { display: inline-block; max-width: 100%; text-align: left; }
</style>

<script lang="ts">
  // An artist's round picture: waits for the real artist photo lookup with a
  // round skeleton (never flashing a song cover while loading), then shows the
  // low-res artist photo immediately and upgrades cleanly to high quality
  // (unless Data Saver is on), falling back to a known song's cover only as a
  // last resort, else a user-round icon (or `initials`).
  import Icon from "./Icon.svelte";
  import Cover from "./Cover.svelte";
  import Skeleton from "./Skeleton.svelte";
  import ProgressiveImg from "./ProgressiveImg.svelte";
  import { app } from "../state.svelte";
  import { artistTrack } from "../pages/lists/actions";
  import type { Track } from "../api/types";

  let { name, size = 32, iconSize = Math.round(size * 0.45), track = null, initials = false }: {
    name: string;
    size?: number;
    iconSize?: number;
    track?: Track | null;
    initials?: boolean;
  } = $props();

  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  const pair = $derived(app.artistPhotoPair(name));
  const hasPhoto = $derived(Boolean(pair.low || pair.medium || pair.high));
  const loading = $derived(!hasPhoto && app.artistPhotoLoading(name));
  const tr = $derived(hasPhoto || loading ? null : (track ?? artistTrack(name)));
  const letters = $derived(name.split(/\s+/).filter((w) => /\p{L}|\p{N}/u.test(w)).slice(0, 2).map((w) => [...w][0]).join("") || "?");
  const hue = $derived([...name].reduce((h, c) => (h * 31 + c.codePointAt(0)!) % 360, 7));
</script>

{#if hasPhoto}
  <ProgressiveImg
    class="av"
    low={pair.low}
    medium={pair.medium}
    high={pair.high}
    {dataSaver}
    style="width:{size}px;height:{size}px"
    onerror={(u) => app.dropArtistPhoto(name, u)}
  />
{:else if loading}
  <Skeleton w={size} h={size} radius={size / 2} id="av-{name.toLowerCase()}" />
{:else if tr}
  <Cover track={tr} {size} round />
{:else if initials}
  <span class="none ini" style:width="{size}px" style:height="{size}px" style:font-size="{Math.round(size * 0.36)}px" style:background="hsl({hue} 32% 24%)">{letters}</span>
{:else}
  <span class="none" style:width="{size}px" style:height="{size}px">
    <Icon name="user-round" size={iconSize} color="rgba(255,255,255,.55)" />
  </span>
{/if}

<style>
  :global(.av), .none { border-radius: 50%; flex: none; }
  :global(.av) { object-fit: cover; display: block; }
  .none { display: grid; place-items: center; background: var(--card); }
  .ini { font-weight: 600; color: rgba(255, 255, 255, .82); letter-spacing: .02em; }
</style>

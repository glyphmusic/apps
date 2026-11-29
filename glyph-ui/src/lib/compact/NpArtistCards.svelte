<script module lang="ts">
  import type { ArtistInfo, ArtistPage } from "../api/types";

  // Shared across the artist ("about") and song-info ("credits") cards so each
  // artist is fetched at most once per session.
  const asked = new Map<string, Promise<ArtistPage | null>>();
  const fetched = $state<Record<string, ArtistInfo | null>>({});
</script>

<script lang="ts">
  // Bottom cards of the phone now-playing sheet:
  // - part="about": "About the artist" (above "Next in queue") — full-bleed
  //   main artist banner (photo as fallback, 3:2) with a smooth dark gradient
  //   scrim behind the bottom bar (picture 40, name + verified, fans /
  //   listeners and Follow).
  // - part="credits": "Song info" (under "Next in queue") — everyone on the
  //   song (main artist, then the ones in "A, B", "A feat. B" or "(feat. B)"
  //   in the title), each row: round picture 44, name + role, Follow pill.
  import { fade } from "svelte/transition";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import Icon from "../components/Icon.svelte";
  import FollowButton from "../pages/lists/FollowButton.svelte";
  import VerifiedBadge from "../pages/lists/VerifiedBadge.svelte";
  import { compactCount } from "../pages/lists/actions";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { splitArtists, type Track } from "../api/types";

  let {
    track,
    onopen,
    part,
    marginTop,
  }: {
    track: Track;
    onopen: () => void;
    part: "about" | "credits";
    marginTop?: number;
  } = $props();

  // Featured names written in the title: "Song (feat. B & C)", "Song [with B]".
  function titleFeatures(title: string): string[] {
    const m = title.match(/[([]\s*(?:feat\.?|ft\.?|featuring|with)\s+([^)\]]+)[)\]]/i);
    return m ? splitArtists(m[1]) : [];
  }
  const people = $derived.by(() => {
    const out: { name: string; main: boolean }[] = [];
    const seen = new Set<string>();
    const add = (n: string, main: boolean) => {
      const k = n.trim().toLowerCase();
      if (!k || seen.has(k)) return;
      seen.add(k);
      out.push({ name: n.trim(), main });
    };
    splitArtists(track.artist).forEach((n, i) => add(n, i === 0));
    titleFeatures(track.title).forEach((n) => add(n, false));
    return out;
  });
  const main = $derived(people[0]?.name ?? track.artist);

  // The main artist's info: from the artist cache when that page was open
  // already, else asked once here (kept for the session).
  const key = $derived(main.toLowerCase());
  const info = $derived(app.artists[key]?.info ?? fetched[key] ?? null);
  const loading = $derived(!info && !(key in fetched));
  $effect(() => {
    const k = key, n = main;
    if (app.artists[k]?.info || k in fetched || asked.has(k)) return;
    const p = backend().call<ArtistPage>("artist", { name: n }).catch(() => null);
    asked.set(k, p);
    p.then((a) => { fetched[k] = a?.info ?? null; });
  });

  const banner = $derived(info?.banner ?? info?.photo ?? null);
  let bannerOk = $state<string | null>(null);
  const verified = $derived(info && typeof info.verified === "boolean" ? info.verified : app.isVerifiedArtist(main));
  const stats = $derived.by(() => {
    const parts: string[] = [];
    if (info?.fans && info.fans > 0) parts.push(tf("artist.fans", { n: compactCount(info.fans) }));
    else if (info?.listeners && info.listeners > 0) parts.push(tf("np.listeners", { n: compactCount(info.listeners) }));
    return parts.join(" · ");
  });

  function open(name: string) {
    app.openArtistPage(name);
    onopen();
  }
</script>

{#if part === "about"}
  <div class="card about" in:fade={{ duration: 180 }} style:margin-top={marginTop !== undefined ? `${marginTop}px` : undefined} onclick={() => open(main)} onkeydown={() => {}} role="button" tabindex="-1">
    {#if banner}
      <img class="bg" src={banner} alt="" draggable="false" decoding="async" class:on={bannerOk === banner} onload={() => (bannerOk = banner)} onerror={() => (bannerOk = null)} />
    {/if}
    {#if !banner || bannerOk !== banner}<div class="ph"><Skeleton w="100%" h="100%" radius={0} /></div>{/if}
    <div class="scrim"></div>
    <span class="tag">{t("np.about_artist")}</span>
    <div class="bar">
      {#if info?.photo}<img class="av" src={info.photo} alt="" draggable="false" decoding="async" />{:else}<ArtistAvatar name={main} size={40} track={track} />{/if}
      <span class="bt">
        <span class="bn"><span class="trunc">{main}</span>{#if verified}<VerifiedBadge size={14} />{/if}</span>
        {#if loading}<Skeleton w="60%" h={12} radius={4} />{:else if stats}<span class="bs trunc">{stats}</span>{/if}
      </span>
      <FollowButton name={main} h={32} pill />
    </div>
  </div>
{:else}
  <div class="card credits" in:fade={{ duration: 180 }} style:margin-top={marginTop !== undefined ? `${marginTop}px` : undefined}>
    <div class="ch"><b>{t("np.song_info")}</b></div>
    {#each people as p (p.name)}
      <div class="pr" onclick={() => open(p.name)} onkeydown={() => {}} role="button" tabindex="-1">
        {#if p.main && info?.photo}<img class="av" style:width="44px" style:height="44px" src={info.photo} alt="" draggable="false" decoding="async" />{:else}<ArtistAvatar name={p.name} size={44} track={p.main ? track : null} />{/if}
        <span class="pt">
          <span class="pn trunc">{p.name}</span>
          <span class="role">{t(p.main ? "np.role_main" : "np.role_featured")}</span>
        </span>
        <FollowButton name={p.name} h={32} pill />
      </div>
    {/each}
    {#if track.album}
      <div class="alb"><Icon name="disc-3" size={15} color="rgba(255,255,255,.55)" /><span class="trunc">{track.album}</span></div>
    {/if}
  </div>
{/if}

<style>
  .card { margin-top: 16px; padding: 16px; border-radius: 12px; background: rgba(255, 255, 255, .07); display: flex; flex-direction: column; gap: 4px; }
  .ch { flex: none; height: 32px; display: flex; align-items: center; }
  .ch b { font-size: 16px; color: #fff; }
  .pr { margin: 0 -8px; padding: 8px; border-radius: 8px; display: flex; align-items: center; gap: 12px; text-align: left; }
  .pr:active { background: rgba(255, 255, 255, .06); }
  .pt { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .pn { font-size: 14px; font-weight: 600; color: #fff; }
  .role { font-size: 12.5px; color: rgba(255, 255, 255, .6); }
  .alb { margin-top: 4px; display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: rgba(255, 255, 255, .6); min-width: 0; }
  .about { position: relative; aspect-ratio: 3 / 2; padding: 14px 16px 16px; gap: 0; justify-content: space-between; overflow: hidden; background: #141417; }
  .about:active::after { content: ""; position: absolute; inset: 0; z-index: 2; background: rgba(255, 255, 255, .05); pointer-events: none; }
  .bg { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; opacity: 0; transition: opacity .3s ease-out; }
  .bg.on { opacity: 1; }
  .ph { position: absolute; inset: 0; }
  .scrim {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background:
      linear-gradient(to bottom, rgba(0, 0, 0, .52) 0%, transparent 28%),
      linear-gradient(
        to top,
        rgba(8, 8, 10, .92) 0%,
        rgba(8, 8, 10, .74) 24%,
        rgba(8, 8, 10, .38) 48%,
        rgba(8, 8, 10, .1) 66%,
        transparent 82%
      );
  }
  .av { flex: none; width: 40px; height: 40px; border-radius: 50%; object-fit: cover; display: block; }
  .tag { position: relative; z-index: 1; align-self: flex-start; font-size: 13px; font-weight: 700; color: #fff; }
  .bar { position: relative; z-index: 1; display: flex; align-items: center; gap: 12px; }
  .bt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .bn { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: 16px; font-weight: 700; color: #fff; }
  .bs { font-size: 12.5px; color: rgba(255, 255, 255, .72); }
</style>

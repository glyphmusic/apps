<script lang="ts" module>
  const callbacks = new WeakMap<Element, (visible: boolean) => void>();
  let observer: IntersectionObserver | null = null;
  function observeMosaic(el: Element, cb: (visible: boolean) => void): () => void {
    if (typeof IntersectionObserver === "undefined") {
      cb(true);
      return () => {};
    }
    if (!observer) {
      observer = new IntersectionObserver(
        (entries) => {
          for (const e of entries) callbacks.get(e.target)?.(e.isIntersecting);
        },
        { rootMargin: "220px 260px" },
      );
    }
    callbacks.set(el, cb);
    observer.observe(el);
    return () => {
      callbacks.delete(el);
      observer?.unobserve(el);
    };
  }
</script>

<script lang="ts">
  // lists.rs list_cover: Liked = heart on a dark accent tile, Recent =
  // history icon, Downloads = download icon; playlists get a mosaic of
  // distinct song covers (4 → 2x2, 3 → one tall + two small, 2 → halves),
  // albums their first song's cover. Radius = size x 0.06, 6..12.
  import Icon from "./Icon.svelte";
  import Cover from "./Cover.svelte";
  import ArtistAvatar from "./ArtistAvatar.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { artworkTier } from "./artwork";
  import { accentTile, themeColors } from "../theme";
  import type { ListKey } from "../api/types";
  import { cornerPx } from "../corners";
  import { asciiCoverSrc } from "../ascii-cover.svelte";
  import { accentHueSat, drawTileField, mixBg, type TileShape } from "../brand/mix-cover";
  import MixCover from "../brand/MixCover.svelte";
  let { list, size = 36 }: { list: ListKey | { kind: "smart"; id: string; cover?: string }; size?: number } = $props();
  const r = $derived(size <= 48 ? 4 : 8);
  const accent = $derived(themeColors(app.config?.visuals.theme ?? "glyph").accent);
  const tracks = $derived(list.kind === "smart" ? [] : app.listTracks(list).slice(0, 8));
  const coverTrack = $derived(list.kind === "album" ? (list.cover ?? tracks[0] ?? null) : (tracks[0] ?? null));
  const own = $derived(list.kind === "playlist" ? app.playlist(list.id) : undefined);
  let failedCover = $state<string | null>(null);
  const playlistCover = $derived(list.kind === "album" ? list.deezerPlaylist?.cover : own?.cover);
  const mosaic = $derived(list.kind === "playlist" || (list.kind === "album" && list.artist.startsWith("@")));
  let urls = $state<string[]>([]);
  let box: HTMLElement | undefined = $state();
  let near = $state(false);
  $effect(() => {
    if (!mosaic || own?.cover || size >= 180) { near = true; return; }
    if (!box) return;
    return observeMosaic(box, (visible) => {
      near = visible;
      if (!visible) urls = [];
    });
  });
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  // Picture size per tile, same rule as Cover: four covers get a quarter each,
  // with two or three a tile keeps the full height. Derived, so a resize only
  // asks again when it needs another size.
  const quarterTier = $derived(artworkTier(size / 2));
  const tallTier = $derived(artworkTier(size));
  $effect(() => {
    void app.coverGeneration;
    const ds = dataSaver;
    if (!mosaic || own?.cover || !near) return;
    const ts = tracks;
    if (ts.length < 2) { urls = []; return; }
    const tiers = [tallTier, quarterTier];
    let alive = true;
    const ac = new AbortController();
    const b = backend();
    (async () => {
      // Phase 1: fast low-res previews so the mosaic paints immediately.
      const lowOut: string[] = [];
      const lowTracks: typeof ts = [];
      const addLow = (t: (typeof ts)[number], u: string | null) => {
        if (!alive || !u || lowOut.includes(u) || lowOut.length >= 4) return;
        lowOut.push(u);
        lowTracks.push(t);
        if (lowOut.length >= 2) urls = [...lowOut];
      };
      const askLow = (t: (typeof ts)[number]) => (b.coverLow ? b.coverLow(t, ac.signal) : b.cover(t, ac.signal));
      const first = await Promise.all(ts.slice(0, 4).map(askLow));
      if (!alive) return;
      first.forEach((u, i) => addLow(ts[i], u));
      for (const t of ts.slice(4)) {
        if (!alive || lowOut.length >= 4) break;
        addLow(t, await askLow(t));
      }
      if (alive && lowOut.length < 2) {
        urls = [];
        return;
      }
      // Phase 2 & 3: upgrade mosaic tiles medium -> high in the background, as far
      // as their shown size needs it, unless Data Saver is on.
      const tier = tiers[lowOut.length >= 4 ? 1 : 0];
      if (ds || tier === "low") return;
      const upgraded = [...lowOut];
      if (b.coverMedium) {
        await Promise.all(
          lowTracks.map(async (t, idx) => {
            const med = await b.coverMedium!(t, ac.signal).catch(() => null);
            if (!alive || !med || med === upgraded[idx]) return;
            upgraded[idx] = med;
            urls = [...upgraded];
          }),
        );
      }
      if (!b.coverHigh || (tier === "med" && b.coverMedium)) return;
      await Promise.all(
        lowTracks.map(async (t, idx) => {
          const high = await b.coverHigh!(t, ac.signal).catch(() => null);
          if (!alive || !high || high === upgraded[idx]) return;
          upgraded[idx] = high;
          urls = [...upgraded];
        }),
      );
    })();
    return () => { alive = false; ac.abort(); };
  });
  const isArtistLiked = $derived(list.kind === "artist_liked");
  const artistBadge = $derived(Math.round(Math.max(16, size * (app.compact ? 0.31 : 0.23))));
  const artistHeart = $derived(Math.max(9, Math.round(artistBadge * 0.54)));
  const artistBorder = $derived(size >= 96 ? (app.compact ? 4 : 3) : 2);
  const artistOffset = $derived(size >= 96 ? (app.compact ? 2 : 4) : -2);
  const tile = $derived(
    list.kind === "liked" ? { bg: accentTile(0.22, 0.45, accent), icon: "heart-fill", fg: "var(--accent)" }
    : list.kind === "smart" ? { bg: accentTile(0.22, 0.45, accent), icon: "sparkles", fg: "var(--accent)" }
    : list.kind === "recent" ? { bg: "var(--card)", icon: "history", fg: "rgba(255,255,255,.75)" }
    : list.kind === "downloads" ? { bg: accentTile(0.16, 0.3, accent), icon: "download", fg: "var(--accent)" }
    : null,
  );
  const isz = $derived(Math.min(72, Math.max(16, Math.round(size * 0.28 + 7))));
  // Brand ASCII field behind the icon tiles (same look as the mix covers):
  // hue and colourfulness come from the theme accent; Recent stays grey.
  const tone = $derived.by(() => {
    const t = accentHueSat(accent);
    return { hue: t.hue, sat: list.kind === "recent" ? 0 : t.sat };
  });
  const emptySeed = $derived(
    list.kind === "playlist" ? list.id
    : list.kind === "album" ? `${list.title}|${list.artist}`
    : list.kind,
  );
  function paintTile(cv: HTMLCanvasElement, k: { s: number; hue: number; sat: number; id: TileShape; seed?: string; isz: number }) {
    drawTileField(cv, k.s, k.id, k.hue, k.sat, k.seed, k.isz);
    return { update: (n: typeof k) => drawTileField(cv, n.s, n.id, n.hue, n.sat, n.seed, n.isz) };
  }
</script>

{#if list.kind === "smart" && list.cover && list.cover !== failedCover}
  {@const picture = list.cover}
  <img class="one" src={picture} onerror={() => failedCover = picture} alt="" decoding="async" style:width="{size}px" style:height="{size}px" style:border-radius={cornerPx(r)} />
{:else if list.kind === "mix"}
  <MixCover {size} hue={list.hue ?? 316} id={list.id} label={size >= 120 ? (list.label ?? "") : ""} radius={cornerPx(r)} />
{:else if isArtistLiked && list.kind === "artist_liked"}
  <div class="artist-wrap" style:width="{size}px" style:height="{size}px">
    <ArtistAvatar name={list.artist} {size} track={tracks[0] ?? null} />
    <span
      class="artist-badge"
      aria-hidden="true"
      style:width="{artistBadge}px"
      style:height="{artistBadge}px"
      style:border-width="{artistBorder}px"
      style:right="{artistOffset}px"
      style:bottom="{artistOffset}px"
    >
      <Icon name="heart-fill" size={artistHeart} color="#0a0a0a" />
    </span>
  </div>
{:else if tile}
  <div class="tile" style:width="{size}px" style:height="{size}px" style:border-radius={cornerPx(r)} style:background={mixBg(tone.hue, tone.sat)}>
    <canvas use:paintTile={{ s: size, hue: tone.hue, sat: tone.sat, id: list.kind === "smart" || list.kind === "recent" || list.kind === "downloads" ? list.kind : "liked", seed: list.kind === "smart" ? list.id : undefined, isz }} aria-hidden="true"></canvas>
    <span class="ic"><Icon name={tile.icon} size={isz} color={tile.fg} /></span>
  </div>
{:else if playlistCover && playlistCover !== failedCover}
  <img class="one" src={asciiCoverSrc(playlistCover, size) ?? playlistCover} onerror={() => failedCover = playlistCover ?? null} alt="" decoding="async" style:width="{size}px" style:height="{size}px" style:border-radius={cornerPx(r)} />
{:else if mosaic && urls.length >= 2}
  <div bind:this={box} class="mo m{Math.min(4, urls.length)}" style:width="{size}px" style:height="{size}px" style:--r={cornerPx(r)}>
    {#each urls.slice(0, urls.length === 3 ? 3 : urls.length >= 4 ? 4 : 2) as u, i}<img class="q{i}" src={asciiCoverSrc(u, Math.ceil(size / 2)) ?? u} alt="" decoding="async" />{/each}
  </div>
{:else if coverTrack}
  <div bind:this={box} class="cv-wrap" style:width="{size}px" style:height="{size}px"><Cover track={coverTrack} {size} radius={r} /></div>
{:else}
  <div bind:this={box} class="tile" style:width="{size}px" style:height="{size}px" style:border-radius={cornerPx(r)} style:background={mixBg(0, 0)}>
    <canvas use:paintTile={{ s: size, hue: 0, sat: 0, id: list.kind === "album" ? "album" : "playlist", seed: emptySeed, isz }} aria-hidden="true"></canvas>
    <span class="ic"><Icon name={list.kind === "album" ? "disc-3" : "list-music"} size={isz} color="rgba(255,255,255,.62)" /></span>
  </div>
{/if}

<style>
  .cv-wrap { flex: none; }
  .artist-wrap { position: relative; flex: none; border-radius: 50%; }
  .artist-badge { position: absolute; border-radius: 28%; background: var(--accent); border-style: solid; border-color: var(--bg); display: grid; place-items: center; transition: opacity .16s ease-out, transform .18s var(--ease); }
  .tile { flex: none; display: grid; place-items: center; position: relative; overflow: hidden; }
  .tile .ic { position: relative; display: grid; place-items: center; }
  .tile canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
  .one { flex: none; object-fit: cover; }
  .mo { position: relative; flex: none; }
  .mo img { position: absolute; object-fit: cover; background: var(--card); }
  .m4 img { width: 50%; height: 50%; }
  .m4 .q0 { left: 0; top: 0; border-radius: var(--r) 0 0 0; }
  .m4 .q1 { right: 0; top: 0; border-radius: 0 var(--r) 0 0; }
  .m4 .q2 { left: 0; bottom: 0; border-radius: 0 0 0 var(--r); }
  .m4 .q3 { right: 0; bottom: 0; border-radius: 0 0 var(--r) 0; }
  .m2 img { top: 0; width: 50%; height: 100%; }
  .m2 .q0 { left: 0; border-radius: var(--r) 0 0 var(--r); }
  .m2 .q1 { right: 0; border-radius: 0 var(--r) var(--r) 0; }
  .m3 .q0 { left: 0; top: 0; width: 50%; height: 100%; border-radius: var(--r) 0 0 var(--r); }
  .m3 .q1 { right: 0; top: 0; width: 50%; height: 50%; border-radius: 0 var(--r) 0 0; }
  .m3 .q2 { right: 0; bottom: 0; width: 50%; height: 50%; border-radius: 0 0 var(--r) 0; }
</style>

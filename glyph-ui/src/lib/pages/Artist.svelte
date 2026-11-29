<script lang="ts">
  // lists/artist.rs artist_view (desktop). Column gap 22:
  // Hero: full bleed (mx -24, mt -12), h 420, rounded top 14; the photo (or
  // the top song's cover once the info is in) fills it, fading out at the
  // bottom (ascii.rs photo_fade: 80 % brightness, alpha falls from 60 % of
  // the height), rising out of an ASCII shimmer over 0.8 s. Back pill at
  // 20 / 32. Bottom-left (left 32, bottom 40): `[ARTIST]` mono 11 / 14 white
  // 55 % → name 46 / 52 bold white + verified 24 (pt 2, gap 12) → `[ 05
  // SONGS · 12K FANS ]` mono 11.5 white 60 % (pt 6) → actions (pt 18, gap
  // 10): round play 48 (mr 6), shuffle, radio, Follow, more. About card
  // bottom-right (w 340, p 14, radius 12, black 60 %, 1 px white 10 %).
  // Then popular songs (5, "Show more") beside "Liked songs" (w 300, gap
  // 32), releases (one sideways row, "Show all"), similar artists.
  import Icon from "../components/Icon.svelte";
  import SongRow from "../components/SongRow.svelte";
  import PhoneSongRow from "../compact/PhoneSongRow.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import SectionTitle from "../components/SectionTitle.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import Button from "../components/Button.svelte";
  import Decode from "../components/Decode.svelte";
  import BackPill from "./lists/BackPill.svelte";
  import VerifiedBadge from "./lists/VerifiedBadge.svelte";
  import RoundPlay from "./lists/RoundPlay.svelte";
  import HeroIcon from "./lists/HeroIcon.svelte";
  import FollowButton from "./lists/FollowButton.svelte";
  import ArtistCard from "./lists/ArtistCard.svelte";
  import ReleaseCard from "./lists/ReleaseCard.svelte";
  import SkeletonRows from "./lists/SkeletonRows.svelte";
  import { app } from "../state.svelte";
  import { registerListNav, scrollDomRowIntoView } from "../state/list-nav.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { revealK, fadeEdges } from "../ui.svelte";
  import { accentTile, themeColors } from "../theme";
  import { artistRadio, compactCount, groupAlbums, playShuffled, playingFrom, releaseKind } from "./lists/actions";
  import { albumLabel } from "./lists/albumMeta.svelte";
  import type { ListKey, Release, Track } from "../api/types";
  import { uniqBy } from "../fmt";
  import { phone, scrollFx } from "../compact/cstate.svelte";
  import { sideScroll } from "../scroll-intent";

  const ROW = 6; // ARTIST_ALBUM_ROW
  const name = $derived(app.openArtist ?? "");
  const page = $derived(app.artists[name.toLowerCase()]);
  const tracks = $derived(page?.tracks ?? []);
  const loading = $derived(page?.loading ?? true);
  const info = $derived(page?.info ?? null);
  const infoLoading = $derived((page as any)?.info_loading ?? (loading && !info));
  const compact = $derived(app.compact);
  // Phones: scrolling down zooms into the photo (up to 125 % over 400 px)
  // and lets it lag a little behind the page, so it feels deeper.
  const heroZoom = $derived.by(() => {
    if (!compact || scrollFx) return undefined;
    const y = Math.min(400, Math.max(0, phone.scroll));
    return y > 0 ? `translateY(${(y * 0.3).toFixed(1)}px) scale(${(1 + y * 0.000625).toFixed(4)})` : undefined;
  });
  // Phones: pulling down at the top of the page stretches the photo; let go
  // past the mark and it opens almost full screen (the name stays at its
  // bottom). Pulling up or a tap closes it again.
  let pull = $state(0);
  let pulling = $state(false);
  let full = $state(false);
  $effect(() => { void name; full = false; pull = 0; });
  const heroH = $derived.by(() => {
    if (!compact) return undefined;
    if (full) return `calc(var(--app-h, 100dvh) - ${phone.bottomH + 4 - Math.min(0, pull)}px)`;
    return pull > 0 ? `calc(min(320px, 44vh) + var(--safe-top, env(safe-area-inset-top, 0px)) + ${pull.toFixed(1)}px)` : undefined;
  });
  function heroPull(el: HTMLElement) {
    let sx = 0, sy = 0, on = false, dir = 0;
    const scroller = () => el.closest<HTMLElement>(".main");
    const start = (e: TouchEvent) => {
      on = false;
      if (!app.compact || e.touches.length !== 1) return;
      if (!full && (scroller()?.scrollTop ?? 0) > 0) return;
      const t = e.touches[0];
      sx = t.clientX; sy = t.clientY; dir = 0; on = true;
    };
    const move = (e: TouchEvent) => {
      if (!on) return;
      const t = e.touches[0];
      const dx = t.clientX - sx, dy = t.clientY - sy;
      if (!dir) {
        if (Math.hypot(dx, dy) < 6) return;
        dir = Math.abs(dy) > Math.abs(dx) * 1.2 ? 1 : -1;
        if (dir < 0) { on = false; return; }
      }
      if (full) {
        // Open: the page does not scroll, a drag up shrinks the photo.
        e.preventDefault();
        pulling = true;
        pull = Math.min(0, dy);
        return;
      }
      if (dy <= 0) { on = false; pulling = false; pull = 0; return; }
      e.preventDefault();
      pulling = true;
      // Rubber band: follows the finger less the further it goes.
      pull = 260 * (1 - Math.exp(-dy / 380));
    };
    const end = () => {
      if (!on) return;
      on = false;
      if (pulling) {
        if (full) { if (pull < -50) full = false; }
        else if (pull > 70) full = true;
      }
      pulling = false;
      pull = 0;
    };
    el.addEventListener("touchstart", start, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", end, { passive: true });
    el.addEventListener("touchcancel", end, { passive: true });
    return { destroy() {
      el.removeEventListener("touchstart", start);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", end);
      el.removeEventListener("touchcancel", end);
    } };
  }
  const has = $derived(tracks.length > 0);
  const totalSongs = $derived(Math.max(info?.total_songs ?? 0, tracks.length));
  const fans = $derived(info?.fans && info.fans > 0 ? info.fans : null);
  const compactMeta = $derived.by(() => {
    const parts: string[] = [];
    if (fans) parts.push(tf("artist.fans", { n: compactCount(fans) }));
    if (totalSongs > 0) parts.push(tf("common.n_songs", { n: totalSongs }));
    return parts.join(" · ");
  });
  const verified = $derived(info && typeof info.verified === "boolean" ? info.verified : app.isVerifiedArtist(name));
  let visibleCount = $state(5);
  let aboutOpen = $state(false);
  /** The closed bio is cut off (more text than its three lines): only then "Show more". */
  let aboutCut = $state(false);
  $effect(() => {
    void name;
    visibleCount = 5;
    aboutOpen = false;
  });
  const shownCount = $derived(Math.min(visibleCount, tracks.length));
  function showMoreSongs() {
    visibleCount = visibleCount <= 5 ? 25 : visibleCount + 50;
  }
  function measureCut(el: HTMLElement, _text: string | null) {
    let raf = 0;
    const check = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => { if (!el.classList.contains("open")) aboutCut = el.scrollHeight > el.clientHeight + 2; });
    };
    const ro = new ResizeObserver(check);
    ro.observe(el);
    check();
    return { update: check, destroy() { cancelAnimationFrame(raf); ro.disconnect(); } };
  }

  // Hero picture: the photo/banner, else the top song's cover (only once the info
  // is in, so it never flashes before the photo).
  let coverUrl = $state<string | null>(null);
  $effect(() => {
    const first = tracks[0];
    coverUrl = null;
    if (!first || (info as any)?.banner || info?.photo || infoLoading) return;
    let alive = true;
    backend().cover(first).then((u) => alive && (coverUrl = u));
    return () => { alive = false; };
  });
  const src = $derived((info as any)?.banner ?? info?.photo ?? (!infoLoading ? coverUrl : null));
  let loaded = $state<string | null>(null);
  $effect(() => {
    const s = src;
    loaded = null;
    if (!s) return;
    let active = true;
    const im = new Image();
    im.onload = () => {
      if (active) loaded = s;
    };
    im.onerror = () => {
      if (active) loaded = null;
    };
    im.src = s;
    return () => {
      active = false;
      im.onload = null;
      im.onerror = null;
      im.src = "";
      loaded = null;
    };
  });
  const heroReady = $derived(!!src && loaded === src);
  const stillLoading = $derived(!heroReady && (!!src || infoLoading || loading));
  const heroE = $derived.by(() => {
    if (!heroReady) return 0;
    const k = revealK(`artist:hero:${name}`, 0.8);
    return 1 - (1 - k) * (1 - k);
  });

  const meta = $derived.by(() => {
    const parts: string[] = [];
    if (totalSongs > 0) parts.push(tf("common.n_songs", { n: totalSongs }));
    if (fans) parts.push(tf("artist.fans", { n: compactCount(fans) }));
    return parts.join(" · ");
  });
  // One of this artist's songs is on: the button pauses / resumes it.
  const here = $derived(!!app.player.current && (app.player.current.artist.toLowerCase() === name.toLowerCase() || playingFrom(tracks)));
  function play() { if (here) app.togglePlay(); else app.play(tracks, 0, name); }
  function more(e: PointerEvent) {
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: tracks[0] ?? null, artist: name });
  }

  const about = $derived(info?.bio?.trim() ? info.bio : null);
  const tags = $derived((info?.tags ?? []).filter((g) => g.trim().length > 0).slice(0, 5));
  const links = $derived((info?.links ?? []).filter((x) => x.url?.trim()));
  const wiki = $derived(links.find((x) => /wikipedia/i.test(x.url) || /wikipedia/i.test(x.label))?.url ?? links[0]?.url ?? "");
  const aboutK = $derived.by(() => (about ? revealK(`artist:about:${wiki || name}`, 0.5) : 1));
  const slimAbout = $derived(!about && !tags.length && !infoLoading && links.length > 0);
  const showAbout = $derived(!!about || links.length > 0 || tags.length > 0 || infoLoading);

  // Your liked songs by this artist.
  const likedList = $derived<ListKey>({ kind: "artist_liked", artist: name });
  const liked = $derived(app.listTracks(likedList));
  const accent = $derived(themeColors(app.config?.visuals.theme ?? "glyph").accent);

  // The catalog's discography when known, else the songs found grouped.
  const releases = $derived(uniqBy(page?.releases ?? [], (r) => r.id));
  const grouped = $derived(releases.length ? [] : groupAlbums(tracks));
  const seed = (r: Release): Track => ({ id: r.id, source: "deezer", title: r.title, artist: r.artist, album: r.title, cover_url: r.cover_url ?? undefined });
  const similar = $derived(page?.similar ?? []);

  let popRowsEl: HTMLDivElement | undefined = $state();
  $effect(() => {
    if (compact) return;
    return registerListNav({
      count: () => shownCount,
      play: (i) => {
        const tr = tracks[i];
        if (tr && app.allowed(tr)) app.play(tracks, i, name);
      },
      scrollTo: (i) => scrollDomRowIntoView(popRowsEl, i),
    });
  });

  function listMenu(e: MouseEvent) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: liked[0] ?? null, list: likedList });
  }
</script>

{#snippet aboutCard(mobile: boolean)}
  <!-- Only links (no bio, no tags): one slim row, title left, links right,
       instead of a tall card with an empty middle. -->
  {#if slimAbout}
    <div class="about slim" class:mob={mobile}>
      <div class="at">{t("artist.about")}</div>
      <div class="alinks">
        {#each links as lnk (lnk.url)}
          <button class="wiki" onclick={() => backend().call("open_url", { url: lnk.url }).catch(() => {})}>{lnk.label}<Icon name="external-link" size={11} /></button>
        {/each}
      </div>
    </div>
  {:else}
  <div class="about" class:mob={mobile}>
    <div class="at">{t("artist.about")}</div>
    <SkeletonSwap loading={!about && !links.length && !tags.length && infoLoading}>
      {#snippet skeleton()}
        <Skeleton w="100%" h={64} radius={6} id="about-sk-{name}" />
      {/snippet}
      {#if tags.length}
        <div class="atags">
          {#each tags as g (g)}<span class="atag">{g}</span>{/each}
        </div>
      {/if}
      {#if about}
        <div class="ab scroll" class:open={aboutOpen} style:opacity={0.15 + 0.85 * aboutK} use:measureCut={about} use:fadeEdges={{ top: 16, bottom: 16, minOverflow: 8, active: aboutOpen }}>{about}</div>
      {/if}
      {#if aboutCut || aboutOpen || links.length}
        <div class="af">
          {#if aboutCut || aboutOpen}<button class="more" onclick={() => (aboutOpen = !aboutOpen)}>{aboutOpen ? t("artist.less") : t("artist.more")}</button>{:else}<span></span>{/if}
          {#if links.length}
            <div class="alinks">
              {#each links as lnk (lnk.url)}
                <button class="wiki" onclick={() => backend().call("open_url", { url: lnk.url }).catch(() => {})}>{lnk.label}<Icon name="external-link" size={11} /></button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </SkeletonSwap>
  </div>
  {/if}
{/snippet}

<div class="ap" class:mob={compact} use:heroPull>
  <div class="hero-wrap" class:has-about={showAbout && !compact}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <section class="hero" class:mob={compact} class:full class:pulling style:height={heroH} onclick={() => { if (full) full = false; }}>
      {#if heroReady}
        <!-- The fade at the bottom sits on a still frame, so it stays at the hero's edge while the photo zooms. -->
        <div class="pmask" class:mob={compact}><img class="photo" class:mob={compact} class:sd={compact && scrollFx} src={loaded} alt="" style:opacity={0.1 + 0.9 * heroE} style:transform={heroZoom} /></div>
        {#if heroE < 1}<div class="sk" style:opacity={1 - heroE}><Skeleton w="100%" h="100%" radius={compact ? 0 : 14} id="hero-rv-{name}" /></div>{/if}
      {/if}
      {#if stillLoading}<div class="sk"><Skeleton w="100%" h="100%" radius={compact ? 0 : 14} id="hero-sk-{name}" /></div>{/if}
      {#if compact}<div class="scrim"></div>{/if}
      <div class="back"><BackPill /></div>
      <div class="hinfo" class:mob={compact}>
        {#if !compact}<span class="badge">{t("artist.badge")}</span>{/if}
        <div class="nrow">
          <h1 class="name" class:trunc={!compact}><Decode text={name} key="artist:name:{name}" dur={0.7} /></h1>
          {#if verified}<VerifiedBadge size={compact ? 20 : 24} />{/if}
        </div>
        {#if !compact}
          {#if meta}<span class="hmeta">{meta}</span>{/if}
          <div class="hacts">
            {#if has}
              <span class="pl"><RoundPlay size={48} playing={here && app.playing} loading={here && app.loading} onclick={play} /></span>
              <HeroIcon name="shuffle" onclick={() => playShuffled(tracks, name)} />
              <HeroIcon name="radio" onclick={() => artistRadio(name)} />
              <FollowButton {name} />
              <HeroIcon name="ellipsis-vertical" onpointerdown={more} />
            {:else}
              <FollowButton {name} />
            {/if}
          </div>
        {/if}
      </div>
    </section>
    {#if showAbout && !compact}
      {@render aboutCard(false)}
    {/if}
  </div>

  {#if compact}
    <div class="mob-bar">
      {#if compactMeta}<div class="mob-meta">{compactMeta}</div>{/if}
      <div class="mob-acts">
        <FollowButton {name} h={34} />
        {#if has}
          <HeroIcon name="radio" onclick={() => artistRadio(name)} />
          <span class="flex1"></span>
          <HeroIcon name="shuffle" onclick={() => playShuffled(tracks, name)} />
          <RoundPlay size={48} accent playing={here && app.playing} loading={here && app.loading} onclick={play} />
        {/if}
      </div>
    </div>
  {/if}

  <div class="top" class:mob={compact}>
    <div class="pop">
      <SectionTitle icon="music-2" title={t("artist.popular")} />
      <SkeletonSwap loading={!has && loading}>
        {#snippet skeleton()}
          <SkeletonRows prefix="artist" n={5} />
        {/snippet}
        {#if !has}
          <EmptyState title={t("artist.empty")} sub={t("artist.empty.sub")} />
        {:else}
          <div class="rows" bind:this={popRowsEl}>
            {#each tracks.slice(0, shownCount) as _, i (i)}
              {#if compact}
                <PhoneSongRow {tracks} index={i} context={name} number={i + 1} />
              {:else}
                <SongRow {tracks} index={i} context={name} selected={app.selectedRow === i} />
              {/if}
            {/each}
          </div>
          {#if tracks.length > 5}
            <div class="all">
              {#if shownCount < tracks.length}
                <Button onclick={showMoreSongs}>{t("artist.show_more_n")}</Button>
              {/if}
              {#if shownCount > 5}
                <Button kind="text" onclick={() => (visibleCount = 5)}>{t("artist.show_less")}</Button>
              {/if}
            </div>
          {/if}
        {/if}
      </SkeletonSwap>
    </div>
    {#if liked.length}
      <div class="liked" class:mob={compact}>
        {#if !compact}<SectionTitle icon="heart" title={t("artist.liked")} />{/if}
        <button class="lcard" class:mob={compact} onclick={() => app.openListView(likedList)} oncontextmenu={listMenu}>
          {#if compact}
            <span class="l-av">
              <ArtistAvatar {name} size={48} />
              <span class="l-badge"><Icon name="heart-fill" size={11} color="#0a0a0a" /></span>
            </span>
          {:else}
            <span class="ltile" style:background={accentTile(0.22, 0.45, accent)}><Icon name="heart-fill" size={20} color="var(--accent)" /></span>
          {/if}
          <span class="ltx">
            <span class="ln">{compact ? t("artist.liked") : tf("artist.liked_n", { n: liked.length })}</span>
            <span class="lb trunc">{compact ? `${tf("common.n_songs", { n: liked.length })} · ${name}` : tf("artist.by", { name })}</span>
          </span>
          {#if compact}<span class="flex1"></span><Icon name="chevron-right" size={18} color="var(--dim)" />{/if}
        </button>
      </div>
    {/if}
  </div>

  {#if releases.length || grouped.length}
    <div class="sect albums">
      <div class="sh">
        <SectionTitle icon="disc-3" title={t("artist.albums")} />
        <span class="flex1"></span>
        <Button kind="text" onclick={() => app.navigate("releases")}>{t("artist.show_all")}</Button>
      </div>
      <div class="side" use:sideScroll use:fadeEdges={{ axis: "x", size: 28, minOverflow: 16 }}>
        {#if releases.length}
          {#each releases.slice(0, ROW) as r (r.id)}
            <ReleaseCard title={r.title} artist={r.artist} tracks={[seed(r)]} label={r.year ? `${r.year} · ${releaseKind(r.kind)}` : releaseKind(r.kind)} onopen={() => app.openAlbum(r.title, r.artist, [], seed(r), { kind: r.kind, tracks: r.tracks })} />
          {/each}
        {:else}
          {#each grouped.slice(0, ROW) as g (g.title)}
            <ReleaseCard title={g.title} artist={name} tracks={g.tracks} label={albumLabel(g.title, name, g.tracks.length)} onopen={() => app.openListView({ kind: "album", title: g.title, artist: name, tracks: g.tracks })} />
          {/each}
        {/if}
      </div>
    </div>
  {/if}

  {#if similar.length}
    <div class="sect sim">
      <div class="sh">
        <SectionTitle icon="user-round" title={t("artist.similar")} />
        <span class="flex1"></span>
        <Button kind="text" onclick={() => app.navigate("similar")}>{t("artist.show_all")}</Button>
      </div>
      <div class="side" use:sideScroll use:fadeEdges={{ axis: "x", size: 28, minOverflow: 16 }}>
        {#each similar as n (n)}<ArtistCard name={n} />{/each}
      </div>
    </div>
  {/if}

  {#if compact && showAbout}
    {@render aboutCard(true)}
  {/if}
</div>

<style>
  .ap { display: flex; flex-direction: column; gap: 22px; padding-bottom: 20px; min-width: 0; }
  .ap:not(.mob) { container: artist / inline-size; }
  .ap.mob { gap: 12px; }
  .hero-wrap { position: relative; display: flex; flex-direction: column; min-width: 0; }
  .hero { position: relative; margin: -12px calc(-1 * var(--page-x)) 0; height: 420px; border-radius: 14px 14px 0 0; overflow: hidden; flex: none; }
  /* Phones: the photo also fills the status bar strip (Compact.svelte .bleed), so it is that much taller. */
  .hero.mob { margin: calc(-1 * var(--page-top, 8px)) calc(-1 * var(--page-x, 16px)) 0; height: calc(min(320px, 44vh) + var(--safe-top, env(safe-area-inset-top, 0px))); min-height: calc(240px + var(--safe-top, env(safe-area-inset-top, 0px))); border-radius: 0; }
  /* ascii.rs photo_fade: crop at 30 % from the top, 80 % brightness, alpha
     fades (smoothstep) from 60 % of the height to the bottom. */
  .pmask { position: absolute; inset: 0; overflow: hidden; border-radius: 14px 14px 0 0;
    -webkit-mask-image: linear-gradient(#000 60%, rgba(0,0,0,.84) 68%, rgba(0,0,0,.5) 80%, rgba(0,0,0,.16) 92%, transparent);
    mask-image: linear-gradient(#000 60%, rgba(0,0,0,.84) 68%, rgba(0,0,0,.5) 80%, rgba(0,0,0,.16) 92%, transparent); }
  .pmask.mob { border-radius: 0; }
  /* Pulled open: grows smoothly to almost the whole screen, the photo fades
     only at the very bottom so most of it shows. */
  .hero.mob { transition: height .42s var(--ease); }
  .hero.mob.pulling { transition: none; }
  .hero.full .pmask { -webkit-mask-image: linear-gradient(#000 78%, rgba(0,0,0,.6) 90%, transparent); mask-image: linear-gradient(#000 78%, rgba(0,0,0,.6) 90%, transparent); }
  .hero.full .photo.mob { object-position: center; filter: none; }
  .hero.full .hinfo.mob { bottom: 18px; }
  .photo { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: center 30%; filter: brightness(.8); }
  .photo.mob { object-position: center 22%; filter: brightness(.9); transform-origin: 50% 22%; will-change: transform; }
  /* Same zoom as heroZoom, run by the browser along the phone page scroll. */
  .photo.sd { animation: hero-zoom linear both; animation-timeline: --page; animation-range: 0px 400px; }
  @keyframes hero-zoom { from { transform: none; } to { transform: translateY(120px) scale(1.25); } }
  .scrim { position: absolute; inset: 0; pointer-events: none; background: linear-gradient(to bottom, rgba(0,0,0,.28) 0%, transparent 30%, rgba(0,0,0,.38) 64%, rgba(0,0,0,.5) 82%, transparent 100%); }
  .sk { position: absolute; inset: 0; }
  .back { position: absolute; top: 20px; left: 32px; }
  .hinfo { position: absolute; left: 32px; right: 32px; bottom: 40px; display: flex; flex-direction: column; min-width: 0; }
  .hero-wrap.has-about .hinfo { right: 400px; }
  .hinfo.mob { left: var(--page-x, 16px); right: var(--page-x, 16px); bottom: 6px; }
  .badge { font-size: var(--sm); font-weight: 500; line-height: 18px; color: rgba(255, 255, 255, .65); }
  .nrow { padding-top: 2px; display: flex; align-items: center; gap: 12px; min-width: 0; }
  .name { margin: 0; font-size: calc(46px * var(--k)); line-height: 52px; font-weight: 700; color: #fff; }
  .hinfo.mob .name { font-size: clamp(28px, 8.5vw, 38px); line-height: 1.08; display: -webkit-box; line-clamp: 2; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .hmeta { padding-top: 6px; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .65); }
  .hacts { padding-top: 18px; display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .mob-bar { display: flex; flex-direction: column; gap: 8px; }
  .mob-meta { font-size: calc(13px * var(--k)); color: var(--dim); font-weight: 500; }
  .mob-acts { display: flex; align-items: center; gap: 12px; }
  .pl { margin-right: 6px; display: flex; }
  .about { position: absolute; right: 8px; bottom: 40px; z-index: 2; width: 340px; padding: 14px; border-radius: 12px; background: rgba(0, 0, 0, .6); display: flex; flex-direction: column; gap: 8px; }
  .about.mob { position: static; width: 100%; background: var(--card); border-color: rgba(255, 255, 255, .07); }
  .about.slim { flex-direction: row; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 14px; }
  .about.slim .wiki { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .6); }
  .at { font-size: calc(14px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .ab { font-size: calc(12.5px * var(--k)); line-height: 18px; color: rgba(255, 255, 255, .72); max-height: 72px; overflow: hidden; user-select: text; transition: max-height .25s var(--ease); white-space: pre-line; }
  .ab.open { max-height: 198px; overflow-y: auto; }
  .af { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .atags { display: flex; flex-wrap: wrap; gap: 5px; }
  .atag { height: 22px; padding: 0 8px; border-radius: 999px; background: rgba(255, 255, 255, .09); color: rgba(255, 255, 255, .78); font-size: calc(11px * var(--k)); font-weight: 500; display: inline-flex; align-items: center; }
  .alinks { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .more { font-size: calc(12px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .6); transition: color .12s; }
  .more:hover { color: rgba(255, 255, 255, .95); }
  .wiki { display: flex; align-items: center; gap: 4px; font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .45); transition: color .12s; }
  .wiki:hover { color: rgba(255, 255, 255, .85); }
  .top { display: flex; align-items: flex-start; gap: 32px; min-width: 0; }
  .top.mob { flex-direction: column; align-items: stretch; gap: 14px; }
  .pop { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px; }
  .rows { display: flex; flex-direction: column; min-width: 0; }
  .all { display: flex; align-items: center; gap: 10px; padding-top: 4px; }
  .liked { flex: none; width: 300px; display: flex; flex-direction: column; gap: 12px; min-width: 0; }
  .liked.mob { order: -1; width: 100%; }
  .lcard { display: flex; align-items: center; gap: 14px; padding: 10px; border-radius: 8px; background: var(--card); transition: background-color .12s ease-out; width: 100%; min-width: 0; }
  .lcard.mob { padding: 8px 10px; border-radius: 10px; }
  .l-av { position: relative; flex: none; }
  .l-badge { position: absolute; right: -3px; bottom: -3px; width: 20px; height: 20px; border-radius: 50%; background: var(--accent); border: 2px solid #0e0e0e; display: grid; place-items: center; }
  .lcard:hover { background: linear-gradient(rgba(255, 255, 255, .04), rgba(255, 255, 255, .04)), var(--card); }
  .ltile { flex: none; width: 56px; height: 56px; border-radius: 8px; display: grid; place-items: center; }
  .ltx { min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 2px; }
  .ln { font-size: var(--md); font-weight: 500; color: rgba(255, 255, 255, .95); }
  .lb { font-size: var(--sm); color: rgba(255, 255, 255, .55); }
  .sect { display: flex; flex-direction: column; }
  .albums { gap: 12px; }
  .sim { gap: 10px; }
  .sh { display: flex; align-items: center; }
  .sh :global(.text) { font-size: var(--sm); font-weight: 500; }
  .side { display: flex; gap: 4px; margin: 0 calc(-1 * var(--page-x)) 0 -8px; padding-right: var(--page-x); overflow-x: auto; overflow-y: hidden; scrollbar-width: none; }
  .ap.mob .side { margin: 0 calc(-1 * var(--page-x)); padding: 0 var(--page-x); }
  .side::-webkit-scrollbar { display: none; }

  /* Cramped desktop (e.g. narrow window or right side panel open): move About below hero and stack Liked songs below Popular songs. */
  @container artist (max-width: 780px) {
    .hero-wrap.has-about { gap: 16px; }
    .hero { height: 350px; }
    .hero-wrap.has-about .hinfo { right: 32px; }
    .hero-wrap > .about { position: static; width: 100%; background: var(--card); }
    .top { flex-direction: column; align-items: stretch; gap: 20px; }
    .liked { width: 100%; }
  }
  @container artist (max-width: 560px) {
    .hero { height: 320px; }
    .back { top: 16px; left: 20px; }
    .hinfo, .hero-wrap.has-about .hinfo { left: 20px; right: 20px; bottom: 24px; }
    .name { font-size: clamp(26px, 8cqi, 40px); line-height: 1.12; }
  }
</style>

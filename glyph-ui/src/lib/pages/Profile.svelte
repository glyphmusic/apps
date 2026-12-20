<script lang="ts">
  import { refreshFollowActivity } from "../notifications.svelte";
  import { saveLabel, saves, updateSaves } from "../playlist-saves.svelte";
  import PlaylistDate from "../components/PlaylistDate.svelte";
  import { confirmBlock, profileLinks } from "./profile/actions";
  import TasteMatch from "./taste/TasteMatch.svelte";
  // ui/profile.rs view(): the page of a profile (opened by handle).
  //  - not loaded: back pill + skeleton (banner 220 high radius 14 + 5 rows),
  //    or an empty state (signed out / error with @handle)
  //  - hero: banner 260 high (mx -24, mt -12, rounded top 14, a photo dimmed
  //    to 80 % that fades out over its lower 40 %; without one an accent
  //    gradient) with the back pill at (32, 20)
  //  - name row: items-end gap 20, mt -78, px 8: avatar 112, then [PROFILE]
  //    (mono 11, white 55 %), @handle (36 / 40 bold, white), edit button
  //    (own) at pb 74
  //  - body gap 22: private note, playlists (176 px cards, 160 px art),
  //    top songs (numbered song rows in a card), recently played (10 song
  //    rows), empty state; the owner picks the order of the three
  // Added for the Svelte profile (types.Profile has them): name, bio, follow
  // button, top artists, top songs; own pictures can be changed right here
  // (crop dialog = pages/profile/CropDialog.svelte). Also: badges next to the
  // handle, a quiet followers / following line under it (joined on hover;
  // the "Profile" label only when private), the song playing now,
  // top artists as numbered chips (from the top and recent songs when the
  // server sends none), and song lists that open with "Show more" like the
  // artist page (pages/profile/MoreRows.svelte).
  import { backend } from "../api/backend";
  import { loadShownPlaylist } from "../collab.svelte";
  import { app } from "../state.svelte";
  import { t, tf, getLang } from "../i18n.svelte";
  import { holdMenu, ink, setUiSuspended, suspendBackground, tip } from "../ui.svelte";
  import { themeColors, accentTile, css } from "../theme";
  import type { Playlist, Profile, Track } from "../api/types";
  import Button from "../components/Button.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import SectionTitle from "../components/SectionTitle.svelte";
  import ListCover from "../components/ListCover.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import Icon from "../components/Icon.svelte";
  import Crown from "../components/Crown.svelte";
  import ArtistName from "./lists/ArtistName.svelte";
  import Ladybug from "./profile/Ladybug.svelte";
  import Avatar from "./profile/Avatar.svelte";
  import SkeletonRows from "./profile/SkeletonRows.svelte";
  import MoreRows from "./profile/MoreRows.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import SongRow from "../components/SongRow.svelte";
  import PhoneSongRow from "../compact/PhoneSongRow.svelte";
  import { compactCount } from "./lists/actions";
  import { normalizeProfileSections } from "../api/types";
  import { colorNum, imageAccentColor, linkLabel, linkUrl } from "./profile/links";
  import LinkIcon from "./profile/LinkIcon.svelte";
  import ImagePreview from "../components/ImagePreview.svelte";
  import CropDialog from "./profile/CropDialog.svelte";
  import { crop, pickProfileImage, profileError } from "./profile/crop.svelte";
  import { setTab } from "../settings/settings.svelte";
  import { phone, scrollFx } from "../compact/cstate.svelte";
  import { heroExpandBounds, heroPhotoScale, heroPullDelta, heroShouldFull } from "./artist-hero";

  /** What the backend sends beyond types.Profile (see api/demo/extra.ts `profile`). */
  type ProfileX = Profile & { private?: boolean; recent?: Track[]; now?: { track: Track; at: number } | null };

  const handle = $derived(app.openProfile);
  const viewer = $derived(app.account?.handle);
  let page = $state<ProfileX | null>(null);
  let pending = $state(false);
  let error = $state<string | null>(null);
  let signedOut = $state(false);
  let bannerOk = $state(false);
  let banEl = $state<HTMLImageElement | null>(null);
  let lastBanner: string | null | undefined;

  // Share a slow request across F5 presses, but never across viewers or edits.
  let inFlight: { key: string; result: Promise<ProfileX | null> } | undefined;
  $effect(() => {
    void app.pageRefresh;
    const h = handle;
    // Access and the match audience depend on the signed-in viewer. A
    // previous visit cannot authorize a new one, even for the same handle.
    const key = JSON.stringify([h, viewer, crop.version]);
    page = null;
    error = null;
    signedOut = false;
    if (!h) return;
    let alive = true;
    if (inFlight?.key !== key) {
      const result = backend().call<ProfileX | null>("profile", { handle: h });
      inFlight = { key, result };
    }
    const request = inFlight;
    request.result.then(
      (p) => {
        if (!alive) return;
        page = p ?? null;
        if (!p) error = t("profile.not_found");
      },
      (e) => {
        if (!alive) return;
        page = null;
        signedOut = String((e as Error)?.message ?? e).includes("signed_out");
        error = profileError(e);
      },
    ).finally(() => { if (inFlight === request) inFlight = undefined; });
    return () => { alive = false; };
  });

  const p = $derived(page && page.handle.toLowerCase() === handle?.toLowerCase() ? page : null);
  // Share the loaded profile's avatar with Compact.svelte's collapsed top bar.
  $effect(() => {
    if (p) {
      phone.profileHandle = p.handle;
      phone.profileAvatar = p.avatar ?? null;
    } else {
      phone.profileHandle = handle ?? null;
      phone.profileAvatar = null;
    }
  });
  $effect(() => () => {
    phone.profileHandle = null;
    phone.profileAvatar = null;
    phone.profilePreview = null;
  });
  // Phones: full-bleed banner/gradient sits behind the top bar and avatar +
  // handle row. Scrolling down zooms the banner in; pulling down at the top
  // stretches it into a fullscreen banner (GPU transforms only, no reflow).
  const compact = $derived(app.compact);
  const previewSrc = $derived(compact && phone.profilePreview && p?.[phone.profilePreview]);
  $effect(() => {
    if (!previewSrc) phone.profilePreview = null;
  });
  const heroZoom = $derived.by(() => {
    if (!compact || scrollFx) return undefined;
    const y = Math.min(400, Math.max(0, phone.scroll));
    return y > 0 ? `translateY(${(y * 0.3).toFixed(1)}px) scale(${(1 + y * 0.000625).toFixed(4)})` : undefined;
  });
  const HERO_ANIM_MS = 380;
  let pulling = $state(false);
  let heroAnim = $state(false);
  let full = $state(false);
  let heroEl: HTMLElement | undefined = $state();
  let stageEl: HTMLDivElement | undefined = $state();
  let photoScaleEl: HTMLDivElement | undefined = $state();
  let bodyEl: HTMLDivElement | undefined = $state();
  let heroBaseH = 0;
  let bodyTravel = 0;
  let heroMaxDelta = 0;
  let currentDelta = 0;
  let animTimer = 0;
  let suppressClickUntil = 0;

  function measureHeroBounds() {
    if (!compact || !heroEl) return;
    const sc = heroEl.closest<HTMLElement>(".main");
    const viewportH = sc?.clientHeight ?? innerHeight;
    const b = heroExpandBounds(heroEl.offsetHeight, viewportH, phone.bottomH);
    heroBaseH = b.baseH;
    bodyTravel = Math.max(0, viewportH - b.baseH);
    heroMaxDelta = b.maxDelta;
    if (b.fullH > 0) heroEl.style.setProperty("--hero-full-h", `${b.fullH}px`);
  }

  function setHeroNoTransition(noTrans: boolean) {
    const v = noTrans ? "none" : "";
    if (stageEl) stageEl.style.transition = v;
    if (photoScaleEl) photoScaleEl.style.transition = v;
    if (bodyEl) bodyEl.style.transition = v;
  }

  function applyHeroTransform(delta: number) {
    const d = Math.max(0, Math.min(heroMaxDelta, delta));
    currentDelta = d;
    const s = heroPhotoScale(heroBaseH, d);
    const ty = `translate3d(0, ${d.toFixed(2)}px, 0)`;
    if (stageEl) stageEl.style.transform = ty;
    if (photoScaleEl) photoScaleEl.style.transform = `scale(${s.toFixed(5)})`;
    if (bodyEl) {
      // Slide past the bottom bar instead of fading the entire song list to
      // zero. WebView otherwise has to rasterize it again during the return.
      const offset = heroMaxDelta > 0 ? d * bodyTravel / heroMaxDelta : 0;
      bodyEl.style.transform = `translate3d(0, ${offset.toFixed(2)}px, 0)`;
    }
  }

  function clearHeroTransform() {
    currentDelta = 0;
    if (stageEl) stageEl.style.transform = "";
    if (photoScaleEl) photoScaleEl.style.transform = "";
    if (bodyEl) bodyEl.style.transform = "";
  }

  function readLiveDelta(): number {
    if (!stageEl || typeof getComputedStyle !== "function") return currentDelta;
    const tf = getComputedStyle(stageEl).transform;
    if (!tf || tf === "none") return 0;
    const m3d = tf.match(/matrix3d\(([^)]+)\)/);
    if (m3d) {
      const y = parseFloat(m3d[1].split(",")[13] ?? "0");
      return Number.isFinite(y) ? Math.max(0, Math.min(heroMaxDelta, y)) : currentDelta;
    }
    const m2d = tf.match(/matrix\(([^)]+)\)/);
    if (m2d) {
      const y = parseFloat(m2d[1].split(",")[5] ?? "0");
      return Number.isFinite(y) ? Math.max(0, Math.min(heroMaxDelta, y)) : currentDelta;
    }
    return currentDelta;
  }

  function finishHeroAnim() {
    clearTimeout(animTimer);
    animTimer = 0;
    heroAnim = false;
    setHeroNoTransition(false);
    if (!full) clearHeroTransform();
  }

  function resetHeroInstant() {
    clearTimeout(animTimer);
    animTimer = 0;
    pulling = false;
    heroAnim = false;
    full = false;
    setUiSuspended("profile-hero", false);
    setHeroNoTransition(true);
    clearHeroTransform();
    setHeroNoTransition(false);
  }

  function animateHeroTo(targetDelta: number, nextFull: boolean) {
    clearTimeout(animTimer);
    animTimer = 0;
    pulling = false;
    full = nextFull;
    setUiSuspended("profile-hero", false);
    if (Math.abs(targetDelta - currentDelta) < 0.5) {
      heroAnim = false;
      setHeroNoTransition(false);
      if (nextFull) applyHeroTransform(targetDelta);
      else clearHeroTransform();
      return;
    }
    heroAnim = true;
    suspendBackground(HERO_ANIM_MS + 60);
    setHeroNoTransition(false);
    // Commit current transform before launching the GPU transition so it never snaps.
    void stageEl?.offsetWidth;
    applyHeroTransform(targetDelta);
    animTimer = window.setTimeout(finishHeroAnim, HERO_ANIM_MS + 60);
  }

  function onStageTransitionEnd(e: TransitionEvent) {
    if (heroAnim && e.target === stageEl && e.propertyName === "transform") finishHeroAnim();
  }

  function onHeroClick() {
    if (!compact || !full) return;
    if (performance.now() < suppressClickUntil) return;
    measureHeroBounds();
    animateHeroTo(0, false);
  }

  $effect(() => { void handle; resetHeroInstant(); });
  $effect(() => { if (!compact) resetHeroInstant(); });
  $effect(() => {
    if (!compact || !heroEl) return;
    void phone.bottomH;
    void p?.banner;
    measureHeroBounds();
    if (full && !pulling && !heroAnim) {
      setHeroNoTransition(true);
      applyHeroTransform(heroMaxDelta);
      setHeroNoTransition(false);
    }
    const sc = heroEl.closest<HTMLElement>(".main");
    const ro = new ResizeObserver(() => {
      if (pulling || heroAnim) return;
      measureHeroBounds();
      if (full) {
        setHeroNoTransition(true);
        applyHeroTransform(heroMaxDelta);
        setHeroNoTransition(false);
      }
    });
    ro.observe(heroEl);
    if (sc) ro.observe(sc);
    return () => ro.disconnect();
  });
  $effect(() => {
    if (compact && full && !pulling && !heroAnim && phone.scroll > 4) {
      animateHeroTo(0, false);
    }
  });

  function heroPull(el: HTMLElement) {
    let sx = 0, sy = 0, on = false, dir = 0, dragged = false;
    let startDelta = 0, lastY = 0, lastT = 0, vy = 0;
    let pendingDelta: number | null = null;
    let dragRaf = 0;
    const scroller = () => el.closest<HTMLElement>(".main");
    const flushDrag = () => {
      dragRaf = 0;
      const d = pendingDelta;
      pendingDelta = null;
      if (d != null) applyHeroTransform(d);
    };
    const cancelDragRaf = () => {
      if (dragRaf) {
        cancelAnimationFrame(dragRaf);
        dragRaf = 0;
      }
      pendingDelta = null;
    };
    const start = (e: TouchEvent) => {
      on = false;
      dragged = false;
      if (!app.compact || e.touches.length !== 1) return;
      if (!full && !heroAnim && (scroller()?.scrollTop ?? 0) > 0) return;
      measureHeroBounds();
      if (heroMaxDelta <= 0) return;
      const t = e.touches[0];
      sx = t.clientX; sy = t.clientY;
      lastY = sy; lastT = performance.now(); vy = 0;
      dir = 0;
      startDelta = heroAnim ? readLiveDelta() : (full ? heroMaxDelta : 0);
      on = true;
    };
    const move = (e: TouchEvent) => {
      if (!on || phone.profilePreview) return;
      const t = e.touches[0];
      const dx = t.clientX - sx, dy = t.clientY - sy;
      const now = performance.now();
      const dt = Math.max(1, now - lastT);
      const ivy = (t.clientY - lastY) / dt;
      vy = vy * 0.35 + ivy * 0.65;
      lastY = t.clientY; lastT = now;
      if (!dir) {
        if (Math.hypot(dx, dy) < 6) return;
        dir = Math.abs(dy) > Math.abs(dx) * 1.2 ? 1 : -1;
        if (dir < 0) { on = false; return; }
      }
      if (!full && startDelta <= 0 && !dragged && dy <= 0) { on = false; return; }
      e.preventDefault();
      if (!dragged) {
        dragged = true;
        clearTimeout(animTimer);
        animTimer = 0;
        heroAnim = false;
        pulling = true;
        setUiSuspended("profile-hero", true);
        setHeroNoTransition(true);
        applyHeroTransform(startDelta);
      }
      const nextDelta = heroAnim || (startDelta > 0 && startDelta < heroMaxDelta)
        ? Math.max(0, Math.min(heroMaxDelta, startDelta + dy))
        : heroPullDelta(dy, full, heroMaxDelta);
      pendingDelta = nextDelta;
      if (!dragRaf) dragRaf = requestAnimationFrame(flushDrag);
    };
    const end = (e: TouchEvent) => {
      // The WebView can send the hold's release click to the newly opened dialog.
      if (phone.profilePreview && e.cancelable) e.preventDefault();
      if (!on) return;
      on = false;
      if (!dragged) return;
      const canceled = e.type === "touchcancel";
      const stale = canceled || performance.now() - lastT > 85;
      if (pendingDelta != null) {
        cancelAnimationFrame(dragRaf);
        dragRaf = 0;
        applyHeroTransform(pendingDelta);
        pendingDelta = null;
      } else {
        cancelDragRaf();
      }
      suppressClickUntil = performance.now() + 350;
      const nextFull = canceled ? full : heroShouldFull(currentDelta, full, heroMaxDelta, stale ? 0 : vy);
      animateHeroTo(nextFull ? heroMaxDelta : 0, nextFull);
    };
    el.addEventListener("touchstart", start, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", end, { passive: false });
    el.addEventListener("touchcancel", end, { passive: true });
    return { destroy() {
      cancelDragRaf();
      resetHeroInstant();
      el.removeEventListener("touchstart", start);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", end);
      el.removeEventListener("touchcancel", end);
    } };
  }

  const themeAccent = $derived(themeColors(app.config?.visuals.theme ?? "glyph").accent);
  let autoImageColor = $state<string | null>(null);
  $effect(() => {
    if (p?.color) { autoImageColor = null; return; }
    const src = p?.banner ?? p?.avatar ?? null;
    if (!src) { autoImageColor = null; return; }
    let alive = true;
    void imageAccentColor(src).then((hex) => { if (alive) autoImageColor = hex; });
    return () => { alive = false; };
  });
  /** The owner's profile colour, else extracted from banner/avatar, else the app's accent. */
  const accent = $derived(colorNum(p?.color) ?? colorNum(autoImageColor) ?? themeAccent);
  const accentCss = $derived(css(accent));
  const accentRgb = $derived(`${(accent >> 16) & 255}, ${(accent >> 8) & 255}, ${accent & 255}`);
  const mobGrad = $derived.by(() => {
    const top = accentTile(0.24, 0.48, accent);
    const mid = accentTile(0.2, 0.44, accent);
    return `linear-gradient(180deg, ${top} 0%, ${mid} 68%, color-mix(in srgb, ${mid} 55%, transparent) 100%)`;
  });
  const own = $derived(!!p?.is_me);
  const priv = $derived(!!p?.private);
  const canToggleFollow = $derived(!!p && !own && (!priv || p.follows || !!p.requested));
  /** Following, or asked and waiting: the button undoes it. */
  const followOn = $derived(!!p && (p.follows || !!p.requested));
  const followLabel = $derived(p?.follows ? "artist.following" : p?.requested ? "profile.request.sent" : "artist.follow");
  /** People who are friends with both of us; the rest only as a number. */
  const mutual = $derived(p?.mutual_friends ?? []);
  const mutualMore = $derived(Math.max(0, (p?.mutual_count ?? 0) - mutual.length));
  const recent = $derived(p?.recent ?? []);
  const top = $derived(p?.top_tracks ?? []);
  /** The song playing now; the server drops it after 10 minutes, so an older one is a stale copy. */
  const nowTrack = $derived(p?.now?.track && (!p.now.at || Date.now() - p.now.at < 12 * 60_000) ? p.now.track : null);
  const BADGE_ICON: Record<string, string> = { team: "badge-check", plugin: "puzzle", supporter: "heart-fill", early: "sparkles" };
  // Both fields describe awarded badges. Keep custom ids visible even on
  // responses without metadata, and accept a detailed list on its own.
  const badgeInfo = $derived(new Map((p?.badge_info ?? []).map((b) => [b.id, b])));
  const badges = $derived([...new Set([...(p?.badges ?? []), ...badgeInfo.keys()])]);
  const avatarFrame = $derived(badges.map((b) => badgeInfo.get(b)?.frame).find(Boolean) ?? null);
  function pickText(m: Record<string, string> | undefined, key: string): string {
    const lang = getLang();
    return m?.[lang] ?? m?.[lang.split("-")[0]] ?? m?.en ?? t(key);
  }
  function badgeName(b: string) {
    const key = `profile.badge.${b}`;
    const names = badgeInfo.get(b)?.name;
    const label = pickText(names, key);
    return label === key ? Object.values(names ?? {}).find(Boolean) || b : label;
  }
  const badgeDesc = (b: string) => pickText(badgeInfo.get(b)?.desc, `profile.badge.${b}.desc`);
  const joined = $derived(p?.created_at ? new Date(p.created_at).toLocaleDateString(undefined, { month: "short", year: "numeric" }) : "");
  /** Top artists, as the owner shares them (most listened, from their stats). */
  const topArtists = $derived((p?.top_artists ?? []).slice(0, 5));
  const sections = $derived(normalizeProfileSections(p?.sections?.length ? p.sections : own ? app.config.sharing.profile_sections : undefined));
  const sourceOf = (pl: Playlist) => pl.owner_id ? `glyph:${pl.owner_id}:${pl.id}` : undefined;
  $effect(() => {
    const keys = p?.playlists.map(sourceOf).filter((key): key is string => !!key) ?? [];
    for (let i = 0; i < keys.length; i += 50) void updateSaves(keys.slice(i, i + 50));
  });

  const listKeyOf = (pl: Playlist) => ({ kind: "album" as const, title: pl.name, playlistSource: sourceOf(pl), profilePlaylistId: pl.id, playlistCreatedAt: pl.created_at, artist: `@${p!.handle}`, tracks: pl.tracks });

  $effect(() => {
    const url = p?.banner;
    if (url !== lastBanner) {
      lastBanner = url;
      bannerOk = Boolean(url && banEl?.complete && banEl.naturalWidth > 0);
    }
  });

  async function openPlaylist(pl: Playlist) {
    if (!p) return;
    const h = p.handle;
    const initial = listKeyOf(pl);
    app.openListView(pl.tracks.length ? initial : { ...initial, loading: true }, false);
    // The songs of a profile playlist come from the server.
    try {
      const full = await loadShownPlaylist(h, pl.id, pl.name);
      if (app.openList?.kind === "album" && app.openList.artist === `@${h}` && app.openList.profilePlaylistId === pl.id) {
        app.openList = { ...app.openList, tracks: full?.length ? full : app.openList.tracks, loading: false };
      }
    } catch (e) {
      if (app.openList?.kind === "album" && app.openList.artist === `@${h}` && app.openList.profilePlaylistId === pl.id) {
        app.openList = { ...app.openList, loading: false };
      }
      app.toastProblem(profileError(e));
    }
  }

  async function follow() {
    if (!p || pending) return;
    const prof = p;
    pending = true;
    try {
      const result = await backend().call<Pick<Profile, "followers" | "follows" | "requested" | "can_match" | "match_percent">>(
        "profile_follow", { handle: prof.handle, on: !(prof.follows || prof.requested) },
      );
      void refreshFollowActivity();
      prof.followers = result.followers;
      prof.follows = result.follows;
      prof.requested = result.requested === true;
      prof.can_match = result.can_match === true;
      prof.match_percent = prof.can_match ? result.match_percent : null;
    } catch (e) {
      app.toastProblem(profileError(e));
    } finally { pending = false; }
  }

  function block() {
    if (!p || own || pending) return;
    const target = p.handle;
    confirmBlock(target, (value) => { pending = value; }, () => {
      if (p?.handle !== target) return;
      page = null;
      if (app.history.length) app.back();
      else app.navigate("home");
    });
  }

  function openLink(kind: string, value: string) {
    const url = linkUrl(kind, value);
    // A website someone typed in: Glyph cannot vouch for it, so ask first.
    if (url && kind === "website") {
      app.ask({
        title: t("profile.link.unknown.title"),
        body: tf("profile.link.unknown.body", { url }),
        ok: t("profile.link.unknown.ok"),
        run: () => { void backend().call("open_url", { url }); },
      });
      return;
    }
    if (url) { void backend().call("open_url", { url }); return; }
    void backend().call("copy_text", { text: value }).then(() => app.toast(t("profile.link.copied")));
  }

  function profileMenu(e: MouseEvent) {
    if (!p) return;
    const title = `@${p.handle}`;
    app.openActions(e, title, [
      ...(canToggleFollow ? [{ icon: "user-round", label: t(p.follows ? "artist.unfollow" : p.requested ? "profile.request.cancel" : "artist.follow"), run: follow }] : []),
      ...profileLinks(p.handle),
      own
        ? { icon: "image-plus", label: t("profile.banner.pick"), run: () => pickProfileImage(true) }
        : { icon: "ban", label: t("profile.block"), danger: true, run: block },
    ]);
  }

  function edit() { setTab("account", 1); app.openSettings("account"); }
</script>

{#snippet menuButton()}
  <div class="bedit" class:mob={compact}>
    <button class="bedit-btn" disabled={pending} aria-label={t("ctl.more")} aria-haspopup={compact ? "dialog" : "menu"} onclick={profileMenu}>
      <Icon name="ellipsis-vertical" size={20} color="#fff" />
    </button>
  </div>
{/snippet}

{#snippet socialActions()}
  {#if p && canToggleFollow}
    <Button kind={followOn ? "default" : "primary"} disabled={pending} title={p.requested ? t("profile.request.cancel") : undefined} onclick={follow}>{t(followLabel)}</Button>
  {/if}
{/snippet}

{#snippet badgeRow()}
  {#if badges.length}
    <span class="bdgs">
      {#each badges as b (b)}
        {@const pic = badgeInfo.get(b)?.icon}
        {#if b === "supporter" && !pic}
          {@const tier = p?.supporter_tier ?? 1}
          {@const tierName = t(`profile.supporter.tier.${tier}`)}
          <span class="bdg bdg-sup" role="img" aria-label="{badgeName(b)} ({tierName})" use:tip={{ label: `${badgeName(b)} (${tierName}) · ${badgeDesc(b)}`, wrap: true, tap: true }}><Crown {tier} size={13} /><span class="bdg-n">{badgeName(b)}</span></span>
        {:else}
          {@const desc = badgeDesc(b)}
          {@const hasDesc = !!desc && desc !== `profile.badge.${b}.desc`}
          {@const color = badgeInfo.get(b)?.color}
          <span class="bdg" class:tinted={!!color} style:--bc={color} role="img" aria-label={badgeName(b)} use:tip={{ label: hasDesc ? `${badgeName(b)} · ${desc}` : badgeName(b), wrap: hasDesc, tap: true }}>
            {#if pic}<img class="bdg-pic" src={pic} alt="" draggable="false" />{:else if b === "bugcatcher"}<Ladybug size={15} />{:else}<Icon name={Object.hasOwn(BADGE_ICON, b) ? BADGE_ICON[b] : "badge-check"} size={12} />{/if}
            <span class="bdg-n">{badgeName(b)}</span>
          </span>
        {/if}
      {/each}
    </span>
  {/if}
{/snippet}

{#snippet stats()}
  {#if p}
    <div class="stats" use:tip={joined ? tf("profile.joined", { date: joined }) : undefined}>
      {compactCount(p.followers)} {t("profile.followers")} · {compactCount(p.following)} {t("profile.following")}
    </div>
  {/if}
{/snippet}

{#snippet linkButtons()}
  {#each p?.links ?? [] as l (l.kind)}
    <Button class="lbtn" title={linkUrl(l.kind, l.value) ?? t("profile.link.copy")} onclick={() => openLink(l.kind, l.value)}><span class="lnk"><LinkIcon kind={l.kind} value={l.value} size={18} plate={!!l.plate} />{linkLabel(l.kind, l.value)}</span></Button>
  {/each}
{/snippet}

<SkeletonSwap loading={!p && !signedOut && !error}>
  {#snippet skeleton()}
    <div class="wrap" class:mob={compact}>
      <div class="load">
        <Skeleton w="100%" h={280} radius={14} id="profile-banner" />
        <SkeletonRows prefix="profile" n={5} />
      </div>
    </div>
  {/snippet}
  {#if !p}
    <div class="wrap" class:mob={compact}>
      {#if signedOut}
        <EmptyState icon="music-2" title={t("profile.signed_out")} sub={t("profile.signed_out.sub")} />
      {:else if error}
        <EmptyState icon="refresh-cw" title={error} sub={handle ? `@${handle}` : ""} />
      {/if}
    </div>
  {:else}
  <div
    class="body"
    class:mob={compact}
    class:hero-full={compact && full}
    class:hero-pulling={compact && pulling}
    style:--accent={accentCss}
    style:--accent-rgb={accentRgb}
    use:heroPull
  >
    {#if compact}
      <div class="hero-wrap">
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <section
          class="hero mob"
          class:has-banner={!!p.banner}
          class:full
          class:pulling
          class:animating={heroAnim}
          style:--hero-bottom={`${phone.bottomH + 4}px`}
          bind:this={heroEl}
          onclick={onHeroClick}
        >
          <div class="hero-stage" bind:this={stageEl} ontransitionend={onStageTransitionEnd}>
            <div class="pmask mob">
              <div class="photo-scale" bind:this={photoScaleEl}>
                {#if !p.banner}
                  <div class="grad mob zoom" class:sd={scrollFx} style:transform={heroZoom} style:background={mobGrad}></div>
                {:else}
                  <img bind:this={banEl} class="ban mob zoom" class:on={bannerOk} class:sd={scrollFx} style:transform={heroZoom} src={p.banner} alt="" draggable="false" onload={() => (bannerOk = true)} />
                {/if}
              </div>
              <div class="dim-veil"></div>
            </div>
            <div class="scrim-bot"></div>
            {#if p.banner && bannerOk}
              <button class="banner-preview" aria-label={t("artist.banner.open")} aria-haspopup="dialog"
                use:holdMenu={() => { if (!pulling) phone.profilePreview = "banner"; }}
                onclick={(e) => {
                  if (e.detail === 0) { e.stopPropagation(); phone.profilePreview = "banner"; }
                }}></button>
            {/if}
            <div class="hinfo mob">
              <div class="name mob">
                <div class="pic">
                  <Avatar src={p.avatar} size={96} crown={p.supporter_tier} bugcatcher={badges.includes("bugcatcher")} frame={avatarFrame} />
                  {#if p.avatar}
                    <button class="avatar-preview" aria-label={t("profile.avatar")} aria-haspopup="dialog"
                      onclick={(e) => {
                        e.stopPropagation();
                        if (performance.now() >= suppressClickUntil) phone.profilePreview = "avatar";
                      }}></button>
                  {/if}
                  {#if own}
                    <button class="pen" aria-label={t("profile.image.change")} onclick={(e) => { e.stopPropagation(); pickProfileImage(false); }}><Icon name="pencil" size={20} color="#fff" /></button>
                  {/if}
                </div>
                <div class="who">
                  {#if priv}<span class="badge">{t("profile.badge.private")}</span>{/if}
                  <div class="hrow"><h1 class="handle">@{p.handle}</h1>{@render badgeRow()}</div>
                  {#if p.name && p.name.toLowerCase() !== p.handle.toLowerCase()}<div class="pname">{p.name}</div>{/if}
                  {@render stats()}
                </div>
              </div>
            </div>
          </div>
          <div class="scrim-top"></div>
          {@render menuButton()}
        </section>
      </div>
    {:else}
      <div class="hero">
        {#if !p.banner}
          <div class="grad" style:background="linear-gradient(0deg, hsla(300, 40%, 16%, 0), {accentTile(0.22, 0.45, accent)})"></div>
        {:else}
          <div class="bmask"><img bind:this={banEl} class="ban" class:on={bannerOk} src={p.banner} alt="" draggable="false" onload={() => (bannerOk = true)} /></div>
        {/if}
        {@render menuButton()}
      </div>

      <div class="name">
        <div class="pic">
          <Avatar src={p.avatar} size={112} crown={p.supporter_tier} bugcatcher={badges.includes("bugcatcher")} frame={avatarFrame} />
          {#if own}
            <button class="pen" aria-label={t("profile.image.change")} onclick={() => pickProfileImage(false)}><Icon name="pencil" size={20} color="#fff" /></button>
          {/if}
        </div>
        <div class="who">
          {#if priv}<span class="badge">{t("profile.badge.private")}</span>{/if}
          <div class="hrow"><h1 class="handle trunc">@{p.handle}</h1>{@render badgeRow()}</div>
          {#if p.name && p.name.toLowerCase() !== p.handle.toLowerCase()}<div class="pname trunc">{p.name}</div>{/if}
          {@render stats()}
        </div>
        {#if own}
          <div class="act"><Button onclick={edit}>{t("profile.edit")}</Button></div>
        {:else}
          <div class="act">{@render socialActions()}</div>
        {/if}
      </div>
    {/if}

    <div class="prof-window">
    <div class="prof-body" bind:this={bodyEl}>
    {#if compact}
      <div class="mob-acts">
        {#if own}
          <Button onclick={edit}>{t("profile.edit")}</Button>
        {:else}
          {@render socialActions()}
        {/if}
        {@render linkButtons()}
      </div>
    {/if}

    {#if !compact && p.links?.length}<div class="links">{@render linkButtons()}</div>{/if}
    {#if p.bio}<div class="bio" use:ink>{p.bio}</div>{/if}
    {#if !own && mutual.length}
      <div class="mutual" use:ink>
        <span class="mface">
          {#each mutual as m (m.handle)}<span class="mav"><Avatar src={m.avatar ?? null} size={22} /></span>{/each}
        </span>
        <span class="mtext">
          {t("profile.mutual")}
          {#each mutual as m, i (m.handle)}{i ? ", " : " "}<button class="mname" onclick={() => app.openProfilePage(m.handle)}>@{m.handle}</button>{/each}{#if mutualMore}{" "}{tf("profile.mutual.more", { n: mutualMore })}{/if}
        </span>
      </div>
    {/if}
    {#if own && priv}<div class="note" use:ink>{t("profile.own_private")}</div>{/if}

    {#if priv && !own}
      <EmptyState icon="music-2" title={t("profile.private")} sub={t("profile.private.sub")} />
    {:else}
      {#if !own && p.can_match && app.config.taste?.enabled !== false}
        <TasteMatch profile={p} />
      {/if}
      {#each sections as sec (sec)}
        {#if sec === "playlists" && p.playlists.length}
          <section class="sec">
            <SectionTitle title={t("profile.playlists")} />
            <div class="cards">
              {#each p.playlists as pl, i (pl.id)}
                {@const count = saves[sourceOf(pl) ?? ""]}
                <button class="card" style:animation-delay="{Math.min(i, 8) * 30}ms" onclick={() => openPlaylist(pl)}>
                  {#if pl.cover}
                    <img class="art" src={pl.cover} alt="" draggable="false" />
                  {:else if pl.tracks.length}
                    <ListCover list={listKeyOf(pl)} size={160} />
                  {:else}
                    <div class="art ph"><Icon name="music-2" size={32} color="rgba(255,255,255,.4)" /></div>
                  {/if}
                  <div class="pn trunc">{pl.name}</div>
                  <div class="pc">{tf("common.n_songs", { n: pl.tracks.length })}{#if count != null} · {saveLabel(count)}{/if}<PlaylistDate value={pl.created_at} /></div>
                </button>
              {/each}
            </div>
          </section>
        {:else if sec === "top" && top.length}
          <section class="sec sm">
            <SectionTitle title={t("profile.top")} accent={t("hl.top")} />
            <div class="topcard bgcard">
              {#if top[0]?.cover_url}<img class="cardbg" src={top[0].cover_url} alt="" draggable="false" />{/if}
              <MoreRows tracks={top} context={`@${p.handle}`} />
            </div>
          </section>
        {:else if sec === "now" && nowTrack}
          <section class="sec sm">
            <SectionTitle title={t("profile.now")} accent={t("hl.now")} />
            <div class="topcard bgcard nowcard">
              {#if nowTrack.cover_url}<img class="cardbg" src={nowTrack.cover_url} alt="" draggable="false" />{/if}
              {#if compact}
                <PhoneSongRow tracks={[nowTrack]} index={0} context={`@${p.handle}`} />
              {:else}
                <SongRow tracks={[nowTrack]} index={0} context={`@${p.handle}`} />
              {/if}
            </div>
          </section>
        {:else if sec === "artists" && topArtists.length}
          <section class="sec">
            <SectionTitle title={t("stats.top_artists")} accent={t("hl.top")} />
            <div class="topcard bgcard acard">
              <div class="cardbg pics" aria-hidden="true">
                {#each topArtists.slice(0, 3) as a (a)}<ArtistAvatar name={a} size={140} />{/each}
              </div>
              <div class="artists">
              {#each topArtists as a, i (a)}
                <button class="achip" style:animation-delay="{i * 30}ms" onclick={() => app.openArtistPage(a)}>
                  <span class="n">{i + 1}</span>
                  <ArtistAvatar name={a} size={28} />
                  <span class="an trunc"><ArtistName name={a} badge={14} /></span>
                </button>
              {/each}
              </div>
            </div>
          </section>
        {:else if sec === "recent" && recent.length}
          <section class="sec sm">
            <SectionTitle title={t("profile.recent")} accent={t("home.recent.hl")} />
            <MoreRows tracks={recent} context={`@${p.handle}`} />
          </section>
        {/if}
      {/each}

      {#if !p.playlists.length && !recent.length && !topArtists.length && !top.length && !nowTrack}
        <EmptyState icon="music-2" title={t("profile.empty")} sub={t(own ? "profile.empty.own" : "profile.empty.sub")} />
      {/if}
    {/if}
    </div>
    </div>
  </div>
  {/if}
</SkeletonSwap>

{#if crop.busy}<div class="busy" use:ink>{t("profile.image.uploading")}</div>{/if}
<CropDialog />
{#if previewSrc && phone.profilePreview}
  {#key previewSrc}
    <ImagePreview src={previewSrc} label={t(phone.profilePreview === "avatar" ? "profile.avatar" : "profile.banner")} close={() => (phone.profilePreview = null)} />
  {/key}
{/if}

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  /* No icon in front of section titles, so they are bigger (like Home). */
  .wrap :global(h2.sec) { font-size: calc(var(--lg) + 4px * var(--k)); font-weight: 700; }
  .wrap.mob { padding-top: calc(var(--safe-top, env(safe-area-inset-top, 0px)) + 54px); }
  .load { display: flex; flex-direction: column; gap: 16px; }
  .body { display: flex; flex-direction: column; gap: 22px; }
  .links { display: flex; flex-wrap: wrap; gap: 8px; }
  .lnk { display: inline-flex; align-items: center; gap: 8px; }
  /* Link pills: tight sides, the logo sits close to the edge. */
  .links :global(.btn.lbtn), .mob-acts :global(.btn.lbtn) { padding: 0 12px 0 9px; }

  /* hero: full frame bleed, mt -12, h 320, rounded top 14 */
  .hero { position: relative; margin: -12px calc(-1 * var(--page-x)) 0; height: 320px; border-radius: 14px 14px 0 0; overflow: hidden; flex: none; }
  .grad { position: absolute; inset: 0; border-radius: 14px 14px 0 0; }
  /* photo_fade: dimmed to 80 %, alpha smoothstep over the lower 40 % */
  .ban { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: 50% 30%; opacity: 0; filter: brightness(.8); transition: opacity .5s ease-out;
    -webkit-mask-image: linear-gradient(to bottom, #000 0, #000 60%, rgba(0,0,0,.84) 70%, rgba(0,0,0,.5) 80%, rgba(0,0,0,.16) 90%, transparent 100%);
    mask-image: linear-gradient(to bottom, #000 0, #000 60%, rgba(0,0,0,.84) 70%, rgba(0,0,0,.5) 80%, rgba(0,0,0,.16) 90%, transparent 100%); }
  .ban.on { opacity: 1; }
  .bmask { position: absolute; inset: 0; overflow: hidden; }
  .bedit { position: absolute; top: 20px; right: 32px; }

  /* name row: items-end, gap 20, mt -(56 + 22), px 8 */
  /* Picture, name and button on one middle line (the picture used to hang
     below the name because the text was pushed up by its bottom padding). */
  .name { display: flex; align-items: center; gap: 20px; margin-top: -64px; padding: 0 8px; position: relative; }
  .pic { position: relative; flex: none; width: 112px; height: 112px; }
  .pen { position: absolute; inset: 0; border-radius: 50%; display: grid; place-items: center; background: rgba(0, 0, 0, .5); opacity: 0; transition: opacity .15s ease-out; }
  .pic:hover .pen, .pen:focus-visible { opacity: 1; }
  .who { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; }
  .badge { font-size: var(--sm); font-weight: 500; line-height: 18px; color: rgba(255, 255, 255, .65); }
  .handle { margin: 0; font-size: calc(36px * var(--k)); line-height: 1.25; font-weight: 700; color: #fff; }
  .pname { font-size: var(--md); color: rgba(255, 255, 255, .7); }
  .act { flex: none; display: flex; align-items: center; gap: 8px; }
  .bio { font-size: var(--md); color: var(--dim); max-width: 640px; line-height: 1.4; }
  .note { font-size: var(--sm); color: var(--faint); }

  /* Phones: full-bleed banner/gradient hero with pull-down fullscreen and
     scroll-up zoom, matching Artist.svelte's GPU-composited hero stage. */
  .prof-body { display: flex; flex-direction: column; gap: 20px; min-width: 0; }
  .body.mob { gap: 12px; }
  /* Keep the scroll range fixed as the list moves under the bottom bar. */
  .prof-window { display: contents; }
  .body.mob .prof-window { display: block; overflow-y: clip; }
  .body.mob .prof-body { position: relative; z-index: 1; will-change: transform; transition: transform .38s var(--ease); }
  .body.mob.hero-full .prof-body { pointer-events: none; }
  .body.mob.hero-pulling .prof-body { transition: none; }
  .hero-wrap { position: relative; z-index: 2; display: flex; flex-direction: column; min-width: 0; }
  .hero.mob {
    --hero-base-h: max(calc(210px + var(--safe-top, env(safe-area-inset-top, 0px))), calc(min(240px, 32vh) + var(--safe-top, env(safe-area-inset-top, 0px))));
    --hero-full-h: calc(var(--app-h, 100dvh) - var(--hero-bottom, 124px));
    margin: calc(-1 * var(--page-top, 8px)) calc(-1 * var(--page-x, 16px)) 0;
    height: var(--hero-base-h);
    border-radius: 0;
    overflow: visible;
  }
  .hero.mob.has-banner {
    --hero-base-h: max(calc(240px + var(--safe-top, env(safe-area-inset-top, 0px))), calc(min(320px, 44vh) + var(--safe-top, env(safe-area-inset-top, 0px))));
  }
  .hero.mob .hero-stage {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: var(--hero-full-h);
    pointer-events: none;
    transition: transform .38s var(--ease);
  }
  .hero.mob.full .hero-stage { pointer-events: auto; }
  .hero.mob .photo-scale {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: var(--hero-base-h);
    overflow: hidden;
    transform-origin: 50% 100%;
    transition: transform .38s var(--ease);
  }
  .hero.mob.pulling .hero-stage,
  .hero.mob.pulling .photo-scale { transition: none; }
  /* Keep the masked banner on the same layer when the pull settles. */
  .hero.mob .hero-stage,
  .hero.mob.pulling .photo-scale,
  .hero.mob.animating .photo-scale { will-change: transform; }
  .pmask.mob {
    position: absolute;
    inset: 0;
    overflow: hidden;
    -webkit-mask-image: linear-gradient(to top, transparent 0px, rgba(0,0,0,.16) 24px, rgba(0,0,0,.5) 58px, rgba(0,0,0,.84) 94px, #000 130px);
    mask-image: linear-gradient(to top, transparent 0px, rgba(0,0,0,.16) 24px, rgba(0,0,0,.5) 58px, rgba(0,0,0,.84) 94px, #000 130px);
  }
  .grad.mob { border-radius: 0; }
  .ban.mob { object-position: 50% 35%; filter: none; -webkit-mask-image: none; mask-image: none; }
  .zoom { transform-origin: 50% 22%; will-change: transform; }
  .sd { animation: profile-zoom linear both; animation-timeline: --page; animation-range: 0px 400px; }
  @keyframes profile-zoom { from { transform: none; } to { transform: translateY(120px) scale(1.25); } }
  .dim-veil { position: absolute; inset: 0; pointer-events: none; background: rgba(0, 0, 0, .14); transition: opacity .38s var(--ease); }
  .hero.mob.full .dim-veil { opacity: 0; }
  .scrim-top { position: absolute; top: 0; left: 0; right: 0; height: 112px; pointer-events: none; background: linear-gradient(to bottom, rgba(0,0,0,.32), transparent); }
  .scrim-bot { position: absolute; left: 0; right: 0; bottom: 0; height: 210px; pointer-events: none; background: linear-gradient(to top, transparent 0px, rgba(0,0,0,.48) 54px, rgba(0,0,0,.34) 114px, transparent 210px); }
  .hinfo.mob { position: absolute; left: var(--page-x, 16px); right: var(--page-x, 16px); bottom: 10px; transition: transform .38s var(--ease); }
  .hero.mob.full .hinfo.mob { transform: translate3d(0, -12px, 0); }
  .hinfo.mob .pen, .hinfo.mob .bdg { pointer-events: auto; }
  .bedit.mob { top: calc(var(--safe-top, env(safe-area-inset-top, 0px)) + 8px); right: 12px; z-index: 2; }
  .bedit-btn { width: 38px; height: 38px; border-radius: 8px; background: #141414; display: grid; place-items: center; transition: background-color .12s ease-out, transform .14s var(--ease); }
  .bedit-btn:hover { background: #1e1e22; }
  .bedit-btn:active { transform: scale(.92); }
  .name.mob { flex-direction: row; align-items: center; gap: 16px; margin-top: 0; padding: 0; z-index: 1; }
  .name.mob .pic { width: 96px; height: 96px; }
  .banner-preview, .avatar-preview { position: absolute; inset: 0; pointer-events: auto; }
  .avatar-preview { border-radius: 50%; }
  .avatar-preview + .pen { inset: auto -2px -2px auto; width: 36px; height: 36px; background: #141414; opacity: 1; }
  .name.mob .who { gap: 3px; }
  .name.mob .handle { font-size: clamp(22px, 6.5vw, 28px); line-height: 1.25; overflow-wrap: anywhere; }
  .name.mob .pname { font-size: calc(14px * var(--k)); }
  .mob-acts { position: relative; z-index: 1; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .mob-acts :global(.btn) { height: 34px; padding: 0 18px; border-radius: 8px; font-weight: 600; }

  .sec { display: flex; flex-direction: column; gap: 12px; }
  .sec.sm { gap: 8px; }
  .cards { display: flex; flex-wrap: wrap; gap: 4px; margin-left: -8px; }
  .card { flex: none; width: 176px; padding: 8px; border-radius: 10px; display: flex; flex-direction: column; gap: 4px; transition: background-color .12s ease-out; animation: rise-in .3s var(--ease) both; }
  .card:hover { background: rgba(255, 255, 255, .05); }
  .art { width: 160px; height: 160px; border-radius: 8px; object-fit: cover; }
  .art.ph { background: rgba(255, 255, 255, .06); display: grid; place-items: center; }
  .pn { padding-top: 4px; font-size: var(--md); font-weight: 500; color: var(--text); }
  .pc { font-size: calc(11px * var(--k)); color: var(--faint); }
  /* Top artists: numbered chips with the artist picture, wrapping. */
  .artists { display: flex; flex-wrap: wrap; gap: 8px; }
  .achip { display: flex; align-items: center; gap: 10px; height: 44px; max-width: 100%; padding: 0 14px 0 12px; border-radius: 10px; background: rgba(255, 255, 255, .06); transition: background-color .12s ease-out; animation: rise-in .3s var(--ease) both; }
  .achip:hover { background: rgba(255, 255, 255, .1); }
  /* Cards with a soft colour from their pictures behind (like Liner): the
     picture blurred far out and faded, only in the background; rows stay flat. */
  .bgcard { position: relative; overflow: hidden; isolation: isolate; }
  .cardbg { position: absolute; z-index: -1; pointer-events: none; }
  img.cardbg { inset: -40%; width: 180%; height: 180%; object-fit: cover; filter: blur(48px) saturate(1.3); opacity: .28; }
  .cardbg.pics { inset: -30px; display: flex; align-items: center; justify-content: flex-end; filter: blur(36px) saturate(1.4); opacity: .55;
    -webkit-mask-image: radial-gradient(60% 75% at 78% 50%, #000 25%, transparent 80%); mask-image: radial-gradient(60% 75% at 78% 50%, #000 25%, transparent 80%); }
  .acard { padding: 12px; }
  /* Listening now: a little room left of the cover. */
  .topcard.nowcard { padding: 8px 6px 8px 10px; }
  .n { min-width: 10px; font-size: var(--md); font-weight: 600; color: var(--dim); text-align: center; }
  .an { min-width: 0; font-size: var(--md); font-weight: 500; }
  /* Badges next to the handle, and followers / following / joined under it. */
  .hrow { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; min-width: 0; }
  .name.mob .hrow { flex-wrap: wrap; gap: 5px 10px; }
  .hrow .handle { min-width: 0; }
  /* Flat chips: picture or icon, then the name. A badge with a server colour is tinted with it. */
  .bdgs { display: flex; flex: 0 1 auto; min-width: 0; flex-wrap: wrap; gap: 6px; }
  .bdg { max-width: 100%; height: 24px; padding: 0 9px 0 6px; border-radius: 6px; display: inline-flex; align-items: center; gap: 5px; background: rgba(255, 255, 255, .08); color: rgba(255, 255, 255, .78); transition: background-color .15s ease-out; animation: fade-in .3s var(--ease) both; }
  .bdg:hover { background: rgba(255, 255, 255, .13); }
  .bdg.tinted { background: color-mix(in srgb, var(--bc) 18%, transparent); color: color-mix(in srgb, var(--bc) 70%, #fff); }
  .bdg.tinted:hover { background: color-mix(in srgb, var(--bc) 28%, transparent); }
  .bdg-n { overflow: hidden; text-overflow: ellipsis; font-size: var(--xs); font-weight: 600; line-height: 1; white-space: nowrap; }
  .bdg-pic { width: 16px; height: 16px; object-fit: contain; animation: fade-in .3s var(--ease) both; }
  .stats { align-self: flex-start; font-size: var(--sm); color: rgba(255, 255, 255, .5); }
  /* Mutual friends: small overlapping pictures, then their handles. */
  .mutual { display: flex; align-items: center; gap: 10px; min-width: 0; font-size: var(--sm); color: rgba(255, 255, 255, .55); }
  .mface { display: flex; flex: none; }
  .mav { display: flex; border-radius: 50%; box-shadow: 0 0 0 2px var(--bg, #000); }
  .mav + .mav { margin-left: -7px; }
  .mtext { min-width: 0; line-height: 1.4; }
  .mname { padding: 0; border: 0; background: none; font: inherit; color: rgba(255, 255, 255, .85); cursor: pointer; }
  .mname:hover { color: #fff; }
  /* Top songs: one card (same surface as the settings cards); the row number is the rank. */
  .topcard { display: flex; flex-direction: column; padding: 6px; border-radius: 12px; background: rgba(255, 255, 255, .035); }
  .busy { position: fixed; right: 24px; bottom: 100px; font-size: var(--xs); color: var(--faint); }
</style>

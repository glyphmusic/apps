<script lang="ts" module>
  // The first sheet of a session is cold (code, icons, layout): it slides in
  // small with a spinner, then grows to its rows. Later sheets open full.
  let warm = false;
</script>

<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  import { dragThumb } from "../glass/drag";
  import { rustWidget } from "../glass/widgets.svelte";
  import { liquid } from "../glass/glass.svelte";
  import { dismissNotification, releaseNotifId } from "../notifications.svelte";
  // lists/ctx_menu.rs ctx_menu: w 244 (MENU_W), p 6, radius 10,
  // hsla(0,0,.075,.98), 1 px white 10 %; opens with a fade and a 6 px slide
  // (140 ms, ease-out cubic), fades out in 110 ms. Kept 8 px inside the
  // window; closes on a click outside, Escape or the wheel.
  // Artist menu: name header → queue, play next, artist radio, follow,
  // copy link | hide artist. List menu: cover header → save (albums), add
  // all to playlist | play, shuffle, queue, radio, download all | pin, open,
  // go to artist; own playlists: edit, storage, versions, delete.
  // Song menu: cover header → play, play next, queue | like, add to
  // playlist (+ remove in playlists) | artist, album, radio, share |
  // recommendations, more (jump to playing, download, video, wrong song).
  // List menu: play, shuffle, queue | save / add to playlist, share, (own: add
  // songs, edit) | more (jump to playing, radio, downloads, pin, open, ...) |
  // delete. When "More" would only hold pin + open, they sit in the menu itself.
  // Share is never inside "More". Sidebar entries add "Hide from sidebar".
  // Flyouts (add to playlist, recommendations, storage, versions) open on
  // hover, right of the menu or left when they would not fit.
  // Own playlists: "Move to folder" flyout (folders with a round check,
  // "Remove from folder", "New folder"). Folder menu: folder header → play,
  // shuffle, queue | rename | delete folder (its playlists stay).
  // "Save to" (right-click on a heart): song header, then Liked Songs and
  // every playlist with a round check (filled = the song is in it); a click
  // adds or removes and the menu stays open; "New playlist" at the end.
  import { tick } from "svelte";
  import { fly } from "svelte/transition";
  import { glassFly, scrim } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Cover from "../components/Cover.svelte";
  import { editRule, openRule, smart } from "../smart-library.svelte";
  import ListCover from "../components/ListCover.svelte";
  import FolderCover from "../components/FolderCover.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import Icon from "../components/Icon.svelte";
  import MenuItem from "./menu/MenuItem.svelte";
  import { menuKeys } from "./menu/keyboard";
  import Sep from "./menu/Sep.svelte";
  import Flyout from "./menu/Flyout.svelte";
  import SleepBody from "./menu/SleepBody.svelte";
  import PrivateBody from "./menu/PrivateBody.svelte";
  import RecommendationReason from "./menu/RecommendationReason.svelte";
  import { deviceIcon, thisIcon, thisName, type DeviceX } from "../connect";
  import { smoothSize } from "../motion";
  import { app, type LibraryCtx } from "../state.svelte";
  import { videoBeta } from "../video-beta.svelte";
  import { adv } from "../settings/advanced.svelte";
  import { toggleWebMini } from "../web-mini.svelte";
  import { playlistScroll } from "../state/list-nav.svelte";
  import { pluginMenu, runMenu, type MenuTarget } from "../settings/plugin-extras.svelte";
  import type { PluginMenuEntry } from "../settings/types";
  import { hiddenPartsOf, hidePart, openPluginDetail, showPart, showPartLabel } from "../settings/plugin-parts.svelte";
  import { onWeb } from "../web";
  import { addFolder as addLocalFolder, newLibraryFolder, rescan as rescanLocal } from "../pages/local/local.svelte";
  import { SHORTCUT_ICONS, displayName, openShortcut, playFolder, removeShortcut, renameShortcut, setShortcutFolder, setShortcutIcon, shortcutName, shortcutOf, addShortcut, togglePinShortcut, local as localPage } from "../pages/local/local.svelte";
  import { avatarOf, openInvite } from "../collab.svelte";
  import { t, tf } from "../i18n.svelte";
  import { fadeEdges, outside, eatTap } from "../ui.svelte";
  import { drag, phone, sheetIn, sheetOut, shouldClose } from "../compact/cstate.svelte";
  import { sameList, splitArtists, trackKey, type ListKey, type Person, type Track } from "../api/types";
  import {
    artistPage, artistRadio, contextOf, copyArtistLink, deletePlaylist, hideSidebar, isDownloading, isHiddenArtist, lib, listRadio,
    openNameDialog, playNextAll, playShuffled, queueAll, recommendFeedback, removeDownloads, removeShown, restoreVersion,
    setPlaylistStorage, shareList, shownTracks, songRadio, toggleHiddenArtist, indexInPlaylist, toggleInPlaylist,
    artistRadioKey, listRadioKey, songRadioKey,
  } from "../pages/lists/actions";

  const MENU_W = 244, SUB_W = 228, SUB_GAP = 5;
  type Sub = "playlist" | "recommend" | "more" | "storage" | "versions" | "artists" | "people" | "folder" | "sort" | "sleep" | "private" | "devices" | "npbg" | "local_icon" | "local_folder" | null;
  type MoreSub = "artists" | "storage" | "versions" | "devices" | null;

  let m = $state(app.ctx!);
  $effect.pre(() => { if (app.ctx) m = app.ctx; });
  const tr = $derived(m.track);
  const rule = $derived.by(() => {
    if (m.smartRule) return smart.rules.find((r) => r.id === m.smartRule);
    const target = m.list;
    return target?.kind === "playlist" ? smart.rules.find((r) => r.playlistId === target.id) : null;
  });
  const list = $derived(m.list ?? null);
  const artist = $derived(m.artist ?? null);
  const libCtx = $derived(m.library ?? null);
  const npCtx = $derived(m.nowPlayingMenu ?? null);
  const qCtx = $derived(m.queueMenu ?? null);
  /** A folder of "Local files" and its library entry (if added). */
  const localDir = $derived(m.localDir ?? null);
  const localSc = $derived(localDir ? shortcutOf(localDir) : null);
  const fold = $derived(m.folder ? app.folder(m.folder) ?? null : libCtx?.folder ? app.folder(libCtx.folder) ?? null : null);
  // Songs the menu acts on: one song, a whole list or a whole folder.
  const songs = $derived<Track[]>(m.tracks?.length ? m.tracks : fold ? app.folderTracks(fold.id) : list ? shownTracks(list) : tr ? [tr] : []);
  let sub = $state<Sub>(null);
  let directArtists = $state(false);
  let moreSub = $state<MoreSub>(null);
  let moreSubTop = $state(-6);
  let subDir = $state<1 | -1 | 0>(0);
  let pull = $state(0);
  let vh = $state(typeof window !== "undefined" ? window.innerHeight : 800);
  let grabEl: HTMLDivElement | undefined = $state();
  let bodyEl: HTMLDivElement | undefined = $state();
  let bodyH = $state<string | undefined>(undefined);
  const compact = $derived(app.compact);
  let ready = $state(warm || !app.compact);
  let appear = $state(false);
  let panelEl: HTMLDivElement | undefined = $state();
  /** Shows the header and rows after the first slide-in and grows the sheet to them. */
  async function reveal() {
    if (ready) return;
    const el = panelEl;
    const from = el?.offsetHeight ?? 0;
    if (el) el.style.height = `${from}px`;
    ready = true;
    appear = true;
    setTimeout(() => (appear = false), 300);
    warm = true;
    await tick();
    if (!el || !el.isConnected) return;
    el.style.height = "";
    const to = el.offsetHeight;
    if (Math.abs(to - from) < 1) return;
    el.style.height = `${from}px`;
    void el.offsetHeight;
    el.classList.add("grow");
    el.style.height = `${to}px`;
    const done = (e: TransitionEvent) => {
      if (e.target !== el || e.propertyName !== "height") return;
      el.removeEventListener("transitionend", done);
      el.classList.remove("grow");
      el.style.height = "";
    };
    el.addEventListener("transitionend", done);
  }
  // Safety net if the slide-in never reports its end.
  $effect(() => {
    if (ready) return;
    const id = setTimeout(reveal, 500);
    return () => clearTimeout(id);
  });
  const subOpen = (s: Sub) => sub === s;
  const closesSub = () => { if (!compact) { sub = null; moreSub = null; } };
  function enterMoreSub(next: MoreSub, e?: MouseEvent) {
    if (compact) return;
    moreSub = next;
    if (next && e) moreSubTop = (e.currentTarget as HTMLElement).offsetTop - 6;
  }
  // While the first sheet loads the grab area is still empty: assume its usual height.
  const bodyMax = $derived.by(() => {
    void ready;
    const gh = grabEl?.offsetHeight ?? 0;
    return Math.max(120, Math.min(vh * 0.82, vh - 16) - (gh > 40 ? gh : 76) - 16);
  });
  async function setSub(next: Sub, dirOverride?: 1 | -1) {
    if (sub === next) return;
    const dir: 1 | -1 = dirOverride ?? (next ? 1 : -1);
    if (compact && bodyEl) {
      const from = bodyEl.offsetHeight;
      bodyH = `${from}px`;
      subDir = dir;
      sub = next;
      await tick();
      if (!bodyEl) { bodyH = undefined; return; }
      const cur = bodyEl.querySelector<HTMLElement>(".bs-slot:not(.leaving)");
      const to = cur ? Math.min(cur.offsetHeight, bodyMax) : from;
      if (Math.abs(to - from) < 1) { bodyH = undefined; return; }
      void bodyEl.offsetHeight;
      bodyH = `${to}px`;
    } else {
      subDir = dir;
      sub = next;
    }
  }
  const subTitle = $derived(
    sub === "playlist" ? t(list ? "ctx.add_all_playlist" : "ctx.add_playlist")
    : sub === "recommend" ? t("ctx.recommend")
    : sub === "more" ? t("ctx.more")
    : sub === "storage" ? t("ctx.storage")
    : sub === "versions" ? t("ctx.versions")
    : sub === "artists" ? t("library.artists")
    : sub === "folder" ? t("ctx.move_to_folder")
    : sub === "sort" ? t("sort.title")
    : sub === "local_icon" ? t("local.lib.icon")
    : sub === "local_folder" ? t("ctx.move_to_folder")
    : sub === "sleep" ? t("tip.timer")
    : sub === "private" ? t("private.title")
    : sub === "devices" ? t("dl_device.menu")
    : sub === "npbg" ? t("np.bg.title")
    : "",
  );
  // List and folder menus name the list, not its first song.
  const subContext = $derived(fold ? fold.name : libCtx ? t("nav.library") : qCtx ? t("queue.title") : list ? app.listTitle(list) : tr ? tr.title : npCtx ? t("nav.now_playing") : artist ?? "");

  // Position: at the pointer, kept 8 px inside the window. Opened from a small
  // button ("…", heart, ...): a fixed place below it (above near the bottom),
  // so the menu never covers the button or the icons next to it.
  let el: HTMLDivElement | undefined = $state();
  let w = $state(MENU_W), h = $state(0);
  const origin = $derived.by(() => {
    if (typeof document === "undefined") return null;
    const hit = document.elementsFromPoint(m.x, m.y).find((e) => !e.closest("[data-part='menu']") && e.closest("button, [role='button']"));
    const r = hit?.closest("button, [role='button']")?.getBoundingClientRect();
    return r && r.width <= 64 && r.height <= 64 ? r : null;
  });
  const below = $derived(!origin || origin.bottom + 6 + h + 8 <= innerHeight || origin.top < innerHeight - origin.bottom);
  const left = $derived(Math.max(8, Math.min(origin ? (origin.left + w > innerWidth - 8 ? origin.right - w : origin.left) : m.x, innerWidth - w - 8)));
  const top = $derived(Math.max(8, Math.min(origin ? (below ? origin.bottom + 6 : origin.top - 6 - h) : m.y, innerHeight - h - 8)));
  const flip = $derived(left + w + SUB_GAP + SUB_W + 8 > innerWidth);
  const nestedFlip = $derived(flip || left + w + SUB_GAP + SUB_W * 2 + 12 > innerWidth);

  function close() { app.ctx = null; }
  /** begin_ctx_close, then the action. */
  function run(f: () => unknown) { return () => { close(); f(); }; }
  $effect(() => {
    const wheel = (e: WheelEvent) => {
      if (!compact && !el?.contains(e.target as Node)) close();
    };
    addEventListener("wheel", wheel, { passive: true });
    return () => removeEventListener("wheel", wheel);
  });
  // A new menu (another row right-clicked or preset artist picker) initializes cleanly.
  $effect.pre(() => {
    const ctx = app.ctx;
    if (!ctx) return;
    const preset = ctx.tracks?.length ? "playlist" : ctx.artists?.length ? "artists" : ctx.people?.length ? "people" : null;
    directArtists = !!preset;
    sub = preset;
    moreSub = null;
    moreSubTop = -6;
    subDir = 0;
    bodyH = undefined;
    pull = 0;
  });

  // ---- artist ----
  const aSongs = $derived(artist ? artistPage(artist)?.tracks ?? [] : []);
  // ---- list ----
  const own = $derived(list?.kind === "playlist" ? list.id : null);
  // A playlist someone else made that I help edit: no rename, delete = leave.
  const joined = $derived(!!own && app.playlist(own)?.collab?.role === "member");
  const album = $derived(list?.kind === "album");
  const has = $derived(songs.length > 0);
  const allDl = $derived(has && songs.every((x) => app.isDownloaded(x)));
  const anyDlBusy = $derived(has && songs.some(isDownloading));
  const allDlOrBusy = $derived(has && songs.every((x) => app.isDownloaded(x) || isDownloading(x)));
  const versions = $derived(own ? (lib().playlist_versions ?? []).filter((v) => v.id === own).slice(0, 10) : []);
  const listKind = $derived(list?.kind === "album" ? list.artist : t("list.kind.playlist"));
  // ---- song ----
  const removable = $derived(m.from && (m.from.list.kind === "playlist" || m.from.list.kind === "recent") ? m.from : null);
  const pickedFrom = $derived(m.tracks?.length && m.from?.list.kind === "playlist" ? m.from.list.id : null);
  const targets = $derived(app.library.playlists.filter((p) => p.id !== own && p.id !== pickedFrom));

  function addTo(id: string) { close(); app.addToPlaylist(id, songs); if (m.tracks?.length) app.stopPicking(); }
  function newPlaylist() { openNameDialog(songs, null); if (m.tracks?.length) app.stopPicking(); }
  function newPlaylistInFolder(folderId: string) {
    app.nameDialog = {
      tracks: [],
      rename: null,
      initial: "",
      onSubmit: async (name: string) => {
        const id = await app.createPlaylist(name, []);
        if (id) await app.movePlaylistToFolder(id, folderId);
      },
    };
  }
  function openList(l: ListKey) { close(); app.openListView(l); }
  function openAddSongs(id: string) {
    app.showQueue = false;
    if (app.view !== "list" || app.openList?.kind !== "playlist" || app.openList.id !== id) {
      app.openListView({ kind: "playlist", id });
    }
    app.addSongs = { id, tab: 0 };
  }

  const sheetArtists = $derived(
    m.artists?.length ? m.artists
    : tr ? splitArtists(artistLine(tr))
    : list?.kind === "album" ? splitArtists(list.artist)
    : [],
  );
  function openPerson(handle: string) {
    close();
    if (compact) phone.npOpen = false;
    app.openProfilePage(handle);
  }
  function openArtist(name: string) {
    close();
    if (compact) phone.npOpen = false;
    app.openArtistPage(name);
  }
  function openAlbum(albumName: string, artistName: string, song: Track) {
    close();
    if (compact) phone.npOpen = false;
    app.openAlbum(albumName, artistName, [], song);
  }
  function ensureNowPlaying() {
    if (app.view !== "now_playing") app.navigate("now_playing");
  }
  function openVideo(song: Track) {
    close();
    const isCurrent = app.player.current && trackKey(app.player.current) === trackKey(song);
    app.videoMode = true;
    if (!isCurrent) void app.play([song], 0);
    if (compact) {
      phone.npOpen = true;
    } else {
      app.lyricsOnly = false;
      app.navigate("now_playing");
    }
  }
</script>

{#snippet playlistBody()}
  <MenuItem icon="plus" label={t("library.playlist.new")} onclick={newPlaylist} />
  <Sep />
  {#if !targets.length}
    <div class="none">
      <span class="n1">{t("ctx.no_playlists")}</span>
      <span class="n2">{t("ctx.no_playlists.sub")}</span>
    </div>
  {/if}
  {#each targets as p (p.id)}
    <button class="pl-row" role="menuitem" onclick={() => addTo(p.id)}>
      <ListCover list={{ kind: "playlist", id: p.id }} size={compact ? 38 : 28} />
      <span class="pl-tx">
        <span class="pl-nm trunc">{p.name}</span>
        <span class="pl-ct trunc">{tf("common.n_songs", { n: p.tracks.length })}</span>
      </span>
    </button>
  {/each}
{/snippet}

{#snippet folderBody(id: string)}
  {@const cur = app.folderOf(id)?.id ?? null}
  <MenuItem icon="folder-plus" label={t("library.folder.new")} onclick={run(() => app.newFolder([id]))} />
  {#if app.library.folders?.length}<Sep />{/if}
  {#each app.library.folders ?? [] as f (f.id)}
    {@const on = cur === f.id}
    <button class="pl-row" role="menuitemradio" aria-checked={on} onclick={run(() => app.movePlaylistToFolder(id, on ? null : f.id))}>
      <FolderCover id={f.id} size={compact ? 38 : 28} />
      <span class="pl-tx">
        <span class="pl-nm trunc">{f.name}</span>
        <span class="pl-ct trunc">{tf(app.folderPlaylists(f.id).length === 1 ? "library.folder.one_playlist" : "library.folder.n_playlists", { n: app.folderPlaylists(f.id).length })}</span>
      </span>
      {@render saveMark(on)}
    </button>
  {/each}
  {#if cur}
    <Sep />
    <MenuItem icon="circle-minus" label={t("ctx.remove_from_folder")} onclick={run(() => app.movePlaylistToFolder(id, null))} />
  {/if}
{/snippet}

{#snippet npBgBody()}
  {@const bgMode = app.npBgMode}
  <button class="sort-row" class:on={bgMode === "cover"} role="menuitemradio" aria-checked={bgMode === "cover"} onclick={run(() => app.setNpBgMode("cover"))}>
    <Icon name="palette" size={compact ? 18 : 15} color={bgMode === "cover" ? "var(--accent)" : "rgba(255,255,255,.7)"} />
    <span class="sort-lb trunc">{t("np.bg.cover")}</span>
    {#if bgMode === "cover"}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
  </button>
  <button class="sort-row" class:on={bgMode === "artist"} role="menuitemradio" aria-checked={bgMode === "artist"} onclick={run(() => app.setNpBgMode("artist"))}>
    <Icon name="image" size={compact ? 18 : 15} color={bgMode === "artist" ? "var(--accent)" : "rgba(255,255,255,.7)"} />
    <span class="sort-lb trunc">{t(compact ? "np.bg.fullcover" : "np.bg.artist")}</span>
    {#if bgMode === "artist"}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
  </button>
  <button class="sort-row" class:on={bgMode === "off"} role="menuitemradio" aria-checked={bgMode === "off"} onclick={run(() => app.setNpBgMode("off"))}>
    <Icon name="ban" size={compact ? 18 : 15} color={bgMode === "off" ? "var(--accent)" : "rgba(255,255,255,.7)"} />
    <span class="sort-lb trunc">{t("np.bg.off")}</span>
    {#if bgMode === "off"}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
  </button>
{/snippet}

{#snippet saveMark(on: boolean)}
  <span class="mark" class:on aria-hidden="true">{#if on}<Icon name="check" size={compact ? 14 : 12} />{/if}</span>
{/snippet}

{#snippet saveBody(song: Track)}
  {@const liked = app.isLiked(song)}
  <div class="save-lbl">{t("ctx.save_to")}</div>
  <div class="save-list" class:save-scroll={!compact} use:fadeEdges={{ top: 10, bottom: 10, minOverflow: 8 }}>
  <button class="pl-row" role="menuitemcheckbox" aria-checked={liked} onclick={() => app.toggleLike(song)}>
    <ListCover list={{ kind: "liked" }} size={compact ? 38 : 28} />
    <span class="pl-tx">
      <span class="pl-nm trunc">{t("library.liked")}</span>
      <span class="pl-ct trunc">{tf("common.n_songs", { n: app.library.liked.length })}</span>
    </span>
    {@render saveMark(liked)}
  </button>
  {#each app.library.playlists as p (p.id)}
    {@const inside = indexInPlaylist(p.id, song) >= 0}
    <button class="pl-row" role="menuitemcheckbox" aria-checked={inside} onclick={() => toggleInPlaylist(p.id, song)}>
      <ListCover list={{ kind: "playlist", id: p.id }} size={compact ? 38 : 28} />
      <span class="pl-tx">
        <span class="pl-nm trunc">{p.name}</span>
        <span class="pl-ct trunc">{tf("common.n_songs", { n: p.tracks.length })}</span>
      </span>
      {@render saveMark(inside)}
    </button>
  {/each}
  </div>
  <Sep />
  <MenuItem icon="plus" label={t("library.playlist.new")} onclick={newPlaylist} />
{/snippet}

{#snippet recommendBody(song: Track)}
  {@const disliked = app.isDislikedTrack(song)}
  <RecommendationReason {song} />
  {#if app.isSnoozed(song)}
    <MenuItem icon="rotate-ccw" label={t("taste.break.resume")} onclick={run(() => app.snoozeTrack(song, 0))} />
  {:else if !disliked}
    {#each [1, 7, 30] as days}
      <MenuItem icon="timer" label={t(`taste.break.${days}`)} onclick={run(() => app.snoozeTrack(song, days))} />
    {/each}
  {/if}
  <MenuItem
    icon={disliked ? "rotate-ccw" : "circle-minus"}
    label={t(disliked ? "taste.ctx.restore_song" : "taste.ctx.dislike_song")}
    onclick={run(() => app.toggleDislikeTrack(song))}
  />
  <Sep />
  {#each [["recommend.more", 1, "thumbs-up"], ["recommend.less", -1, "thumbs-down"], ["recommend.block", -2, "ban"], ["recommend.reset", null, "rotate-ccw"]] as const as [key, pref, icon]}
    <MenuItem {icon} label={t(key)} onclick={run(() => recommendFeedback(song.artist, pref))} />
  {/each}
  {#if removable && removable.list.kind === "recent"}
    {@const from = removable}
    <Sep />
    <MenuItem icon="circle-minus" label={t("ctx.remove_recent")} danger onclick={run(() => removeShown(from.list, from.index))} />
  {/if}
{/snippet}

{#snippet artistsBody(names: string[], avatarSize: number)}
  {#each names as a (a)}
    <button class="art-row" onclick={() => openArtist(a)}>
      <ArtistAvatar name={a} size={avatarSize} />
      <span class="art-nm trunc">{a}</span>
    </button>
  {/each}
{/snippet}

{#snippet peopleBody(people: Person[], avatarSize: number)}
  {#each people as p (p.handle)}
    <button class="art-row" onclick={() => openPerson(p.handle)}>
      <Avatar src={avatarOf(p)} size={avatarSize} />
      <span class="art-nm trunc">@{p.handle}</span>
    </button>
  {/each}
{/snippet}

{#snippet devicesBody(song: Track)}
  <MenuItem icon={thisIcon()} label={thisName()} onclick={run(() => app.download([song]))} />
  {#each (app.downloadDevices as DeviceX[]) as d (d.id)}
    <MenuItem icon={deviceIcon(d)} label={d.offline ? tf("dl_device.row_offline", { name: d.name }) : d.name} onclick={run(() => app.downloadOn(d.id, [song]))} />
  {/each}
{/snippet}

{#snippet moreBody(song: Track)}
  {#if app.isCurrent(song) && (app.view === "list" || app.view === "section") && playlistScroll.hasPlaying && playlistScroll.jump}
    <MenuItem
      icon="locate-fixed"
      color="var(--accent)"
      label={t("list.scroll_to_playing")}
      onenter={() => (moreSub = null)}
      onclick={run(() => {
        if (compact) phone.npOpen = false;
        playlistScroll.jump?.();
      })}
    />
    <Sep />
  {/if}
  {#if !onWeb() && !isDownloading(song)}
    {#if app.isDownloaded(song)}
      <MenuItem icon="trash-2" label={t("ctx.remove_download")} danger onenter={() => (moreSub = null)} onclick={run(() => removeDownloads([song]))} />
    {:else if app.canDownload}
      <MenuItem icon="download" label={t("ctx.download")} onenter={() => (moreSub = null)} onclick={run(() => app.download([song]))} />
    {/if}
    {#if app.downloadDevices.length}
      {#if !compact}
        <div class="sub-wrap" role="none" onmouseenter={(e) => enterMoreSub("devices", e)}>
          <MenuItem icon="smartphone" label={t("dl_device.menu")} sub open={moreSub === "devices"} onenter={() => (moreSub = "devices")} />
        </div>
      {:else}
        <MenuItem icon="smartphone" label={t("dl_device.menu")} sub onclick={() => setSub("devices")} />
      {/if}
    {/if}
  {/if}
  {#if app.account && videoBeta.on && !(compact && m.nowPlaying && app.videoMode)}
    <MenuItem icon="tv" label={t("ctx.watch_video")} onenter={() => (moreSub = null)} onclick={() => openVideo(song)} />
  {/if}
  <Sep />
  <MenuItem icon="arrow-right-left" label={t("ctx.wrong_song")} onenter={() => (moreSub = null)} onclick={run(() => app.openWrongSong(song))} />
  {#if app.isCurrent(song)}
    <MenuItem icon="info" label={t("nerd.title")} color={app.nerdStats ? "var(--accent)" : undefined} onenter={() => (moreSub = null)} onclick={run(() => (app.nerdStats = !app.nerdStats))} />
  {/if}
{/snippet}

{#snippet listMoreBody(k: ListKey)}
  {@const pinned = app.isPinned(k)}
  {#if has}
    {#if app.view === "list" && app.openList && sameList(k, app.openList) && playlistScroll.hasPlaying && playlistScroll.jump}
      <MenuItem icon="locate-fixed" color="var(--accent)" label={t("list.scroll_to_playing")} onenter={() => (moreSub = null)} onclick={run(() => playlistScroll.jump?.())} />
    {/if}
    <MenuItem icon="radio" label={t("ctx.radio")} color={app.isRadioOn(listRadioKey(k)) ? "var(--accent)" : undefined} onenter={() => (moreSub = null)} onclick={run(() => listRadio(k))} />
    {#if !onWeb()}
      {#if allDl}
        <MenuItem icon="trash-2" label={t("ctx.remove_downloads")} danger onenter={() => (moreSub = null)} onclick={run(() => removeDownloads(songs))} />
      {:else if app.canDownload && !allDlOrBusy}
        <MenuItem icon="download" label={t("ctx.download_all")} onenter={() => (moreSub = null)} onclick={run(() => app.download(songs))} />
      {:else if allDlOrBusy}
        <MenuItem icon="x" label={t("ctx.cancel_downloads")} danger onenter={() => (moreSub = null)} onclick={run(() => app.cancelDownloads(songs))} />
      {/if}
    {/if}
    <Sep />
  {/if}
  <MenuItem icon={pinned ? "pin-fill" : "pin"} label={t(pinned ? "ctx.unpin" : "ctx.pin")} onenter={() => (moreSub = null)} onclick={run(() => app.togglePin(k))} />
  <MenuItem icon="list-music" label={t("ctx.open")} onenter={() => (moreSub = null)} onclick={() => openList(k)} />
  {#if k.kind === "album" || k.kind === "artist_liked"}
    {@const a = k.artist}
    {@const listArtists = k.kind === "album" ? splitArtists(a) : [a]}
    {#if listArtists.length > 1 && !compact}
      <div class="sub-wrap" role="none" onmouseenter={(e) => enterMoreSub("artists", e)}>
        <MenuItem icon="user-round" label={t("ctx.artist")} sub open={moreSub === "artists"} onenter={() => (moreSub = "artists")} />
      </div>
    {:else if listArtists.length > 1}
      <MenuItem icon="user-round" label={t("ctx.artist")} sub onclick={() => setSub("artists")} />
    {:else}
      <MenuItem icon="user-round" label={t("ctx.artist")} onenter={() => (moreSub = null)} onclick={() => openArtist(a)} />
    {/if}
  {:else if own}
    {@const id = own}
    {#if app.account || versions.length}<Sep />{/if}
    {#if app.account}
      {#if !compact}
        <div class="sub-wrap" role="none" onmouseenter={(e) => enterMoreSub("storage", e)}>
          <MenuItem icon="hard-drive" label={t("ctx.storage")} sub open={moreSub === "storage"} onenter={() => (moreSub = "storage")} />
        </div>
      {:else}
        <MenuItem icon="hard-drive" label={t("ctx.storage")} sub onclick={() => setSub("storage")} />
      {/if}
    {/if}
    {#if versions.length}
      {#if !compact}
        <div class="sub-wrap" role="none" onmouseenter={(e) => enterMoreSub("versions", e)}>
          <MenuItem icon="history" label={t("ctx.versions")} sub open={moreSub === "versions"} onenter={() => (moreSub = "versions")} />
        </div>
      {:else}
        <MenuItem icon="history" label={t("ctx.versions")} sub onclick={() => setSub("versions")} />
      {/if}
    {/if}
  {/if}
{/snippet}

{#snippet storageBody(id: string)}
  {#each [[0, "playlist.scope.local"], [1, "playlist.scope.account"], [2, "playlist.scope.offline"]] as const as [mode, key]}
    <MenuItem icon="hard-drive" label={t(key)} onclick={run(() => setPlaylistStorage(id, mode))} />
  {/each}
{/snippet}

{#snippet versionsBody()}
  {#each versions as v (v.revision)}
    <MenuItem icon="history" label={tf("playlist.restore_version", { date: v.saved_at })} onclick={run(() => restoreVersion(v.revision))} />
  {/each}
{/snippet}

{#snippet playlistSub()}
  <MenuItem icon="list-music" label={t(list ? "ctx.add_all_playlist" : "ctx.add_playlist")} sub open={!compact && subOpen("playlist")}
    onenter={() => { if (!compact) sub = "playlist"; }} onclick={compact ? () => setSub("playlist") : undefined}>
    {#if !compact && subOpen("playlist")}
      <Flyout {flip}>{@render playlistBody()}</Flyout>
    {/if}
  </MenuItem>
{/snippet}

{#snippet localIconBody(path: string)}
  {@const cur = shortcutOf(path)?.icon ?? "folder"}
  <div class="icon-grid">
    {#each SHORTCUT_ICONS as name (name)}
      <button class="icon-pick" class:on={cur === name} aria-label={name} onclick={run(() => setShortcutIcon(path, name))}>
        <Icon {name} size={compact ? 20 : 17} color={cur === name ? "var(--accent)" : "rgba(255,255,255,.8)"} />
      </button>
    {/each}
  </div>
{/snippet}

{#snippet localFolderBody(path: string)}
  {@const cur = shortcutOf(path)?.folder ?? null}
  <MenuItem icon="folder-plus" label={t("library.folder.new")} onclick={run(() => newLibraryFolder(path))} />
  {#if app.library.folders?.length}<Sep />{/if}
  {#each app.library.folders ?? [] as f (f.id)}
    {@const on = cur === f.id}
    <button class="pl-row" role="menuitemradio" aria-checked={on} onclick={run(() => setShortcutFolder(path, on ? null : f.id))}>
      <FolderCover id={f.id} size={compact ? 38 : 28} />
      <span class="pl-tx"><span class="pl-nm trunc">{f.name}</span></span>
      {@render saveMark(on)}
    </button>
  {/each}
  {#if cur}
    <Sep />
    <MenuItem icon="circle-minus" label={t("ctx.remove_from_folder")} onclick={run(() => setShortcutFolder(path, null))} />
  {/if}
{/snippet}

{#snippet libSortBody(lc: LibraryCtx)}
  {#each [
    ["default", "pin", "library.sort.default"],
    ["name", "arrow-up-down", "library.sort.name"],
    ["songs", "list-music", "library.sort.songs"],
  ] as const as [val, icon, key]}
    {@const on = lc.sort === val}
    <button class="sort-row" class:on role="menuitemradio" aria-checked={on} onclick={run(() => lc.onSort?.(val))}>
      <Icon name={icon} size={compact ? 18 : 15} color={on ? "var(--accent)" : "rgba(255,255,255,.7)"} />
      <span class="sort-lb trunc">{t(key)}</span>
      {#if on}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
    </button>
  {/each}
{/snippet}

{#snippet header()}
  {#if m.pluginPart}
    <div class="ah trunc">{m.pluginPart.label}</div>
  {:else if rule}
    <div class="hd">
      <ListCover list={{ kind: "smart", id: rule.id, cover: rule.cover }} size={compact ? 42 : 36} />
      <div class="ht">
        <span class="t1 trunc">{rule.name}</span>
        <span class="t2 trunc">{t("smart.playlist")}</span>
      </div>
    </div>
  {:else if artist}
    <div class="ah trunc">{artist}</div>
  {:else if m.localPage}
    <div class="ah trunc">{t("local.title")}</div>
  {:else if localDir}
    <div class="hd">
      <span class="lhd"><Icon name={localSc?.icon ?? "folder"} size={compact ? 20 : 17} color="var(--dim)" /></span>
      <div class="ht">
        <span class="t1 trunc">{localSc ? shortcutName(localSc) : displayName(localDir)}</span>
        <span class="t2 trunc">{t("local.title")}</span>
      </div>
    </div>
  {:else if fold}
    {@const n = app.folderPlaylists(fold.id).length}
    <div class="hd">
      <FolderCover id={fold.id} size={compact ? 42 : 36} />
      <div class="ht">
        <span class="t1 trunc">{fold.name}</span>
        <span class="t2 trunc">{t("list.kind.folder")} · {tf(n === 1 ? "library.folder.one_playlist" : "library.folder.n_playlists", { n })}</span>
      </div>
    </div>
  {:else if libCtx}
    <div class="ah trunc">{t("nav.library")}</div>
  {:else if qCtx}
    <div class="ah trunc">{t("queue.title")}</div>
  {:else if npCtx && !tr}
    <div class="ah trunc">{t("nav.now_playing")}</div>
  {:else if list}
    <div class="hd">
      <ListCover {list} size={compact ? 42 : 36} />
      <div class="ht">
        <span class="t1 trunc">{app.listTitle(list)}</span>
        <span class="t2 trunc">{listKind}</span>
      </div>
    </div>
  {:else if tr}
    <div class="hd">
      <Cover track={tr} size={compact ? 42 : 36} radius={5} />
      <div class="ht">
        <span class="t1 trunc">{tr.title}</span>
        <span class="t2 trunc" use:watchArtists={tr}>{artistLine(tr)}</span>
      </div>
    </div>
  {/if}
{/snippet}

<!-- Entries running plugins add to this kind of menu (manifest "menus"). -->
{#snippet pluginItems(kind: PluginMenuEntry["menu"], target: MenuTarget)}
  {@const entries = pluginMenu(kind)}
  {#if entries.length}
    <Sep />
    {#each entries as e (e.plugin + ":" + e.id)}
      <MenuItem icon="puzzle" label={e.label} onenter={closesSub} onclick={run(() => runMenu(e, target))} />
    {/each}
  {/if}
{/snippet}

<!-- A part a plugin added (sidebar entry, title bar button, search row):
     hide it, show its other hidden parts again, open the plugin in Settings. -->
{#snippet pluginPartItems(pp: NonNullable<typeof m.pluginPart>)}
  <MenuItem icon="eye-off" label={t("ctx.hide")} onclick={run(() => hidePart(pp.plugin, pp.part))} />
  {#each hiddenPartsOf(pp.plugin).filter((p) => p !== pp.part) as part (part)}
    <MenuItem icon="eye" label={showPartLabel(pp.plugin, part)} onclick={run(() => showPart(pp.plugin, part))} />
  {/each}
  <Sep />
  <MenuItem icon="puzzle" label={t("ctx.plugin_settings")} onclick={run(() => openPluginDetail(pp.plugin))} />
{/snippet}

{#snippet rootItems()}
  {#if m.pluginPart}
    {@render pluginPartItems(m.pluginPart)}
  {:else if rule}
    {@const selected = rule}
    <MenuItem icon="sparkles" label={t("ctx.open")} onclick={run(() => openRule(selected))} />
    <MenuItem icon="pencil" label={t("list.edit")} onclick={run(() => editRule(selected))} />
  {:else if libCtx}
    {@const lc = libCtx}
    {#if fold}
      {@const fid = fold.id}
      {#if has}
        <MenuItem icon="play" label={t("ctx.play")} onenter={closesSub} onclick={run(() => app.play(songs, 0, fold.name))} />
        <MenuItem icon="shuffle" label={t("ctx.shuffle")} onenter={closesSub} onclick={run(() => playShuffled(songs, fold.name))} />
        <MenuItem icon="list-plus" label={t("ctx.queue")} onenter={closesSub} onclick={run(() => queueAll(songs))} />
        <Sep />
      {/if}
      <MenuItem icon="plus" label={t("library.playlist.new")} onenter={closesSub} onclick={run(() => newPlaylistInFolder(fid))} />
      {#if lc.onSort || lc.onFilter}
        <Sep />
        {#if lc.onSort}
          <MenuItem icon="arrow-up-down" label={t("sort.title")} sub open={!compact && subOpen("sort")}
            onenter={() => { if (!compact) sub = "sort"; }} onclick={compact ? () => setSub("sort") : undefined}>
            {#if !compact && subOpen("sort")}<Flyout {flip}>{@render libSortBody(lc)}</Flyout>{/if}
          </MenuItem>
        {/if}
        {#if lc.onFilter}
          <MenuItem icon="search" label={t("library.search")} onenter={closesSub} onclick={run(() => lc.onFilter?.())} />
        {/if}
      {/if}
      <Sep />
      <MenuItem icon="pencil" label={t("library.folder.rename")} onenter={closesSub} onclick={run(() => app.renameFolderDialog(fid))} />
      <MenuItem icon="trash-2" label={t("library.folder.delete")} danger onenter={closesSub} onclick={run(() => app.deleteFolder(fid))} />
    {:else}
      <MenuItem icon="plus" label={t("library.playlist.new")} onenter={closesSub} onclick={() => openNameDialog([], null)} />
      <MenuItem icon="folder-plus" label={t("library.folder.new")} onenter={closesSub} onclick={run(() => app.newFolder())} />
      {#if lc.onSort || lc.onFilter}
        <Sep />
        {#if lc.onSort}
          <MenuItem icon="arrow-up-down" label={t("sort.title")} sub open={!compact && subOpen("sort")}
            onenter={() => { if (!compact) sub = "sort"; }} onclick={compact ? () => setSub("sort") : undefined}>
            {#if !compact && subOpen("sort")}<Flyout {flip}>{@render libSortBody(lc)}</Flyout>{/if}
          </MenuItem>
        {/if}
        {#if lc.onFilter}
          <MenuItem icon="search" label={t("library.search")} onenter={closesSub} onclick={run(() => lc.onFilter?.())} />
        {/if}
      {/if}
      <Sep />
      {#if app.platform !== "ios" && !onWeb()}
        <MenuItem icon="hard-drive" label={t("local.title")} onenter={closesSub} onclick={run(() => app.navigate("local"))} />
      {/if}
      {#if !onWeb()}
        <MenuItem icon="arrow-right-left" label={t("library.migrate")} onenter={closesSub} onclick={run(() => app.openSettings("migrate"))} />
      {/if}
      <MenuItem icon="sparkles" label={t("taste.title")} onenter={closesSub} onclick={run(() => app.navigate("taste"))} />
      {#if adv.on}
        <MenuItem icon="chart-column" label={t("stats.title")} onenter={closesSub} onclick={run(() => app.navigate("stats"))} />
      {/if}
    {/if}
  {:else if npCtx}
    {@const isSplit = app.view === "now_playing" && !app.zen && !app.lyricsOnly && !app.videoMode}
    {@const isLyricsOnly = app.view === "now_playing" && !app.zen && app.lyricsOnly && !app.videoMode}
    {@const isVideo = app.view === "now_playing" && !app.zen && app.videoMode}
    {@const isZen = app.view === "now_playing" && app.zen}
    {@const bgMode = app.npBgMode}
    <button class="sort-row" class:on={isSplit} role="menuitemradio" aria-checked={isSplit} onpointerenter={closesSub}
      onclick={run(() => { app.zen = false; app.videoMode = false; app.lyricsOnly = false; ensureNowPlaying(); })}>
      <Icon name={app.showLyrics ? "layout-split" : "music-2"} size={compact ? 18 : 15} color={isSplit ? "var(--accent)" : "rgba(255,255,255,.7)"} />
      <span class="sort-lb trunc">{t(app.showLyrics ? "np.mode.split" : "np.mode.song")}</span>
      {#if isSplit}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
    </button>
    {#if app.showLyrics}
      <button class="sort-row" class:on={isLyricsOnly} role="menuitemradio" aria-checked={isLyricsOnly} onpointerenter={closesSub}
        onclick={run(() => { app.zen = false; app.videoMode = false; app.lyricsOnly = true; ensureNowPlaying(); })}>
        <Icon name="text-center" size={compact ? 18 : 15} color={isLyricsOnly ? "var(--accent)" : "rgba(255,255,255,.7)"} />
        <span class="sort-lb trunc">{t("np.mode.lyrics")}</span>
        {#if isLyricsOnly}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
      </button>
    {/if}
    {#if app.account && videoBeta.on}
      <button class="sort-row" class:on={isVideo} role="menuitemradio" aria-checked={isVideo} onpointerenter={closesSub}
        onclick={run(() => { app.zen = false; app.lyricsOnly = false; app.videoMode = true; ensureNowPlaying(); })}>
        <Icon name="tv" size={compact ? 18 : 15} color={isVideo ? "var(--accent)" : "rgba(255,255,255,.7)"} />
        <span class="sort-lb trunc">{t("np.mode.video")}</span>
        {#if isVideo}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
      </button>
    {/if}
    <button class="sort-row" class:on={isZen} role="menuitemradio" aria-checked={isZen} onpointerenter={closesSub}
      onclick={run(() => {
        if (isZen) { app.zen = false; }
        else { app.videoMode = false; app.zen = true; ensureNowPlaying(); }
      })}>
      <Icon name="maximize-2" size={compact ? 18 : 15} color={isZen ? "var(--accent)" : "rgba(255,255,255,.7)"} />
      <span class="sort-lb trunc">{t(isZen ? "np.zen.exit" : "np.zen")}</span>
      {#if isZen}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
    </button>
    <Sep />
    <MenuItem icon="timer" label={t("tip.timer")} color={app.sleep != null ? "var(--accent)" : undefined} sub open={!compact && subOpen("sleep")}
      onenter={() => { if (!compact) sub = "sleep"; }} onclick={compact ? () => setSub("sleep") : undefined}>
      {#if !compact && subOpen("sleep")}<Flyout {flip}><SleepBody onpick={close} /></Flyout>{/if}
    </MenuItem>
    <MenuItem icon="eye-off" label={t("private.title")} color={app.privateListen != null ? "var(--accent)" : undefined} sub open={!compact && subOpen("private")}
      onenter={() => { if (!compact) sub = "private"; }} onclick={compact ? () => setSub("private") : undefined}>
      {#if !compact && subOpen("private")}<Flyout {flip}><PrivateBody onpick={close} /></Flyout>{/if}
    </MenuItem>
    <button class="sort-row" class:on={app.showQueue} role="menuitemcheckbox" aria-checked={app.showQueue} onpointerenter={closesSub}
      onclick={run(() => { app.showQueue = !app.showQueue; if (app.showQueue) { app.showDevices = false; app.jamOpen = false; app.addSongs = null; } })}>
      <Icon name="list-music" size={compact ? 18 : 15} color={app.showQueue ? "var(--accent)" : "rgba(255,255,255,.7)"} />
      <span class="sort-lb trunc">{t("np.open_queue")}</span>
      {#if app.showQueue}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
    </button>
    {#if !compact}
      <button class="sort-row" class:on={app.miniShown} role="menuitemcheckbox" aria-checked={app.miniShown} onpointerenter={closesSub}
        onclick={run(() => { if (onWeb()) toggleWebMini(app); else app.miniShown = !app.miniShown; })}>
        <Icon name="picture-in-picture-2" size={15} color={app.miniShown ? "var(--accent)" : "rgba(255,255,255,.7)"} />
        <span class="sort-lb trunc">{t("tip.picture-in-picture-2")}</span>
        {#if app.miniShown}<Icon name="check" size={14} color="var(--accent)" />{/if}
      </button>
    {/if}
    <MenuItem icon={bgMode === "artist" ? "image" : "palette"} label={t("np.bg.title")} color={bgMode !== "off" ? "var(--accent)" : undefined} sub open={!compact && subOpen("npbg")}
      onenter={() => { if (!compact) sub = "npbg"; }} onclick={compact ? () => setSub("npbg") : undefined}>
      {#if !compact && subOpen("npbg")}
        <Flyout {flip}>{@render npBgBody()}</Flyout>
      {/if}
    </MenuItem>
    {#if tr}
      {@const song = tr}
      <Sep />
      {@render playlistSub()}
      <MenuItem icon={app.compact ? "share-2" : "link-2"} label={t(app.compact ? "share.title" : "ctx.copy_link")} onenter={closesSub} onclick={run(() => app.share({ track: song }))} />
      <MenuItem icon="arrow-right-left" label={t("ctx.wrong_song")} onenter={closesSub} onclick={run(() => app.openWrongSong(song))} />
      <MenuItem icon="info" label={t("nerd.title")} color={app.nerdStats ? "var(--accent)" : undefined} onenter={closesSub} onclick={run(() => (app.nerdStats = !app.nerdStats))} />
    {/if}
  {:else if qCtx}
    {@const q = qCtx}
    {#if q.canSave}
      <MenuItem icon="list-plus" label={t("queue.save_playlist")} onenter={closesSub} onclick={run(() => q.onSave())} />
      <Sep />
    {/if}
    <button class="sort-row" class:on={app.player.shuffle} role="menuitemcheckbox" aria-checked={app.player.shuffle} onpointerenter={closesSub}
      onclick={run(() => app.toggleShuffle())}>
      <Icon name="shuffle" size={compact ? 18 : 15} color={app.player.shuffle ? "var(--accent)" : "rgba(255,255,255,.7)"} />
      <span class="sort-lb trunc">{t("tip.shuffle")}</span>
      {#if app.player.shuffle}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
    </button>
    <button class="sort-row" class:on={q.radioOn} role="menuitemcheckbox" aria-checked={q.radioOn} onpointerenter={closesSub}
      onclick={run(() => q.onToggleRadio())}>
      <Icon name="radio" size={compact ? 18 : 15} color={q.radioOn ? "var(--accent)" : "rgba(255,255,255,.7)"} />
      <span class="sort-lb trunc">{t("queue.radio")}</span>
      {#if q.radioOn}<Icon name="check" size={compact ? 16 : 14} color="var(--accent)" />{/if}
    </button>
    {#if q.canClear}
      <Sep />
      <MenuItem icon="trash-2" label={t("queue.clear")} danger onenter={closesSub} onclick={run(() => q.onClear())} />
    {/if}
  {:else if m.save && tr}
    {@render saveBody(tr)}
  {:else if artist}
    {#if aSongs.length}
      <MenuItem icon="list-plus" label={t("ctx.queue")} onenter={closesSub} onclick={run(() => queueAll(aSongs))} />
      <MenuItem icon="list-start" label={t("ctx.play_next")} onenter={closesSub} onclick={run(() => playNextAll(aSongs))} />
    {/if}
    <MenuItem icon="radio" label={t("ctx.artist_radio")} color={app.isRadioOn(artistRadioKey(artist)) ? "var(--accent)" : undefined} onenter={closesSub} onclick={run(() => artistRadio(artist))} />
    <MenuItem icon="user-round" label={t(app.follows(artist) ? "artist.unfollow" : "artist.follow")} onenter={closesSub} onclick={run(() => app.toggleFollow(artist))} />
    <MenuItem icon={app.compact ? "share-2" : "link-2"} label={t(app.compact ? "share.title" : "ctx.copy_link")} onenter={closesSub} onclick={run(() => copyArtistLink(artist))} />
    <Sep />
    {#if isHiddenArtist(artist)}
      <MenuItem icon="eye" label={t("ctx.show_artist")} onenter={closesSub} onclick={run(() => toggleHiddenArtist(artist))} />
    {:else}
      <MenuItem icon="ban" label={t("ctx.hide_artist")} danger onenter={closesSub} onclick={run(() => toggleHiddenArtist(artist))} />
    {/if}
    {@render pluginItems("artist", { artist })}
  {:else if localDir}
    {@const path = localDir}
    <MenuItem icon="play" label={t("ctx.play")} onenter={closesSub} onclick={run(() => playFolder(path, false, false))} />
    <MenuItem icon="shuffle" label={t("ctx.shuffle")} onenter={closesSub} onclick={run(() => playFolder(path, true, false))} />
    <MenuItem icon="list-music" label={t("local.play_deep")} onenter={closesSub} onclick={run(() => playFolder(path, false, true))} />
    <Sep />
    {#if !(app.view === "local" && localPage.dir === path)}
      <MenuItem icon="folder-open" label={t("ctx.open")} onenter={closesSub} onclick={run(() => openShortcut(path))} />
    {/if}
    {#if localSc}
      <MenuItem icon="library" label={t("local.lib.remove")} onenter={closesSub} onclick={run(() => removeShortcut(path))} />
    {:else}
      <MenuItem icon="library" label={t("local.lib.add")} onenter={closesSub} onclick={run(() => addShortcut(path))} />
    {/if}
    <MenuItem icon={localSc?.pinned ? "pin-fill" : "pin"} label={t(localSc?.pinned ? "ctx.unpin" : "ctx.pin")} onenter={closesSub} onclick={run(() => togglePinShortcut(path))} />
    <MenuItem icon="pencil" label={t("local.lib.rename")} onenter={closesSub} onclick={run(() => renameShortcut(path))} />
    <MenuItem icon="palette" label={t("local.lib.icon")} sub open={!compact && subOpen("local_icon")}
      onenter={() => { if (!compact) sub = "local_icon"; }} onclick={compact ? () => setSub("local_icon") : undefined}>
      {#if !compact && subOpen("local_icon")}<Flyout {flip}>{@render localIconBody(path)}</Flyout>{/if}
    </MenuItem>
    <MenuItem icon="folder" label={t("ctx.move_to_folder")} sub open={!compact && subOpen("local_folder")}
      onenter={() => { if (!compact) sub = "local_folder"; }} onclick={compact ? () => setSub("local_folder") : undefined}>
      {#if !compact && subOpen("local_folder")}<Flyout {flip}>{@render localFolderBody(path)}</Flyout>{/if}
    </MenuItem>
  {:else if m.localPage}
    <MenuItem icon="folder-plus" label={t("local.add")} onenter={closesSub} onclick={run(() => addLocalFolder())} />
    <MenuItem icon="folder" label={t("library.folder.new")} onenter={closesSub} onclick={run(() => newLibraryFolder())} />
    <MenuItem icon="refresh-cw" label={t("local.rescan")} onenter={closesSub} onclick={run(() => rescanLocal())} />
  {:else if fold}
    {@const fid = fold.id}
    {#if has}
      <MenuItem icon="play" label={t("ctx.play")} onenter={closesSub} onclick={run(() => app.play(songs, 0, fold.name))} />
      <MenuItem icon="shuffle" label={t("ctx.shuffle")} onenter={closesSub} onclick={run(() => playShuffled(songs, fold.name))} />
      <MenuItem icon="list-plus" label={t("ctx.queue")} onenter={closesSub} onclick={run(() => queueAll(songs))} />
      <Sep />
    {/if}
    {#if !(app.view === "library" && app.libraryFolder === fid)}
      <MenuItem icon="folder-open" label={t("ctx.open")} onenter={closesSub} onclick={run(() => { if (app.view !== "library") app.navigate("library"); app.libraryFolder = fid; })} />
    {/if}
    <MenuItem icon="pencil" label={t("library.folder.rename")} onenter={closesSub} onclick={run(() => app.renameFolderDialog(fid))} />
    <Sep />
    <MenuItem icon="trash-2" label={t("library.folder.delete")} danger onenter={closesSub} onclick={run(() => app.deleteFolder(fid))} />
  {:else if list}
    {#if has}
      <MenuItem icon="play" label={t("ctx.play")} onenter={closesSub} onclick={run(() => app.play(songs, 0, contextOf(list)))} />
      <MenuItem icon="shuffle" label={t("ctx.shuffle")} onenter={closesSub} onclick={run(() => playShuffled(songs, contextOf(list)))} />
      <MenuItem icon="list-plus" label={t("ctx.queue")} onenter={closesSub} onclick={run(() => queueAll(songs))} />
      <Sep />
    {/if}
    {#if album}
      {@const saved = app.isSavedAlbum(list)}
      <MenuItem icon={saved ? "heart-fill" : "heart"} color={saved ? "var(--accent)" : undefined} label={t(saved ? "ctx.unsave" : "ctx.save")} onenter={closesSub} onclick={run(() => app.toggleSaveAlbum(list))} />
    {/if}
    {#if has}{@render playlistSub()}{/if}
    {#if has}<MenuItem icon={app.compact ? "share-2" : "link-2"} label={t("ctx.share_list")} onenter={closesSub} onclick={run(() => shareList(list))} />{/if}
    {#if own && app.account && !app.playlist(own)?.local_only}
      {@const id = own}
      <MenuItem icon="users" label={t(joined ? "collab.people_tip" : "collab.invite")} onenter={closesSub} onclick={run(() => openInvite(id))} />
    {/if}
    {#if own}
      {@const id = own}
      <MenuItem icon="circle-plus" label={t("add.title")} onenter={closesSub} onclick={run(() => openAddSongs(id))} />
      {#if !joined}<MenuItem icon="pencil" label={t("list.edit")} onenter={closesSub} onclick={() => openNameDialog([], id)} />{/if}
      <MenuItem icon="folder" label={t("ctx.move_to_folder")} sub open={!compact && subOpen("folder")}
        onenter={() => { if (!compact) sub = "folder"; }} onclick={compact ? () => setSub("folder") : undefined}>
        {#if !compact && subOpen("folder")}<Flyout {flip}>{@render folderBody(id)}</Flyout>{/if}
      </MenuItem>
    {/if}
    {#if album || has || own}<Sep />{/if}
    {#if !onWeb() && anyDlBusy}
      <MenuItem icon="x" label={t("ctx.cancel_downloads")} danger onenter={closesSub} onclick={run(() => app.cancelDownloads(songs))} />
    {/if}
    {#if !has && list.kind !== "album" && list.kind !== "artist_liked" && !(own && (app.account || versions.length))}
      <!-- Only pin + open would be left: a "More" with two rows is not worth the extra step. -->
      {@const pinned = app.isPinned(list)}
      <MenuItem icon={pinned ? "pin-fill" : "pin"} label={t(pinned ? "ctx.unpin" : "ctx.pin")} onenter={closesSub} onclick={run(() => app.togglePin(list))} />
      <MenuItem icon="list-music" label={t("ctx.open")} onenter={closesSub} onclick={() => openList(list)} />
    {:else}
    <MenuItem icon="ellipsis" label={t("ctx.more")} sub open={!compact && subOpen("more")}
      onenter={() => { if (!compact) { sub = "more"; moreSub = null; } }} onclick={compact ? () => setSub("more") : undefined}>
      {#if !compact && subOpen("more")}
        {@const listArtists = list.kind === "album" ? splitArtists(list.artist) : []}
        <Flyout {flip}>
          {@render listMoreBody(list)}
          {#snippet aside()}
            {#if moreSub === "artists" && listArtists.length > 1}
              <Flyout flip={nestedFlip} top={moreSubTop}>{@render artistsBody(listArtists, 24)}</Flyout>
            {:else if moreSub === "storage" && own}
              <Flyout flip={nestedFlip} top={moreSubTop}>{@render storageBody(own)}</Flyout>
            {:else if moreSub === "versions" && versions.length}
              <Flyout flip={nestedFlip} top={moreSubTop}>{@render versionsBody()}</Flyout>
            {/if}
          {/snippet}
        </Flyout>
      {/if}
    </MenuItem>
    {/if}
    {#if own}{@render pluginItems("playlist", { playlist: { id: own, name: app.listTitle(list) } })}{/if}
    {#if list.kind === "album"}{@render pluginItems("album", { album: { title: list.title, artist: list.artist } })}{/if}
    {#if m.release}
      {@const rel = m.release}
      <Sep />
      <MenuItem icon="eye-off" label={t("ctx.hide")} onenter={closesSub} onclick={run(() => dismissNotification(releaseNotifId(rel.artist, rel.title)))} />
    {/if}
    {#if own}
      {@const id = own}
      <Sep />
      {#if joined}
        <MenuItem icon="log-out" label={t("collab.leave")} danger onenter={closesSub} onclick={run(() => openInvite(id))} />
      {:else}
        <MenuItem icon="trash-2" label={t("list.delete")} danger onenter={closesSub} onclick={run(() => deletePlaylist(id))} />
      {/if}
    {/if}
  {:else if tr}
    {@const song = tr}
    {@const liked = app.isLiked(song)}
    {@const songArtists = splitArtists(artistLine(song))}
    <!-- Play first, then keep (like, playlist), then go (artist, album,
         radio); the rarely used ones live under "More". -->
    <MenuItem icon="play" label={t("ctx.play")} onenter={closesSub} onclick={run(() => app.play([song], 0))} />
    <MenuItem icon="list-start" label={t("ctx.play_next")} onenter={closesSub} onclick={run(() => app.queueAdd([song], true))} />
    <MenuItem icon="list-plus" label={t("ctx.queue")} onenter={closesSub} onclick={run(() => app.queueAdd([song], false))} />
    <Sep />
    <MenuItem icon={liked ? "heart-fill" : "heart"} color={liked ? "var(--accent)" : undefined} label={t(liked ? "ctx.unlike" : "ctx.like")} onenter={closesSub} onclick={run(() => app.toggleLike(song))} />
    {@render playlistSub()}
    {#if removable && removable.list.kind === "playlist"}
      {@const from = removable}
      <MenuItem icon="circle-minus" label={t("ctx.remove")} danger onenter={closesSub} onclick={run(() => removeShown(from.list, from.index))} />
    {/if}
    {#if m.queueIndex != null}
      {@const qi = m.queueIndex}
      <MenuItem icon="circle-minus" label={t("queue.remove")} danger onenter={closesSub} onclick={run(() => app.queueRemove(qi))} />
    {/if}
    <Sep />
    {#if songArtists.length > 1}
      <MenuItem icon="user-round" label={t("ctx.artist")} sub open={!compact && subOpen("artists")}
        onenter={() => { if (!compact) sub = "artists"; }} onclick={compact ? () => setSub("artists") : undefined}>
        {#if !compact && subOpen("artists")}<Flyout {flip}>{@render artistsBody(songArtists, 24)}</Flyout>{/if}
      </MenuItem>
    {:else}
      <MenuItem icon="user-round" label={t("ctx.artist")} onenter={closesSub} onclick={() => openArtist(songArtists[0] ?? song.artist)} />
    {/if}
    {#if song.album?.trim()}
      <MenuItem icon="disc-3" label={t("ctx.album")} onenter={closesSub} onclick={() => openAlbum(song.album!, song.artist, song)} />
    {/if}
    <MenuItem icon="radio" label={t("ctx.radio")} color={app.isRadioOn(songRadioKey(song)) ? "var(--accent)" : undefined} onenter={closesSub} onclick={run(() => songRadio(song))} />
    <MenuItem icon={app.compact ? "share-2" : "link-2"} label={t(app.compact ? "share.title" : "ctx.copy_link")} onenter={closesSub} onclick={run(() => app.share({ track: song }))} />
    {#if compact && m.nowPlaying && app.videoMode}
      <MenuItem icon="search" label={t("video.switch")} onenter={closesSub} onclick={run(() => (phone.videoPickerOpen = true))} />
      <MenuItem icon="music-2" label={t("video.back_to_song")} onenter={closesSub} onclick={run(() => { app.videoMode = false; phone.videoPickerOpen = false; })} />
    {/if}
    {#if !onWeb() && isDownloading(song)}
      <MenuItem icon="x" label={t("ctx.cancel_download")} danger onenter={closesSub} onclick={run(() => app.cancelDownloads([song]))} />
    {/if}
    {@render pluginItems("song", { song })}
    <Sep />
    <MenuItem icon="sliders-horizontal" label={t("ctx.recommend")} sub open={!compact && subOpen("recommend")}
      onenter={() => { if (!compact) sub = "recommend"; }} onclick={compact ? () => setSub("recommend") : undefined}>
      {#if !compact && subOpen("recommend")}<Flyout {flip}>{@render recommendBody(song)}</Flyout>{/if}
    </MenuItem>
    <MenuItem icon="ellipsis" label={t("ctx.more")} sub open={!compact && subOpen("more")}
      onenter={() => { if (!compact) { sub = "more"; moreSub = null; } }} onclick={compact ? () => setSub("more") : undefined}>
      {#if !compact && subOpen("more")}
        <Flyout {flip}>
          {@render moreBody(song)}
          {#snippet aside()}
            {#if moreSub === "devices" && app.downloadDevices.length}
              <Flyout flip={nestedFlip} top={moreSubTop}>{@render devicesBody(song)}</Flyout>
            {/if}
          {/snippet}
        </Flyout>
      {/if}
    </MenuItem>
  {/if}

  {#if compact && m.nowPlaying && !m.save}
    {@const lyricLine = app.config.ui.np_lyric_line !== false}
    {@const bgMode = app.npBgMode}
    <Sep />
    {#if !app.videoMode}
      {#if app.player.loop_a != null}
        <MenuItem icon="x" label={t("sp.keys.loop_clear")} onenter={closesSub} onclick={run(() => app.clearLoop())} />
      {:else}
        <MenuItem icon="repeat" label={t("loop.start")} onenter={closesSub} onclick={run(() => app.setLoop(app.position, null))} />
      {/if}
    {/if}
    <MenuItem icon={bgMode === "artist" ? "image" : "palette"} label={t("np.bg.title")} sub onclick={() => setSub("npbg")} />
    <button
      class="sw-row"
      role="switch" use:dragThumb
      aria-checked={lyricLine}
      onclick={() => app.setConfig((c) => { c.ui.np_lyric_line = !(c.ui.np_lyric_line !== false); })}
    >
      <Icon name="mic-vocal" size={18} color="rgba(255,255,255,.7)" />
      <span class="sw-lb trunc">{t("ctx.lyric_line")}</span>
      <span class="sw-tog" data-switch-track use:rustWidget={() => ({ kind: "toggle", value: lyricLine, disabled: false })} class:on={lyricLine} aria-hidden="true"><span class="sw-knob"></span></span>
    </button>
  {/if}

  {#if m.sidebar && !m.save}
    {@const sid = m.sidebar}
    {#if artist || list || tr}<Sep />{/if}
    <!-- Pinned lists stay in the sidebar until unpinned (hiding does nothing for them). -->
    {#if list && app.isPinned(list)}
      <MenuItem icon="pin-fill" label={t("ctx.unpin_sidebar")} onenter={closesSub} onclick={run(() => app.togglePin(list))} />
    {:else}
      {#if list}<MenuItem icon="pin" label={t("ctx.pin_sidebar")} onenter={closesSub} onclick={run(() => app.togglePin(list))} />{/if}
      <MenuItem icon="eye-off" label={t("ctx.hide_sidebar")} onenter={closesSub} onclick={run(() => hideSidebar(sid))} />
    {/if}
  {/if}
{/snippet}

<svelte:window bind:innerHeight={vh} />

{#if compact}
  <div class="bs-dim" transition:scrim|global={{ duration: 180 }} onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")} onpointerdown={() => { eatTap(); close(); }} oncontextmenu={(e) => e.preventDefault()} role="presentation">
    <div class="bs-panel" use:liquid={"panel"} bind:this={panelEl} class:loading={!ready} data-part="menu" style:--bs-body-max="{bodyMax}px" style:transform="translateY({pull}px)" class:settle={pull === 0} class:dragging={pull > 0} in:sheetIn|global={{ duration: 340 }} out:sheetOut|global={{ duration: 210 }} onintroend={() => requestAnimationFrame(() => void reveal())} onpointerdown={(e) => e.stopPropagation()} role="dialog" tabindex="-1">
      <div class="bs-grab" bind:this={grabEl} use:drag={{ axis: "y", move: (_, dy) => (pull = Math.max(0, dy)), end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}>
        <span class="hdl"></span>
        {#if ready}
        <div class="bs-stage">
          {#key sub ?? "root"}
            <div
              class="bs-slot"
              class:appear
              in:fly|local={{ x: subDir * 36, duration: subDir ? 220 : 0, easing: cubicOut }}
              out:fly|local={{ x: -subDir * 24, duration: subDir ? 150 : 0, easing: cubicOut }}
              onoutrostart={(e) => (e.currentTarget as HTMLElement).classList.add("leaving")}
            >
              {#if sub === "artists" && directArtists}
                <div class="bs-title">{t("library.artists")}</div>
              {:else if sub === "people" && m.people?.length}
                <div class="bs-title">{t("collab.people_tip")}</div>
              {:else if sub === "playlist" && directArtists}
                <div class="bs-title">{t("pick.playlist")} · {tf("pick.n", { n: songs.length })}</div>
              {:else if sub}
                <button class="bs-back" onclick={() => setSub(((sub === "artists" || sub === "storage" || sub === "versions") && list) || (sub === "devices" && tr) ? "more" : null, -1)}>
                  <span class="bs-bk-ic"><Icon name="chevron-left" size={20} color="rgba(255,255,255,.85)" /></span>
                  <span class="ht">
                    <span class="t1 trunc">{subTitle}</span>
                    {#if subContext}<span class="t2 trunc">{subContext}</span>{/if}
                  </span>
                </button>
              {:else if artist || list || tr || fold || rule || m.pluginPart || libCtx || npCtx || qCtx}
                <div class="bs-hd">{@render header()}</div>
              {/if}
            </div>
          {/key}
        </div>
        {/if}
      </div>
      <div
        class="bs-stage bs-body"
        bind:this={bodyEl}
        style:height={bodyH}
        ontransitionend={(e) => { if (e.target === bodyEl && e.propertyName === "height") bodyH = undefined; }}
      >
        {#if !ready}
          <div class="bs-slot bs-wait" aria-busy="true"><span class="bs-spin" aria-hidden="true"></span></div>
        {:else}
        {#key sub ?? "root"}
          <div
            class="bs-slot bs-list scroll"
            class:appear
            use:fadeEdges={{ top: 12, bottom: 12, minOverflow: 8 }}
            use:drag={{ axis: "y", onlyAtTop: () => (bodyEl?.querySelector<HTMLElement>(".bs-slot:not(.leaving)")?.scrollTop ?? 0) <= 0, move: (_, dy) => (pull = Math.max(0, dy)), end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}
            in:fly|local={{ x: subDir * 40, duration: subDir ? 220 : 0, easing: cubicOut }}
            out:fly|local={{ x: -subDir * 28, duration: subDir ? 150 : 0, easing: cubicOut }}
            onoutrostart={(e) => (e.currentTarget as HTMLElement).classList.add("leaving")}
          >
            {#if sub === "playlist"}{@render playlistBody()}
            {:else if sub === "recommend" && tr}{@render recommendBody(tr)}
            {:else if sub === "more" && list}{@render listMoreBody(list)}
            {:else if sub === "more" && tr}{@render moreBody(tr)}
            {:else if sub === "storage" && own}{@render storageBody(own)}
            {:else if sub === "folder" && own}{@render folderBody(own)}
            {:else if sub === "versions"}{@render versionsBody()}
            {:else if sub === "artists"}{@render artistsBody(sheetArtists, 44)}
            {:else if sub === "people" && m.people?.length}{@render peopleBody(m.people, 44)}
            {:else if sub === "sort" && libCtx?.onSort}{@render libSortBody(libCtx)}
            {:else if sub === "local_icon" && localDir}{@render localIconBody(localDir)}
            {:else if sub === "local_folder" && localDir}{@render localFolderBody(localDir)}
            {:else if sub === "sleep"}<SleepBody onpick={close} />
            {:else if sub === "private"}<PrivateBody onpick={close} />
            {:else if sub === "devices" && tr}{@render devicesBody(tr)}
            {:else if sub === "npbg"}{@render npBgBody()}
            {:else}{@render rootItems()}{/if}
          </div>
        {/key}
        {/if}
      </div>
    </div>
  </div>
{:else}
  <div class="ctx" data-part="menu" use:liquid={"panel"} use:menuKeys={() => { if (moreSub) moreSub = null; else sub = null; }} bind:this={el} bind:clientWidth={w} bind:clientHeight={h} style:left="{left}px" style:top="{top}px" use:outside={close} use:smoothSize={{ axis: "y", clip: false }}
    oncontextmenu={(e) => e.preventDefault()} role="menu" tabindex="-1"
    in:glassFly|global={{ y: -6, duration: 140, easing: cubicOut }} out:glassFly|global={{ y: -6, duration: 110, easing: cubicOut }}>
    {#if m.people?.length}
      <div class="ah trunc">{t("collab.people_tip")}</div>
      <Sep />
      {@render peopleBody(m.people, 24)}
    {:else}
      {#if artist || list || tr || fold || rule || m.pluginPart || libCtx || npCtx || qCtx}{@render header()}<Sep />{/if}
      {@render rootItems()}
    {/if}
  </div>
{/if}

<style>
  .ctx { position: fixed; z-index: 80; width: 244px; padding: 6px; border-radius: 10px; background: #181818; display: flex; flex-direction: column; font-family: var(--font); }
  .ah { padding: 6px 8px; font-size: calc(13px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .hd { display: flex; align-items: center; gap: 10px; padding: 4px 6px; }
  .ht { min-width: 0; display: flex; flex-direction: column; }
  .t1 { font-size: calc(13px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .95); }
  .t2 { font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .55); }
  .save-lbl { padding: 6px 10px 4px; font-size: calc(11.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .5); }
  .bs-list .save-lbl { padding: 6px 16px 6px; font-size: calc(12.5px * var(--k)); }
  .save-list { display: flex; flex-direction: column; }
  .save-scroll { max-height: min(60vh, 420px); overflow-y: auto; }
  .mark { flex: none; width: 18px; height: 18px; border-radius: 5px; box-shadow: inset 0 0 0 1.5px rgba(255, 255, 255, .35); display: grid; place-items: center; color: #0d0d0d; transition: background-color .14s ease-out, box-shadow .14s ease-out, transform .16s var(--ease); }
  .mark.on { background: var(--accent); box-shadow: none; animation: mark-pop .24s var(--ease); }
  .bs-list .mark { width: 22px; height: 22px; }
  .pl-row:hover .mark:not(.on) { box-shadow: inset 0 0 0 1.5px rgba(255, 255, 255, .6); }
  @keyframes mark-pop { 0% { transform: scale(.7); } 60% { transform: scale(1.15); } 100% { transform: scale(1); } }
  .none { display: flex; flex-direction: column; gap: 2px; padding: 8px 10px; cursor: default; }
  .n1 { font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .75); }
  .n2 { font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .45); }

  .bs-dim { position: fixed; inset: 0; z-index: 80; background: rgba(0, 0, 0, .55); }
  .bs-panel { position: absolute; left: 0; right: 0; bottom: 0; max-height: min(82vh, calc(100vh - var(--safe-top, env(safe-area-inset-top)) - 16px)); max-width: var(--sheet-max); margin-inline: auto; border-radius: 16px 16px 0 0; border-top: 1px solid rgba(255, 255, 255, .08); background: hsl(0 0% 8%); box-shadow: 0 -12px 40px rgba(0, 0, 0, .6); padding-bottom: max(10px, var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px)); display: flex; flex-direction: column; overflow: hidden; --mi-h: 42px; --mi-px: 14px; --mi-fs: 15.5px; --mi-gap: 13px; }
  .bs-panel.settle { transition: transform .24s var(--ease); }
  .bs-panel.dragging { will-change: transform; }
  .bs-grab { flex: none; touch-action: none; }
  .hdl { display: block; width: 36px; height: 4px; margin: 10px auto 6px; border-radius: 2px; background: rgba(255, 255, 255, .25); }
  .bs-hd { padding: 4px 10px 10px; border-bottom: 1px solid rgba(255, 255, 255, .07); }
  .bs-hd .t1, .bs-back .t1 { font-size: calc(15px * var(--k)); font-weight: 600; }
  .bs-hd .t2, .bs-back .t2 { font-size: calc(12.5px * var(--k)); }
  .bs-hd .ah { padding: 6px 8px; font-size: calc(16px * var(--k)); font-weight: 700; }
  .bs-title { padding: 8px 16px 14px; text-align: center; font-size: calc(16px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .95); border-bottom: 1px solid rgba(255, 255, 255, .07); }
  .bs-back { width: 100%; padding: 8px 16px 14px; display: flex; align-items: center; gap: 10px; text-align: left; border-bottom: 1px solid rgba(255, 255, 255, .07); }
  .bs-bk-ic { flex: none; width: 36px; height: 36px; border-radius: 8px; background: rgba(255, 255, 255, .06); display: grid; place-items: center; transition: background-color .14s ease-out, transform .16s var(--ease); }
  .bs-back:active .bs-bk-ic { background: rgba(255, 255, 255, .12); transform: scale(.92); }
  .bs-stage { position: relative; display: grid; grid-template-columns: minmax(0, 1fr); align-items: start; overflow: hidden; }
  .bs-body { flex: 0 1 auto; min-height: 0; transition: height .22s var(--ease); }
  .bs-slot { grid-area: 1 / 1; min-width: 0; }
  .bs-wait { height: 72px; display: grid; place-items: center; }
  .bs-panel:global(.grow) { transition: transform .24s var(--ease), height .3s var(--ease); }  .bs-spin { width: 20px; height: 20px; border-radius: 50%; border: 2px solid rgba(255, 255, 255, .15); border-top-color: var(--accent); animation: bs-spin .8s linear infinite; }
  @keyframes bs-spin { to { transform: rotate(360deg); } }
  .bs-slot.appear { animation: bs-appear .2s ease-out; }
  @keyframes bs-appear { from { opacity: 0; } }
  .bs-slot:global(.leaving) { position: absolute; top: 0; left: 0; right: 0; pointer-events: none; }
  .bs-list { flex: 0 1 auto; min-height: 0; max-height: var(--bs-body-max, 65vh); padding: 6px 8px; display: flex; flex-direction: column; }

  .pl-row { flex: none; width: 100%; min-height: var(--mi-h, 38px); padding: 5px var(--mi-px, 10px); border-radius: var(--mi-r, 6px); display: flex; align-items: center; gap: var(--mi-gap, 10px); text-align: left; cursor: pointer; transition: background-color .12s ease-out, transform .16s var(--ease); }
  .bs-list .pl-row { padding-top: 7px; padding-bottom: 7px; }
  .pl-row:hover { background: rgba(255, 255, 255, .07); }
  .pl-row:active { background: rgba(255, 255, 255, .1); transform: scale(.975); }
  .pl-tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .pl-nm { font-size: var(--mi-fs, 13px); color: rgba(255, 255, 255, .9); font-weight: 500; }
  .pl-ct { font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .5); }
  .bs-list .pl-ct { font-size: calc(12.5px * var(--k)); }

  .art-row { flex: none; width: 100%; min-height: var(--mi-h, 36px); padding: 5px var(--mi-px, 10px); border-radius: var(--mi-r, 6px); display: flex; align-items: center; gap: var(--mi-gap, 10px); text-align: left; cursor: pointer; transition: background-color .12s ease-out, transform .16s var(--ease); }
  .bs-list .art-row { min-height: 58px; padding-top: 7px; padding-bottom: 7px; }
  .art-row:hover { background: rgba(255, 255, 255, .07); }
  .art-row:active { background: rgba(255, 255, 255, .1); transform: scale(.975); }
  .art-nm { flex: 1; min-width: 0; font-size: var(--mi-fs, 13px); font-weight: 500; color: rgba(255, 255, 255, .95); }
  .bs-list .art-nm { font-size: calc(15.5px * var(--k)); }

  .sort-row { flex: none; width: 100%; height: var(--mi-h, 32px); padding: 0 var(--mi-px, 10px); border-radius: var(--mi-r, 6px); display: flex; align-items: center; gap: var(--mi-gap, 10px); text-align: left; font-size: var(--mi-fs, 13px); color: rgba(255, 255, 255, .88); cursor: pointer; transition: background-color .12s ease-out, color .12s ease-out, transform .16s var(--ease); }
  .sort-row:hover { background: rgba(255, 255, 255, .07); }
  .icon-grid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 4px; padding: 4px; }
  .icon-pick { height: var(--mi-h, 36px); border-radius: var(--mi-r, 6px); display: grid; place-items: center; transition: background-color .12s ease-out, transform .16s var(--ease); }
  .icon-pick:hover { background: rgba(255, 255, 255, .07); }
  .icon-pick.on { background: rgba(255, 255, 255, .1); }
  .icon-pick:active { transform: scale(.94); }
  .lhd { flex: none; width: 36px; height: 36px; border-radius: 6px; background: rgba(var(--ink), .08); display: grid; place-items: center; }
  .sort-row:active { background: rgba(255, 255, 255, .1); transform: scale(.975); }
  .sort-row.on { color: var(--accent); }
  .sort-lb { flex: 1; min-width: 0; }

  .sw-row { flex: none; width: 100%; height: var(--mi-h, 42px); padding: 0 var(--mi-px, 14px); border-radius: var(--mi-r, 10px); display: flex; align-items: center; gap: var(--mi-gap, 13px); text-align: left; font-size: var(--mi-fs, 15.5px); color: rgba(255, 255, 255, .88); cursor: pointer; transition: background-color .12s ease-out, transform .16s var(--ease); }
  .sw-row:hover { background: rgba(255, 255, 255, .07); }
  .sw-row:active { background: rgba(255, 255, 255, .1); transform: scale(.975); }
  .sw-lb { flex: 1; min-width: 0; }
  .sw-tog { flex: none; width: 36px; height: 20px; padding: 2px; border-radius: 10px; display: flex; background: rgba(255, 255, 255, .14); transition: background-color .15s ease-out; }
  .sw-knob { width: 16px; height: 16px; border-radius: 50%; background: rgba(255, 255, 255, .75); transition: transform .18s var(--ease), background-color .15s; }
  .sw-tog.on { background: #fff; }
  .sw-tog.on .sw-knob { background: #000; transform: translateX(16px); }
</style>

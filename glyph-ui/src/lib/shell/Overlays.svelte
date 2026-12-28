<script lang="ts" module>
  import type { LazyLoader } from "../lazy.svelte";

  const loadContextMenu: LazyLoader = () => import("../overlays/ContextMenu.svelte");
  const loadControlMenu: LazyLoader = () => import("../overlays/ControlMenu.svelte");
  const loadAudioFxMenu: LazyLoader = () => import("../overlays/AudioFxMenu.svelte");
  const loadSmartPlaylistDialog: LazyLoader<any> = () => import("../overlays/SmartPlaylistDialog.svelte");
  const loadNameDialog: LazyLoader = () => import("../overlays/NameDialog.svelte");
  const loadIdentify: LazyLoader = () => import("./Identify.svelte");
  const loadPlaylistDoctor: LazyLoader<any> = () => import("../pages/lists/PlaylistDoctor.svelte");
  const loadAddSongsSheet: LazyLoader = () => import("../compact/AddSongsSheet.svelte");
  const loadTimeline: LazyLoader<any> = () => import("../pages/lists/Timeline.svelte");
  const loadArtistAbout: LazyLoader<any> = () => import("../pages/lists/ArtistAbout.svelte");
  const loadShareChart: LazyLoader<any> = () => import("../pages/share/ShareChart.svelte");
  const loadAddShared: LazyLoader = () => import("../overlays/AddShared.svelte");
  const loadWrongSongModal: LazyLoader = () => import("../overlays/WrongSongModal.svelte");
  const loadConfirmDialog: LazyLoader = () => import("../overlays/ConfirmDialog.svelte");
  const loadAnnouncement: LazyLoader = () => import("../overlays/Announcement.svelte");
  const loadMcpApprove: LazyLoader = () => import("../overlays/McpApprove.svelte");
  const loadMiniPlayer: LazyLoader = () => import("../overlays/MiniPlayer.svelte");
  const loadNerdStats: LazyLoader = () => import("../overlays/NerdStats.svelte");
  const loadJam: LazyLoader = () => import("../overlays/Jam.svelte");
  const loadOnboarding: LazyLoader = () => import("../overlays/Onboarding.svelte");
  const loadFeatureGuide: LazyLoader = () => import("../overlays/FeatureGuide.svelte");
  const loadSplash: LazyLoader = () => import("../overlays/Splash.svelte");
  const loadInstallSheet: LazyLoader = () => import("../overlays/InstallSheet.svelte");
  const loadChangelog: LazyLoader = () => import("../overlays/Changelog.svelte");
  const loadFeedbackModal: LazyLoader = () => import("../overlays/FeedbackModal.svelte");
  const loadTastePickerModal: LazyLoader = () => import("../overlays/TastePickerModal.svelte");
  const loadUiRefreshModal: LazyLoader = () => import("../overlays/UiRefreshModal.svelte");
  const loadAutoPluginModal: LazyLoader = () => import("../overlays/AutoPluginModal.svelte");
  const loadAccountSetup: LazyLoader = () => import("../settings/AccountSetup.svelte");
  const loadCropDialog: LazyLoader = () => import("../pages/profile/CropDialog.svelte");
  const loadCollabDialog: LazyLoader = () => import("../overlays/CollabDialog.svelte");
  const loadCollabAccept: LazyLoader = () => import("../overlays/CollabAccept.svelte");
  const loadJamAccept: LazyLoader = () => import("../overlays/JamAccept.svelte");
  const loadShareAccept: LazyLoader = () => import("../overlays/ShareAccept.svelte");
</script>

<script lang="ts">
  // Everything that floats over the page: song / list menu, player control
  // menus, dialogs, the mini player, splash and the first-start tour.
  import { app } from "../state.svelte";
  import { announcements } from "../announcements.svelte";
  import { audioFx } from "../audio-fx.svelte";
  import { isTauri } from "../api/backend";
  import { isWebMiniFallback } from "../web-mini.svelte";
  import { pwa } from "../pwa.svelte";
  import { smart } from "../smart-library.svelte";
  import { collab } from "../collab.svelte";
  import { jam } from "../jam.svelte";
  import { mcpq } from "../settings/plugin-events.svelte";
  import { setup } from "../settings/account-setup.svelte";
  import { cancelCrop, crop } from "../pages/profile/crop.svelte";
  import Lazy from "../components/Lazy.svelte";

  let audioFxMounted = $state(false);
  $effect(() => { if (audioFx.menu) audioFxMounted = true; });

  const checkedPlaylist = $derived(app.playlistCheckId ? app.playlist(app.playlistCheckId) : undefined);
  $effect(() => {
    if (app.timelinePlays && (app.view !== "list" || app.openList?.kind !== "recent" || !app.config.stats.enabled)) app.timelinePlays = null;
    if (app.artistAbout && (app.view !== "artist" || app.openArtist !== app.artistAbout.name)) app.artistAbout = null;
  });
  $effect(() => {
    const otherPanel = !app.compact && (app.showQueue || app.showDevices || app.addSongsOpen);
    if (app.playlistCheckId && (otherPanel || !checkedPlaylist?.tracks.length || app.view !== "list" ||
      app.openList?.kind !== "playlist" || app.openList.id !== app.playlistCheckId)) app.playlistCheckId = null;
  });
</script>

<!-- Tauri: the mini player is a window of its own (App.svelte, #mini); Web opens a separate popup, falling back to in-page if blocked. -->
{#if app.miniShown && !isTauri() && isWebMiniFallback()}<Lazy load={loadMiniPlayer} onfail={() => (app.miniShown = false)} />{/if}
{#if app.nerdStats}<Lazy load={loadNerdStats} onfail={() => (app.nerdStats = false)} />{/if}
{#if app.ctx}<Lazy load={loadContextMenu} onfail={() => (app.ctx = null)} />{/if}
{#if app.controlMenu}<Lazy load={loadControlMenu} onfail={() => (app.controlMenu = null)} />{/if}
{#if audioFxMounted}<Lazy load={loadAudioFxMenu} onfail={() => { audioFxMounted = false; audioFx.menu = null; }} />{/if}
{#if app.pickSongs}<Lazy load={loadAddShared} onfail={() => (app.pickSongs = null)} />{/if}
{#if app.wrongSong}<Lazy load={loadWrongSongModal} onfail={() => (app.wrongSong = null)} />{/if}
{#if app.changelogOpen}<Lazy load={loadChangelog} onfail={() => (app.changelogOpen = false)} />{/if}
{#if app.feedbackOpen}<Lazy load={loadFeedbackModal} onfail={() => (app.feedbackOpen = false)} />{/if}
{#if app.tastePickerOpen}<Lazy load={loadTastePickerModal} onfail={() => (app.tastePickerOpen = false)} />{/if}
{#if app.uiRefreshOpen}<Lazy load={loadUiRefreshModal} onfail={() => (app.uiRefreshOpen = false)} />{/if}
{#if app.autoPluginNotice}<Lazy load={loadAutoPluginModal} onfail={() => (app.autoPluginNotice = null)} />{/if}
{#if smart.draft}<Lazy load={loadSmartPlaylistDialog} props={{ draft: smart.draft }} onfail={() => (smart.draft = null)} />{/if}
{#if app.nameDialog}<Lazy load={loadNameDialog} onfail={() => (app.nameDialog = null)} />{/if}
{#if app.identifyOpen}<Lazy load={loadIdentify} onfail={() => (app.identifyOpen = false)} />{/if}
{#if app.timelinePlays}<Lazy load={loadTimeline} props={{ plays: app.timelinePlays }} onfail={() => (app.timelinePlays = null)} />{/if}
{#if app.artistAbout}<Lazy load={loadArtistAbout} props={{ details: app.artistAbout }} onfail={() => (app.artistAbout = null)} />{/if}
{#if app.chartCard}{#key app.chartCard}<Lazy load={loadShareChart} props={{ card: app.chartCard }} onfail={() => (app.chartCard = null)} />{/key}{/if}
{#if app.compact && checkedPlaylist}{#key checkedPlaylist.id}<Lazy load={loadPlaylistDoctor} props={{ playlist: checkedPlaylist }} onfail={() => (app.playlistCheckId = null)} />{/key}{/if}
{#if app.compact && app.addSongsOpen}<Lazy load={loadAddSongsSheet} onfail={() => (app.addSongs = null)} />{/if}
{#if collab.inviteFor}<Lazy load={loadCollabDialog} onfail={() => (collab.inviteFor = null)} />{/if}
{#if collab.accept}{#key collab.accept}<Lazy load={loadCollabAccept} onfail={() => (collab.accept = null)} />{/key}{/if}
{#if jam.accept}<Lazy load={loadJamAccept} onfail={() => (jam.accept = null)} />{/if}
{#if app.sharedPreview?.prompt}<Lazy load={loadShareAccept} onfail={() => { if (app.sharedPreview) app.sharedPreview.prompt = false; }} />{/if}
{#if app.confirm}<Lazy load={loadConfirmDialog} onfail={() => (app.confirm = null)} />{/if}
{#if announcements.queue.length && app.ready && !app.splash && !app.onboarding && !app.uiRefreshOpen && !app.autoPluginNotice}<Lazy load={loadAnnouncement} />{/if}
{#if app.jamOpen}<Lazy load={loadJam} onfail={() => (app.jamOpen = false)} />{/if}
{#if app.onboarding}<Lazy load={loadOnboarding} onfail={() => (app.onboarding = false)} />{/if}
{#if app.featureGuide}<Lazy load={loadFeatureGuide} onfail={() => (app.featureGuide = false)} />{/if}
{#if app.splash}<Lazy load={loadSplash} onfail={() => (app.splash = false)} />{/if}
{#if pwa.sheetOpen}<Lazy load={loadInstallSheet} onfail={() => (pwa.sheetOpen = false)} />{/if}
{#if mcpq.approvals.length > 0}<Lazy load={loadMcpApprove} />{/if}
{#if setup.active || setup.offer}<Lazy load={loadAccountSetup} onfail={() => { setup.active = null; setup.offer = null; }} />{/if}
{#if crop.dlg}<Lazy load={loadCropDialog} onfail={() => cancelCrop()} />{/if}

<script lang="ts">
  // Everything that floats over the page: song / list menu, player control
  // menus, dialogs, the mini player, splash and the first-start tour.
  import { app } from "../state.svelte";
  import { isTauri } from "../api/backend";
  import { isWebMiniFallback } from "../web-mini.svelte";
  import { pwa } from "../pwa.svelte";
  import ContextMenu from "../overlays/ContextMenu.svelte";
  import ControlMenu from "../overlays/ControlMenu.svelte";
  import AudioFxMenu from "../overlays/AudioFxMenu.svelte";
  import { smart } from "../smart-library.svelte";
  import SmartPlaylistDialog from "../overlays/SmartPlaylistDialog.svelte";
  import NameDialog from "../overlays/NameDialog.svelte";
  import PlaylistDoctor from "../pages/lists/PlaylistDoctor.svelte";
  import AddSongsSheet from "../compact/AddSongsSheet.svelte";
  import Timeline from "../pages/lists/Timeline.svelte";
  import ArtistAbout from "../pages/lists/ArtistAbout.svelte";
  import AddShared from "../overlays/AddShared.svelte";
  import WrongSongModal from "../overlays/WrongSongModal.svelte";
  import ConfirmDialog from "../overlays/ConfirmDialog.svelte";
  import McpApprove from "../overlays/McpApprove.svelte";
  import MiniPlayer from "../overlays/MiniPlayer.svelte";
  import Jam from "../overlays/Jam.svelte";
  import Onboarding from "../overlays/Onboarding.svelte";
  import FeatureGuide from "../overlays/FeatureGuide.svelte";
  import Splash from "../overlays/Splash.svelte";
  import InstallSheet from "../overlays/InstallSheet.svelte";
  import Changelog from "../overlays/Changelog.svelte";
  import FeedbackModal from "../overlays/FeedbackModal.svelte";
  import TastePickerModal from "../overlays/TastePickerModal.svelte";
  import UiRefreshModal from "../overlays/UiRefreshModal.svelte";
  import AutoPluginModal from "../overlays/AutoPluginModal.svelte";
  import AccountSetup from "../settings/AccountSetup.svelte";
  import CropDialog from "../pages/profile/CropDialog.svelte";
  import CollabDialog from "../overlays/CollabDialog.svelte";
  import CollabAccept from "../overlays/CollabAccept.svelte";
  import JamAccept from "../overlays/JamAccept.svelte";
  import ShareAccept from "../overlays/ShareAccept.svelte";
  import { collab } from "../collab.svelte";
  import { jam } from "../jam.svelte";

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
{#if app.miniShown && !isTauri() && isWebMiniFallback()}<MiniPlayer />{/if}
{#if app.ctx}<ContextMenu />{/if}
{#if app.controlMenu}<ControlMenu />{/if}
<AudioFxMenu />
{#if app.pickSongs}<AddShared />{/if}
{#if app.wrongSong}<WrongSongModal />{/if}
{#if app.changelogOpen}<Changelog />{/if}
{#if app.feedbackOpen}<FeedbackModal />{/if}
{#if app.tastePickerOpen}<TastePickerModal />{/if}
{#if app.uiRefreshOpen}<UiRefreshModal />{/if}
{#if app.autoPluginNotice}<AutoPluginModal />{/if}
{#if smart.draft}<SmartPlaylistDialog draft={smart.draft} />{/if}
{#if app.nameDialog}<NameDialog />{/if}
{#if app.timelinePlays}<Timeline plays={app.timelinePlays} />{/if}
{#if app.artistAbout}<ArtistAbout details={app.artistAbout} />{/if}
{#if app.compact && checkedPlaylist}{#key checkedPlaylist.id}<PlaylistDoctor playlist={checkedPlaylist} />{/key}{/if}
{#if app.compact && app.addSongsOpen}<AddSongsSheet />{/if}
{#if collab.inviteFor}<CollabDialog />{/if}
{#if collab.accept}{#key collab.accept}<CollabAccept />{/key}{/if}
{#if jam.accept}<JamAccept />{/if}
{#if app.sharedPreview?.prompt}<ShareAccept />{/if}
{#if app.confirm}<ConfirmDialog />{/if}
{#if app.jamOpen}<Jam />{/if}
{#if app.onboarding}<Onboarding />{/if}
{#if app.featureGuide}<FeatureGuide />{/if}
{#if app.splash}<Splash />{/if}
{#if pwa.sheetOpen}<InstallSheet />{/if}
<McpApprove />
<AccountSetup />
<CropDialog />

<script lang="ts">
  // Someone asked me to help edit their playlist (an invite link was opened,
  // or an invite in the library was tapped). Opens a preview of the playlist
  // in the background while asking to join or decline. Escape closes, Enter joins.
  import { onDestroy } from "svelte";
  import { scale } from "svelte/transition";
  import { glassFade } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { eatTap } from "../ui.svelte";
  import { avatarOf, collab, loadInfo, refreshCollab, shownKey } from "../collab.svelte";
  import type { InviteInfo } from "../api/types";

  const code = collab.accept!;
  const known = collab.invites.find((i) => i.code === code) ?? null;
  let info = $state<InviteInfo | null>(known);
  let failed = $state<string | null>(null);
  let busy = $state(false);
  let alive = true;
  let previewed = false;
  let previewList: { artist: string; title: string } | null = null;

  onDestroy(() => { alive = false; });

  function showingPreview() {
    return !!previewList
      && app.view === "list"
      && app.openList?.kind === "album"
      && app.openList.artist === previewList.artist
      && app.openList.title === previewList.title;
  }

  function openPreview(inv: InviteInfo, loading: boolean) {
    const author = `@${inv.owner.handle}`;
    const key = shownKey(author, inv.name);
    if (inv.members?.length) {
      collab.shown[key] = [inv.owner, ...inv.members];
      collab.shownBy[key] = inv.added_by ?? {};
    }
    app.settingsOpen = false;
    app.openListView(
      { kind: "album", title: inv.name, artist: author, tracks: inv.tracks ?? [], loading },
      !previewed,
    );
    previewed = true;
    previewList = { artist: author, title: inv.name };
  }

  let fetched = false;

  $effect(() => {
    const account = app.account;
    const starting = app.backendState.kind === "connecting";
    if (!account) {
      if (!starting && !fetched) failed = t("collab.sign_in");
      return;
    }
    if (fetched) return;
    fetched = true;
    failed = null;
    if (known) openPreview(known, true);
    backend().call<InviteInfo | null>("collab_invite_info", { code })
      .then((i) => {
        if (!alive) return;
        if (i) {
          info = i;
          openPreview(i, false);
        } else if (!known) {
          failed = t("collab.invite_gone");
        } else {
          openPreview(known, false);
        }
      })
      .catch(() => {
        if (!alive) return;
        if (!known) failed = t("collab.invite_gone");
        else openPreview(known, false);
      });
  });

  const bodyParts = $derived(t("collab.accept.body").split("{who}"));

  function close() { collab.accept = null; }
  async function join() {
    if (!info || busy) return;
    busy = true;
    const ownerId = info.owner.id;
    const pid = info.playlist_id;
    const replace = showingPreview();
    try {
      await backend().call("collab_accept", { code });
      await refreshCollab();
      close();
      const id = `collab:${ownerId}:${pid}`;
      void loadInfo(id, true);
      if (app.playlist(id)) app.openListView({ kind: "playlist", id }, !replace);
      app.toast(tf("collab.joined", { name: info.name }), "ok");
    } catch (e) {
      failed = String((e as Error)?.message ?? e) || t("collab.failed");
    } finally {
      busy = false;
    }
  }
  async function decline() {
    const wasPreview = showingPreview();
    close();
    if (wasPreview) {
      if (app.history.length > 0) app.back();
      else app.navigate("home");
    }
    try { await backend().call("collab_decline", { code }); } catch { /* the invite stays */ }
    void refreshCollab();
  }
  function key(e: KeyboardEvent) {
    if (e.key === "Escape") { e.preventDefault(); close(); }
    else if (e.key === "Enter" && info && !failed) { e.preventDefault(); void join(); }
  }
</script>

<svelte:window onkeydown={key} />

<div class="layer" transition:glassFade|global={{ duration: 160 }}>
  <div class="tdim"></div>
  <div class="bd" onpointerdown={(e) => { if (e.target === e.currentTarget) { eatTap(); close(); } }} role="presentation">
    <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="dialog" aria-label={t("collab.accept.title")} tabindex="-1">
      <div class="tt">{info ? info.name : t("collab.accept.title")}</div>
      <div class="body">
        {#if failed}{failed}
        {:else if info}
          {bodyParts[0]}<span class="mention"><Avatar src={avatarOf(info.owner)} size={18} flat /><span>@{info.owner.handle}</span></span>{bodyParts.slice(1).join("")}
        {:else}{t("common.loading")}{/if}
      </div>
      <div class="foot">
        <span class="flex1"></span>
        {#if info && !failed}
          <Button onclick={decline}>{t("collab.decline")}</Button>
          <Button kind="primary" disabled={busy} onclick={join}>{t("collab.join")}</Button>
        {:else}
          <Button onclick={close}>{t("common.close")}</Button>
        {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .layer { position: fixed; inset: 0; z-index: 90; }
  .tdim { position: absolute; left: 0; right: 0; top: 0; height: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); pointer-events: none; }
  .bd { position: absolute; top: var(--titlebar-h); left: 0; right: 0; bottom: 0; padding-bottom: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); display: flex; align-items: center; justify-content: center; }
  .panel { width: 380px; max-width: calc(100vw - 32px); padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); overflow-wrap: anywhere; }
  .body { font-size: var(--sm); line-height: 1.6; color: var(--dim); }
  .mention { display: inline-flex; align-items: center; gap: 5px; padding: 2px 7px 2px 3px; border-radius: 6px; background: rgba(255, 255, 255, .09); color: rgba(255, 255, 255, .95); font-weight: 500; line-height: 1.2; vertical-align: baseline; }
  .foot { display: flex; align-items: center; gap: 8px; }
</style>

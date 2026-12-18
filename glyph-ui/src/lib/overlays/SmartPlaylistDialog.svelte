<script lang="ts">
  import { onMount } from "svelte";
  import { fade, scale, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { app } from "../state.svelte";
  import { phone } from "../compact/cstate.svelte";
  import { t, tf } from "../i18n.svelte";
  import { fadeEdges, fx } from "../ui.svelte";
  import Icon from "../components/Icon.svelte";
  import { libraryPool, ruleTracks, smart, saveRules, type Rule } from "../smart-library.svelte";
  import { backend } from "../api/backend";
  import type { ProfileSettingsData } from "../settings/types";
  import { pickSquarePicture } from "../picture";
  import ListCover from "../components/ListCover.svelte";
  import Button from "../components/Button.svelte";
  import Switch from "../components/Switch.svelte";
  import ModalLayer from "./ModalLayer.svelte";

  let { draft }: { draft: Rule } = $props();
  const pool = $derived(libraryPool());
  const count = $derived(ruleTracks(draft, pool).length);
  const energy = ["any", "low", "high"] as const;
  const title = $derived(t(draft.id ? "smart.playlist" : "smart.new"));
  const newId = crypto.randomUUID?.() || crypto.getRandomValues(new Uint32Array(4)).join(".");
  let listed = $state<boolean | null>(null);
  let publish = $state<boolean | null>(null);
  let unavailable = $state(false);
  let saving = $state(false);
  const visibilityError = () => new Error(t("dialog.playlist.public.unavailable"));
  // Rules most people never touch stay folded away; open when one is set.
  const advCount = $derived([draft.downloaded, draft.clean, draft.excludeRecent, draft.energy !== "any"].filter(Boolean).length);
  let showAdv = $state(advCount > 0);
  let panel: HTMLDivElement;
  let name: HTMLInputElement;

  onMount(() => {
    if (app.account) {
      if (!draft.playlistId) listed = publish = false;
      else backend().call<ProfileSettingsData>("profile_settings").then((settings) => {
        listed = publish = settings.playlists.includes(draft.playlistId!);
      }).catch(() => unavailable = true);
    }
    const previous = document.activeElement;
    (app.compact ? panel : name).focus({ preventScroll: true });
    return () => { if (previous instanceof HTMLElement) previous.focus({ preventScroll: true }); };
  });
  function keepFocus(e: KeyboardEvent) {
    if (e.key !== "Tab" || app.confirm) return;
    const controls = panel.querySelectorAll<HTMLElement>("input, button:enabled");
    const first = controls[0], last = controls[controls.length - 1];
    if (e.shiftKey && (e.target === first || e.target === panel)) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && e.target === last) { e.preventDefault(); first.focus(); }
  }
  function close() { if (!saving && smart.draft === draft) smart.draft = null; }
  async function pick() {
    try {
      const cover = await pickSquarePicture();
      if (cover) draft.cover = cover;
    } catch (e) { app.toastProblem(tf("toast.cover_error", { e: String(e) })); }
  }
  async function setPublic(id: string, value: boolean) {
    // Recheck before toggling in case another device changed the profile.
    const settings = await backend().call<ProfileSettingsData>("profile_settings");
    if (smart.draft !== draft || !app.account || !settings) throw visibilityError();
    const local = app.playlist(id);
    if (value && local?.local_only) {
      await backend().call("playlist_storage", { id, mode: local.auto_download ? 2 : 1 });
      if (smart.draft !== draft) throw visibilityError();
    }
    if (settings.playlists.includes(id) !== value) await backend().call("profile_toggle_playlist", { id });
    listed = value;
  }
  async function save() {
    if (saving || !draft.name.trim()) return;
    saving = true;
    const item = { ...draft, id: draft.id || newId, name: draft.name.trim(), artist: draft.artist.trim() };
    const previous = smart.rules.find((r) => r.id === item.id);
    const changed = publish !== null && publish !== listed;
    const check = () => {
      if (smart.draft !== draft || !app.account) throw visibilityError();
    };
    try {
      let id = item.playlistId;
      if (id || changed) check();
      if (id && app.playlist(id)?.collab) throw visibilityError();
      // Hide first so a private edit never goes through the public profile.
      if (id && changed && !publish) {
        await setPublic(id, false);
        check();
      }
      if (!id && publish) {
        id = await app.createPlaylist(item.name, ruleTracks(item, pool));
        check();
        // Keep the ID on retry if cover upload or profile settings fail.
        draft.playlistId = item.playlistId = id;
      }
      if (id) {
        if (app.playlist(id) && app.playlist(id)?.name !== item.name) await app.renamePlaylist(id, item.name);
        check();
        if (item.cover !== previous?.cover || (!previous?.playlistId && item.cover)) {
          if (item.cover) await backend().call("playlist_set_cover", { id, data: item.cover });
          else await backend().call("playlist_remove_cover", { id });
          check();
        }
        if (previous?.playlistId && !await backend().call<boolean>("playlist_set_smart_tracks", { id, tracks: ruleTracks(item, pool) })) {
          throw visibilityError();
        }
        check();
      }
      saveRules(previous ? smart.rules.map((r) => r.id === item.id ? item : r) : [item, ...smart.rules]);
      if (!draft.id) {
        app.libraryFolder = null;
        if (phone.libFilter > 1) phone.libFilter = app.libraryTab = 0;
      }
      if (id && changed && publish) {
        await setPublic(id, true);
      }
      if (smart.draft === draft) smart.draft = null;
    } catch (e) { app.toastProblem(String(e)); }
    finally { saving = false; }
  }
  function remove() {
    const id = draft.id;
    app.ask({ title: t("list.delete.confirm.title"), body: draft.name, ok: t("list.delete.confirm.ok"), danger: true, async run() {
      if (smart.draft !== draft || saving) return;
      saving = true;
      try {
        if (draft.playlistId) {
          if (app.playlist(draft.playlistId)?.collab) throw visibilityError();
          await setPublic(draft.playlistId, false);
          if (smart.draft !== draft) return;
          listed = publish = false;
          await app.deletePlaylist(draft.playlistId);
          if (smart.draft !== draft) return;
        }
        saveRules(smart.rules.filter((r) => r.id !== id));
        smart.draft = null;
        if (app.view === "section" && app.section?.smartRule === id) app.back();
      } catch (e) { app.toastProblem(String(e)); }
      finally { saving = false; }
    } });
  }
</script>

<div class:mobile={app.compact} transition:fade|global={{ duration: fx.reduce ? 0 : 150 }}>
  <ModalLayer z={90} onbackdrop={close}>
    <div class="panel" data-part="dialog" role="dialog" aria-modal="true" aria-label={title} tabindex="-1"
      bind:this={panel} onkeydown={keepFocus} transition:scale|global={{ start: .97, duration: fx.reduce ? 0 : 180, easing: cubicOut }}>
      <header>
        <strong>{title}</strong>
        <span aria-live="polite">{tf("common.n_songs", { n: count })}</span>
      </header>
      <form onsubmit={(e) => { e.preventDefault(); save(); }}>
        <div class="scroll" inert={saving} use:fadeEdges={{ top: 16, bottom: 16, minOverflow: 8 }}>
          <p>{t("smart.info")}</p>
          <div class="picture">
            <button type="button" aria-label={t("dialog.playlist.pick")} onclick={pick}>
              <ListCover list={{ kind: "smart", id: draft.id || newId, cover: draft.cover }} size={72} />
            </button>
            <div>
              <Button kind="text" onclick={pick}>{t("dialog.playlist.pick")}</Button>
              {#if draft.cover}<Button kind="text" onclick={() => draft.cover = undefined}>{t("dialog.playlist.unpick")}</Button>{/if}
            </div>
          </div>
          <input bind:this={name} required maxlength="96" placeholder={t("dialog.playlist.placeholder")} aria-label={t("dialog.playlist.placeholder")} bind:value={draft.name} />
          <input maxlength="96" placeholder={t("search.kind.artist")} aria-label={t("search.kind.artist")} bind:value={draft.artist} />
          <div class="rules">
            <Switch label={t("library.liked")} on={draft.liked} onchange={(v) => draft.liked = v} />
          </div>
          <button type="button" class="adv-row" aria-expanded={showAdv} onclick={() => (showAdv = !showAdv)}>
            <Icon name="sliders-horizontal" size={15} color={showAdv || advCount ? "var(--accent)" : "rgba(255, 255, 255, .62)"} />
            <span class="adv-lbl">{t("sp.advanced")}</span>
            {#if advCount && !showAdv}<span class="adv-n" transition:fade={{ duration: fx.reduce ? 0 : 120 }}>{advCount}</span>{/if}
            <span class="adv-chev" class:open={showAdv}><Icon name="chevron-down" size={15} color="rgba(255, 255, 255, .45)" /></span>
          </button>
          {#if showAdv}
            <div class="adv" transition:slide={{ duration: fx.reduce ? 0 : 180, easing: cubicOut }}>
              <div class="rules">
                <Switch label={t("library.downloads")} on={draft.downloaded} onchange={(v) => draft.downloaded = v} />
                <Switch label={t("smart.clean")} on={draft.clean} onchange={(v) => draft.clean = v} />
                <Switch label={t("smart.older")} on={draft.excludeRecent} onchange={(v) => draft.excludeRecent = v} />
              </div>
              <strong class="energy-label">{t("taste.intent.energy")}</strong>
              <div class="energy" role="group" aria-label={t("taste.intent.energy")}>
                {#each energy as value}
                  <button type="button" aria-pressed={draft.energy === value} onclick={() => draft.energy = value}>{t("smart." + value)}</button>
                {/each}
              </div>
            </div>
          {/if}
          <div class="rules publish">
            <Switch label={t("dialog.playlist.public")} on={!!publish} disabled={!app.account || publish === null || saving}
              why={!app.account ? t("dialog.playlist.public.signed_out") : unavailable ? t("dialog.playlist.public.unavailable") : undefined}
              onchange={(v) => publish = v} />
          </div>
        </div>
        <footer>
          {#if draft.id}
            <Button kind="danger" icon="trash-2" title={t("list.delete")} disabled={saving} onclick={remove}>
              <span class="delete-label">{t("list.delete.confirm.ok")}</span>
            </Button>
          {/if}
          <div class="actions">
            <Button kind="text" disabled={saving} onclick={close}>{t("common.cancel")}</Button>
            <Button type="submit" kind="primary" disabled={saving || !draft.name.trim()}>{t("common.save")}</Button>
          </div>
        </footer>
      </form>
    </div>
  </ModalLayer>
</div>

<style>
  .mobile { --titlebar-h: 0px; }
  .panel, form { display: flex; flex-direction: column; min-height: 0; }
  .panel {
    width: min(440px, 100vw - 32px); max-height: calc(100% - 32px);
    background: #161616; border-radius: var(--corner-lg); padding: 20px; font-size: var(--sm);
  }
  .mobile .panel {
    --top: max(16px, var(--safe-top, env(safe-area-inset-top)));
    --bottom: max(16px, var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px));
    margin-block: var(--top) var(--bottom);
    max-height: calc(100% - var(--top) - var(--bottom));
  }
  header, footer, .actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  header { justify-content: space-between; }
  header strong { font-size: var(--lg); }
  header span { color: var(--dim); font-size: var(--xs); font-variant-numeric: tabular-nums; }
  p { color: var(--dim); margin: 8px 0 16px; line-height: 1.45; }
  .picture { display: flex; align-items: center; gap: 12px; margin-bottom: 12px; }
  .picture > div { display: flex; flex-direction: column; align-items: start; }
  input { display: block; width: 100%; padding: 0 12px; height: 42px; border: 0; background: var(--hover); border-radius: var(--corner-control); caret-color: var(--accent); }
  input + input { margin-top: 8px; }
  .panel :global(button:focus-visible), input:focus { outline: 2px solid var(--accent); outline-offset: -2px; }
  .rules { display: grid; gap: 2px; margin-block: 16px; border-radius: var(--corner-md); overflow: hidden; }
  .rules.publish { margin-bottom: 6px; }
  .rules + .adv-row { margin-top: -10px; }
  .adv-row {
    width: 100%; min-height: 44px; padding: 8px 12px; border-radius: var(--corner-control); background: #222224;
    display: flex; align-items: center; gap: 10px; font-weight: 500; text-align: left;
  }
  .adv-row[aria-expanded="true"] { border-radius: var(--corner-md) var(--corner-md) var(--corner-sm) var(--corner-sm); }
  .adv-lbl { flex: 1; min-width: 0; }
  .adv-n { min-width: 20px; height: 20px; padding: 0 6px; border-radius: var(--corner-md); background: rgba(var(--accent-rgb), .16); color: var(--accent); font-size: var(--xs); font-weight: 600; display: grid; place-items: center; }
  .adv-chev { display: grid; place-items: center; transition: transform .18s var(--ease); }
  .adv-chev.open { transform: rotate(180deg); }
  .adv { padding-bottom: 2px; }
  .adv .rules { margin-top: 2px; border-radius: var(--corner-sm) var(--corner-sm) var(--corner-md) var(--corner-md); }
  .rules :global(.sw) {
    flex-direction: row-reverse; justify-content: space-between; min-height: 44px;
    padding: 8px 12px; background: #222224; font-weight: 500;
  }
  .rules :global(.sw.on) { background: rgba(var(--accent-rgb), .16); font-weight: 600; }
  .rules :global(.sw.on .track) { background: var(--accent); }
  .energy-label { display: block; margin-bottom: 8px; font-weight: 600; }
  .energy { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px; background: #222224; border-radius: var(--corner-md); padding: 4px; }
  .energy button { min-width: 0; min-height: 36px; border-radius: var(--corner-control); color: var(--dim); text-align: center; overflow-wrap: anywhere; }
  .energy button[aria-pressed="true"] { background: var(--accent); color: #101012; font-weight: 600; }
  footer { margin-top: 16px; }
  .actions { margin-left: auto; justify-content: flex-end; }
  footer :global(.btn) { min-height: 40px; }
  @media (max-width: 380px) {
    .panel { padding: 16px; }
  }
  @media (max-width: 430px) {
    footer :global(.danger) { width: 40px; padding: 0; }
    .delete-label { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  }
  @media (prefers-reduced-motion: no-preference) {
    .rules :global(.sw), .energy button { transition: background-color .15s, color .15s; }
  }
</style>

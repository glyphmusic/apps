<script lang="ts">
  import SwapText from "../components/SwapText.svelte";
  // Who edits a playlist (collab.svelte.ts). The owner gets the invite link,
  // invites a person by name and removes people; someone who helps edit it
  // sees the people and can leave. Built from ConfirmDialog's panel (title,
  // text, plain buttons); on the phone it is a sheet from the bottom like
  // the share sheet. Escape closes.
  import { fade, scale, slide } from "svelte/transition";
  import { glassFade, scrim } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import Chip from "../components/Chip.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { eatTap, fadeEdges } from "../ui.svelte";
  import { drag, sheetIn, sheetOut, shouldClose } from "../compact/cstate.svelte";
  import { avatarOf, collab, loadInfo, peopleOf, watchCollab } from "../collab.svelte";
  import type { PendingInvite, Person } from "../api/types";

  const id = collab.inviteFor!;
  const pl = $derived(app.playlist(id));
  const info = $derived(collab.info[id] ?? null);
  const owner = $derived(pl?.collab?.role !== "member");
  const me = $derived(app.account?.handle ?? "");
  const people = $derived<Person[]>(peopleOf(pl, info));
  const pending = $derived<PendingInvite[]>(owner ? (info?.pending ?? []) : []);

  let link = $state<string | null>(null);
  let linkBusy = $state(false);
  let copied = $state(false);
  let name = $state("");
  let sending = $state(false);
  let pendingOpen = $state(false);
  let note = $state<{ text: string; bad: boolean } | null>(null);
  let pull = $state(0);
  $effect(() => { if (info?.link && !link) link = info.link; });
  $effect(() => {
    if (!app.account) return;
    return watchCollab(id, 20_000);
  });

  function close() { collab.inviteFor = null; }
  function key(e: KeyboardEvent) { if (e.key === "Escape") { e.preventDefault(); close(); } }

  async function getLink(): Promise<string | null> {
    if (link) return link;
    linkBusy = true;
    try {
      const r = await backend().call<{ url?: string | null } | null>("collab_invite", { id });
      link = r?.url ?? null;
      if (!link) note = { text: t("collab.failed"), bad: true };
      else void loadInfo(id, true);
      return link;
    } catch (e) {
      note = { text: String((e as Error)?.message ?? e) || t("collab.failed"), bad: true };
      return null;
    } finally {
      linkBusy = false;
    }
  }
  async function copyLink() {
    const l = await getLink();
    if (!l) return;
    try { await backend().call("copy_text", { text: l }); } catch { return; }
    copied = true;
    setTimeout(() => (copied = false), 1600);
  }
  async function shareLink() {
    const l = await getLink();
    if (!l) return;
    try { await backend().call("share_system", { text: l, title: pl?.name ?? "Glyph" }); } catch { await copyLink(); }
  }
  async function revokeLink() {
    try { await backend().call("collab_revoke_link", { id }); link = null; void loadInfo(id, true); } catch { note = { text: t("collab.failed"), bad: true }; }
  }
  async function invite(e: SubmitEvent) {
    e.preventDefault();
    const h = name.trim().replace(/^@/, "");
    if (!h || sending) return;
    sending = true;
    note = null;
    try {
      await backend().call("collab_invite", { id, handle: h });
      note = { text: tf("collab.invited", { who: `@${h}` }), bad: false };
      name = "";
      pendingOpen = true;
      void loadInfo(id, true);
    } catch (err) {
      note = { text: String((err as Error)?.message ?? err) || t("collab.failed"), bad: true };
    } finally {
      sending = false;
    }
  }
  async function cancelInvite(inv: PendingInvite) {
    try {
      await backend().call("collab_decline", { code: inv.code });
      void loadInfo(id, true);
    } catch {
      app.toast(t("collab.failed"), "info");
    }
  }
  function remove(p: Person) {
    app.confirm = {
      title: tf("collab.remove.title", { who: `@${p.handle}` }),
      body: t("collab.remove.body"),
      ok: t("collab.remove"),
      danger: true,
      person: p,
      run: async () => {
        try { await backend().call("collab_remove_member", { id, member: p.handle }); void loadInfo(id, true); }
        catch { app.toast(t("collab.failed"), "info"); }
      },
    };
  }
  function leave() {
    app.confirm = {
      title: t("collab.leave.title"),
      body: t("collab.leave.body"),
      ok: t("collab.leave"),
      danger: true,
      run: async () => {
        close();
        if (app.view === "list" && app.openList?.kind === "playlist" && app.openList.id === id) app.back();
        try { await backend().call("collab_remove_member", { id, member: me }); }
        catch { app.toast(t("collab.failed"), "info"); }
      },
    };
  }
</script>

<svelte:window onkeydown={key} />

{#snippet body()}
  <div class="tt">{owner ? t("collab.invite") : t("collab.people_tip")}</div>
  <div class="txt">{owner ? t("collab.invite.body") : t("collab.member.body")}</div>

  {#if owner}
    <div class="sec">{t("collab.link")}</div>
    <div class="row2">
      <Button kind="primary" class="grow" disabled={linkBusy} onclick={copyLink}><SwapText text={copied ? t("share.copied") : t("ctx.copy_link")} /></Button>
      {#if app.compact}<Button class="grow" disabled={linkBusy} onclick={shareLink}>{t("share.title")}</Button>{/if}
    </div>
    {#if link}
      <div class="lrow" transition:slide={{ duration: 160 }}>
        <span class="lurl trunc mono">{link.replace(/^https?:\/\//, "")}</span>
        <Button kind="text" onclick={revokeLink}>{t("collab.link_off")}</Button>
      </div>
    {/if}

    <div class="sec">{t("collab.by_name")}</div>
    <form class="byname" onsubmit={invite}>
      <input bind:value={name} placeholder={t("collab.name_placeholder")} maxlength="40" spellcheck="false" autocomplete="off" autocapitalize="off" />
      <Button kind="primary" type="submit" disabled={sending || !name.trim()}>{t("collab.send")}</Button>
    </form>
  {/if}
  {#if note}<div class="note" class:bad={note.bad} transition:slide={{ duration: 160 }}>{note.text}</div>{/if}

  <div class="sec">{tf("collab.people_n", { n: people.length })}</div>
  <div class="list" use:fadeEdges>
    {#each people as p, i (p.handle)}
      <div class="p" class:sep={i > 0} in:fade={{ duration: 160 }}>
        <Avatar src={avatarOf(p)} size={30} flat />
        <button class="pn trunc" onclick={() => { close(); app.openProfilePage(p.handle); }}>@{p.handle}</button>
        {#if i === 0}<Chip kind="kind">{t("collab.owner")}</Chip>{/if}
        {#if p.handle === me && i > 0}<Chip kind="kind">{t("jam.you")}</Chip>{/if}
        {#if owner && i > 0}<IconButton name="x" size={13} color="var(--faint)" label={t("collab.remove")} onclick={() => remove(p)} />{/if}
      </div>
    {/each}
  </div>

  {#if owner && pending.length > 0}
    <div class="drop" transition:slide={{ duration: 160 }}>
      <button type="button" class="drop-hd" aria-expanded={pendingOpen} onclick={() => (pendingOpen = !pendingOpen)}>
        <span class="drop-t">{tf("collab.pending_n", { n: pending.length })}</span>
        <span class="drop-ic" class:open={pendingOpen}><Icon name="chevron-down" size={14} color="var(--faint)" /></span>
      </button>
      {#if pendingOpen}
        <div class="list drop-list" transition:slide={{ duration: 160 }} use:fadeEdges>
          {#each pending as inv, i (inv.code)}
            <div class="p" class:sep={i > 0} in:fade={{ duration: 160 }}>
              <Avatar src={avatarOf(inv.person)} size={28} flat />
              <button class="pn trunc" onclick={() => { close(); app.openProfilePage(inv.person.handle); }}>@{inv.person.handle}</button>
              <IconButton name="x" size={13} color="var(--faint)" label={t("collab.cancel_invite")} onclick={() => cancelInvite(inv)} />
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  <div class="foot">
    {#if !owner}<Button kind="danger" onclick={leave}>{t("collab.leave")}</Button>{/if}
    <span class="flex1"></span>
    <Button onclick={close}>{t("common.close")}</Button>
  </div>
{/snippet}

{#if app.compact}
  <div class="dim" transition:scrim|global={{ duration: 200 }} onpointerdown={() => { eatTap(); close(); }} role="presentation">
    <div class="sheet" style:transform="translateY({pull}px)" class:settle={pull === 0} in:sheetIn|global={{ duration: 340 }} out:sheetOut|global={{ duration: 210 }}
      onpointerdown={(e) => e.stopPropagation()} role="dialog" aria-label={t("collab.invite")} tabindex="-1"
      use:drag={{ axis: "y", move: (_, dy) => (pull = Math.max(0, dy)), end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}>
      <span class="hdl"></span>
      {@render body()}
    </div>
  </div>
{:else}
  <div class="layer" transition:glassFade|global={{ duration: 160 }}>
    <div class="tdim"></div>
    <div class="bd" onpointerdown={(e) => { if (e.target === e.currentTarget) { eatTap(); close(); } }} role="presentation">
      <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="dialog" aria-label={t("collab.invite")} tabindex="-1">
        {@render body()}
      </div>
    </div>
  </div>
{/if}

<style>
  .layer { position: fixed; inset: 0; z-index: 90; }
  .tdim { position: absolute; left: 0; right: 0; top: 0; height: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); pointer-events: none; }
  .bd { position: absolute; top: var(--titlebar-h); left: 0; right: 0; bottom: 0; padding-bottom: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); display: flex; align-items: center; justify-content: center; }
  .panel { width: 420px; max-width: calc(100vw - 32px); max-height: calc(100vh - var(--titlebar-h) - 48px); padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 10px; }

  .dim { position: fixed; inset: 0; z-index: 60; background: rgba(0, 0, 0, .55); }
  .sheet { position: absolute; left: 0; right: 0; bottom: 0; max-height: calc(100dvh - var(--safe-top, env(safe-area-inset-top)) - 12px); max-width: var(--sheet-max); margin-inline: auto; border-radius: 16px 16px 0 0; background: hsl(0 0% 8%); padding: 0 16px calc(14px + var(--safe-bottom, env(safe-area-inset-bottom))); display: flex; flex-direction: column; gap: 10px; }
  .sheet.settle { transition: transform .24s var(--ease); }
  .hdl { flex: none; display: block; width: 36px; height: 4px; margin: 10px auto 4px; border-radius: 2px; background: rgba(255, 255, 255, .25); }

  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .txt { font-size: var(--sm); line-height: 1.45; color: var(--dim); }
  .sec { margin-top: 6px; font-size: var(--xs); font-weight: 500; color: var(--faint); }
  .row2 { display: flex; gap: 8px; }
  .row2 :global(.grow) { flex: 1; min-width: 0; }
  .lrow { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .lurl { flex: 1; min-width: 0; font-size: var(--xs); color: var(--dim); }
  .byname { display: flex; align-items: center; gap: 8px; }
  .byname input { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 0; border-radius: 8px; background: rgba(255, 255, 255, .06); font-size: var(--sm); color: var(--text); outline: none; transition: background-color .15s ease-out; }
  .byname input::placeholder { color: rgba(255, 255, 255, .4); }
  .byname input:focus { background: rgba(255, 255, 255, .1); }
  .note { font-size: var(--xs); color: var(--dim); }
  .note.bad { color: var(--danger, #ff6b6b); }
  .list { display: flex; flex-direction: column; padding: 0 2px; max-height: 240px; overflow-y: auto; border-radius: 10px; background: rgba(255, 255, 255, .035); padding: 4px 10px; }
  .p { display: flex; align-items: center; gap: 10px; min-height: 42px; padding: 4px 0; }
  .p.sep { border-top: 1px solid rgba(255, 255, 255, .06); }
  .pn { flex: 1; min-width: 0; font-size: var(--sm); color: var(--text); text-align: left; }
  .pn:hover { text-decoration: underline; }
  .drop { display: flex; flex-direction: column; gap: 6px; margin-top: 2px; }
  .drop-hd { display: flex; align-items: center; justify-content: space-between; width: 100%; padding: 6px 10px; border-radius: 8px; background: rgba(255, 255, 255, .04); color: var(--dim); font-size: var(--xs); font-weight: 500; transition: background-color .15s ease-out, color .15s ease-out; }
  .drop-hd:hover { background: rgba(255, 255, 255, .07); color: var(--text); }
  .drop-t { text-align: left; }
  .drop-ic { display: grid; place-items: center; transition: transform .18s var(--ease); }
  .drop-ic.open { transform: rotate(180deg); }
  .drop-list { max-height: 180px; }
  .foot { margin-top: 6px; display: flex; align-items: center; gap: 8px; }
</style>

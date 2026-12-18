<script lang="ts">
  // ui/profile.rs settings_page + privacy: Settings > Profile (signed in
  // only). Sub-tabs Profile (picture 40 round, banner 120 x 40, view my
  // profile) and Privacy (public / recent switches, then the playlists
  // shown on the profile: a draggable list, row h 56 with grip, cover 40,
  // name, song count and a switch).
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import { drop } from "../motion";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import { tip } from "../ui.svelte";
  import Row from "./Row.svelte";
  import Select from "./Select.svelte";
  import { refreshCollab } from "../collab.svelte";
  import Rows from "./Rows.svelte";
  import Field from "./Field.svelte";
  import Tog from "./Tog.svelte";
  import DragList from "./DragList.svelte";
  import { dragScroll } from "../dragscroll";
  import * as A from "./account-state.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import ListCover from "../components/ListCover.svelte";
  import { themeColors, accentTile } from "../theme";
  import { errText } from "./util";
  import type { ProfileSettingsData } from "./types";
  import type { Playlist, ProfileSection, TasteMatchAudience } from "../api/types";
  import { normalizeProfileSections } from "../api/types";
  import { LINK_KINDS, PROFILE_COLORS, colorNum, imageAccentColor, linkIcon, linkLabel } from "../pages/profile/links";
  import LinkIcon from "../pages/profile/LinkIcon.svelte";
  import { crop } from "../pages/profile/crop.svelte";

  let s = $state<ProfileSettingsData | null>(null);
  let notice = $state<{ text: string; ok: boolean } | null>(null);
  let busy = $state(false);
  let editingHandle = $state(false);
  let draftHandle = $state("");
  const handle = $derived(app.account?.handle ?? "");
  const accent = $derived(themeColors(app.config?.visuals.theme ?? "glyph").accent);

  const normalizeSections = normalizeProfileSections;

  const sections = $derived(normalizeSections(s?.sections ?? app.config.sharing.profile_sections));

  async function load() {
    try {
      const next = await backend().call<ProfileSettingsData>("profile_settings");
      if (next) {
        s = { ...next, sections: normalizeSections(next.sections?.length ? next.sections : app.config.sharing.profile_sections) };
        app.ownAvatarUrl = next.avatar_url ?? null;
      }
      notice = null;
    }
    catch (e) { notice = { text: errText(e), ok: false }; }
  }
  onMount(load);

  async function setRequests(v: boolean) {
    if (!s) return;
    s.follow_requests = v;
    try { await backend().call("profile_update", { follow_requests: v }); } catch (e) { notice = { text: errText(e), ok: false }; load(); }
  }

  async function image(banner: boolean, remove: boolean) {
    if (busy) return;
    busy = true;
    try { await backend().call(remove ? "profile_remove_image" : "profile_pick_image", { banner }); await load(); }
    catch (e) { notice = { text: errText(e), ok: false }; }
    busy = false;
  }
  /** Links: the one being added or edited (service + text), and the service picker. */
  let linkEdit = $state<{ kind: string; value: string; plate?: boolean } | null>(null);
  let linkPick = $state(false);
  let colorOpen = $state(false);
  let bannerColor = $state<string | null>(null);
  let avatarColor = $state<string | null>(null);
  $effect(() => {
    const url = s?.banner_url ?? null;
    if (!url) { bannerColor = null; return; }
    let alive = true;
    void imageAccentColor(url).then((hex) => { if (alive) bannerColor = hex; });
    return () => { alive = false; };
  });
  $effect(() => {
    const url = s?.avatar_url ?? null;
    if (!url) { avatarColor = null; return; }
    let alive = true;
    void imageAccentColor(url).then((hex) => { if (alive) avatarColor = hex; });
    return () => { alive = false; };
  });
  const autoAccent = $derived(colorNum(bannerColor) ?? colorNum(avatarColor) ?? accent);
  const effectiveAccent = $derived(colorNum(s?.color) ?? autoAccent);
  const pickedColor = $derived(s?.color?.toLowerCase() ?? null);
  const freeKinds = $derived(LINK_KINDS.filter((k) => !(s?.links ?? []).some((l) => l.kind === k.kind)));
  async function saveLinks(links: { kind: string; value: string }[]) {
    if (!s) return;
    const prev = s.links ?? [];
    s.links = links;
    try {
      await backend().call("profile_update", { links });
      // The open profile page reloads on this (it counts own profile changes).
      crop.version++;
      await load();
    } catch (e) { s.links = prev; notice = { text: errText(e), ok: false }; }
  }
  function commitLink() {
    const e = linkEdit;
    linkEdit = null;
    if (!e || !s) return;
    const v = e.value.trim();
    const rest = (s.links ?? []).filter((l) => l.kind !== e.kind);
    const at = (s.links ?? []).findIndex((l) => l.kind === e.kind);
    const link = { kind: e.kind, value: v, plate: !!e.plate };
    const next = v ? (at < 0 ? [...rest, link] : (s.links ?? []).map((l) => (l.kind === e.kind ? link : l))) : rest;
    if (JSON.stringify(next) !== JSON.stringify(s.links ?? [])) void saveLinks(next);
  }
  /** Focus the field as soon as a link is being added or edited. */
  function focusField(el: HTMLElement) { setTimeout(() => el.querySelector("input")?.focus(), 40); }
  /** Click on a link's icon: light plate behind it on/off (for dark logos). */
  const togglePlate = (kind: string) => saveLinks((s?.links ?? []).map((l) => (l.kind === kind ? { ...l, plate: !l.plate } : l)));
  const removeLink = (kind: string) => saveLinks((s?.links ?? []).filter((l) => l.kind !== kind));
  async function setColor(c: string | null) {
    if (!s) return;
    s.color = c;
    try { await backend().call("profile_update", { color: c ?? "" }); crop.version++; } catch (e) { notice = { text: errText(e), ok: false }; load(); }
  }

  async function update(patch: { public?: boolean; show_recent?: boolean; show_top?: boolean; show_now?: boolean; show_artists?: boolean; sections?: ProfileSection[] }) {
    if (s) Object.assign(s, patch);
    if (patch.sections) app.config = { ...app.config, sharing: { ...app.config.sharing, profile_sections: patch.sections } };
    try { await backend().call("profile_update", patch); } catch (e) { notice = { text: errText(e), ok: false }; load(); }
  }

  let privacyBusy = $state(false);
  const audiences = $derived<{ value: TasteMatchAudience; label: string }[]>([
    { value: "everyone", label: t("profile.match.everyone") },
    { value: "mutual", label: t("profile.match.mutual") },
    { value: "nobody", label: t("profile.match.nobody") },
  ]);

  async function setAudience(value: TasteMatchAudience) {
    if (!s || privacyBusy || value === s.taste_match) return;
    privacyBusy = true;
    try {
      await backend().call("profile_update", { taste_match: value });
      s.taste_match = value;
      app.discoveryRevision++;
    } catch (e) { app.toastProblem(errText(e)); }
    finally { privacyBusy = false; }
  }

  /** What Taste Match needs on this side; `fix` turns a missing one on. */
  const matchSteps = $derived(s ? [
    { ok: s.public, label: t("match.need.public"), fix: () => update({ public: true }) },
    { ok: s.taste_match !== "nobody", label: tf("match.need.audience", { setting: t("match.title"), nobody: t("profile.match.nobody") }), fix: () => setAudience("mutual") },
  ] : []);

  async function unblock(target: string) {
    if (!s || privacyBusy) return;
    privacyBusy = true;
    try {
      await backend().call("profile_block", { handle: target, on: false });
      app.discoveryRevision++;
      s.blocked = s.blocked?.filter((h) => h !== target);
      crop.version++;
      void refreshCollab();
    } catch (e) { app.toastProblem(errText(e)); }
    finally { privacyBusy = false; }
  }

  function startHandleEdit() {
    draftHandle = handle;
    editingHandle = true;
  }
  function saveHandle() {
    const h = draftHandle.trim().replace(/^@/, "");
    if (!h || h === handle) { editingHandle = false; return; }
    A.rename(h, () => { editingHandle = false; });
  }

  // Variable-height drag reordering for profile sections (Playlists, Top songs, Recently played).
  let secWrap: HTMLDivElement | undefined = $state();
  let secFrom = $state<number | null>(null);
  let secSlot = $state(0);
  let secDy = $state(0);
  let secStartY = 0;
  let secRects: { top: number; height: number }[] = [];
  const SEC_GAP = 10;
  let secTop = 0;
  let secY = 0;
  let secAuto: ReturnType<typeof dragScroll> | undefined;
  $effect(() => () => secAuto?.stop());
  function secCancel() { secAuto?.stop(); secFrom = null; secDy = 0; }

  function secDown(e: PointerEvent, i: number) {
    if (!e.isPrimary || e.button !== 0 || (e.target as HTMLElement).closest("button, input, [data-nodrag]")) return;
    if (app.compact && !(e.target as HTMLElement).closest(".sec-grip")) return;
    const nodes = secWrap ? [...secWrap.querySelectorAll<HTMLElement>(":scope > .sec-card")] : [];
    secRects = nodes.map((n) => {
      const r = n.getBoundingClientRect();
      return { top: r.top, height: r.height };
    });
    secFrom = i; secSlot = i; secDy = 0; secStartY = secY = e.clientY;
    secTop = secWrap?.getBoundingClientRect().top ?? 0;
    secAuto = dragScroll(secWrap, secPlace);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function secMove(e: PointerEvent) {
    if (secFrom == null) return;
    secY = e.clientY;
    secPlace();
    if (Math.abs(secY - secStartY) > 4) secAuto?.move(secY);
  }
  function secPlace() {
    if (secFrom == null || !secWrap) return;
    const first = secRects[0], end = secRects[secRects.length - 1], own = secRects[secFrom];
    if (!first || !end || !own) return;
    const moved = secY - secStartY + secTop - secWrap.getBoundingClientRect().top;
    secDy = Math.max(first.top - own.top, Math.min(end.top + end.height - own.top - own.height, moved));
    const orig = secRects[secFrom];
    if (!orig) return;
    const cy = orig.top + orig.height / 2 + secDy;
    let target = 0;
    for (let j = 0; j < secRects.length; j++) {
      if (j === secFrom) continue;
      const mid = secRects[j].top + secRects[j].height / 2;
      if (cy > mid) target++;
    }
    secSlot = target;
  }
  function secUp() {
    secAuto?.stop();
    if (secFrom == null) return;
    const f = secFrom, to = secSlot;
    secFrom = null; secDy = 0;
    if (f !== to) {
      const next = [...sections];
      const [moved] = next.splice(f, 1);
      next.splice(to, 0, moved);
      update({ sections: next });
    }
  }
  function secShift(i: number): number {
    if (secFrom == null) return 0;
    if (i === secFrom) return secDy;
    const h = (secRects[secFrom]?.height ?? 0) + SEC_GAP;
    if (secFrom < i && i <= secSlot) return -h;
    if (secSlot <= i && i < secFrom) return h;
    return 0;
  }

  /** Playlists on the profile first, in their profile order; the rest below. */
  const playlists = $derived.by(() => {
    const order = s?.playlists ?? [];
    const idx = (p: Playlist) => { const i = order.indexOf(p.id); return i < 0 ? Infinity : i; };
    return [...app.library.playlists].sort((a, b) => idx(a) - idx(b));
  });
  function reorder(from: number, to: number) {
    const ids = playlists.map((p) => p.id);
    const [id] = ids.splice(from, 1);
    ids.splice(to, 0, id);
    if (s) s.playlists = ids.filter((x) => s!.playlists.includes(x));
    backend().call("profile_reorder_playlist", { order: ids, from, to });
  }
  function toggle(id: string, on: boolean) {
    if (s) s.playlists = on ? [...s.playlists, id] : s.playlists.filter((x) => x !== id);
    backend().call("profile_toggle_playlist", { id });
  }
</script>

<div class="col">
  {#if !app.account}
    <div class="pad">{t("profile.signed_out.sub")}</div>
  {:else if !s}
    {#if notice}
      <div class="nt warn">{notice.text}</div>
      <div class="ret"><Button onclick={load}>{t("common.retry")}</Button></div>
    {:else}
      <!-- Same shape as the page: profile card, public row, two section cards. -->
      <div class="sk">
        <Skeleton w="100%" h={186} radius={8} id="ps-card" />
        <Skeleton w="100%" h={52} radius={8} id="ps-public" />
        <Skeleton w="100%" h={120} radius={8} id="ps-sec-0" />
        <Skeleton w="100%" h={50} radius={8} id="ps-sec-1" />
        <Skeleton w="100%" h={50} radius={8} id="ps-sec-2" />
      </div>
    {/if}
  {:else}
    <div class="mini" class:busy>
      <div class="mini-hero">
        {#if s.banner_url}
          <img class="mini-ban" src={s.banner_url} alt="" draggable="false" />
        {:else}
          <div class="mini-grad" style:background="linear-gradient(0deg, hsla(300, 40%, 16%, 0), {accentTile(0.22, 0.45, effectiveAccent)})"></div>
        {/if}
        <button
          class="hero-hit"
          onclick={() => image(true, false)}
          disabled={busy}
          aria-label={t("profile.banner")}
        >
          <span class="hero-ov"><Icon name="image-plus" size={20} color="#fff" /></span>
        </button>
        <div class="hero-acts">
          <button
            class="act-ic"
            class:on={colorOpen}
            onclick={() => (colorOpen = !colorOpen)}
            use:tip={t("profile.color")}
            aria-label={t("profile.color")}
          >
            <Icon name="palette" size={14} color="rgba(255,255,255,.88)" />
          </button>
          <button
            class="act-ic"
            onclick={() => image(true, false)}
            disabled={busy}
            use:tip={t(busy ? "profile.image.uploading" : s.banner ? "profile.image.change" : "profile.image.pick")}
            aria-label={t("profile.banner")}
          >
            <Icon name="image-plus" size={14} color="rgba(255,255,255,.88)" />
          </button>
          {#if s.banner}
            <button
              class="act-ic"
              transition:fade={{ duration: 140 }}
              onclick={() => image(true, true)}
              disabled={busy}
              use:tip={t("profile.image.remove")}
              aria-label={t("profile.image.remove")}
            >
              <Icon name="trash-2" size={14} color="var(--danger)" />
            </button>
          {/if}
        </div>
        {#if colorOpen}
          <div class="swatches" in:drop={{ duration: 180 }} out:drop={{ duration: 130 }}>
            <button class="sw" style:background={accentTile(0.5, 0.7, autoAccent)} onclick={() => setColor(null)} use:tip={t("profile.color.auto")} aria-label={t("profile.color.auto")}>
              {#if !s.color}<Icon name="check" size={12} color="#fff" />{:else}<Icon name="sparkles" size={11} color="rgba(255,255,255,.88)" />{/if}
            </button>
            {#if bannerColor}
              <button class="sw" style:background={accentTile(0.5, 0.7, colorNum(bannerColor) ?? accent)} onclick={() => setColor(bannerColor)} use:tip={t("profile.color.from_banner")} aria-label={t("profile.color.from_banner")}>
                {#if pickedColor === bannerColor.toLowerCase()}<Icon name="check" size={12} color="#fff" />{:else}<Icon name="image" size={11} color="rgba(255,255,255,.9)" />{/if}
              </button>
            {/if}
            {#if avatarColor}
              <button class="sw" style:background={accentTile(0.5, 0.7, colorNum(avatarColor) ?? accent)} onclick={() => setColor(avatarColor)} use:tip={t("profile.color.from_avatar")} aria-label={t("profile.color.from_avatar")}>
                {#if pickedColor === avatarColor.toLowerCase()}<Icon name="check" size={12} color="#fff" />{:else}<Icon name="user-round" size={11} color="rgba(255,255,255,.9)" />{/if}
              </button>
            {/if}
            {#if bannerColor || avatarColor}<span class="sw-sep" aria-hidden="true"></span>{/if}
            {#each PROFILE_COLORS as c (c)}
              <button class="sw" style:background={accentTile(0.5, 0.7, colorNum(c) ?? accent)} onclick={() => setColor(c)} aria-label={c}>
                {#if pickedColor === c.toLowerCase()}<Icon name="check" size={12} color="#fff" />{/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <div class="mini-name">
        <div class="mini-pic">
          <div class="mini-av-ring"><Avatar src={s.avatar_url ?? null} size={76} /></div>
          <button
            class="mini-pen"
            onclick={() => image(false, false)}
            disabled={busy}
            use:tip={t(busy ? "profile.image.uploading" : s.avatar ? "profile.image.change" : "profile.image.pick")}
            aria-label={t("profile.avatar")}
          >
            <Icon name="pencil" size={17} color="#fff" />
          </button>
          {#if s.avatar}
            <button
              class="av-rm"
              onclick={() => image(false, true)}
              disabled={busy}
              use:tip={t("profile.image.remove")}
              aria-label={t("profile.image.remove")}
            >
              <Icon name="trash-2" size={12} color="var(--danger)" />
            </button>
          {/if}
        </div>
        <div class="mini-who">
          <button
            class="mini-badge"
            onclick={() => update({ public: !s!.public })}
            use:tip={t("profile.public")}
          >
            {t(s.public ? "profile.badge" : "profile.badge.private")}
          </button>
          {#if editingHandle}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="handle-edit" onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); editingHandle = false; } }}>
              <Field bind:value={draftHandle} width={160} height={30} placeholder={t("account.handle.placeholder")} onenter={saveHandle} />
              <Button onclick={saveHandle}>{t("account.handle.save")}</Button>
              <button class="act-ic cancel" onclick={() => (editingHandle = false)} use:tip={t("account.login.cancel")} aria-label={t("account.login.cancel")}>
                <Icon name="x" size={14} color="rgba(255,255,255,.7)" />
              </button>
            </div>
          {:else}
            <button class="mini-handle-btn" onclick={startHandleEdit} use:tip={t("account.handle")}>
              <span class="mini-handle trunc">@{handle}</span>
              <span class="handle-pen"><Icon name="pencil" size={13} color="rgba(255,255,255,.55)" /></span>
            </button>
            {#if s.display_name}<span class="trunc display-name" dir="auto">{s.display_name}</span>{/if}
          {/if}
        </div>
        <Button onclick={() => { app.settingsOpen = false; app.openProfilePage(handle); }}>{t("profile.view.button")}</Button>
      </div>

      <!-- Links to other services: chips (click to edit, x to remove), then "+ Link". -->
      <div class="mini-links">
        {#each s.links ?? [] as l (l.kind)}
          {#if linkEdit?.kind !== l.kind}
            <span class="lchip">
              <button class="lfav" onclick={() => togglePlate(l.kind)} use:tip={t("profile.link.plate")} aria-label={t("profile.link.plate")}>
                <LinkIcon kind={l.kind} value={l.value} size={16} plate={!!l.plate} />
              </button>
              <button class="lmain" onclick={() => { linkPick = false; linkEdit = { kind: l.kind, value: l.value, plate: !!l.plate }; }} use:tip={t("profile.link.edit")}>
                <span class="trunc">{linkLabel(l.kind, l.value)}</span>
              </button>
              <button class="lx" onclick={() => removeLink(l.kind)} use:tip={t("profile.image.remove")} aria-label={t("profile.image.remove")}><Icon name="x" size={11} /></button>
            </span>
          {/if}
        {/each}
        {#if linkEdit}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="ledit" use:focusField onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); linkEdit = null; } }}>
            <Field
              bind:value={linkEdit.value}
              icon={linkIcon(linkEdit.kind)}
              width={200}
              height={30}
              placeholder={linkEdit.kind === "website" ? "https://…" : (LINK_KINDS.find((k) => k.kind === linkEdit?.kind)?.name ?? "")}
              onenter={commitLink}
            />
            <Button onclick={commitLink}>{t("account.handle.save")}</Button>
            <button class="act-ic cancel" onclick={() => (linkEdit = null)} use:tip={t("account.login.cancel")} aria-label={t("account.login.cancel")}>
              <Icon name="x" size={14} color="rgba(255,255,255,.7)" />
            </button>
          </div>
        {:else if linkPick}
          {#each freeKinds as k (k.kind)}
            <button class="lchip pick" onclick={() => { linkPick = false; linkEdit = { kind: k.kind, value: "" }; }}>
              <LinkIcon kind={k.kind} value="" size={16} /><span>{k.name}</span>
            </button>
          {/each}
          <button class="act-ic cancel" onclick={() => (linkPick = false)} aria-label={t("account.login.cancel")}><Icon name="x" size={14} color="rgba(255,255,255,.7)" /></button>
        {:else if freeKinds.length}
          <button class="lchip add" onclick={() => (linkPick = true)}><Icon name="plus" size={13} /><span>{t("profile.link.add")}</span></button>
        {/if}
      </div>
    </div>

    <div class="priv-box">
      <Rows>
        <Row label={t("profile.public")} info={t("profile.public.desc")}>
          <Tog on={s.public} onchange={(v) => update({ public: v })} label={t("profile.public")} />
        </Row>
        <Row label={t("profile.requests")} info={t("profile.requests.desc")}>
          <Tog on={!!s.follow_requests} onchange={setRequests} label={t("profile.requests")} />
        </Row>
        {#if s.taste_match}
          <Row label={t("match.title")} info={t("profile.match.desc")}>
            <div inert={privacyBusy}>
              <Select value={s.taste_match} options={audiences} onpick={setAudience} />
            </div>
          </Row>
        {/if}
      </Rows>
      {#if s.taste_match}
        <ul class="match-steps">
          {#each matchSteps as step (step.label)}
            <li class:ok={step.ok}>
              <span class="mark">{#if step.ok}<Icon name="check" size={13} />{/if}</span>
              <span class="what">{step.label}</span>
              {#if !step.ok}<button class="fix" disabled={privacyBusy} onclick={step.fix}>{t("match.need.fix")}</button>{/if}
            </li>
          {/each}
          {#if s.taste_match === "mutual"}
            <li><span class="mark"><Icon name="users" size={13} /></span><span class="what">{t("match.need.follow")}</span></li>
          {/if}
          <li class="note">{t("match.need.both")}</li>
        </ul>
      {/if}
      {#if s.blocked?.length}
        <details>
          <summary>{t("profile.blocked")} · {s.blocked.length}</summary>
          <Rows>
            {#each s.blocked as target (target)}
              <Row label={"@" + target}>
                <Button disabled={privacyBusy} onclick={() => unblock(target)}>{t("profile.unblock")}</Button>
              </Row>
            {/each}
          </Rows>
        </details>
      {/if}
    </div>

    <div class="sections" bind:this={secWrap}>
      {#each sections as sec, i (sec)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="sec-card"
          class:lift={secFrom === i}
          style:transform="translateY({secShift(i)}px)"
        >
          {#if sec === "playlists"}
            <div class="sec-head" onpointerdown={(e) => secDown(e, i)} onpointermove={secMove} onpointerup={secUp} onpointercancel={secCancel}>
              <span class="sec-grip" data-drag-own><Icon name="grip-vertical" size={app.compact ? 20 : 15} color="rgba(255,255,255,.5)" /></span>
              <Icon name="library" size={14} color="rgba(255,255,255,.6)" />
              <span class="sec-title">{t("profile.playlists.section")}</span>
              <span class="sec-sub">{t(s.public ? "profile.playlists.desc" : "profile.playlists.desc_private")}</span>
            </div>
            <div class="sec-body" data-nodrag>
              {#if !playlists.length}
                <div class="pad dim">{t("profile.playlists.none")}</div>
              {:else}
                <DragList items={playlists} pitch={56} key={(p) => p.id} onmove={reorder} handleOnly={app.compact}>
                  {#snippet row(p)}
                    <div class="pr">
                      <span class="grip" data-drag-handle><Icon name="grip-vertical" size={app.compact ? 20 : 15} color="rgba(255,255,255,.6)" /></span>
                      <span class="cv"><ListCover list={{ kind: "playlist", id: (p as Playlist).id }} size={40} /></span>
                      <span class="tx"><span class="nm">{(p as Playlist).name}</span><span class="ct">{tf("common.n_songs", { n: (p as Playlist).tracks.length })}</span></span>
                      <span data-nodrag><Tog on={s!.playlists.includes((p as Playlist).id)} onchange={(v) => toggle((p as Playlist).id, v)} label={(p as Playlist).name} /></span>
                    </div>
                  {/snippet}
                </DragList>
              {/if}
            </div>
          {:else if sec === "top"}
            <div class="sec-head" onpointerdown={(e) => secDown(e, i)} onpointermove={secMove} onpointerup={secUp} onpointercancel={secCancel}>
              <span class="sec-grip" data-drag-own><Icon name="grip-vertical" size={app.compact ? 20 : 15} color="rgba(255,255,255,.5)" /></span>
              <Icon name="trophy" size={14} color="rgba(255,255,255,.6)" />
              <span class="sec-title">{t("profile.top")}</span>
              <span class="sec-sub">{t("profile.show_top.desc")}</span>
              <span class="sp"></span>
              <span data-nodrag><Tog on={!!s.show_top} onchange={(v) => update({ show_top: v })} label={t("profile.show_top")} /></span>
            </div>
          {:else if sec === "now"}
            <div class="sec-head" onpointerdown={(e) => secDown(e, i)} onpointermove={secMove} onpointerup={secUp} onpointercancel={secCancel}>
              <span class="sec-grip" data-drag-own><Icon name="grip-vertical" size={app.compact ? 20 : 15} color="rgba(255,255,255,.5)" /></span>
              <Icon name="audio-lines" size={14} color="rgba(255,255,255,.6)" />
              <span class="sec-title">{t("profile.now")}</span>
              <span class="sec-sub">{t("profile.show_now.desc")}</span>
              <span class="sp"></span>
              <span data-nodrag><Tog on={!!s.show_now} onchange={(v) => update({ show_now: v })} label={t("profile.show_now")} /></span>
            </div>
          {:else if sec === "artists"}
            <div class="sec-head" onpointerdown={(e) => secDown(e, i)} onpointermove={secMove} onpointerup={secUp} onpointercancel={secCancel}>
              <span class="sec-grip" data-drag-own><Icon name="grip-vertical" size={app.compact ? 20 : 15} color="rgba(255,255,255,.5)" /></span>
              <Icon name="users" size={14} color="rgba(255,255,255,.6)" />
              <span class="sec-title">{t("stats.top_artists")}</span>
              <span class="sec-sub">{t("profile.show_artists.desc")}</span>
              <span class="sp"></span>
              <span data-nodrag><Tog on={!!s.show_artists} onchange={(v) => update({ show_artists: v })} label={t("profile.show_artists")} /></span>
            </div>
          {:else}
            <div class="sec-head" onpointerdown={(e) => secDown(e, i)} onpointermove={secMove} onpointerup={secUp} onpointercancel={secCancel}>
              <span class="sec-grip" data-drag-own><Icon name="grip-vertical" size={app.compact ? 20 : 15} color="rgba(255,255,255,.5)" /></span>
              <Icon name="music-2" size={14} color="rgba(255,255,255,.6)" />
              <span class="sec-title">{t("profile.recent")}</span>
              <span class="sec-sub">{t("profile.show_recent.desc")}</span>
              <span class="sp"></span>
              <span data-nodrag><Tog on={s.show_recent} onchange={(v) => update({ show_recent: v })} label={t("profile.show_recent")} /></span>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
  {#if notice && s}<div class="nt" class:warn={!notice.ok}>{notice.text}</div>{/if}
</div>

<style>
  .col { display: flex; flex-direction: column; }
  .pad { padding: 10px 0; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .6); }
  .nt { padding-top: 8px; font-size: calc(12.5px * var(--k)); color: var(--ok); }
  .nt.warn { color: var(--warn); }
  .ret { display: flex; padding-top: 10px; }
  .sk { display: flex; flex-direction: column; gap: 10px; }
  .pr { height: 100%; padding: 0 6px; display: flex; align-items: center; gap: 12px; }
  .grip { flex: none; display: flex; opacity: .4; transition: opacity .15s; }
  .pr:hover .grip { opacity: 1; }
  .cv { flex: none; width: 40px; height: 40px; display: flex; }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .nm { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: calc(14px * var(--k)); font-weight: 500; color: #fff; }
  .ct { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); }

  .mini { border-radius: var(--corner-lg); overflow: hidden; background: rgba(255, 255, 255, .035); transition: opacity .15s ease-out; }
  .mini.busy { opacity: .7; }
  .mini-hero { position: relative; height: 128px; overflow: hidden; }
  .mini-grad { position: absolute; inset: 0; }
  .mini-ban { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: 50% 30%; filter: brightness(.8);
    -webkit-mask-image: linear-gradient(to bottom, #000 0, #000 60%, rgba(0,0,0,.84) 70%, rgba(0,0,0,.5) 80%, rgba(0,0,0,.16) 90%, transparent 100%);
    mask-image: linear-gradient(to bottom, #000 0, #000 60%, rgba(0,0,0,.84) 70%, rgba(0,0,0,.5) 80%, rgba(0,0,0,.16) 90%, transparent 100%); }
  .hero-hit { position: absolute; inset: 0; width: 100%; height: 100%; display: grid; place-items: center; }
  .hero-ov { width: 38px; height: 38px; border-radius: var(--corner-md); display: grid; place-items: center; background: rgba(0, 0, 0, .55); opacity: 0; transition: opacity .15s ease-out; }
  .hero-hit:hover .hero-ov, .hero-hit:focus-visible .hero-ov { opacity: 1; }
  .hero-acts { position: absolute; top: 10px; right: 10px; z-index: 2; display: flex; gap: 6px; }
  .act-ic { width: 30px; height: 30px; border-radius: var(--corner-control); display: grid; place-items: center; background: rgba(16, 16, 16, .72); backdrop-filter: blur(8px); transition: background-color .12s ease-out; }
  .act-ic:hover { background: rgba(28, 28, 28, .9); }
  .act-ic:active { background: rgba(40, 40, 40, .95); }
  .act-ic.cancel { background: rgba(255, 255, 255, .09); backdrop-filter: none; }
  .act-ic.cancel:hover { background: rgba(255, 255, 255, .14); }

  .mini-name { position: relative; display: flex; align-items: flex-end; gap: 14px; margin-top: -38px; padding: 0 16px 14px; }
  .mini-pic { position: relative; flex: none; width: 76px; height: 76px; }
  .mini-av-ring { width: 76px; height: 76px; border-radius: 50%; box-shadow: 0 0 0 3px #101010; }
  .mini-pen { position: absolute; inset: 0; border-radius: 50%; display: grid; place-items: center; background: rgba(0, 0, 0, .52); opacity: 0; transition: opacity .15s ease-out; }
  .mini-pic:hover .mini-pen, .mini-pen:focus-visible { opacity: 1; }
  .av-rm { position: absolute; right: -3px; bottom: -3px; z-index: 2; width: 24px; height: 24px; border-radius: var(--corner-control); display: grid; place-items: center; background: #181818; box-shadow: 0 0 0 2px #101010; transition: background-color .12s ease-out; }
  .av-rm:hover { background: #262626; }
  .mini-who { flex: 1; min-width: 0; padding-bottom: 4px; display: flex; flex-direction: column; align-items: flex-start; gap: 3px; }
  .mini-badge { font-size: calc(10.5px * var(--k)); color: rgba(255, 255, 255, .52); transition: color .12s; }
  .mini-badge:hover { color: rgba(255, 255, 255, .85); }
  .mini-handle-btn { display: inline-flex; align-items: center; gap: 6px; max-width: 100%; border-radius: var(--corner-control); padding: 1px 4px; margin-left: -4px; transition: background-color .12s ease-out; }
  .mini-handle-btn:hover { background: rgba(255, 255, 255, .07); }
  .display-name { max-width: 100%; font-size: var(--sm); color: var(--dim); }
  .mini-handle { font-size: calc(20px * var(--k)); line-height: 24px; font-weight: 700; color: #fff; }
  .handle-pen { opacity: 0; display: inline-flex; transition: opacity .12s ease-out; }
  .mini-handle-btn:hover .handle-pen, .mini-handle-btn:focus-visible .handle-pen { opacity: 1; }
  .handle-edit { display: flex; align-items: center; gap: 6px; padding-top: 2px; }
  .act-ic:disabled, .hero-hit:disabled, .mini-pen:disabled, .av-rm:disabled { pointer-events: none; }

  .priv-box { padding-top: 6px; }
  .match-steps { list-style: none; margin: 4px 0 8px; padding: 10px 12px; border-radius: var(--corner-md); background: var(--hover); display: flex; flex-direction: column; gap: 8px; font-size: var(--sm); }
  .match-steps li { display: flex; align-items: center; gap: 10px; min-height: 22px; color: var(--text); }
  .match-steps .mark { flex: none; display: grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; background: var(--active); color: var(--dim); transition: background .2s ease, color .2s ease; }
  .match-steps li.ok .mark { background: var(--accent); color: #fff; }
  .match-steps li.ok .what { color: var(--dim); }
  .match-steps .what { flex: 1; min-width: 0; }
  .match-steps .fix { flex: none; padding: 3px 10px; border-radius: var(--corner-control); background: var(--active); color: var(--text); font-size: var(--sm); }
  .match-steps .fix:hover, .match-steps .fix:focus-visible { filter: brightness(1.25); }
  .match-steps .note { color: var(--dim); padding-top: 2px; }
  summary { cursor: pointer; font-size: var(--sm); color: var(--dim); padding: 12px 0; }
  /* Colour picker: a solid strip under the hero buttons. */
  .swatches { position: absolute; z-index: 3; top: 46px; right: 10px; max-width: calc(100% - 20px); display: flex; flex-wrap: wrap; justify-content: flex-end; align-items: center; gap: 6px; padding: 7px; border-radius: var(--corner-md); background: #161616; }
  .sw-sep { width: 1px; height: 14px; background: rgba(255, 255, 255, .14); margin: 0 1px; }
  .act-ic.on { background: rgba(48, 48, 48, .95); }
  .mini-links { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 0 16px 14px; min-height: 30px; }
  .lchip { height: 30px; max-width: 220px; display: inline-flex; align-items: center; border-radius: var(--corner-control); background: rgba(255, 255, 255, .07); color: rgba(255, 255, 255, .85); font-size: var(--sm); transition: background-color .12s ease-out; }
  .lchip:hover { background: rgba(255, 255, 255, .11); }
  .lfav { height: 100%; display: grid; place-items: center; padding: 0 2px 0 8px; border-radius: var(--corner-control) 0 0 var(--corner-md); transition: opacity .12s; }
  .lfav:hover { opacity: .75; }
  .lmain { display: inline-flex; align-items: center; gap: 7px; min-width: 0; height: 100%; padding: 0 4px 0 5px; }
  .lx { width: 24px; height: 100%; display: grid; place-items: center; color: rgba(255, 255, 255, .45); }
  .lx:hover { color: #fff; }
  .lchip.add, .lchip.pick { gap: 7px; padding: 0 11px; }
  .lchip.add { color: rgba(255, 255, 255, .6); }
  .ledit { display: flex; align-items: center; gap: 6px; }
  .sw { width: 22px; height: 22px; border-radius: 50%; display: grid; place-items: center; transition: transform .14s var(--ease); }
  .sw:hover { transform: scale(1.12); }
  .sw:active { transform: scale(.92); }
  .sections { display: flex; flex-direction: column; gap: 10px; padding-top: 10px; }
  .sec-card { position: relative; border-radius: var(--corner-md); background: rgba(255, 255, 255, .035); padding: 10px 14px; transition: transform .15s var(--ease), background-color .12s; }
  .sec-card.lift { z-index: 4; transition: none; background: rgba(34, 34, 34, .98); }
  .sec-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; cursor: grab; touch-action: none; user-select: none; min-height: 28px; }
  .sec-card.lift .sec-head { cursor: grabbing; }
  .sec-grip { display: inline-flex; opacity: .45; transition: opacity .12s; }
  .sec-head:hover .sec-grip { opacity: 1; }
  .sec-title { font-size: calc(13px * var(--k)); font-weight: 600; color: #fff; }
  .sec-sub { font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .48); }
  .sp { flex: 1; }
  .sec-body { padding-top: 8px; }
  :global(html.compact) .sec-head {
    display: grid; grid-template-columns: auto auto minmax(0, 1fr) auto; gap: 5px 8px;
    touch-action: pan-y; cursor: default;
  }
  :global(html.compact) .sec-head .sp { display: none; }
  :global(html.compact) .sec-head .sec-sub { grid-row: 2; grid-column: 1 / -1; line-height: 1.4; }
  :global(html.compact) .sec-head [data-nodrag] { grid-column: 4; grid-row: 1; display: flex; }
  :global(html.compact) .sec-card :global(.tog) { position: relative; }
  :global(html.compact) .sec-card :global(.tog)::after { content: ""; position: absolute; inset: -12px -8px; }
  :global(html.compact) .sec-grip, :global(html.compact) .grip {
    display: flex; align-items: center; justify-content: center; flex: none; width: 44px; height: 44px;
    touch-action: none; cursor: grab; margin: -6px -6px -6px -12px; opacity: .8;
  }
  :global(html.compact) .pr { padding-left: 0; gap: 8px; }
  :global(html.compact) .grip { margin-block: 0; }
</style>

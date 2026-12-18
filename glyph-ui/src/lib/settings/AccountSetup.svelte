<script lang="ts">
  import { tick, untrack } from "svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { backend } from "../api/backend";
  import { dialogFocus } from "../dialog-focus";
  import ModalLayer from "../overlays/ModalLayer.svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { fx, press } from "../ui.svelte";
  import { PROFILE_COLORS } from "../pages/profile/links";
  import Avatar from "../pages/profile/Avatar.svelte";
  import TourContent from "../pages/onboarding/TourContent.svelte";
  import Button from "../components/Button.svelte";
  import Tog from "./Tog.svelte";
  import Icon from "../components/Icon.svelte";
  import { crop, pickProfileImage, profileError } from "../pages/profile/crop.svelte";
  import { homeSections as home } from "../pages/home/sections.svelte";
  import { ac } from "./account-state.svelte";
  import { setup, setupFeeds, makeSetup, rememberSetup, type Setup } from "./account-setup.svelte";
  import RecoveryCode from "./RecoveryCode.svelte";
  import HomePreview from "./HomePreview.svelte";

  const d = $derived(setup.active);
  const registering = $derived(d?.kind === "register");
  const steps = $derived(d?.kind === "invite" ? 2 : 3);
  const recovery = $derived(d?.step === 3);
  const ready = $derived(!!d && !d.pending && d.handle === app.account?.handle);
  let vh = $state(innerHeight);
  let dir = $state(0);
  const stageH = $derived(app.compact ? Math.min(390, Math.max(310, vh * .45)) : Math.min(340, Math.max(275, vh - 330)));
  const bars = [5,10,19,11,24,46,22,32,14,7,18,40,67,84,54,30,47,24,15,32,22,12,24,59,94,77,43,32,19,37,52,29,17,9,16,30,49,32,18,24,10,5];
  const privacy = ["public", "show_top", "show_artists"] as const;
  let saving = $state(false);
  let error = $state("");
  let panel = $state<HTMLDivElement>();

  // Reuse the avatar preload. Never interrupt the device tour or a merge decision.
  $effect(() => {
    const handle = setup.offer;
    if (!handle || handle !== app.account?.handle || d || ac.busy || ac.setupLoading ||
        app.account.merge_pending || app.onboarding || app.splash || app.featureGuide || app.changelogOpen ||
        app.uiRefreshOpen || app.autoPluginNotice || app.updatePromptOpen || app.confirm || app.nameDialog ||
        app.outdated || app.feedbackOpen || crop.dlg || app.ctx || app.controlMenu ||
        (app.settingsOpen ? app.settingsPage !== "account" : app.view !== "home")) return;
    setup.offer = null;
    setup.active = makeSetup("invite", handle);
  });

  $effect(() => {
    if (!d) return;
    setup.back = back;
    dir = 0;
    return () => { setup.back = null; error = ""; };
  });

  $effect(() => {
    if (d?.later && ready) untrack(() => skip(d!));
  });

  function current(draft: Setup) {
    return setup.active === draft && draft.handle === app.account?.handle && !draft.pending;
  }

  function togglePrivacy(draft: Setup, key: typeof privacy[number]) {
    draft[key] = !draft[key];
    if (key === "public" && !draft.public && !draft.profile) {
      draft.show_top = draft.show_artists = false;
    }
  }

  async function go(step: number) {
    if (!d || d.step === step || step < 0 || step > 3) return;
    dir = step > d.step ? 1 : -1;
    d.step = step;
    await tick();
    if (panel) {
      panel.scrollTop = 0;
      panel.focus({ preventScroll: true });
    }
  }

  function close() {
    ac.recoveryVisible = false;
    setup.active = null;
  }

  function finish(draft: Setup) {
    rememberSetup(app.config.server_url, draft.handle);
    if (draft.kind === "register" && ac.recovery) void go(3);
    else close();
  }

  function skip(draft: Setup) {
    if (saving || crop.busy) return;
    if (draft.kind === "edit") return close();
    if (!current(draft)) { draft.later = true; return; }
    draft.later = false;
    // Dismissal never submits the draft or changes visibility.
    void backend().call("profile_update", { setup_done: true }).catch(() => {});
    finish(draft);
  }

  function back() {
    if (!d || saving || crop.busy || crop.dlg) return;
    if (recovery) close();
    else if (d.later) d.later = false;
    else if (d.step) void go(d.step - 1);
    else skip(d);
  }

  function turn(delta: number) {
    if (!d || crop.dlg || crop.busy || saving || recovery || d.later) return;
    const step = d.step + delta;
    if (step >= 0 && step < steps) void go(step);
  }

  let swipe: { x: number; y: number; id: number } | null = null;
  function down(e: PointerEvent) {
    if (!app.compact || !e.isPrimary || (e.target as HTMLElement).closest("input, label, button")) return;
    swipe = { x: e.clientX, y: e.clientY, id: e.pointerId };
  }
  function up(e: PointerEvent) {
    if (swipe?.id !== e.pointerId) return;
    const dx = e.clientX - swipe.x, dy = e.clientY - swipe.y;
    swipe = null;
    if (Math.abs(dx) > Math.max(56, Math.abs(dy) * 2)) turn(dx < 0 ? 1 : -1);
  }

  function picture(draft: Setup, banner: boolean) {
    pickProfileImage(banner, (data) => {
      if (setup.active === draft) draft[banner ? "banner" : "avatar"] = data;
    });
  }

  async function save(draft: Setup) {
    if (!current(draft) || saving) return;
    saving = true;
    error = "";
    try {
      const original = draft.profile;
      for (const banner of [false, true]) {
        const image = banner ? draft.banner : draft.avatar;
        if (!image || image === (banner ? original?.banner_url : original?.avatar_url)) continue;
        if (!current(draft)) return;
        await backend().call("profile_set_image", { banner, image });
        if (current(draft) && !banner) app.ownAvatarUrl = image;
        crop.version++;
      }
      if (!current(draft)) return;
      const patch: Record<string, unknown> = { setup_done: true };
      if (draft.name.trim() !== (original?.display_name ?? "")) patch.display_name = draft.name.trim();
      if (draft.color !== (original?.color ?? "")) patch.color = draft.color;
      for (const key of privacy) {
        if (draft[key] !== !!original?.[key]) patch[key] = draft[key];
      }
      await backend().call("profile_update", patch);
      if (!current(draft)) return;
      crop.version++;
      for (const [id, on] of Object.entries(draft.feeds)) home.toggle(id, on);
      finish(draft);
    } catch (e) {
      if (current(draft)) error = profileError(e);
    } finally { saving = false; }
  }

  function next(draft: Setup) {
    if (recovery) {
      ac.recovery = null;
      close();
    } else if (draft.step < steps - 1) void go(draft.step + 1);
    else void save(draft);
  }
</script>

<svelte:window bind:innerHeight={vh} />

{#if d}
  {@const draft = d}
  {@const title = t(recovery ? "onboarding.ready.title" : draft.later ? "account.setup.creating" :
    draft.step === 0 ? (registering ? "onboarding.welcome.title" : "account.setup.style") :
    draft.step === 1 ? "sp.sub.privacy" : "sp.sub.home")}
  {@const body = t(recovery ? "account.recovery.desc" : draft.later ? "account.setup.resume" :
    draft.step === 0 ? (registering ? "account.setup.ask" : "account.setup.pick") :
    draft.step === 1 ? "account.setup.anonymous" : "account.setup.home")}
  {@const last = draft.step >= steps - 1}
  {#snippet art()}
    <div class="art" class:touch={app.compact}>
      {#if recovery}
        <div class="code">
          <strong>{t("account.recovery")}</strong>
          <RecoveryCode />
        </div>
      {:else if draft.later}
        <div class="wait"><i class="spinner"></i>@{draft.handle}</div>
      {:else if draft.step === 0}
        <div class="profile" style:--tint={draft.color || "var(--accent)"}>
          <div class="preview">
            <button class="banner" use:press aria-label={t("profile.banner.pick")} onclick={() => picture(draft, true)}>
              {#if draft.banner}
                <img src={draft.banner} alt="" />
              {:else}
                <span class="wave" aria-hidden="true">
                  {#each bars as height}<i style:height={height + "%"}></i>{/each}
                </span>
              {/if}
              <span class="edit"><Icon name="image-plus" size={17} color="#fff" /></span>
            </button>
            <div class="identity">
              <button class="avatar" use:press aria-label={t("profile.avatar.pick")} onclick={() => picture(draft, false)}>
                <Avatar src={draft.avatar} size={app.compact ? 68 : 76} flat />
                <span class="edit"><Icon name="pencil" size={14} color="#fff" /></span>
              </button>
              <label>
                <span>{t("account.setup.name")}</span>
                <span class="input">
                  <input autocomplete="off" maxlength="40" bind:value={draft.name} placeholder={draft.handle}
                    onkeydown={(e) => { if (!e.isComposing && e.key === "Enter") next(draft); }} />
                  <Icon name="pencil" size={15} color="var(--dim)" />
                </span>
                <small class="trunc">@{draft.handle}</small>
              </label>
            </div>
          </div>
          <div class="colors" role="group" aria-label={t("profile.color")}>
            {#each PROFILE_COLORS as c, i}
              <button class="swatch" use:press aria-label={t("profile.color") + " " + (i+1)} aria-pressed={draft.color === c}
                onclick={() => draft.color = draft.color === c ? "" : c}><i style:background={c}></i></button>
            {/each}
          </div>
        </div>
      {:else if draft.step === 1}
        <div class="rows">
          {#each privacy as key, i}
            {@const locked = key !== "public" && !draft.public}
            {@const title = t("profile." + key)}
            <div class="option" class:locked>
              <button class="label" disabled={locked || saving} onclick={() => togglePrivacy(draft, key)}>
                <span class="symbol"><Icon name={["user-round", "music-2", "mic-vocal"][i]} size={20} color="var(--accent)" /></span>
                <span>{title}<small>{t("profile." + key + ".desc")}</small></span>
              </button>
              <Tog label={title} on={!locked && draft[key]} disabled={locked || saving} onchange={() => togglePrivacy(draft, key)} />
            </div>
          {/each}
        </div>
      {:else}
        <div class="rows">
          {#each Object.entries(setupFeeds) as [id, label]}
            {@const on = draft.feeds[id] ?? (registering || home.visible.includes(id))}
            <div class="option">
              <button class="label" disabled={saving} onclick={() => draft.feeds[id] = !on}>
                <span class="mini"><HomePreview {id} /></span>
                <span>{t(label)}</span>
              </button>
              <Tog label={t(label)} {on} disabled={saving} onchange={(v) => draft.feeds[id] = v} />
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/snippet}
  {#snippet status()}
    {#if error && !recovery}
      <div class="error" role="alert"><Icon name="circle-alert" size={16} color="var(--warn)" />{error}</div>
    {:else if registering && !recovery && !draft.later}
      <div class="status" role="status">
        {#if ready}<Icon name="check" size={17} color="var(--ok)" />{t("account.setup.created")}
        {:else}<i class="spinner"></i>{t("account.setup.creating")}{/if}
      </div>
    {/if}
  {/snippet}
  {#snippet actions()}
    {#if draft.later}
      <Button onclick={back}>{t("common.back")}</Button>
    {:else}
      {#if !recovery}
        <Button class="skip" disabled={saving || crop.busy} onclick={() => skip(draft)}>
          {t(draft.kind === "edit" ? "common.cancel" : "onboarding.skip")}
        </Button>
      {/if}
      <Button kind="primary" class="go" onclick={() => next(draft)} disabled={saving || crop.busy || (last && !ready)}>
        {#if saving}<i class="spinner"></i>{/if}
        {t(recovery ? "pick.done" : last ? "common.save" : "onboarding.next")}
        <Icon name={last ? "check" : "arrow-right"} size={14} color="rgba(0,0,0,.9)" />
      </Button>
    {/if}
  {/snippet}
  {#snippet content()}
    <div class="setup" class:touch={app.compact} bind:this={panel} data-part="account-setup" role="dialog" aria-modal="true"
      onpointerdown={down} onpointerup={up} onpointercancel={() => swipe = null}
      onkeydown={(e) => {
        if (e.target instanceof HTMLInputElement || e.altKey || e.ctrlKey || e.metaKey) return;
        if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
          e.preventDefault();
          turn(e.key === "ArrowRight" ? 1 : -1);
        }
      }}
      aria-label={title} tabindex="-1" use:dialogFocus inert={!!crop.dlg} transition:fly|global={{ y: 16, duration: fx.reduce ? 0 : 210, easing: cubicOut }}>
      <TourContent page={draft.step} count={recovery || draft.later ? 0 : steps} {dir} {title}
        {body} {art} {actions} {status} {stageH} disabled={saving || crop.busy} {go} />
    </div>
  {/snippet}
  {#if app.compact}
    {@render content()}
  {:else}
    <ModalLayer z={68} dim={0.45} blur={16}>{@render content()}</ModalLayer>
  {/if}
{/if}

<style>
  .setup {
    display: flex; flex-direction: column; font-family: var(--font); width: min(640px, calc(100vw - 48px));
    max-height: calc(100dvh - 2 * var(--titlebar-h) - 24px);
    padding: 20px; background: rgba(19,19,19,.985); border-radius: var(--corner-lg);
    overflow-x: hidden; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: thin;
  }
  .setup.touch {
    position: fixed; z-index: 85; inset: 0; width: 100%; max-height: none; background: #050505; border-radius: 0;
    padding: calc(10px + var(--safe-top, env(safe-area-inset-top, 0px))) 16px calc(16px + var(--safe-bottom, env(safe-area-inset-bottom, 0px)));
    touch-action: pan-y;
  }
  .art { height: 100%; display: grid; align-items: safe center; justify-items: center; grid-template-columns: minmax(0,1fr); overflow-x: hidden; overflow-y: auto; scrollbar-width: thin; padding: 12px; }
  .profile { display: grid; grid-template-columns: minmax(0,1fr); gap: 16px; width: min(100%, 414px); }
  .preview { border-radius: var(--corner-md); background: #111; overflow: hidden; }
  .banner, .avatar, .edit, .swatch, .symbol { display: grid; place-items: center; }
  .banner { position: relative; width: 100%; height: clamp(90px, 16vh, 132px); background: linear-gradient(0deg,#111, color-mix(in srgb,var(--tint) 34%,#111)); }
  .banner img { width: 100%; height: 100%; position: absolute; inset: 0; object-fit: cover; }
  .wave { width: 70%; height: 56%; display: flex; gap: 1.2%; align-items: center; justify-content: center; }
  .wave i { width: 1%; min-width: 2px; background: color-mix(in srgb,var(--tint) 72%,white); opacity: .8; border-radius: var(--corner-sm); transition: background-color .25s; }
  .edit { position: absolute; width: 32px; height: 32px; border-radius: var(--corner-control); top: 10px; right: 10px; background: #111a; }
  .identity { display: flex; gap: 16px; align-items: flex-start; position: relative; margin-top: -26px; padding: 0 16px 14px; pointer-events: none; }
  .avatar { position: relative; border-radius: 50%; background: #151515; pointer-events: auto; }
  .avatar .edit { width: 26px; height: 26px; background: #303030; right: -2px; top: auto; bottom: -2px; border-radius: var(--corner-control); }
  .banner:hover .edit, .avatar:hover .edit { background: #222; }
  label { display: grid; grid-template-columns: minmax(0, 1fr); min-width: 0; flex: 1; pointer-events: auto; margin-top: 21px; gap: 2px; font-size: calc(12px * var(--k)); color: var(--dim); }
  .input { min-width: 0; display: flex; gap: 6px; align-items: center; cursor: text; }
  input { flex: 1; min-width: 0; background: none; border: 0; padding: 0; font-size: calc(20px * var(--k)); font-weight: 700; color: white; }
  input::placeholder { color: #fffc; }
  .colors, .option, .label, .status, .error, .wait { display: flex; align-items: center; }
  .colors { justify-content: space-evenly; }
  .swatch { width: min(38px, 10.8%); aspect-ratio: 1; border-radius: 50%; border: 2px solid transparent; transition: border-color .2s ease-out; }
  .swatch i { width: 76%; aspect-ratio: 1; display: block; border-radius: 50%; }
  .swatch[aria-pressed=true] { border-color: #fffe; }
  .rows { width: min(100%, 510px); }
  .option { gap: 12px; padding: 0 12px; }
  .label { flex: 1; min-width: 0; min-height: 76px; gap: 14px; padding: 8px 0; text-align: left; font-weight: 600; font-size: calc(14px * var(--k)); overflow-wrap: anywhere; }
  .option + .option { border-top: 1px solid #ffffff0f; }
  .symbol { width: 38px; height: 38px; background: #ffffff0c; border-radius: var(--corner-md); flex: none; }
  .locked .label { opacity: .54; cursor: default; }
  small { display: block; font-size: calc(12.5px * var(--k)); font-weight: 450; color: #ffffffa6; line-height: 1.35; }
  .option small { margin-top: 4px; }
  .mini { flex: none; width: 40%; }
  .code { width: min(100%, 460px); text-align: center; overflow-wrap: anywhere; }
  .code strong { font-size: calc(16px * var(--k)); }
  .setup :global(.content) { overflow-x: clip; }
  .setup :global(.title) { overflow-wrap: anywhere; }
  .setup :global(.btns .btn) { white-space: normal; overflow-wrap: anywhere; text-align: center; }
  .setup :global(.dotw) { min-height: 36px; }
  .setup :global(.foot) { min-height: 36px; }
  .touch :global(.btns .btn) { min-width: max-content; padding: 0 12px; }
  .touch :global(.dotw) { min-width: 32px; min-height: 42px; display: grid; place-items: center; }
  .status, .error, .wait { gap: 7px; color: var(--dim); font-size: var(--sm); padding-top: 5px; }
  .error { color: var(--warn); }
  .spinner { display: inline-block; width: 15px; height: 15px; border: 2px solid #ffffff40; border-top-color: var(--accent); border-radius: 50%; animation: spin .85s linear infinite; }
  .touch .option { padding: 0; gap: 8px; }
  .touch .label { min-height: 70px; padding: 5px 0; gap: 10px; }
  .touch .symbol { width: 32px; height: 32px; }
  .touch .mini { width: 35%; }
  .touch .banner { height: 128px; }
  .touch .identity { padding-inline: 12px; gap: 12px; }
  @media (max-width: 350px) {
    .touch .symbol { display: none; }
    .touch :global(.title) { font-size: calc(22px * var(--k)); }
    .touch :global(.btns .btn) { padding: 0 10px; }
  }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
</style>

<script lang="ts">
  import { liquid } from "../glass/glass.svelte";
  import { eatTap, fadeEdges } from "../ui.svelte";
  // compact.rs drawer: the profile menu from the left, 86 % of the width (max
  // 360), surface hsla(0 0 7%); profile row (52 px picture, @handle 19 bold),
  // a rule, then Stats, Recently played, Downloads, Transfer music, Settings.
  // Tap outside or swipe left closes it.
  import { fade } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import Avatar from "./Avatar.svelte";
  import { app } from "../state.svelte";
  import { onWeb } from "../web";
  import { openInstallSheet, pwa } from "../pwa.svelte";
  import { t, tf } from "../i18n.svelte";
  import { adv } from "../settings/advanced.svelte";
  import { admin } from "../admin/admin.svelte";
  import { gstatus, statusMark } from "../glyph-status.svelte";
  import { anyLocal, playModeNow, tempLocalParts } from "../play-mode.svelte";
  import { phone, drag, sheetIn, sheetOut, shouldClose } from "./cstate.svelte";
  import { pl } from "../settings/plugins-state.svelte";
  import { isPartHidden, partMenu } from "../settings/plugin-parts.svelte";
  import { holdMenu } from "../ui.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  import { sideRight } from "../layout.svelte";
  // Opens from the side the profile picture sits on (Settings > Appearance).
  const right = sideRight();
  const dir = right ? 1 : -1;
  let sx = $state(0);
  $effect(() => admin.onResume(app.account?.handle, app.backendState.kind === "ready"));
  const close = () => (phone.drawerOpen = false);
  const mark = $derived(statusMark());
  // Something runs on this device (local mode, or a mix): a row at the
  // bottom that opens Settings > Playback to switch.
  // An hourglass while parts run here only because the status page reports
  // the server or the Companion down.
  const temp = $derived(!onWeb() && tempLocalParts().length > 0);
  const local = $derived(!onWeb() && (anyLocal() || temp));
  const directServer = $derived(/^(off|direct)$/i.test(app.config?.server_url?.trim() ?? ""));
  const localKey = $derived(`mode.${temp ? "temp." : ""}${playModeNow() === "device" ? "local" : "mixed"}.title`);
  function go(f: () => void) { close(); f(); }
  const rows = $derived<{ icon: string; label: string; run: () => void; menu?: (e: MouseEvent) => void }[]>([
    { icon: "sparkles", label: t("taste.title"), run: () => app.navigate("taste") },
    // Statistics only show with Advanced settings on (still counted while off).
    ...(adv.on ? [{ icon: "chart-column", label: t("stats.title"), run: () => app.navigate("stats") }] : []),
    { icon: "history", label: t("home.recent"), run: () => app.openListView({ kind: "recent" }) },
    ...(app.library.downloads.length ? [{ icon: "arrow-down-to-line", label: t("library.downloads"), run: () => app.openListView({ kind: "downloads" }) }] : []),
    ...(onWeb() ? [] : [
      ...(app.platform === "android" ? [{ icon: "hard-drive", label: t("local.title"), run: () => app.navigate("local") }] : []),
      ...(app.account != null && !directServer ? [{ icon: "users", label: t("jam.title"), run: () => { app.showQueue = false; app.showDevices = true; app.jamOpen = true; } }] : []),
      { icon: "arrow-right-left", label: t("library.migrate"), run: () => app.openSettings("migrate") },
    ]),
    ...(onWeb() && !pwa.installed ? [{ icon: "smartphone", label: t(pwa.ios ? "web.pwa.add_home" : "web.install_app"), run: openInstallSheet }] : []),
    ...(admin.on ? [{ icon: "server", label: t("admin.title"), run: () => { admin.sub = ""; app.navigate("server"); } }] : []),
    // Pages of running plugins; long press: "Hide" (plugin-parts.svelte.ts).
    ...(pl.ui.views ?? []).filter((v) => !isPartHidden(v.id, "page")).map((v) => ({ icon: v.icon ?? "puzzle", label: v.title, run: () => app.openPluginPage(v.id), menu: (e: MouseEvent) => partMenu(e, v.id, "page", v.title) })),
    { icon: "book-open", label: t("update.whats_new"), run: () => (app.changelogOpen = true) },
    { icon: "settings", label: t("nav.settings"), run: () => app.openSettings() },
  ]);
</script>

<div class="back" transition:fade|global={{ duration: 200 }} onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")} onpointerdown={() => { eatTap(); close(); }} role="presentation"
  use:drag={{ axis: "x", move: (dx) => (sx = right ? Math.max(0, dx) : Math.min(0, dx)), end: (dx, _dy, vx) => { if (shouldClose(dx * dir, vx * dir)) { close(); return; } sx = 0; } }}>
  <div data-part="mobile-drawer" use:liquid={"panel"} class="panel" class:right class:dragging={sx !== 0} style:transform="translateX({sx}px)" in:sheetIn|global={{ axis: "x", dir, duration: 300 }} out:sheetOut|global={{ axis: "x", dir, duration: 200 }} onpointerdown={(e) => e.stopPropagation()} role="dialog" tabindex="-1">
    <button data-part="drawer-profile" class="prof" onclick={() => go(() => (app.account ? app.openProfilePage(app.account.handle) : app.openSettings("account")))}>
      <Avatar size={52} />
      <span class="pt">
        <span class="n trunc">{app.account ? `@${app.account.handle}` : t("mobile.signed_out")}</span>
        <span class="s">{app.account ? t("profile.view") : t("account.signin.button")}</span>
      </span>
    </button>
    <span class="rule"></span>
    <div class="body scroll" use:fadeEdges={{ top: 14, bottom: 14 }}>
      {#each rows as r}
        <button data-part="drawer-item" class="mr" onclick={() => go(r.run)} oncontextmenu={r.menu} use:holdMenu={r.menu}>
          <Icon name={r.icon} size={22} color="rgba(255,255,255,.85)" />
          <span class="trunc">{r.label}</span>
        </button>
      {/each}
      <PluginSlot place="sidebar" />
      {#if (mark && gstatus.data) || local || app.update}<span class="sp"></span>{/if}
      {#if mark && gstatus.data}
        <button class="upd gsr" class:solo={!app.update && !local} onclick={() => go(() => { app.settingsDirect = "status"; app.openSettings("status"); })}>
          <span class="ui gsi {mark}"><Icon name={mark === "info" ? "info" : "circle-alert"} size={18} color="#000" /></span>
          <span class="pt">
            <span class="ut trunc">{t(`gstatus.overall.${gstatus.data.overall}`)}</span>
            <span class="s gsm">{gstatus.data.message?.text ?? t("gstatus.tap")}</span>
          </span>
        </button>
      {/if}
      {#if local}
        <button class="upd gsr" class:solo={!app.update} onclick={() => go(() => { app.settingsDirect = "playback"; app.openSettings("playback"); })}>
          <span class="ui lmi"><Icon name={temp ? "hourglass" : "monitor"} size={temp ? 17 : 18} color="#000" /></span>
          <span class="pt">
            <span class="ut trunc">{t(localKey)}</span>
            <span class="s">{t("mode.local.tap")}</span>
          </span>
        </button>
      {/if}
      {#if app.update}
        <button class="upd" onclick={() => go(() => app.runUpdateAction())}>
          <span class="ui"><Icon name={app.updatePhase === "restart" ? "rotate-cw" : app.updatePhase === "downloading" ? "arrow-down" : "arrow-up"} size={18} color="#000" /></span>
          <span class="pt">
            <span class="ut trunc">{app.updateLabel}</span>
            {#if app.updatePhase !== "downloading"}<span class="s">{t(app.updatePhase === "restart" ? "update.restart" : "update.tap")}</span>{/if}
          </span>
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 60; background: rgba(0, 0, 0, .55); touch-action: pan-y; }
  .panel { position: absolute; top: 0; bottom: 0; left: 0; width: min(86vw, calc(360px + var(--safe-left, env(safe-area-inset-left, 0px)))); background: hsl(0 0% 7%); padding: calc(var(--safe-top, env(safe-area-inset-top, 0px)) + 8px) 0 0 var(--safe-left, env(safe-area-inset-left, 0px)); display: flex; flex-direction: column; overflow: hidden; transition: transform .2s var(--ease); }
  .panel.dragging { transition: none; }
  .panel.right { left: auto; right: 0; width: min(86vw, calc(360px + var(--safe-right, env(safe-area-inset-right, 0px)))); padding-left: 0; padding-right: var(--safe-right, env(safe-area-inset-right, 0px)); }
  .prof { flex: none; display: flex; align-items: center; gap: 14px; padding: 14px 16px; text-align: left; }
  .prof:active, .mr:active { background: rgba(255, 255, 255, .06); }
  .pt { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .n { font-size: calc(19px * var(--k)); font-weight: 700; color: #fff; }
  .s { font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .6); }
  .rule { flex: none; height: 1px; margin: 0 16px; background: rgba(255, 255, 255, .1); }
  .body { flex: 1; min-height: 0; display: flex; flex-direction: column; padding: 6px 0 calc(var(--safe-bottom, env(safe-area-inset-bottom, 0px)) + 8px); touch-action: pan-y; }
  .body :global([data-part="plugin-slot"]) { flex: none; margin: 8px 16px; }
  .sp { flex: 1 0 12px; }
  .upd { flex: none; margin: 0 12px 4px; display: flex; align-items: center; gap: 12px; padding: 12px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .06); text-align: left; }
  .upd:active { background: rgba(255, 255, 255, .1); }
  /* Status row: above the update row, both at the bottom (the spacer pushes them down). */
  .gsr:not(.solo) { margin-bottom: 8px; }
  .gsi.down { background: var(--danger); }
  .gsi.issue { background: var(--warn); }
  .gsi.info { background: var(--accent); }
  .ui.lmi { background: hsl(212 95% 62%); }
  .gsm { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  .ui { flex: none; width: 32px; height: 32px; border-radius: var(--corner-md); display: grid; place-items: center; background: var(--accent); }
  .ut { font-size: calc(15px * var(--k)); font-weight: 600; color: #fff; }
  .mr { flex: none; display: flex; align-items: center; gap: 16px; min-height: 52px; padding: 8px 16px; font-size: calc(15px * var(--k)); color: #fff; text-align: left; }
</style>

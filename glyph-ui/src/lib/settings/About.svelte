<script lang="ts">
  import SwapText from "../components/SwapText.svelte";
  // settings/about.rs about + support: Settings > About. Sub-tabs Version,
  // Support, Shortcuts. Version: a card (surface, centred, py 20) with the
  // mark, "Glyph" (20 bold) and the version chip (h 20, radius 6, white 8 %,
  // green dot 6, mono 11.5), Check for updates / Install / Restart buttons,
  // the status line (mono 11.5); then auto update, channel and the
  // introduction (opens onboarding); links (GitHub, X, Releases, Support) last.
  import { onMount, untrack } from "svelte";
  import { slide } from "svelte/transition";
  import { aboutLinks, loadAboutLinks, resolveAboutLinkIcon, resolveAboutLinkLabel, resolveAboutLinkUrl } from "../about-links.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { restartApp } from "../restart.svelte";
  import { t, tf } from "../i18n.svelte";
  import Button from "../components/Button.svelte";
  import ReleaseNotes from "../components/ReleaseNotes.svelte";
  import Icon from "../components/Icon.svelte";
  import ErrorCode from "../components/ErrorCode.svelte";
  import Surface from "./Surface.svelte";
  import Row from "./Row.svelte";
  import Rows from "./Rows.svelte";
  import Tog from "./Tog.svelte";
  import Segmented from "./Segmented.svelte";
  import LinkButton from "./LinkButton.svelte";
  import PluginHost from "./PluginHost.svelte";
  import Spin from "./Spin.svelte";
  import Support from "./Support.svelte";
  import Shortcuts from "./Shortcuts.svelte";
  import AppOnly from "./AppOnly.svelte";
  import AdvHint from "./AdvHint.svelte";
  import NoteLogo from "../overlays/NoteLogo.svelte";
  import { onWeb } from "../web";
  import { openInstallSheet, pwa } from "../pwa.svelte";
  import { copyText, errText, isMobile } from "./util";
  import { ERROR_CODES, displayErrorCode, extractErrorCode, stripErrorCode } from "../errors";
  import { recentErrors } from "../recent-errors.svelte";
  import { replayAllGuides } from "../guides.svelte";
  import type { UpdateState } from "./types";
  let { sub = 0 }: { sub?: number } = $props();

  $effect(() => {
    void app.config.service_domain;
    void loadAboutLinks();
  });

  let u = $state({ checking: false, installing: null as [number, number] | null, installed: false, error: null as string | null, status: { kind: "none" } as UpdateState, suggested_variant: null as "hyperos" | "originos" | "standard" | null });
  const android = $derived(app.platform === "android");
  /** The web player is always the newest version: no updates to check. */
  const web = onWeb();

  async function sync() {
    const s = await backend().call<typeof u | undefined>("update_state");
    if (s) Object.assign(u, s);
  }
  onMount(() => { if (web) return; sync(); const id = setInterval(() => u.installing && sync(), 700); return () => clearInterval(id); });

  // An update that downloads in the background shows here too.
  $effect(() => { void app.updatePhase; if (!web) untrack(() => void sync()); });

  async function check() {
    u.checking = true; u.error = null;
    try { u.status = (await backend().call<UpdateState>("update_check", { manual: true })) ?? u.status; }
    catch (e) { u.error = errText(e); }
    u.checking = false;
  }
  async function install() {
    u.installing = [0, 0]; u.error = null;
    try { await backend().call("update_install"); u.installed = true; if (android) app.toastInfo(t("update.android_confirm")); }
    catch (e) { u.error = errText(e); }
    u.installing = null;
    sync();
  }
  const restart = () => restartApp("app");

  const status = $derived.by((): [string, string] => {
    if (u.checking) return [t("update.checking"), "rgba(255,255,255,.6)"];
    if (u.installing) { const [d, n] = u.installing; return [tf("update.downloading", { p: n > 0 ? Math.floor((d * 100) / n) : 0 }), "#fff"]; }
    if (u.installed) return [t(android ? "update.android_confirm" : "update.installed"), "var(--ok)"];
    if (u.error) return [tf("update.error", { e: stripErrorCode(u.error) }), "var(--warn)"];
    const s = u.status;
    if (s.kind === "up_to_date") return [tf("update.up_to_date", { v: s.current }), "var(--ok)"];
    if (s.kind === "skipped") return [t("update.skipped"), "rgba(255,255,255,.55)"];
    if (s.kind === "available" && s.downgrade) return [tf("update.back_to_stable", { v: s.version.replace(/^v/, "") }), "rgba(255,255,255,.85)"];
    if (s.kind === "available") return [tf("update.badge", { v: s.version.replace(/^v/, "") }), "var(--ok)"];
    return [t("update.not_checked"), "rgba(255,255,255,.55)"];
  });
  const updateErrCode = $derived(u.error ? (extractErrorCode(u.error) ?? ERROR_CODES.GX_UPD_001) : null);
  $effect(() => {
    if (u.error && updateErrCode) recentErrors.record(updateErrCode, stripErrorCode(u.error));
  });
  let showErrors = $state(false);
  let copiedAll = $state(false);
  let copiedId = $state<number | null>(null);
  function fmtErrTime(at: number): string {
    try {
      return new Date(at).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
    } catch { return ""; }
  }
  async function copyOne(id: number, code: string) {
    if (await copyText(code)) {
      copiedId = id;
      setTimeout(() => { if (copiedId === id) copiedId = null; }, 1400);
    }
  }
  async function copyAllErrors() {
    if (await copyText(recentErrors.formatAll())) {
      copiedAll = true;
      setTimeout(() => (copiedAll = false), 1500);
    }
  }
  const avail = $derived(u.status.kind === "available" ? u.status : null);
  const installable = $derived(!!avail && avail.can_self_install && (!u.installed || android) && !u.installing);
  const prerelease = $derived(app.config.updates.channel === "prerelease");
  const manual = $derived(avail && !avail.can_self_install
    ? tf(app.platform === "ios" ? "update.ios" : avail.downgrade && android ? "update.back_to_stable_android" : avail.release_package ? "update.release_package" : "update.package_manager", { url: avail.html_url })
    : null);

  /** Switching the channel checks right away: back on Stable after a
   * Latest build, the newest stable version can then be installed. */
  async function setChannel(latest: boolean) {
    await app.setConfig((c) => { c.updates.channel = latest ? "prerelease" : "stable"; });
    if (!u.installing && !u.installed) void check();
  }

  function intro() { app.settingsOpen = false; app.onboarding = true; }
  function guide() { app.openFeatureGuide(0); }
  void copyText;
</script>

{#if sub === 1}
  <Support />
{:else if sub === 2 && !isMobile()}
  <Shortcuts />
{:else}
  <PluginHost page="about">
    <div class="col">
      <Surface gap={10} pad={20}>
        <div class="card">
          <NoteLogo rowH={9} />
          <div class="nm"><span class="g">Glyph</span><span class="ver"><span class="dot"></span><span class="mono">v{app.version}</span></span></div>
          <div class="acts">
            {#if !web}<button class="chk" onclick={check} disabled={u.checking}><Icon name="refresh-cw" size={14} color="rgba(255,255,255,.85)" /><span>{t("update.check")}</span></button>{/if}
            {#if installable}<Button kind="primary" onclick={install}>{avail?.downgrade ? tf("update.install_stable", { v: avail.version.replace(/^v/, "") }) : t("update.install")}</Button>{/if}
            {#if u.installed && !android}<Button kind="primary" onclick={restart}>{t("update.restart")}</Button>{/if}
          </div>
          {#if !web}<div class="mono st" style:color={status[1]}>{#if u.checking}<Spin label={status[0]} />{:else}{status[0]}{#if updateErrCode} <ErrorCode code={updateErrCode} compact />{/if}{/if}</div>{/if}
          {#if avail?.notes?.trim()}
            <div class="wn">
              <div class="wn-head">{t("update.whats_new")}</div>
              <ReleaseNotes notes={avail.notes} maxHeight="198px" />
            </div>
          {/if}
        </div>
      </Surface>
      <div class="gap"></div>
      <Rows>
        {#if web}
        <Row label={t(pwa.ios ? "web.pwa.add_home" : "web.pwa.row_title")} info={t(pwa.installed ? "web.pwa.installed_desc" : (pwa.ios ? "web.pwa.sub_ios" : "web.pwa.sub"))}>
          {#if pwa.installed}
            <span class="pwa-ok"><Icon name="check" size={14} color="var(--ok)" /><span>{t("web.pwa.installed_badge")}</span></span>
          {:else}
            <Button kind="primary" icon="download" onclick={openInstallSheet}>{t(pwa.ios ? "web.pwa.banner.add" : "web.pwa.banner.install")}</Button>
          {/if}
        </Row>
        <AppOnly />
        {:else}
        {#if u.suggested_variant}
        <Row
          label={t(`variant_prompt.${u.suggested_variant}_title`)}
          info={t(`variant_prompt.${u.suggested_variant}_body`)}
        >
          <Button kind="primary" icon="download" onclick={() => backend().call("open_url", { url: "https://github.com/glyphmusic/apps/releases" })}>{t("variant_prompt.download")}</Button>
        </Row>
        {/if}
        <Row label={t("update.auto")} info={t("sp.about.auto.desc")}>
          <Tog on={app.config.updates.auto_install} onchange={(v) => app.setAutoInstall(v)} label={t("update.auto")} />
        </Row>
        <Row label={t("update.prompt_show")} info={t("update.prompt_show.desc")}>
          <Tog on={!app.updatePromptOff} onchange={(v) => app.setUpdatePromptOff(!v)} label={t("update.prompt_show")} />
        </Row>
        {/if}
        <Row label={t("sp.about.intro")} info={t("sp.about.intro.desc")}>
          <Button onclick={intro}>{t("sp.about.intro.open")}</Button>
        </Row>
        <Row label={t("sp.about.guide")} info={t("sp.about.guide.desc")}>
          <Button onclick={guide}>{t("sp.about.intro.open")}</Button>
        </Row>
        <Row label={t("sp.about.tips")} info={t("sp.about.tips.desc")}>
          <Button onclick={() => { replayAllGuides(); app.settingsOpen = false; app.navigate("home"); }}>{t("sp.about.tips.replay")}</Button>
        </Row>
        <Row label={t("about.recent_errors")} info={t("about.recent_errors.desc")}>
          <Button onclick={() => (showErrors = !showErrors)}>
            {showErrors ? t("about.recent_errors.hide") : t("about.recent_errors.show")}{#if recentErrors.items.length > 0} ({recentErrors.items.length}){/if}
          </Button>
        </Row>
        {#if showErrors}
          <div class="re-box" transition:slide={{ duration: 200 }}>
            {#if recentErrors.items.length === 0}
              <div class="re-empty">{t("about.recent_errors.empty")}</div>
            {:else}
              <div class="re-head">
                <button type="button" class="re-act" onclick={copyAllErrors}>
                  <Icon name={copiedAll ? "check" : "copy"} size={13} />
                  <SwapText text={copiedAll ? t("error.code.copied") : t("about.recent_errors.copy_all")} />
                </button>
                <button type="button" class="re-act" onclick={() => recentErrors.clear()}>
                  <Icon name="trash-2" size={13} />
                  <span>{t("about.recent_errors.clear")}</span>
                </button>
              </div>
              <div class="re-list">
                {#each recentErrors.items as item (item.id)}
                  <div class="re-row">
                    <span class="re-time mono">{fmtErrTime(item.at)}</span>
                    <span class="re-msg" title={item.message}>{item.message || displayErrorCode(item.code)}</span>
                    <ErrorCode code={item.code} compact separator={false} />
                    <button type="button" class="re-cp" onclick={() => copyOne(item.id, item.code)} title={t("error.code.copy")} aria-label={t("error.code.copy")}>
                      <Icon name={copiedId === item.id ? "check" : "copy"} size={13} color={copiedId === item.id ? "var(--ok)" : undefined} />
                    </button>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
        {#if manual}<div class="srow man" transition:slide={{ duration: 180 }}>{manual}</div>{/if}
      </Rows>
      {#if !web}
        <AdvHint>
          <Rows>
            <Row label={t("update.channel")} info={t("sp.about.channel.latest_desc")}>
              <Segmented value={prerelease} options={[{ value: false, label: t("update.channel.stable") }, { value: true, label: t("update.channel.latest") }]}
                onpick={setChannel} />
            </Row>
          </Rows>
        </AdvHint>
      {/if}
      <!-- Links at the very bottom of the page, loaded from the service domain. -->
      {#if aboutLinks.items.length > 0}
        <div class="links">
          {#each aboutLinks.items as link (link.id)}
            <LinkButton icon={resolveAboutLinkIcon(link)} label={resolveAboutLinkLabel(link)} url={resolveAboutLinkUrl(link)} />
          {/each}
        </div>
      {/if}
    </div>
  </PluginHost>
{/if}

<style>
  .col { display: flex; flex-direction: column; }
  .gap { height: 10px; }
  .card { display: flex; flex-direction: column; align-items: center; gap: 10px; }
  .nm { display: flex; align-items: center; gap: 8px; }
  .g { font-size: calc(20px * var(--k)); font-weight: 700; color: #fff; }
  .ver { height: 20px; padding: 0 7px; display: flex; align-items: center; gap: 5px; border-radius: 6px; background: rgba(255, 255, 255, .08); }
  .ver .mono { font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .85); }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--ok); }
  .acts { padding-top: 6px; display: flex; flex-wrap: wrap; justify-content: center; align-items: center; gap: 8px; }
  .chk { height: 34px; padding: 0 14px; display: flex; align-items: center; gap: 8px; border-radius: 8px; background: rgba(255, 255, 255, .08); font-size: calc(13.5px * var(--k)); color: #fff; transition: background-color .12s; }
  .chk:hover:not(:disabled) { background: rgba(255, 255, 255, .13); }
  .chk:disabled { opacity: .6; cursor: default; }
  .st { font-size: calc(11.5px * var(--k)); text-align: center; }
  .wn { display: flex; flex-direction: column; gap: 8px; width: 100%; max-width: 420px; text-align: left; }
  .wn-head { font-size: var(--sm); font-weight: 600; color: rgba(255, 255, 255, .85); }
  .links { padding: 20px 0 8px; display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  .pwa-ok { height: 30px; padding: 0 11px; border-radius: 999px; background: rgba(255, 255, 255, .07); display: inline-flex; align-items: center; gap: 6px; font-size: calc(12.5px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .86); }
  .man { padding: 12px 0; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); }
  /* The open list belongs to its row: no hairline behind its round corners. */
  .col :global(.rows > .srow:has(+ .re-box)) { border-bottom-color: transparent; }
  .re-box { margin-bottom: 14px; padding: 10px 12px; border-radius: 10px; background: rgba(255, 255, 255, .04); display: flex; flex-direction: column; gap: 8px; }
  .re-empty { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .5); padding: 4px 2px; }
  .re-head { display: flex; align-items: center; justify-content: flex-end; gap: 6px; }
  .re-act { display: inline-flex; align-items: center; gap: 5px; height: 26px; padding: 0 8px; border-radius: 6px; background: rgba(255, 255, 255, .06); font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .8); transition: background-color .12s; }
  .re-act:hover { background: rgba(255, 255, 255, .12); color: #fff; }
  .re-list { display: flex; flex-direction: column; gap: 6px; max-height: 220px; overflow: auto; }
  .re-row { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border-radius: 8px; background: rgba(255, 255, 255, .03); min-width: 0; }
  .re-time { font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .45); flex: none; }
  .re-msg { flex: 1; min-width: 0; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .82); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .re-cp { flex: none; width: 26px; height: 26px; border-radius: 6px; display: grid; place-items: center; color: rgba(255, 255, 255, .65); transition: background-color .12s, color .12s; }
  .re-cp:hover { background: rgba(255, 255, 255, .08); color: #fff; }
</style>

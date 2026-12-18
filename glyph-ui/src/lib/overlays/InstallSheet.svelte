<script lang="ts">
  // Flat install sheet (bottom sheet on compact/mobile, modal on desktop) for
  // adding Glyph Web as a standalone PWA / iOS Home Screen pseudo-app.
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { getAppUrl } from "../web";
  import { closeInstallSheet, pwa, triggerNativeInstall } from "../pwa.svelte";
  import { drag, sheetIn, sheetOut, shouldClose } from "../compact/cstate.svelte";

  let pull = $state(0);
  let sheetEl: HTMLDivElement | undefined = $state();
  let installing = $state(false);
  let copiedUrl = $state(false);

  const close = () => closeInstallSheet();

  async function installNow() {
    installing = true;
    const outcome = await triggerNativeInstall();
    installing = false;
    if (outcome === "accepted") {
      app.toast(t("web.pwa.installed_toast"));
    }
  }

  async function copyPageUrl() {
    try {
      await navigator.clipboard.writeText(`${location.origin}${import.meta.env.BASE_URL}`);
      copiedUrl = true;
      setTimeout(() => (copiedUrl = false), 2000);
    } catch { /* clipboard blocked */ }
  }
</script>

{#snippet steps(keys: string[])}
  <ol class="steps">
    {#each keys as k, i (k)}
      <li>
        <span class="num">{i + 1}</span>
        <span class="step-tx">
          <b>{t(`${k}.title`)}</b>
          <span>{t(`${k}.desc`)}</span>
        </span>
      </li>
    {/each}
  </ol>
{/snippet}

{#snippet content()}
  <p class="sub">{t(pwa.ios ? "web.pwa.sub_ios" : "web.pwa.sub")}</p>

  {#if pwa.canPrompt}
    <div class="cta">
      <button class="act pri" disabled={installing} onclick={installNow}>
        {installing ? t("web.pwa.installing") : t("web.pwa.install_now")}
      </button>
      <p class="hint">{t("web.pwa.prompt_hint")}</p>
    </div>
  {:else if pwa.ios}
    {#if !pwa.iosSafari}
      <div class="safari-note">
        <span class="sn-tx">{t("web.pwa.ios_use_safari")}</span>
        <button class="sn-copy" onclick={copyPageUrl}>{t(copiedUrl ? "share.copied" : "ctx.copy_link")}</button>
      </div>
    {/if}
    {@render steps(["web.pwa.ios.step1", "web.pwa.ios.step2", "web.pwa.ios.step3"])}
  {:else if pwa.macSafari}
    {@render steps(["web.pwa.mac.step1", "web.pwa.mac.step2"])}
  {:else}
    {@render steps(["web.pwa.other.step1", "web.pwa.other.step2"])}
  {/if}
{/snippet}

{#snippet native()}
  {#if !pwa.ios}
    <a class="native" href={getAppUrl()} target="_blank" rel="noopener noreferrer" onclick={close}>
      <span class="nt">
        <b>{t("web.pwa.native.title")}</b>
        <span>{t("web.pwa.native.sub")}</span>
      </span>
      <Icon name="external-link" size={15} color="var(--dim)" />
    </a>
  {/if}
{/snippet}

<div
  class="dim"
  class:modal={!app.compact}
  transition:fade|global={{ duration: 180 }}
  onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")}
  onpointerdown={close}
  role="presentation"
>
  {#if app.compact}
    <div
      class="sheet"
      bind:this={sheetEl}
      style:transform="translateY({pull}px)"
      class:settle={pull === 0}
      in:sheetIn|global={{ duration: 340 }}
      out:sheetOut|global={{ duration: 200 }}
      onpointerdown={(e) => e.stopPropagation()}
      role="dialog"
      aria-label={t("web.pwa.title")}
      tabindex="-1"
      use:drag={{
        axis: "y",
        onlyAtTop: () => (sheetEl?.scrollTop ?? 0) <= 0,
        move: (_, dy) => (pull = Math.max(0, dy)),
        end: (_, dy, _vx, vy) => {
          if (shouldClose(dy, vy)) { close(); return; }
          pull = 0;
        },
      }}
    >
      <div class="grab">
        <span class="hdl"></span>
        <div class="title">{t(pwa.ios ? "web.pwa.title_ios" : "web.pwa.title")}</div>
      </div>
      <div class="inner">{@render content()}</div>
      {#if !pwa.ios}<div class="sfoot">{@render native()}</div>{/if}
    </div>
  {:else}
    <div
      class="box"
      in:scale|global={{ start: 0.96, duration: 180, easing: cubicOut }}
      out:fade|global={{ duration: 130 }}
      onpointerdown={(e) => e.stopPropagation()}
      role="dialog"
      aria-label={t("web.pwa.title")}
      tabindex="-1"
    >
      <div class="head">
        <div class="tt">{t(pwa.ios ? "web.pwa.title_ios" : "web.pwa.title")}</div>
        <IconButton name="x" size={18} onclick={close} />
      </div>
      {@render content()}
      {@render native()}
    </div>
  {/if}
</div>

<style>
  .dim { position: fixed; inset: 0; z-index: 70; background: rgba(0, 0, 0, .55); }
  .dim.modal { display: grid; place-items: center; padding: 20px; }

  /* phone sheet (same build as McpApprove / AddShared bs-*) */
  .sheet {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    max-height: min(82vh, calc(100vh - var(--safe-top, env(safe-area-inset-top)) - 16px));
    max-width: var(--sheet-max);
    margin-inline: auto;
    border-radius: var(--corner-lg) var(--corner-lg) 0 0;
    border-top: 1px solid rgba(255, 255, 255, .08);
    background: hsl(0 0% 8%);
    box-shadow: 0 -12px 40px rgba(0, 0, 0, .6);
    padding-bottom: max(10px, var(--safe-bottom, env(safe-area-inset-bottom)));
    display: flex;
    flex-direction: column;
    overflow-y: auto;
  }
  .sheet.settle { transition: transform .24s var(--ease); }
  .grab { flex: none; padding: 0 10px 10px; border-bottom: 1px solid rgba(255, 255, 255, .07); }
  .hdl { display: block; width: 36px; height: 4px; margin: 10px auto 6px; border-radius: 999px; background: rgba(255, 255, 255, .25); }
  .title { padding: 2px 6px 0; font-size: calc(16px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .95); }
  .inner { padding: 14px 16px; display: flex; flex-direction: column; gap: 14px; }
  .sfoot { flex: none; padding: 10px 14px 4px; border-top: 1px solid rgba(255, 255, 255, .07); }

  /* computer dialog */
  .box { width: 460px; max-width: 100%; max-height: calc(100dvh - 40px); overflow-y: auto; padding: 24px; border-radius: var(--corner-md); background: #171717; display: flex; flex-direction: column; gap: 18px; }
  .head { display: flex; align-items: center; gap: 10px; }
  .tt { flex: 1; font-size: calc(20px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .95); }

  .sub { margin: 0; font-size: calc(14px * var(--k)); line-height: 1.45; color: rgba(255, 255, 255, .7); }

  .cta { display: flex; flex-direction: column; gap: 8px; }
  .act { width: 100%; height: 46px; border-radius: var(--corner-control); font-size: calc(15px * var(--k)); font-weight: 700; text-align: center; transition: transform .14s var(--ease), opacity .12s; }
  .act:active { transform: scale(.98); }
  .act:disabled { opacity: .6; }
  .act.pri { background: #fff; color: #000; }
  .hint { margin: 0; font-size: var(--sm); color: rgba(255, 255, 255, .45); text-align: center; }

  .safari-note { padding: 10px 12px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .06); display: flex; align-items: center; gap: 10px; }
  .sn-tx { flex: 1; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .85); line-height: 1.35; }
  .sn-copy { flex: none; height: 30px; padding: 0 12px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .12); font-size: calc(12px * var(--k)); font-weight: 600; color: #fff; }
  .sn-copy:active { background: rgba(255, 255, 255, .2); }

  .steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 14px; }
  .steps li { display: flex; align-items: flex-start; gap: 12px; }
  .num { flex: none; width: 24px; height: 24px; border-radius: 50%; background: rgba(255, 255, 255, .1); display: grid; place-items: center; font-size: calc(12px * var(--k)); font-weight: 700; color: #fff; }
  .step-tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; padding-top: 2px; }
  .step-tx b { font-size: calc(14px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .step-tx span { font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .55); line-height: 1.4; }

  .native { display: flex; align-items: center; gap: 12px; padding: 10px 6px; border-radius: var(--corner-md); transition: background-color .12s; }
  .native:hover { background: rgba(255, 255, 255, .05); }
  .native:active { background: rgba(255, 255, 255, .08); }
  .nt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .nt b { font-size: calc(13px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .9); }
  .nt span { font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .45); }
</style>

<script lang="ts">
  // One-time modal shown to returning users when the refreshed UI (Figtree +
  // filled icons) rolls out. Lets them preview and switch font/icons right
  // away or jump to Settings > Appearance.
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { iconOv } from "../icon-overrides.svelte";
  import ModalLayer from "./ModalLayer.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import Segmented from "../settings/Segmented.svelte";

  const uiFont = $derived<"figtree" | "onest" | "inter">(
    app.config.ui.font === "onest" || app.config.ui.font === "inter" ? app.config.ui.font : "figtree",
  );
  const iconStyle = $derived<"filled" | "outline">(
    app.config.ui.icon_style === "outline" ? "outline" : "filled",
  );
  const fontOptions: { value: "figtree" | "onest" | "inter"; label: string }[] = [
    { value: "figtree", label: "Figtree" },
    { value: "onest", label: "Onest" },
    { value: "inter", label: "Inter" },
  ];
  const iconOptions = $derived<{ value: "filled" | "outline"; label: string }[]>([
    { value: "filled", label: t("sp.appearance.icons.filled") },
    { value: "outline", label: t("sp.appearance.icons.outline") },
  ]);
  const sampleIcons = $derived([
    "house",
    "search",
    "library",
    "disc-3",
    iconOv.style === "filled" ? "heart-fill" : "heart",
    "settings",
  ]);

  function close() {
    app.uiRefreshOpen = false;
  }

  function openAppearance() {
    app.uiRefreshOpen = false;
    app.openSettings("appearance");
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      close();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div transition:fade|global={{ duration: 160 }}>
  <ModalLayer dim={0.55} blur={16} vis={1} z={84} onbackdrop={close}>
    <div class="card" role="dialog" aria-modal="true" aria-label={t("ui_refresh.title")} transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }}>
    <div class="head">
      <div class="htx">
        <div class="title">{t("ui_refresh.title")}</div>
        <div class="sub">{t("ui_refresh.modal_body")}</div>
      </div>
      <button type="button" class="xbtn" onclick={close} aria-label={t("tip.x")}>
        <Icon name="x" size={16} color="var(--dim)" />
      </button>
    </div>

    <div class="preview" aria-hidden="true">
      <div class="p-icons">
        {#each sampleIcons as name}
          <span class="p-ic"><Icon {name} size={20} color="var(--text)" /></span>
        {/each}
      </div>
      <div class="p-tx">
        <span class="p-h">glyph</span>
        <span class="p-b">Figtree · Onest · Inter</span>
      </div>
    </div>

    <div class="opts">
      <div class="opt">
        <span class="lab">{t("sp.appearance.font")}</span>
        <Segmented value={uiFont} options={fontOptions} onpick={(f) => app.setConfig((c) => { c.ui.font = f; })} />
      </div>
      <div class="opt">
        <span class="lab">{t("sp.appearance.icons")}</span>
        <Segmented value={iconStyle} options={iconOptions} onpick={(s) => app.setConfig((c) => { c.ui.icon_style = s; })} />
      </div>
    </div>

    <div class="foot">
      <Button onclick={openAppearance}>{t("ui_refresh.action")}</Button>
      <Button kind="primary" onclick={close}>{t("ui_refresh.done")}</Button>
    </div>
    </div>
  </ModalLayer>
</div>

<style>
  .card {
    width: min(calc(100vw - 32px), 440px);
    padding: 22px;
    border-radius: var(--corner-lg);
    background: rgba(19, 19, 19, .985);
    display: flex;
    flex-direction: column;
    gap: 16px;
    font-family: var(--font);
  }
  .head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
  .htx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .title { font-size: calc(17px * var(--k)); font-weight: 700; color: var(--text); line-height: 1.25; }
  .sub { font-size: calc(13px * var(--k)); color: var(--dim); line-height: 1.45; }
  .xbtn {
    flex: none;
    width: 30px;
    height: 30px;
    border-radius: var(--corner-control);
    display: grid;
    place-items: center;
    transition: background-color .12s ease-out;
  }
  .xbtn:hover { background: var(--hover); }

  .preview {
    padding: 14px 16px;
    border-radius: var(--corner-md);
    background: #0e0e10;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .p-icons { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .p-ic {
    width: 36px;
    height: 36px;
    border-radius: var(--corner-md);
    background: rgba(255, 255, 255, .05);
    display: grid;
    place-items: center;
  }
  .p-tx { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; }
  .p-h { font-size: calc(16px * var(--k)); font-weight: 700; letter-spacing: -0.03em; color: var(--text); }
  .p-b { font-size: calc(12.5px * var(--k)); color: var(--dim); }

  .opts { display: flex; flex-direction: column; gap: 10px; }
  .opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .lab { font-size: calc(13.5px * var(--k)); font-weight: 500; color: var(--text); }

  .foot {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }
</style>

<script lang="ts">
  // settings/appearance.rs appearance + theme_swatches: language, visual text
  // size card, background shape + theme + glow intensity & reactivity,
  // background picture (own or from plugins), mini
  // player style, ASCII covers & effects, throttle, startup animation.
  import { onMount } from "svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { LANGS } from "../i18n.svelte";
  import Row from "./Row.svelte";
  import Rows from "./Rows.svelte";
  import Tog from "./Tog.svelte";
  import Select from "./Select.svelte";
  import Segmented from "./Segmented.svelte";
  import PluginHost from "./PluginHost.svelte";
  import TextScaleVisual from "./TextScaleVisual.svelte";
  import { glass } from "../glass/glass.svelte";
  import VisualCard from "./VisualCard.svelte";
  import GlassVisual from "./GlassVisual.svelte";
  import GlowVisual from "./GlowVisual.svelte";
  import BackgroundVisual from "./BackgroundVisual.svelte";
  import MiniPlayerVisual from "./MiniPlayerVisual.svelte";
  import AsciiVisual from "./AsciiVisual.svelte";
  import PerformanceVisual from "./PerformanceVisual.svelte";
  import RenderVisual from "./RenderVisual.svelte";
  import AdvHint from "./AdvHint.svelte";
  import { loadPlugins, pl } from "./plugins-state.svelte";
  import { onWeb } from "../web";
  import { isMobile } from "./util";
  import { motion, setMotion, type MotionPref } from "../ui.svelte";

  import HomeSettings from "./HomeSettings.svelte";
  import { playerAt, sideRight } from "../layout.svelte";
  import { pins, setPinned } from "../shell/indicators.svelte";
  import { setVideoBeta, videoBeta } from "../video-beta.svelte";
  let { sub = 0 }: { sub?: number } = $props();
  onMount(() => { if (!onWeb() && !pl.loaded) loadPlugins(); });

  const mobile = $derived(isMobile());
  const v = $derived(app.config.visuals);
  const langOptions = LANGS.map(([code, name]) => ({ value: code as string, label: name }));
  const lang = $derived(LANGS.find(([c]) => c === (app.config.language || ""))?.[0] ?? LANGS.find(([c]) => c === document.documentElement.lang)?.[0] ?? "en");
  const uiFont = $derived<"figtree" | "onest" | "inter">(app.config.ui.font === "onest" || app.config.ui.font === "inter" ? app.config.ui.font : "figtree");
  const iconStyle = $derived<"filled" | "outline">(app.config.ui.icon_style === "outline" ? "outline" : "filled");
  const fontOptions: { value: "figtree" | "onest" | "inter"; label: string }[] = [
    { value: "figtree", label: "Figtree" },
    { value: "onest", label: "Onest" },
    { value: "inter", label: "Inter" },
  ];
  const iconOptions = $derived<{ value: "filled" | "outline"; label: string }[]>([
    { value: "filled", label: t("sp.appearance.icons.filled") },
    { value: "outline", label: t("sp.appearance.icons.outline") },
  ]);
  // Sidebar (desktop) or profile picture (mobile) side, and the desktop player's place.
  const side = $derived<"left" | "right">(sideRight() ? "right" : "left");
  const sideOptions = $derived<{ value: "left" | "right"; label: string }[]>([
    { value: "left", label: t("sp.appearance.side.left") },
    { value: "right", label: t("sp.appearance.side.right") },
  ]);
  const player = $derived<"bottom" | "top">(playerAt() === "top" ? "top" : "bottom");
  const playerOptions = $derived<{ value: "bottom" | "top"; label: string }[]>([
    { value: "bottom", label: t("sp.appearance.player.bottom") },
    { value: "top", label: t("sp.appearance.player.top") },
  ]);
  const motionOptions = $derived<{ value: MotionPref; label: string }[]>([
    { value: "system", label: t("sp.appearance.motion.system") },
    { value: "reduce", label: t("sp.appearance.motion.reduce") },
    { value: "full", label: t("sp.appearance.motion.full") },
  ]);
</script>

{#if sub === 1}
  <HomeSettings />
{:else if sub === 2}
  <div class="col">
    {#if app.account}
      <Rows>
        <Row label={t("sp.video")} info={t("sp.video.desc")}>
          <Tog label={t("sp.video")} on={videoBeta.on} onchange={setVideoBeta} />
        </Row>
      </Rows>
    {/if}
    {#if !mobile}
      <VisualCard alwaysVisible label={t("glass.music")}>
        {#snippet right()}
          <Tog on={glass.musicStyle} label={t("glass.music")} describedBy="music-plugin-info" onchange={on => glass.musicStyle = on} />
        {/snippet}
        <p class="notice" id="music-plugin-info">{t("glass.music.desc")}</p>
      </VisualCard>
    {/if}
    <GlassVisual />
  </div>
{:else}
<PluginHost page="appearance">
  <div class="col">
    <Rows>
      <Row label={t("settings.language")} info={t("sp.appearance.lang.desc")}>
        <Select value={lang} options={langOptions} onpick={(c) => app.setConfig((cfg) => { cfg.language = c; })} />
      </Row>
      <Row label={t("sp.appearance.motion")} info={t("sp.appearance.motion.desc")}>
        <Segmented value={motion.pref} options={motionOptions} onpick={setMotion} />
      </Row>
    </Rows>

    <Rows>
      <Row label={t(mobile ? "sp.appearance.pfp" : "sp.appearance.sidebar")} info={t(mobile ? "sp.appearance.pfp.desc" : "sp.appearance.sidebar.desc")}>
        <Segmented value={side} options={sideOptions} onpick={(x) => app.setConfig((cfg) => { cfg.ui.sidebar_side = x; })} />
      </Row>
      {#if !mobile}
        <Row label={t("sp.appearance.player")} info={t("sp.appearance.player.desc")}>
          <Segmented value={player} options={playerOptions} onpick={(x) => app.setConfig((cfg) => { cfg.ui.player_position = x; })} />
        </Row>
      {/if}
    </Rows>

    <Rows>
      <Row label={t("connection.pin")} info={t("connection.pin.desc")}>
        <Tog label={t("connection.pin")} on={pins.connection} onchange={(v) => setPinned("connection", v)} />
      </Row>
      <Row label={t("mode.pin")} info={t("mode.pin.desc")}>
        <Tog label={t("mode.pin")} on={pins.mode} onchange={(v) => setPinned("mode", v)} />
      </Row>
    </Rows>

    <TextScaleVisual />

    <GlowVisual />

    <BackgroundVisual />

    {#if !onWeb() && !mobile}
      <MiniPlayerVisual />
    {/if}

    <AsciiVisual />

    <PerformanceVisual />

    <Rows>
      <Row label={t("np.bg.title")} info={t("np.bg.desc")}>
        <Segmented
          value={app.npBgMode}
          options={[
            { value: "off" as const, label: t("np.bg.off") },
            { value: "cover" as const, label: t("np.bg.cover") },
            { value: "artist" as const, label: t(mobile ? "np.bg.fullcover" : "np.bg.artist") },
          ]}
          onpick={(m) => app.setNpBgMode(m)}
        />
      </Row>
    </Rows>
    <AdvHint>
      <Rows>
        <Row label={t("sp.appearance.font")} info={t("sp.appearance.font.desc")}>
          <Segmented value={uiFont} options={fontOptions} onpick={(f) => app.setConfig((cfg) => { cfg.ui.font = f; })} />
        </Row>
        <Row label={t("sp.appearance.icons")} info={t("sp.appearance.icons.desc")}>
          <Segmented value={iconStyle} options={iconOptions} onpick={(s) => app.setConfig((cfg) => { cfg.ui.icon_style = s; })} />
        </Row>
        <Row label={t("sp.appearance.list_glow")} info={t("sp.appearance.list_glow.desc")}>
          <Tog on={app.config.ui.list_glow !== false} onchange={(x) => app.setConfig((c) => { c.ui.list_glow = x; })} label={t("sp.appearance.list_glow")} />
        </Row>
        <Row label={t("sp.appearance.cover_color")} info={t("sp.appearance.cover_color.desc")}>
          <Tog on={app.config.ui.np_cover_color !== false} onchange={(x) => app.setConfig((c) => { c.ui.np_cover_color = x; })} label={t("sp.appearance.cover_color")} />
        </Row>
        {#if !mobile}
          <Row label={t("sp.appearance.throttle")} info={t("sp.appearance.throttle.desc")}>
            <Tog on={v.throttle_unfocused} onchange={(x) => app.setConfig((c) => { c.visuals.throttle_unfocused = x; })} label={t("sp.appearance.throttle")} />
          </Row>
        {/if}
        <Row label={t("sp.appearance.startup")} info={t("sp.appearance.startup.desc")}>
          <Tog on={v.startup_animation} onchange={(x) => app.setConfig((c) => { c.visuals.startup_animation = x; })} label={t("sp.appearance.startup")} />
        </Row>
      </Rows>
      <RenderVisual />
    </AdvHint>
  </div>
</PluginHost>
{/if}

<style>
  .notice { margin: 0; color: var(--dim); font-size: var(--sm); line-height: 1.45; }
  .col { display: flex; flex-direction: column; gap: 14px; }
</style>

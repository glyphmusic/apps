<script lang="ts">
  // Glyph Sound popover above the player bar (TitlePopover / CoachMark card
  // style on desktop, swipe-to-dismiss bottom sheet on mobile/compact).
  import { liquid } from "../glass/glass.svelte";
  import { fade, fly, slide } from "svelte/transition";
  import { dialogFocus } from "../dialog-focus";
  import { cubicOut } from "svelte/easing";
  import { drop } from "../motion";
  import Icon from "../components/Icon.svelte";
  import SwapText from "../components/SwapText.svelte";
  import Switch from "../components/Switch.svelte";
  import ThinBar from "../components/ThinBar.svelte";
  import InfoTip from "../settings/InfoTip.svelte";
  import { fmtMs } from "../fmt";
  import { app } from "../state.svelte";
  import { drag, sheetIn, sheetOut, shouldClose } from "../compact/cstate.svelte";
  import { trackKey } from "../api/types";
  import {
    audioFx,
    MAX_PITCH,
    MAX_SPEED,
    MIN_PITCH,
    MIN_SPEED,
    type FoundVersion,
    type FxPreset,
    type TrackAudioFx,
  } from "../audio-fx.svelte";
  import { t } from "../i18n.svelte";
  import { fx, tip } from "../ui.svelte";

  const W = 304;

  let vw = $state(1200);
  let vh = $state(800);
  let pull = $state(0);
  let showAdv = $state(false);
  let showVers = $state(false);

  let m = $state(audioFx.menu);
  $effect.pre(() => {
    if (audioFx.menu) m = audioFx.menu;
  });
  $effect(() => {
    void audioFx.menu;
    pull = 0;
    if (audioFx.menu) {
      audioFx.syncFromConfig(app.config.audio.fx_tracks);
      if (audioFx.active && audioFx.activePreset === null) showAdv = true;
      if (audioFx.preferRealVersions && cur) void audioFx.resolveAllVersions(cur);
    }
  });

  const compact = $derived(app.compact);
  const cur = $derived(app.player.current);
  const curKey = $derived(cur ? trackKey(cur) : "");
  const close = () => audioFx.closeMenu();

  const origin = $derived.by(() => {
    if (!m || compact || typeof document === "undefined") return null;
    const hit = document
      .elementsFromPoint(m.x, m.y)
      .find((e) => !e.closest("[data-audio-fx]") && e.closest("button"));
    const r = hit?.closest("button")?.getBoundingClientRect();
    return r && r.height <= 80 ? r : null;
  });

  const anchorCx = $derived(origin ? origin.left + origin.width / 2 : (m?.x ?? vw / 2));
  const left = $derived(Math.max(12, Math.min(vw - W - 12, anchorCx - W / 2)));
  const arrowLeft = $derived(Math.max(24, Math.min(W - 24, anchorCx - left)));
  const bottom = $derived.by(() => {
    if (!m) return 16;
    const anchorTop = origin ? origin.top : m.y;
    return Math.max(16, vh - anchorTop + 14);
  });

  const speedFrac = $derived((audioFx.speed - MIN_SPEED) / (MAX_SPEED - MIN_SPEED));
  const pitchFrac = $derived((audioFx.pitch - MIN_PITCH) / (MAX_PITCH - MIN_PITCH));
  const reverbFrac = $derived(audioFx.reverbMix / 100);

  const speedChanged = $derived(Math.abs(audioFx.speed - 1.0) > 0.005);
  const pitchChanged = $derived(Math.abs(audioFx.pitch) > 0.05);
  const reverbChanged = $derived(audioFx.reverbMix > 0);
  const preset = $derived(audioFx.activePreset);
  const activeVersion = $derived(
    audioFx.foundVersions.find((v) => trackKey(v.track) === curKey) ?? null,
  );
  const activeTile = $derived.by((): FxPreset | null => {
    if (activeVersion) return activeVersion.kind;
    return preset;
  });
  const hasSaved = $derived(!!audioFx.savedFor(cur));
  const savedExact = $derived(audioFx.matchesSaved(cur));

  const advSummary = $derived.by(() => {
    if (!audioFx.enabled) return t("fx.off");
    const parts: string[] = [];
    if (speedChanged) parts.push(`${audioFx.speed.toFixed(2)}x`);
    if (pitchChanged && !audioFx.linkSpeedPitch) {
      parts.push(`${audioFx.pitch > 0 ? "+" : ""}${audioFx.pitch.toFixed(1)} st`);
    }
    if (reverbChanged) parts.push(`${audioFx.reverbMix}%`);
    return parts.length ? parts.join(" · ") : "1.00x";
  });

  const PRESETS: { id: FxPreset; icon: string; key: string }[] = [
    { id: "normal", icon: "audio-lines", key: "fx.preset.normal" },
    { id: "slowed", icon: "sparkles", key: "fx.preset.slowed" },
    { id: "sped_up", icon: "flame", key: "fx.preset.sped_up" },
  ];

  const VER_ICON: Record<string, string> = { slowed: "sparkles", sped_up: "flame" };
  /** "+1:24" / "-0:31" against the original's length. */
  function delta(ms: number | null | undefined): string {
    const base = audioFx.baseTrack?.duration_ms;
    if (!ms || !base) return "";
    const d = Math.round((ms - base) / 1000);
    if (Math.abs(d) < 2) return "";
    const a = Math.abs(d);
    return `${d > 0 ? "+" : "-"}${Math.floor(a / 60)}:${String(a % 60).padStart(2, "0")}`;
  }

  function fracToSpeed(f: number): number {
    return MIN_SPEED + f * (MAX_SPEED - MIN_SPEED);
  }
  function fracToPitch(f: number): number {
    return MIN_PITCH + f * (MAX_PITCH - MIN_PITCH);
  }
  function fmtSpeed(v: number): string {
    return `${v.toFixed(2)}x`;
  }
  function fmtPitch(st: number): string {
    const clean = Math.abs(st) < 0.05 ? 0 : st;
    return `${clean > 0 ? "+" : ""}${clean.toFixed(1)} st`;
  }

  const syncCfg = (next: Record<string, TrackAudioFx>) => {
    void app.setConfig((c) => { c.audio.fx_tracks = next; });
  };

  function playRealVersion(v: FoundVersion) {
    // Reset live DSP to neutral without turning off the master switch so the
    // official slowed/sped-up track plays cleanly without double-processing.
    audioFx.resetEffects();
    audioFx.recordVersionPick(v, syncCfg);
    void app.play([v.track]);
  }

  async function pickPreset(id: FxPreset) {
    if (id === "normal") {
      if (audioFx.baseTrack && cur && trackKey(audioFx.baseTrack) !== curKey) {
        const orig = audioFx.baseTrack;
        audioFx.resetEffects();
        void app.play([orig]);
        return;
      }
      audioFx.applyPreset("normal");
      return;
    }

    if (audioFx.preferRealVersions && cur) {
      const list = await audioFx.findRealVersions(cur, id);
      if (list.length) {
        playRealVersion(list[0]);
        return;
      }
    }
    audioFx.applyPreset(id);
  }

  function toggleSaveTrack() {
    if (!cur) return;
    if (savedExact) {
      audioFx.removeForTrack(cur, syncCfg);
      app.toastInfo(t("fx.song_removed"));
    } else {
      audioFx.saveForTrack(cur, syncCfg);
      app.toastInfo(t("fx.song_saved"));
    }
  }

  async function toggleRealVersions(next: boolean) {
    audioFx.setPreferRealVersions(next);
    if (!next) {
      showVers = false;
      // If currently playing an official version, switch back to the original
      // track and apply the matching live DSP preset instead.
      const kind = activeVersion?.kind ?? null;
      if (audioFx.baseTrack && cur && trackKey(audioFx.baseTrack) !== curKey) {
        const orig = audioFx.baseTrack;
        if (kind) audioFx.applyPreset(kind);
        void app.play([orig]);
      }
      return;
    }
    if (cur) {
      const list = await audioFx.resolveAllVersions(cur);
      if (preset === "slowed" || preset === "sped_up") {
        const match = list.find((v) => v.kind === preset);
        if (match) playRealVersion(match);
      }
    }
  }
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} />

{#snippet fxBody()}
  <div class="modes" role="radiogroup" aria-label={t("fx.title")}>
    {#each PRESETS as p (p.id)}
      {@const on = activeTile === p.id}
      <button
        type="button"
        class="mode"
        class:on
        role="radio"
        aria-checked={on}
        onclick={() => void pickPreset(p.id)}
      >
        <Icon name={p.icon} size={15} color={on ? "var(--accent)" : undefined} />
        <span>{t(p.key)}</span>
      </button>
    {/each}
  </div>

  <!-- Clean grouped rows: Official versions dropdown (only when enabled) + Save for song + Advanced dropdown -->
  <div class="card">
    {#if audioFx.preferRealVersions && (audioFx.searchingVersions || audioFx.foundVersions.length)}
      <div class="arow-wrap" transition:slide={{ duration: fx.reduce ? 0 : 180, easing: cubicOut }}>
        <button
          type="button"
          class="arow"
          aria-expanded={showVers}
          disabled={audioFx.searchingVersions}
          onclick={() => (showVers = !showVers)}
        >
          <Icon name="disc-3" size={14} color={activeVersion || showVers ? "var(--accent)" : "rgba(255, 255, 255, .62)"} />
          <span class="albl">{t("fx.versions.title")}</span>
          <span class="asum mono" class:ac={!!activeVersion}><SwapText wrap text={audioFx.searchingVersions ? "..." : activeVersion ? activeVersion.label : String(audioFx.foundVersions.length)} /></span>
          <span class="achev" class:open={showVers}>
            <Icon name="chevron-down" size={14} color="rgba(255, 255, 255, .45)" />
          </span>
        </button>

        {#if showVers && audioFx.foundVersions.length}
          <div class="ver-drop" transition:slide={{ duration: fx.reduce ? 0 : 170, easing: cubicOut }}>
            {#if audioFx.baseTrack}
              {@const isOrig = curKey === trackKey(audioFx.baseTrack)}
              <button
                type="button"
                class="ver-row"
                class:on={isOrig}
                in:fly={{ y: 4, duration: fx.reduce ? 0 : 150, easing: cubicOut }}
                onclick={() => {
                  const orig = audioFx.baseTrack!;
                  audioFx.resetEffects();
                  void app.play([orig]);
                }}
              >
                <span class="ver-ic" class:on={isOrig} aria-hidden="true"><Icon name="audio-lines" size={12} /></span>
                <span class="ver-name trunc">{t("fx.preset.normal")}</span>
                {#if audioFx.baseTrack.duration_ms}
                  <span class="ver-dur mono">{fmtMs(audioFx.baseTrack.duration_ms)}</span>
                {/if}
              </button>
            {/if}
            {#each audioFx.foundVersions as v, i (trackKey(v.track))}
              {@const activeV = curKey === trackKey(v.track)}
              <button
                type="button"
                class="ver-row"
                class:on={activeV}
                in:fly={{ y: 4, duration: fx.reduce ? 0 : 150, delay: fx.reduce ? 0 : (i + 1) * 30, easing: cubicOut }}
                onclick={() => playRealVersion(v)}
              >
                <span class="ver-ic" class:on={activeV} aria-hidden="true"><Icon name={VER_ICON[v.kind] ?? "audio-lines"} size={12} /></span>
                <span class="ver-name trunc">{v.label}</span>
                {#if delta(v.track.duration_ms)}<span class="ver-delta mono">{delta(v.track.duration_ms)}</span>{/if}
                {#if v.track.duration_ms}
                  <span class="ver-dur mono">{fmtMs(v.track.duration_ms)}</span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    <button type="button" class="arow" disabled={!cur} onclick={toggleSaveTrack}>
      <Icon name={savedExact ? "check" : "heart"} size={14} color={hasSaved ? "var(--accent)" : "rgba(255, 255, 255, .62)"} />
      <span class="albl"><SwapText text={savedExact ? t("fx.saved_song") : t("fx.save_song")} /></span>
      {#if hasSaved && !savedExact}<span class="apill">{t("fx.saved_other")}</span>{/if}
    </button>

    <button
      type="button"
      class="arow"
      aria-expanded={showAdv}
      onclick={() => (showAdv = !showAdv)}
    >
      <Icon name="sliders-horizontal" size={14} color={showAdv ? "var(--accent)" : "rgba(255, 255, 255, .62)"} />
      <span class="albl">{t("sp.advanced")}</span>
      <span class="asum mono" class:ac={audioFx.active}><SwapText wrap text={advSummary} /></span>
      <span class="achev" class:open={showAdv}>
        <Icon name="chevron-down" size={14} color="rgba(255, 255, 255, .45)" />
      </span>
    </button>
  </div>

  {#if showAdv}
    <div class="adv" transition:slide={{ duration: fx.reduce ? 0 : 170, easing: cubicOut }}>
      <div class="card sliders" class:muted={!audioFx.enabled}>
        <div class="srow" class:linked={audioFx.linkSpeedPitch}>
          <div class="shead">
            <span class="slbl">{t("fx.speed")}</span>
            <button
              type="button"
              class="sval mono"
              class:ac={audioFx.enabled && speedChanged}
              use:tip={t("fx.reset_value")}
              onclick={() => audioFx.setSpeed(1.0)}
            >{fmtSpeed(audioFx.speed)}</button>
          </div>
          <ThinBar
            ariaLabel={t("fx.speed")} keyStep={0.05 / (MAX_SPEED - MIN_SPEED)}
            width="100%"
            value={speedFrac}
            onpick={(f) => audioFx.setSpeed(fracToSpeed(f))}
            onwheelstep={(n) => audioFx.stepSpeed(n * 0.05)}
            label={(f) => fmtSpeed(fracToSpeed(f))}
          />
          {#if audioFx.linkSpeedPitch}
            <span
              class="chain"
              role="img"
              aria-label={t("fx.tape")}
              use:tip={t("fx.tape.tip")}
              transition:fade={{ duration: fx.reduce ? 0 : 160 }}
            ><Icon name="link" size={16} color="var(--accent)" /></span>
          {/if}
        </div>

        <div class="srow" class:linked={audioFx.linkSpeedPitch}>
          <div class="shead">
            <span class="slbl">{t("fx.pitch")}</span>
            <button
              type="button"
              class="sval mono"
              class:ac={audioFx.enabled && pitchChanged}
              use:tip={t("fx.reset_value")}
              onclick={() => audioFx.setPitch(0.0)}
            >{fmtPitch(audioFx.pitch)}</button>
          </div>
          <ThinBar
            ariaLabel={t("fx.pitch")} keyStep={0.5 / (MAX_PITCH - MIN_PITCH)}
            width="100%"
            value={pitchFrac}
            onpick={(f) => audioFx.setPitch(fracToPitch(f))}
            onwheelstep={(n) => audioFx.stepPitch(n * 0.5)}
            label={(f) => fmtPitch(fracToPitch(f))}
          />
        </div>

        <div class="srow">
          <div class="shead">
            <span class="slbl">{t("fx.reverb")}</span>
            <button
              type="button"
              class="sval mono"
              class:ac={audioFx.enabled && reverbChanged}
              use:tip={t("fx.reset_value")}
              onclick={() => audioFx.setReverbAmount(reverbChanged ? 0 : 35)}
            >{reverbChanged ? `${audioFx.reverbMix}%` : t("fx.off")}</button>
          </div>
          <ThinBar
            ariaLabel={t("fx.reverb")}
            width="100%"
            value={reverbFrac}
            onpick={(f) => audioFx.setReverbAmount(Math.round(f * 100))}
            onwheelstep={(n) => audioFx.stepReverbMix(n * 5)}
            label={(f) => (Math.round(f * 100) > 0 ? `${Math.round(f * 100)}%` : t("fx.off"))}
          />
        </div>
      </div>

      <div class="card">
        <div class="trow">
          <div class="tcol">
            <div class="thead">
              <span class="tlbl">{t("fx.tape")}</span>
              <InfoTip text={t("fx.tape.tip")} />
            </div>
            <InfoTip text={t("fx.tape.tip")} under />
          </div>
          <Switch ariaLabel={t("fx.tape")} on={audioFx.linkSpeedPitch} onchange={(v) => audioFx.setLinkSpeedPitch(v)} />
        </div>
        <div class="trow">
          <div class="tcol">
            <div class="thead">
              <span class="tlbl">{t("fx.keep")}</span>
              <InfoTip text={t("fx.keep.tip")} />
            </div>
            <InfoTip text={t("fx.keep.tip")} under />
          </div>
          <Switch ariaLabel={t("fx.keep")} on={audioFx.keepAcrossTracks} onchange={(v) => audioFx.setKeepAcrossTracks(v)} />
        </div>
        <div class="trow">
          <div class="tcol">
            <div class="thead">
              <span class="tlbl">{t("fx.real_versions")}</span>
              <InfoTip text={t("fx.real_versions.tip")} />
            </div>
            <InfoTip text={t("fx.real_versions.tip")} under />
          </div>
          <Switch ariaLabel={t("fx.real_versions")} on={audioFx.preferRealVersions} onchange={(v) => void toggleRealVersions(v)} />
        </div>
      </div>
    </div>
  {/if}
{/snippet}

{#if m && audioFx.menu}
  {#if compact}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="bs-dim"
      transition:fade|global={{ duration: 180 }}
      onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")}
      onpointerdown={close}
      oncontextmenu={(e) => { e.preventDefault(); close(); }}
      role="presentation"
    >
      <div
        class="bs-panel ink-light" use:liquid={"panel"}
        data-audio-fx
        style:transform="translateY({pull}px)"
        class:settle={pull === 0}
        in:sheetIn|global={{ duration: 320 }}
        out:sheetOut|global={{ duration: 200 }}
        onpointerdown={(e) => e.stopPropagation()}
        oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); }}
        role="dialog"
        aria-label={t("fx.title")}
        tabindex="-1"
      >
        <div
          class="bs-grab"
          use:drag={{
            axis: "y",
            move: (_, dy) => (pull = Math.max(0, dy)),
            end: (_, dy, _vx, vy) => {
              if (shouldClose(dy, vy)) { close(); return; }
              pull = 0;
            },
          }}
        >
          <span class="hdl"></span>
          <div class="head bs-head">
            <div class="head-l">
              <span class="title">{t("fx.title")}</span>
              <Switch ariaLabel={t("fx.title")} on={audioFx.enabled} onchange={(v) => audioFx.setEnabled(v)} />
            </div>
            {#if audioFx.hasChanges}
              <button type="button" class="reset" transition:fade={{ duration: fx.reduce ? 0 : 130 }} onclick={() => audioFx.resetEffects()}>
                <Icon name="rotate-ccw" size={12} />
                <span>{t("fx.reset")}</span>
              </button>
            {/if}
          </div>
        </div>
        <div class="bs-body">
          {@render fxBody()}
        </div>
      </div>
    </div>
  {:else}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="back"
      transition:fade|global={{ duration: fx.reduce ? 0 : 140 }}
      onpointerdown={close}
      oncontextmenu={(e) => { e.preventDefault(); close(); }}
      role="presentation"
    ></div>

    <div
      class="pop ink-light" use:liquid={"panel"}
      data-audio-fx
      role="dialog"
      aria-modal="true"
      use:dialogFocus={".head-l button"}
      tabindex="-1"
      aria-label={t("fx.title")}
      style:left="{left}px"
      style:bottom="{bottom}px"
      style:width="{W}px"
      in:drop|global={{ duration: fx.reduce ? 0 : 200, y: 8, from: 0.95 }}
      out:drop|global={{ duration: fx.reduce ? 0 : 130 }}
    >
      <svg class="arrow" style:left="{arrowLeft}px" width="32" height="13" viewBox="0 0 32 13" aria-hidden="true">
        <path d="M0 -0.5 L0 0.5 C7 0.5 11 11.5 16 11.5 C21 11.5 25 0.5 32 0.5 L32 -0.5 Z" fill="#202024" />
        <path d="M0 0.5 C7 0.5 11 11.5 16 11.5 C21 11.5 25 0.5 32 0.5" fill="none" stroke="rgba(255, 255, 255, .07)" stroke-width="1" />
      </svg>

      <div class="head">
        <div class="head-l">
          <span class="title">{t("fx.title")}</span>
          <Switch ariaLabel={t("fx.title")} on={audioFx.enabled} onchange={(v) => audioFx.setEnabled(v)} />
        </div>
        <div class="head-r">
          {#if audioFx.hasChanges}
            <button type="button" class="reset" transition:fade={{ duration: fx.reduce ? 0 : 130 }} onclick={() => audioFx.resetEffects()} use:tip={t("fx.reset")} aria-label={t("fx.reset")}>
              <Icon name="rotate-ccw" size={12} />
            </button>
          {/if}
          <button type="button" class="x" aria-label={t("common.cancel")} onclick={close}>
            <Icon name="x" size={14} />
          </button>
        </div>
      </div>

      {@render fxBody()}
    </div>
  {/if}
{/if}

<style>
  .back { position: fixed; inset: 0; z-index: 89; }
  .pop {
    position: fixed;
    z-index: 90;
    padding: 14px 16px;
    border-radius: var(--corner-md);
    background: #202024;
    border: 1px solid rgba(255, 255, 255, .07);
    box-shadow: 0 20px 48px rgba(0, 0, 0, .72);
    display: flex;
    flex-direction: column;
    gap: 10px;
    user-select: none;
  }
  .arrow {
    position: absolute;
    bottom: -13px;
    margin-left: -16px;
    display: block;
    overflow: visible;
    pointer-events: none;
  }

  .bs-dim {
    position: fixed;
    inset: 0;
    z-index: 95;
    background: rgba(0, 0, 0, .55);
    display: flex;
    align-items: flex-end;
    justify-content: center;
  }
  .bs-panel {
    width: 100%;
    max-width: 480px;
    max-height: 86vh;
    overflow-y: auto;
    border-radius: var(--corner-lg) var(--corner-lg) 0 0;
    background: #202024;
    padding-bottom: calc(18px + env(safe-area-inset-bottom, 0px));
    user-select: none;
  }
  .bs-panel.settle { transition: transform .22s var(--ease); }
  .bs-grab {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 10px 16px 6px;
    gap: 10px;
    touch-action: none;
  }
  .hdl { width: 36px; height: 4px; border-radius: 999px; background: rgba(255, 255, 255, .2); }
  .bs-head { width: 100%; }
  .bs-body {
    padding: 4px 16px 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .head-l { display: inline-flex; align-items: center; gap: 10px; }
  .title { font-size: calc(14px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .head-r { display: inline-flex; align-items: center; gap: 4px; }
  .reset {
    height: 24px;
    min-width: 24px;
    padding: 0 6px;
    border-radius: var(--corner-control);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    font-size: calc(11.5px * var(--k));
    font-weight: 500;
    color: rgba(255, 255, 255, .62);
    background: rgba(255, 255, 255, .06);
    transition: background-color .12s, color .12s;
  }
  .reset:hover { background: rgba(255, 255, 255, .11); color: #fff; }
  .x {
    width: 24px;
    height: 24px;
    border-radius: var(--corner-control);
    display: grid;
    place-items: center;
    color: rgba(255, 255, 255, .45);
    transition: background-color .12s, color .12s;
  }
  .x:hover { background: rgba(255, 255, 255, .08); color: #fff; }

  .modes { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; }
  .mode {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 9px 6px;
    border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .04);
    font-size: calc(11.5px * var(--k));
    color: rgba(255, 255, 255, .68);
    white-space: nowrap;
    min-width: 0;
    transition: background-color .12s, color .12s;
  }
  .mode:hover { background: rgba(255, 255, 255, .09); color: #fff; }
  .mode.on { background: rgba(255, 255, 255, .13); color: #fff; font-weight: 600; }

  .arow-wrap { position: relative; }
  .arow-wrap::after {
    content: "";
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 0;
    height: 1px;
    background: rgba(255, 255, 255, .07);
    pointer-events: none;
  }
  .ver-drop {
    padding: 0 0 4px;
    background: rgba(0, 0, 0, .14);
  }
  .ver-row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 34px;
    padding: 0 12px 0 14px;
    font-size: calc(12px * var(--k));
    color: rgba(255, 255, 255, .76);
    transition: background-color .12s, color .12s;
  }
  .ver-row:hover { background: rgba(255, 255, 255, .06); color: #fff; }
  .ver-row.on { color: #fff; font-weight: 600; background: rgba(255, 255, 255, .05); }
  .ver-ic { width: 22px; height: 22px; border-radius: var(--corner-control); flex: none; display: grid; place-items: center; background: rgba(255, 255, 255, .06); color: rgba(255, 255, 255, .5); transition: background-color .12s, color .12s; }
  .ver-ic.on { background: color-mix(in srgb, var(--accent) 18%, transparent); color: var(--accent); }
  .ver-delta { font-size: calc(10.5px * var(--k)); color: rgba(255, 255, 255, .34); flex: none; }
  .apill { height: 18px; padding: 0 7px; border-radius: var(--corner-control); display: inline-flex; align-items: center; background: color-mix(in srgb, var(--accent) 15%, transparent); color: var(--accent); font-size: calc(10.5px * var(--k)); font-weight: 600; flex: none; }
  .ver-name { flex: 1; text-align: left; }
  .ver-dur { font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .44); flex: none; }

  .card {
    display: flex;
    flex-direction: column;
    border-radius: var(--corner-md);
    background: rgba(255, 255, 255, .04);
    overflow: hidden;
  }
  .arow {
    position: relative;
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    height: 36px;
    padding: 0 12px;
    font-size: calc(12.5px * var(--k));
    color: rgba(255, 255, 255, .86);
    transition: background-color .12s, color .12s, opacity .12s;
  }
  .arow:hover:not(:disabled) { background: rgba(255, 255, 255, .06); color: #fff; }
  .arow:disabled { opacity: .35; cursor: default; }
  .albl { flex: 1; text-align: left; font-weight: 500; }
  .asum { font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .48); }
  .asum.ac { color: var(--accent); }
  .achev { display: grid; place-items: center; transition: transform .18s var(--ease); }
  .achev.open { transform: rotate(180deg); }

  .adv { display: flex; flex-direction: column; gap: 10px; }

  .sliders { transition: opacity .15s ease-out; }
  .sliders.muted { opacity: .45; }
  .srow {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 9px 12px 8px;
    transition: padding .16s var(--ease);
  }
  /* Room for the chain so it does not touch the bars. */
  .srow.linked:first-child { padding-bottom: 15px; }
  .srow.linked:first-child + .srow.linked { padding-top: 12px; }
  .trow {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 36px;
    padding: 7px 12px;
  }
  .tcol { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .thead { display: flex; align-items: center; gap: 5px; }
  .tlbl { font-size: calc(12.5px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .84); }

  /* Inset dividers with left & right padding */
  .arow:not(:last-child)::after,
  .srow:not(:last-child)::after,
  .trow:not(:last-child)::after,
  .ver-row:not(:last-child)::after {
    content: "";
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 0;
    height: 1px;
    background: rgba(255, 255, 255, .07);
    pointer-events: none;
  }

  /* Tape link: both bars go grey (accent again on hover / drag). */
  .srow.linked :global(.thin:not(.hot) [data-part="slider-fill"]) { background: rgba(255, 255, 255, .42); }

  /* Tape link: chain on the line between speed and pitch, so it is clear
     the two sliders move together. Solid card colour hides the divider. */
  .chain {
    position: absolute;
    left: 50%;
    bottom: 0;
    z-index: 1;
    display: grid;
    place-items: center;
    width: 34px;
    height: 24px;
    border-radius: var(--corner-md);
    background: color-mix(in srgb, var(--accent) 22%, #29292d);
    transform: translate(-50%, 50%);
  }

  .shead { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .slbl { font-size: calc(12.5px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .86); }
  .sval {
    height: 20px;
    padding: 0 6px;
    border-radius: var(--corner-sm);
    font-size: calc(11.5px * var(--k));
    color: rgba(255, 255, 255, .62);
    transition: background-color .12s, color .12s;
  }
  .sval:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .sval.ac { color: var(--accent); font-weight: 500; }
</style>

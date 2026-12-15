<script lang="ts">
  // player_bar.rs: 80 px, radius 12, px 16, hsla(0 0 6% / .94). Left 300 px
  // (cover 48, title / artist + source badge, like), transport (shuffle, prev,
  // play, next, repeat) + seek row centred on the whole bar, right pill
  // (connect, volume, sleep, mini, queue). Right click on a control opens its menu.
  import { untrack } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import ArtistHoverLink from "../components/ArtistHoverLink.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import ToggleButton from "../components/ToggleButton.svelte";
  import { seekSlider } from "../components/slider";
  import ThinBar from "../components/ThinBar.svelte";
  import Cover from "../components/Cover.svelte";
  import SongTitle from "../components/SongTitle.svelte";
  import SongBadges from "../components/SongBadges.svelte";
  import Badges from "../components/Badges.svelte";
  import Decode from "../components/Decode.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import StatusStrip from "./StatusStrip.svelte";
  import { app, type ControlMenu } from "../state.svelte";
  import { audioFx } from "../audio-fx.svelte";
  import { videoState } from "../pages/nowplaying/video-state.svelte";
  import { saveMenu } from "../pages/lists/actions";
  import { jam } from "../jam.svelte";
  import { onWeb } from "../web";
  import { toggleWebMini } from "../web-mini.svelte";
  import { t, tf } from "../i18n.svelte";
  import { fmtTime } from "../fmt";
  import { fx, menuPoint, press } from "../ui.svelte";
  import { rating, trackKey } from "../api/types";
  import PluginSlot from "../components/PluginSlot.svelte";
  import { ensureCoverPalette, getCoverPalette, rgbCss } from "../compact/cover-palette.svelte";
  import { smoothSize } from "../motion";

  import { arrange, layout } from "../layout.svelte";

  let { above = false }: { above?: boolean } = $props();
  const transport = $derived(arrange(["shuffle", "previous", "play", "next", "repeat"] as const, layout.shell.transport));
  const tools = $derived(arrange(["more", "effects", "devices", "volume", "mini", "queue"] as const, layout.shell.tools));

  let barW = $state(1200);
  let volHover = $state(false);
  let volFocused = $state(false);
  let barMenu = $state<{ x: number; y: number; kind: "bar" | "loop"; at: number | null } | null>(null);
  function openBarMenu(e: MouseEvent) {
    e.preventDefault();
    app.closeMenus();
    const x = Math.min(window.innerWidth - 236, Math.max(8, e.clientX));
    const y = Math.min(window.innerHeight - 16, Math.max(48, e.clientY));
    const pad = 5;
    if (seekEl && cur && dur) {
      const r = seekEl.getBoundingClientRect();
      if (e.clientX >= r.left - pad && e.clientX <= r.right + pad && e.clientY >= r.top - pad && e.clientY <= r.bottom + pad) {
        const at = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * dur;
        barMenu = { x, y, kind: "loop", at };
        return;
      }
    }
    barMenu = { x, y, kind: "bar", at: null };
  }
  function setLoopFromMenu(kind: "a" | "b" | "clear") {
    const at = barMenu?.at ?? pos;
    barMenu = null;
    if (kind === "clear") { void app.clearLoop(); return; }
    if (!dur) return;
    if (kind === "a") {
      const b = app.player.loop_b;
      app.setLoop(b != null ? Math.min(at, b) : at, b != null ? Math.max(at, b) : null);
    } else {
      const a = app.player.loop_a;
      app.setLoop(a != null ? Math.min(a, at) : null, a != null ? Math.max(a, at) : at);
    }
  }
  $effect(() => {
    if (app.view === "now_playing") {
      barMenu = null;
      volHover = volFocused = false;
    }
  });
  function onWinKey(e: KeyboardEvent) {
    if (barMenu && e.key === "Escape") { e.preventDefault(); e.stopPropagation(); barMenu = null; }
  }
  function toggleCoverColor() {
    const next = !useCoverColor;
    void app.setConfig((c) => { c.ui.np_cover_color = next; });
  }
  // Keep the side columns wide enough for the song and the folded tools.
  const dense = $derived(barW < 950);
  const tight = $derived(barW < 640);
  const SEEK_W = $derived(Math.min(340, Math.max(100, barW - 530)));
  const folded = $derived(barW < 1072);
  const cur = $derived(app.player.current);
  const pos = $derived(app.position);
  const dur = $derived(app.duration);
  const frac = $derived(dur ? pos / dur : 0);
  const volVal = $derived(app.videoMode ? (videoState.muted ? 0 : videoState.volume) : app.volume);
  const key = $derived(cur ? trackKey(cur) : "");
  const elsewhere = $derived(app.devices.some((d) => d.active && d.kind !== "this") || app.jamOpen);

  // Cover-derived accent tint along the player bar (same palette & cross-fade as mobile MiniBar).
  const useCoverColor = $derived(app.config.ui.np_cover_color !== false);
  const coverPal = $derived(useCoverColor && cur ? getCoverPalette(cur) : null);
  $effect(() => {
    if (useCoverColor && cur) ensureCoverPalette(cur);
  });
  const barTint = $derived.by(() => {
    if (!coverPal) return "";
    const dark = rgbCss(coverPal[0]);
    const mid = rgbCss(coverPal[1]);
    return `linear-gradient(105deg, rgba(${mid}, .34) 0%, rgba(${dark}, .42) 55%, rgba(${dark}, .24) 100%)`;
  });
  let tintSlots = $state<[string, string]>(["", ""]);
  let tintSlot = $state<0 | 1>(0);
  $effect(() => {
    const bg = barTint;
    untrack(() => {
      if (!bg) return;
      if (!tintSlots[0] && !tintSlots[1]) {
        tintSlots = [bg, ""];
        tintSlot = 0;
        return;
      }
      if (tintSlots[tintSlot] === bg) return;
      const nextSlot: 0 | 1 = tintSlot === 0 ? 1 : 0;
      const copy: [string, string] = [tintSlots[0], tintSlots[1]];
      copy[nextSlot] = bg;
      tintSlots = copy;
      tintSlot = nextSlot;
    });
  });

  function menu(m: ControlMenu) {
    return (e: MouseEvent) => { e.preventDefault(); e.stopPropagation(); app.closeMenus(); app.controlMenu = { menu: m, ...menuPoint(e) }; };
  }
  function toggleFx(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (audioFx.menu) {
      audioFx.closeMenu();
    } else {
      app.closeMenus();
      const { x, y } = menuPoint(e);
      audioFx.openMenu(x, y);
    }
  }
  function wheelSeek(n: number) { const s = app.config.ui.wheel_seek_s; if (s && dur) app.seekRelative(n * s); }
  function setBarVolume(f: number) {
    if (app.videoMode) {
      videoState.volume = f;
      videoState.muted = f <= 0.01;
    } else {
      app.setVolume(f);
    }
  }
  function toggleBarMute() {
    if (app.videoMode) {
      videoState.muted = !videoState.muted;
    } else {
      app.toggleMute();
    }
  }
  function volumeKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || !(volHover || volFocused)) return;
    e.preventDefault();
    e.stopPropagation();
    (e.currentTarget as HTMLElement).querySelector("button")?.focus({ preventScroll: true });
    volHover = volFocused = false;
  }
  function wheelVol(n: number) {
    const s = app.config.ui.wheel_volume_pct / 100;
    if (!s) return;
    setBarVolume(Math.min(1, Math.max(0, Math.round((volVal + n * s) / s) * s)));
  }
  // A-B loop ends: drag along the seek bar.
  let seekEl: HTMLDivElement | undefined = $state();
  function dragLoop(start: boolean) {
    return (e: PointerEvent) => {
      e.stopPropagation();
      const el = e.currentTarget as HTMLElement;
      el.setPointerCapture(e.pointerId);
      const move = (ev: PointerEvent) => {
        if (!seekEl || !dur) return;
        const r = seekEl.getBoundingClientRect(), f = Math.min(1, Math.max(0, (ev.clientX - r.left) / r.width)) * dur;
        if (start) app.setLoop(Math.min(f, app.player.loop_b ?? dur), app.player.loop_b ?? null);
        else app.setLoop(app.player.loop_a ?? null, Math.max(f, app.player.loop_a ?? 0));
      };
      el.addEventListener("pointermove", move);
      el.addEventListener("pointerup", () => {
        el.removeEventListener("pointermove", move);
        if (cur && app.loopSaved(cur)) app.saveLoop(cur, true, true);
      }, { once: true });
    };
  }
  const la =$derived(dur && app.player.loop_a != null ? (app.player.loop_a / dur) * SEEK_W : null);
  const lb = $derived(dur && app.player.loop_b != null ? (app.player.loop_b / dur) * SEEK_W : null);
</script>

<svelte:window onkeydowncapture={onWinKey} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="bar ink-light" class:above class:dense class:tight bind:clientWidth={barW} data-part="player-bar" oncontextmenu={openBarMenu}>
  <span class="tint" data-part="player-tint" aria-hidden="true" style:opacity={barTint ? 1 : 0}>
    <i class="tint-l" class:on={tintSlot === 0 && !!tintSlots[0]} class:instant={fx.reduce} style:background={tintSlots[0]}></i>
    <i class="tint-l" class:on={tintSlot === 1 && !!tintSlots[1]} class:instant={fx.reduce} style:background={tintSlots[1]}></i>
  </span>
  {#if jam.bursts.length}
    <div class="bursts" aria-hidden="true">
      {#each jam.bursts as b (b.id)}
        <span
          class="burst"
          class:ac={b.accent}
          style="left:{b.x}%;--dx:{b.dx}px;--rise:{b.rise}px;--r0:{b.rot0}deg;--r1:{b.rot1}deg;--s:{b.scale};animation-duration:{b.dur}ms;animation-delay:{b.delay}ms"
        ><Icon name={b.icon} size={b.size} /></span>
      {/each}
    </div>
  {/if}
  <!-- left: the song -->
  <div class="side l" data-part="player-track">
    {#if cur}
      <div class="now" role="group" oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: cur }); }}>
        <button class="open" data-part="player-open" onclick={() => app.navigate("now_playing")}>
          <Cover track={cur} size={tight ? 36 : dense ? 40 : 48} radius={6} />
          <span class="nt">
            <span data-part="player-title" class="t"><SongTitle badges={false} rating={rating(cur)} track={cur}><Decode text={cur.title} key="bar-meta:{key}" /></SongTitle></span>
            <span data-part="player-artist" class="a">
              <ArtistHoverLink name={cur.artist} track={cur} asSpan trunc delay={180} class="artist"><Decode text={cur.artist} key="bar-meta:{key}" /></ArtistHoverLink>
              <SongBadges track={cur} rating={rating(cur)} />
              {#if app.player.source && !dense}<Badges source={app.player.source} />{/if}
              {#if app.player.preview}<span class="pv mono">Preview 0:30</span>{/if}
            </span>
          </span>
        </button>
        <ToggleButton control="like" name="heart" size={16} on={app.isLiked(cur)} accent="var(--accent)" onclick={() => app.toggleLike(cur)} oncontextmenu={saveMenu(cur)} />
      </div>
    {:else}
      <div class="now">
        <span class="ph"><Icon name="music-2" size={18} color="var(--faint)" /></span>
        <span class="nt"><span class="t">{t("player.idle.title")}</span><span class="a trunc faint">{t("player.idle.sub")}</span></span>
      </div>
    {/if}
    <div class="pslot"><PluginSlot place="player" /></div>
  </div>

  <!-- centre: transport + seek, centred on the bar itself -->
  <div class="center" data-part="player-center">
    <div class="tr" data-part="transport">
      {#each transport as control (control)}
        {#if control === "shuffle"}
          <ToggleButton {control} name="shuffle" on={app.player.shuffle || app.controlMenu?.menu === "shuffle"} accent="var(--accent)" onclick={() => app.toggleShuffle()} oncontextmenu={menu("shuffle")} />
        {:else if control === "previous"}
          <IconButton {control} name="skip-back" size={19} box={32} color="var(--text)" onclick={() => app.previous()} oncontextmenu={menu("back")} />
        {:else if control === "play"}
          <button class="play" data-control="play" use:press aria-label={app.playing ? t("common.pause") : t("common.play")} onclick={() => app.togglePlay()}>
            <i><PlayGlyph loading={app.loading} playing={app.playing} size={15} button={34} /></i>
          </button>
        {:else if control === "next"}
          <IconButton {control} name="skip-forward" size={19} box={32} color="var(--text)" onclick={() => app.next()} oncontextmenu={menu("forward")} />
        {:else if control === "repeat"}
          <ToggleButton {control} name={app.player.repeat === "one" ? "repeat-1" : "repeat"} on={app.player.repeat !== "off" || app.controlMenu?.menu === "repeat"} accent="var(--accent)" onclick={() => app.cycleRepeat()} oncontextmenu={menu("repeat")} />
        {/if}
      {/each}
    </div>
    <div class="seekrow" data-part="timeline">
      <span data-part="player-time" class="tm r mono">{fmtTime(pos)}</span>
      <div class="seek" bind:this={seekEl}>
        <ThinBar {...seekSlider(dur, frac, (s) => app.seek(s))} width={SEEK_W} live={false} label={dur ? (f) => fmtTime(f * dur) : undefined} onwheelstep={wheelSeek} />
        {#if la != null && lb != null}<span class="loop" style:left="{la}px" style:width="{Math.max(0, lb - la)}px"></span>{/if}
        {#if la != null}<span class="lh" style:left="{la - 7}px" onpointerdown={dragLoop(true)} role="slider" aria-valuenow={la} tabindex="-1"><i></i></span>{/if}
        {#if lb != null}<span class="lh" style:left="{lb - 7}px" onpointerdown={dragLoop(false)} role="slider" aria-valuenow={lb} tabindex="-1"><i></i></span>{/if}
      </div>
      <span data-part="player-time" class="tm mono">{dur != null ? fmtTime(dur) : "-:--"}</span>
    </div>
  </div>

  <!-- right: the controls pill -->
  <div class="side r" data-part="player-actions">
    <div class="pill" data-part="player-tools" use:smoothSize={{ axis: "x" }}>
      {#each tools as control (control)}
        {#if control === "more"}
          <ToggleButton {control}
            name="ellipsis"
            label={t("ctl.more")}
            on={app.sleep != null || app.videoMode || app.controlMenu?.menu === "more" || app.controlMenu?.menu === "sleep"}
            accent="var(--accent)"
            onclick={menu("more")}
            oncontextmenu={menu("more")}
          />
        {:else if control === "effects"}
          <ToggleButton {control}
            name="sliders-horizontal"
            label={tf("fx.tip", { speed: `${audioFx.effectiveSpeed.toFixed(2)}x` })}
            on={audioFx.active || !!audioFx.menu}
            accent="var(--accent)"
            onclick={toggleFx}
            oncontextmenu={toggleFx}
          />
        {:else if control === "devices"}
          <ToggleButton {control} name="monitor-speaker" on={app.showDevices || elsewhere} accent="var(--accent)" onclick={() => { app.showDevices = !app.showDevices; if (app.showDevices) app.showQueue = false; else app.jamOpen = false; }} />
        {:else if control === "volume"}
          {#if folded}
            <div class="vfold" data-control="volume" role="presentation" onkeydown={volumeKey}
              onfocusin={(e) => (volFocused = (e.target as HTMLElement).matches(":focus-visible"))}
              onfocusout={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) volFocused = false; }}
              onpointerenter={() => (volHover = true)} onpointerleave={() => (volHover = false)}>
              <IconButton name={volVal <= 0.001 ? "volume-x" : "volume-2"} size={17} color={app.controlMenu?.menu === "volume" ? "var(--accent)" : undefined} notip onclick={toggleBarMute} oncontextmenu={menu("volume")} />
              {#if volHover || volFocused}
                <div class="vpop" transition:fade={{ duration: 120 }}><ThinBar ariaLabel={t("connect.volume")} vertical width={84} value={volVal} onpick={setBarVolume} onwheelstep={wheelVol} /></div>
              {/if}
            </div>
          {:else}
            <div class="vgroup" data-control="volume">
              <IconButton name={volVal <= 0.001 ? "volume-x" : "volume-2"} size={17} color={app.controlMenu?.menu === "volume" ? "var(--accent)" : undefined} onclick={toggleBarMute} oncontextmenu={menu("volume")} />
              <ThinBar ariaLabel={t("connect.volume")} width={80} value={volVal} onpick={setBarVolume} label={(f) => `${Math.round(f * 100)}%`} onwheelstep={wheelVol} />
            </div>
          {/if}
        {:else if control === "mini"}
          <ToggleButton {control} name="picture-in-picture-2" on={app.miniShown || app.controlMenu?.menu === "mini"} accent="var(--accent)" onclick={() => (onWeb() ? toggleWebMini(app) : (app.miniShown = !app.miniShown))} oncontextmenu={menu("mini")} />
        {:else if control === "queue"}
          <ToggleButton {control} name="list-music" on={app.showQueue} accent="var(--accent)" onclick={() => { app.showQueue = !app.showQueue; if (app.showQueue) { app.showDevices = false; app.jamOpen = false; } }} />
        {/if}
      {/each}
    </div>
    <StatusStrip />
  </div>
</div>

{#if barMenu}
  <div
    class="bm-back"
    transition:fade={{ duration: 110 }}
    onpointerdown={(e) => { e.stopPropagation(); e.preventDefault(); }}
    onclick={() => (barMenu = null)}
    oncontextmenu={(e) => { e.preventDefault(); barMenu = null; }}
    role="presentation"
  ></div>
  <div
    class="bm ink-light"
    role="menu"
    tabindex="-1"
    in:fly={{ y: 6, duration: 140, easing: cubicOut }}
    out:fly={{ y: 6, duration: 110, easing: cubicOut }}
    style:left="{barMenu.x}px"
    style:bottom="{Math.max(12, window.innerHeight - barMenu.y + 6)}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.stopPropagation()}
  >
    {#if barMenu.kind === "loop"}
      <button type="button" class="bmi" role="menuitem" onclick={() => setLoopFromMenu("a")}>
        <Icon name="repeat" size={15} color={app.player.loop_a != null ? "var(--accent)" : undefined} />
        <span class="bml">{t("sp.keys.loop_start")}</span>
        {#if app.player.loop_a != null}<span class="bmt mono">{fmtTime(app.player.loop_a)}</span>{/if}
      </button>
      <button type="button" class="bmi" role="menuitem" onclick={() => setLoopFromMenu("b")}>
        <Icon name="repeat" size={15} color={app.player.loop_b != null ? "var(--accent)" : undefined} />
        <span class="bml">{t("sp.keys.loop_end")}</span>
        {#if app.player.loop_b != null}<span class="bmt mono">{fmtTime(app.player.loop_b)}</span>{/if}
      </button>
      {#if cur && app.player.loop_a != null && app.player.loop_b != null}
        {@const saved = app.loopSaved(cur)}
        <button type="button" class="bmi" role="menuitemcheckbox" aria-checked={saved} onclick={() => { barMenu = null; app.saveLoop(cur, !saved); }}>
          <Icon name="pin" size={15} color={saved ? "var(--accent)" : undefined} />
          <span class="bml">{t("loop.save")}</span>
          <span class="bmc">{#if saved}<Icon name="check" size={14} color="var(--accent)" />{/if}</span>
        </button>
      {/if}
      {#if app.player.loop_a != null || app.player.loop_b != null}
        <div class="bm-sep"></div>
        <button type="button" class="bmi" role="menuitem" onclick={() => setLoopFromMenu("clear")}>
          <Icon name="x" size={15} />
          <span class="bml">{t("sp.keys.loop_clear")}</span>
        </button>
      {/if}
    {:else}
      <button type="button" class="bmi" role="menuitemcheckbox" aria-checked={useCoverColor} onclick={toggleCoverColor}>
        <Icon name="sparkles" size={15} color={useCoverColor ? "var(--accent)" : undefined} />
        <span class="bml">{t("sp.appearance.cover_color")}</span>
        <span class="bmc">{#if useCoverColor}<Icon name="check" size={14} color="var(--accent)" />{/if}</span>
      </button>
      <div class="bm-sep"></div>
      <button type="button" class="bmi" role="menuitem" onclick={() => { barMenu = null; app.openSettings("appearance"); }}>
        <Icon name="sliders-horizontal" size={15} />
        <span class="bml">{t("sp.appearance")}</span>
      </button>
    {/if}
  </div>
{/if}

<style>
  .bar { position: relative; flex: none; height: var(--player-h); width: 100%; padding: 0 16px; display: grid; grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr); align-items: center; gap: 12px; border-radius: 12px; background: rgba(15, 15, 15, .94); }
  .tint { position: absolute; inset: 0; border-radius: inherit; overflow: hidden; pointer-events: none; z-index: 0; transition: opacity .45s ease-out; }
  .tint-l { position: absolute; inset: 0; opacity: 0; transition: opacity .65s ease-out; }
  .tint-l.on { opacity: 1; }
  .tint-l.instant { transition: none; }
  .center, .side { z-index: 1; }
  .center { position: relative; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; min-width: 0; }
  .tr { display: flex; align-items: center; gap: 14px; }
  .play { width: 34px; height: 34px; display: grid; place-items: center; }
  .play i { width: 34px; height: 34px; border-radius: 50%; background: #fff; display: grid; place-items: center; transition: opacity .12s, transform .26s var(--ease-spring); }
  .play i:hover { opacity: .88; }
  .play:global(.pressing) i { transform: scale(.86); transition-duration: .09s; transition-timing-function: var(--ease); }
  .seekrow { display: flex; align-items: center; gap: 8px; }
  .tm { flex: none; width: 38px; font-size: calc(11px * var(--k)); color: var(--faint); }
  .tm.r { text-align: right; }
  .seek { position: relative; }
  .loop { position: absolute; top: 0; bottom: 0; background: rgba(var(--accent-rgb, 255, 95, 210), .25); pointer-events: none; }
  .lh { position: absolute; top: -8px; width: 14px; height: 20px; display: grid; place-items: center; cursor: ew-resize; }
  .lh i { width: 2px; height: 12px; border-radius: 2px; background: var(--accent); transition: width .12s, height .12s; }
  .lh:hover i { width: 4px; height: 18px; }
  .side { position: relative; width: 100%; max-width: 300px; min-width: 0; display: flex; }
  .side.l { justify-self: start; align-items: center; }
  .pslot { flex: 0 1 180px; min-width: 0; margin-left: 10px; }
  .pslot:empty { display: none; }
  .side.r { justify-self: end; flex-direction: column; align-items: flex-end; justify-content: center; gap: 5px; }
  .now { display: flex; align-items: center; gap: 10px; min-width: 0; max-width: 100%; }
  .open { display: flex; align-items: center; gap: 12px; min-width: 0; flex: 1; }
  .ph { flex: none; width: 48px; height: 48px; border-radius: 6px; background: rgba(255, 255, 255, .06); display: grid; place-items: center; }
  .nt { display: flex; flex-direction: column; justify-content: center; gap: 2px; min-width: 0; }
  .t { font-size: var(--md); font-weight: 500; min-width: 0; }
  .a { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: var(--sm); color: var(--dim); }
  .pv { flex: none; font-size: var(--xs); color: var(--warn); }
  .pill { flex: none; display: flex; align-items: center; gap: 2px; height: 36px; padding: 0 4px; border-radius: 10px; background: rgba(255, 255, 255, .04); }
  .pill:empty { display: none; }
  .bar.dense { padding: 0 10px; gap: 8px; }
  .dense .now { gap: 4px; }
  .dense .open { gap: 8px; }
  .dense .tr { gap: 10px; }
  .dense .pill { gap: 0; padding: 0 2px; }
  .dense .seekrow { gap: 5px; }
  .bar.tight { padding-inline: 8px; gap: 6px; }
  .tight .tr { gap: 7px; }
  .tight .open { gap: 6px; }
  .vgroup { display: flex; align-items: center; gap: 6px; padding: 0 4px; }
  .vfold { position: relative; }
  .vpop { position: absolute; bottom: 29px; left: 1px; width: 28px; height: 108px; padding: 10px 0 18px; display: flex; justify-content: center; z-index: 30; }
  .above .vpop { bottom: auto; top: 29px; padding: 18px 0 10px; }
  .above .vpop::before { inset: 4px 0 0; }
  .vpop::before { content: ""; position: absolute; inset: 0 0 4px; border-radius: 8px; background: rgba(26, 26, 26, .98); }
  .vpop :global(.thin) { position: relative; }
  .bursts { position: absolute; left: 0; right: 0; bottom: calc(100% + 4px); height: 0; pointer-events: none; overflow: visible; z-index: 25; }
  .burst { position: absolute; bottom: 0; display: inline-flex; color: rgba(255, 255, 255, .92); user-select: none; will-change: transform, opacity; animation: jam-float 1.6s cubic-bezier(.2, .8, .25, 1) both; }
  .burst.ac { color: var(--accent); }
  .bm-back { position: fixed; inset: 0; z-index: 90; }
  .bm {
    position: fixed;
    z-index: 91;
    min-width: 224px;
    padding: 5px;
    border-radius: 10px;
    background: #1f1f1f;
    box-shadow: 0 12px 32px rgba(0, 0, 0, .58);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .bmi {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: calc(13px * var(--k));
    color: rgba(255, 255, 255, .88);
    white-space: nowrap;
    transition: background-color .12s ease-out, color .12s ease-out;
  }
  .bmi:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .bml { flex: 1; text-align: left; }
  .bmt { flex: none; font-size: calc(11px * var(--k)); color: var(--accent); }
  .bmc { width: 16px; display: grid; place-items: center; flex: none; }
  .bm-sep { height: 1px; margin: 3px 6px; background: rgba(255, 255, 255, .08); }
  @keyframes jam-float {
    0% { opacity: 0; transform: translate3d(-50%, 8px, 0) rotate(var(--r0)) scale(calc(var(--s) * .72)); }
    14% { opacity: 1; }
    74% { opacity: 1; }
    100% { opacity: 0; transform: translate3d(calc(-50% + var(--dx)), calc(var(--rise) * -1), 0) rotate(var(--r1)) scale(var(--s)); }
  }
</style>

<script lang="ts">
  // now_playing.rs now_playing: Liner layout. One centred block (px 40, max
  // 1180, gap 56) of the left column (w 380, gap 16: cover, title / artist,
  // seek, transport, volume row) and the lyrics. The cover grows with tall
  // windows (vh x .36, 280..360; zen: vh - 290, max vw x .6, 240..640),
  // radius 12. Meta: title 16 semibold (zen 20) with the E badge, below it
  // [DZ] badge, artist link md dim and [PREVIEW 0:30]. Seek: times mono xs
  // dim, thin bar (cover - 30). Transport (gap 14): shuffle 17, prev 19, play
  // 44 white circle, next 19, repeat 17; right click opens the control menus.
  // Volume row (gap 10): mute, bar 150, like 16 pink, sleep timer, download
  // (ring / pink check), zen. Lyrics only: a centred column (max 820, the
  // player bar does transport). Zen: only cover + meta, exit button top
  // right. Nothing playing: empty state.
  import { fly } from "svelte/transition";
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
  import EmptyState from "../components/EmptyState.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import Lyrics from "./nowplaying/Lyrics.svelte";
  import VideoView from "./nowplaying/VideoView.svelte";
  import { app, type ControlMenu } from "../state.svelte";
  import { saveMenu } from "./lists/actions";
  import { t, tf } from "../i18n.svelte";
  import { audioFx } from "../audio-fx.svelte";
  import { fmtTime } from "../fmt";
  import { menuPoint, press, tip } from "../ui.svelte";
  import { rating } from "../api/types";
  import PluginSlot from "../components/PluginSlot.svelte";
  import Flyout from "../overlays/menu/Flyout.svelte";
  import SleepBody from "../overlays/menu/SleepBody.svelte";
  import LoopMenu from "../overlays/LoopMenu.svelte";

  let vw = $state(1200), vh = $state(800), pageW = $state(1200);
  let moreOpen = $state(false);
  const cur = $derived(app.player.current);
  $effect(() => { void cur?.id; void app.view; moreOpen = false; });
  function onWinKey(e: KeyboardEvent) {
    if (!moreOpen || e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (sleepSub) sleepSub = false;
    else moreOpen = false;
  }
  const zen = $derived(app.zen);
  const artistZen = $derived(zen && app.npBgMode === "artist");
  // The queue can leave as little as 300 px for both columns.
  const tight = $derived(app.showLyrics && pageW < 780);
  const stacked = $derived(tight && pageW < 490);
  const cover = $derived.by(() => {
    if (zen) return Math.min(Math.max(Math.min(vh - 290, vw * 0.6), 240), 640);
    if (stacked) return 68;
    const usual = Math.min(360, Math.max(280, vh * 0.36));
    return tight ? Math.min(usual, Math.max(208, Math.round(pageW * 0.39))) : usual;
  });
  // Big monitors: the whole page (cover column, gap, lyrics) grows together,
  // like Liner's fullscreenColumnScale. 1 up to 1600x1000, at most 1.6, and
  // the column (cover + ~260 of controls) always fits the height.
  const npScale = $derived(Math.max(1, Math.min(vw / 1600, vh / 1000, (vh - 120) / (cover + 260), 1.6)));
  const pos = $derived(app.position);
  const dur = $derived(app.player.duration);
  const frac = $derived(dur ? pos / dur : 0);

  function menu(m: ControlMenu) {
    return (e: MouseEvent) => { e.preventDefault(); e.stopPropagation(); app.closeMenus(); app.controlMenu = { menu: m, ...menuPoint(e) }; };
  }
  function toggleFx(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    moreOpen = false;
    if (audioFx.menu) {
      audioFx.closeMenu();
    } else {
      app.closeMenus();
      const { x, y } = menuPoint(e);
      audioFx.openMenu(x, y);
    }
  }
  // Sleep timer in the "…" menu: a flyout beside the row that opens on hover
  // (or a click), right of the menu or left when it would not fit.
  let sleepSub = $state(false);
  let sleepFlip = $state(false);
  $effect(() => { if (!moreOpen) sleepSub = false; });
  function openSleepSub(e: Event) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    sleepFlip = r.right + 12 + 228 + 8 > innerWidth;
    sleepSub = true;
  }
  function trackMenu(e: MouseEvent) {
    if (!cur) return;
    e.preventDefault();
    e.stopPropagation();
    moreOpen = false;
    app.openCtx({ ...menuPoint(e), track: cur });
  }
  function npMenu(e: MouseEvent) {
    if (e.defaultPrevented) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, [contenteditable], button, a, [role='menuitem'], [role='slider'], [data-part='menu'], video")) return;
    e.preventDefault();
    e.stopPropagation();
    moreOpen = false;
    app.openCtx({ ...menuPoint(e), track: cur ?? null, nowPlayingMenu: { inView: true } });
  }
  // Right-click on the seek bar: A-B loop at that time.
  let seekEl: HTMLDivElement | undefined = $state();
  let loopMenu = $state<{ x: number; y: number; at: number } | null>(null);
  $effect(() => { void cur?.id; void app.view; loopMenu = null; });
  function openLoopMenu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (!seekEl || !dur || app.videoMode) return;
    app.closeMenus();
    moreOpen = false;
    const r = seekEl.getBoundingClientRect();
    loopMenu = { x: e.clientX, y: e.clientY, at: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * dur };
  }
  const laPct = $derived(dur && app.player.loop_a != null ? Math.min(100, Math.max(0, (app.player.loop_a / dur) * 100)) : null);
  const lbPct = $derived(dur && app.player.loop_b != null ? Math.min(100, Math.max(0, (app.player.loop_b / dur) * 100)) : null);
  function wheelSeek(n: number) { const s = app.config.ui.wheel_seek_s; if (s && dur) app.seekRelative(n * s); }
  function wheelVol(n: number) {
    const s = app.config.ui.wheel_volume_pct / 100;
    if (!s) return;
    app.setVolume(Math.min(1, Math.max(0, Math.round((app.volume + n * s) / s) * s)));
  }
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} onkeydowncapture={onWinKey} />

{#snippet meta()}
  {#if cur}
    <div class="meta">
      <div class="title" class:zen><SongTitle badges={false} rating={rating(cur)} track={cur}>{cur.title}</SongTitle></div>
      <div class="by">
        <Badges track={cur} />
        <ArtistHoverLink name={cur.artist} track={cur} trunc delay={180} class="artist" />
        <SongBadges track={cur} rating={rating(cur)} />
        {#if app.player.preview}<span class="pv mono">Preview 0:30</span>{/if}
      </div>
    </div>
  {/if}
{/snippet}

{#if !cur}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="empty" oncontextmenu={npMenu}><EmptyState title={t("np.empty.title")} sub={t("np.empty.sub")} /></div>
{:else if zen}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="zen" class:artist-zen={artistZen} oncontextmenu={npMenu}>
    {#if artistZen}
      <div class="zen-badge" class:bar-up={!app.npIdle} oncontextmenu={trackMenu}>
        <Cover track={cur} size={64} radius={10} />
        <div class="zb-meta">
          <div class="zb-title"><SongTitle badges={false} rating={rating(cur)} track={cur}>{cur.title}</SongTitle></div>
          <div class="zb-sub">
            <ArtistHoverLink name={cur.artist} track={cur} trunc delay={180} class="artist" />
            <SongBadges track={cur} rating={rating(cur)} />
            {#if app.player.source}<span class="zb-dot" aria-hidden="true">·</span><Badges source={app.player.source} />{/if}
            {#if app.player.preview}<span class="pv mono">Preview 0:30</span>{/if}
          </div>
        </div>
      </div>
    {:else}
      <div class="np-song" oncontextmenu={trackMenu}>
        <div class="cov-wrap" data-part="now-playing-cover"><Cover track={cur} size={cover} radius={12} /></div>
        {@render meta()}
      </div>
    {/if}
  </div>
{:else}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="page" bind:clientWidth={pageW} data-part="now-playing" oncontextmenu={npMenu}>
    {#if app.videoMode}
      <VideoView />
    {:else if app.showLyrics && app.lyricsOnly}
      <div class="root only" style:--np-s={npScale}><div class="col"><Lyrics compact={app.compact} /></div></div>
    {:else}
      <div class="root" class:tight class:stacked style:--np-s={npScale}>
        <div class="wrap" data-part="now-playing-body">
          <div data-part="now-playing-controls" class="left" style:--cov="{cover}px">
            <div class="cov-wrap" data-part="now-playing-cover" oncontextmenu={trackMenu}><Cover track={cur} size={cover} radius={14} /></div>
            <div class="meta-row" data-part="now-playing-meta">
              <div class="meta left-align" oncontextmenu={trackMenu}>
                <div data-part="player-title" class="title"><SongTitle badges={false} rating={rating(cur)} track={cur}>{cur.title}</SongTitle></div>
                <div data-part="player-artist" class="by">
                  <Badges track={cur} />
                  <ArtistHoverLink name={cur.artist} track={cur} trunc delay={180} class="artist" />
        <SongBadges track={cur} rating={rating(cur)} />
                  {#if app.player.preview}<span class="pv mono">Preview 0:30</span>{/if}
                </div>
              </div>
              <div class="meta-acts">
                <ToggleButton name="heart" size={17} on={app.isLiked(cur)} accent="var(--accent)" onclick={() => app.toggleLike(cur)} oncontextmenu={saveMenu(cur)} />
              </div>
            </div>
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div data-part="timeline" class="seek-col" oncontextmenu={openLoopMenu}>
              <div class="seek-line" bind:this={seekEl}>
                <ThinBar {...seekSlider(dur, frac, (s) => app.seek(s))} width="100%" live={false} label={dur ? (f) => fmtTime(f * dur) : undefined} onwheelstep={wheelSeek} />
                {#if laPct != null && lbPct != null}<span class="loop-band" style:left="{laPct}%" style:width="{Math.max(0, lbPct - laPct)}%"></span>{/if}
                {#if laPct != null}<span class="loop-mark" style:left="{laPct}%"></span>{/if}
                {#if lbPct != null}<span class="loop-mark" style:left="{lbPct}%"></span>{/if}
              </div>
              <div data-part="player-time" class="seek-times">
                <span class="tm mono">{fmtTime(pos)}</span>
                <span class="tm mono">{dur != null ? fmtTime(dur) : "-:--"}</span>
              </div>
            </div>
            <div data-part="transport" class="tr">
              <ToggleButton control="shuffle" name="shuffle" size={17} on={app.player.shuffle || app.controlMenu?.menu === "shuffle"} accent="var(--accent)" onclick={() => app.toggleShuffle()} oncontextmenu={menu("shuffle")} />
              <IconButton control="previous" name="skip-back" size={19} color="var(--text)" onclick={() => app.previous()} oncontextmenu={menu("back")} />
              <button data-control="play" class="play" use:press aria-label={app.playing ? t("common.pause") : t("common.play")} onclick={() => app.togglePlay()}>
                <PlayGlyph loading={app.loading} playing={app.playing} size={18} button={44} />
              </button>
              <IconButton control="next" name="skip-forward" size={19} color="var(--text)" onclick={() => app.next()} oncontextmenu={menu("forward")} />
              <ToggleButton control="repeat" name={app.player.repeat === "one" ? "repeat-1" : "repeat"} size={17} on={app.player.repeat !== "off" || app.controlMenu?.menu === "repeat"} accent="var(--accent)" onclick={() => app.cycleRepeat()} oncontextmenu={menu("repeat")} />
            </div>
            <div data-part="player-volume" class="vol">
              <IconButton name={app.volume <= 0.001 ? "volume-x" : "volume-2"} size={16} color={app.controlMenu?.menu === "volume" ? "var(--accent)" : undefined} onclick={() => app.toggleMute()} oncontextmenu={menu("volume")} />
              <ThinBar ariaLabel={t("connect.volume")} width={tight ? Math.max(94, Math.round(cover * 0.42)) : Math.max(120, Math.round(cover * 0.44))} value={app.volume} onpick={(f) => app.setVolume(f)} label={(f) => `${Math.round(f * 100)}%`} onwheelstep={wheelVol} />
              <ToggleButton
                name="sliders-horizontal"
                size={16}
                label={tf("fx.tip", { speed: `${audioFx.effectiveSpeed.toFixed(2)}x` })}
                on={audioFx.active || !!audioFx.menu}
                accent="var(--accent)"
                onclick={toggleFx}
                oncontextmenu={toggleFx}
              />
              <div class="more-wrap">
                {#if moreOpen}
                  <div
                    class="more-back"
                    onpointerdown={(e) => { e.stopPropagation(); e.preventDefault(); }}
                    onclick={(e) => { e.stopPropagation(); moreOpen = false; }}
                    role="presentation"
                  ></div>
                {/if}
                <button
                  type="button"
                  class="more-btn"
                  class:open={moreOpen}
                  aria-label={t("tip.ellipsis-vertical")}
                  use:tip={moreOpen ? undefined : t("tip.ellipsis-vertical")}
                  onclick={(e) => { e.stopPropagation(); audioFx.closeMenu(); moreOpen = !moreOpen; }}
                >
                  <Icon name="ellipsis" size={16} color={app.sleep != null || moreOpen ? "var(--accent)" : undefined} />
                </button>
                {#if moreOpen}
                  <div class="more-menu ink-light" role="menu" tabindex="-1" in:fly={{ y: 6, duration: 140, easing: cubicOut }} out:fly={{ y: 6, duration: 110, easing: cubicOut }} onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
                    <div class="mi-sub">
                      <button type="button" class="mi" class:on={app.sleep != null} class:open={sleepSub} role="menuitem" aria-haspopup="menu" aria-expanded={sleepSub}
                        onpointerenter={openSleepSub} onclick={(e) => { if (sleepSub) sleepSub = false; else openSleepSub(e); }}>
                        <Icon name="timer" size={15} color={app.sleep != null ? "var(--accent)" : undefined} />
                        <span>{t("tip.timer")}</span>
                        <span class="chev"><Icon name="chevron-right" size={14} color="rgba(255,255,255,.4)" /></span>
                      </button>
                      {#if sleepSub}<Flyout flip={sleepFlip} top={-5}><SleepBody onpick={() => (moreOpen = false)} /></Flyout>{/if}
                    </div>
                    <button type="button" class="mi" role="menuitem" onpointerenter={() => (sleepSub = false)} onclick={() => { moreOpen = false; app.zen = false; app.lyricsOnly = false; app.videoMode = true; }}>
                      <Icon name="tv" size={15} />
                      <span>{t("np.mode.video")}</span>
                    </button>
                    <button type="button" class="mi" role="menuitem" onpointerenter={() => (sleepSub = false)} onclick={() => { moreOpen = false; app.openWrongSong(cur); }}>
                      <Icon name="arrow-right-left" size={15} />
                      <span>{t("tip.wrong_song")}</span>
                    </button>
                  </div>
                {/if}
              </div>
            </div>
            <div class="np-slot" style:width="{cover}px"><PluginSlot place="now_playing" /></div>
          </div>
          {#if app.showLyrics}<Lyrics compact={app.compact} />{/if}
        </div>
      </div>
    {/if}
  </div>
{/if}

{#if loopMenu}
  <LoopMenu x={loopMenu.x} y={loopMenu.y} at={loopMenu.at} onclose={() => (loopMenu = null)} />
{/if}

<style>
  .empty { width: 100%; height: 100%; display: flex; align-items: center; justify-content: center; }
  .np-song { display: flex; flex-direction: column; align-items: center; gap: 20px; }
  .cov-wrap { flex: none; display: flex; }
  .np-slot { max-width: 100%; }
  .np-slot:empty { display: none; }
  .empty :global(.es) { align-self: center; }
  .page { width: 100%; height: 100%; display: flex; flex-direction: column; min-height: 0; }
  .root { flex: 1; min-height: 0; width: 100%; display: flex; justify-content: center; padding: 0 40px; }
  .wrap { width: 100%; max-width: calc(1180px * var(--np-s, 1)); height: 100%; display: flex; align-items: center; gap: calc(64px * var(--np-s, 1)); }
  .only .col { width: 100%; max-width: calc(820px * var(--np-s, 1)); height: 100%; display: flex; }
  /* zoom grows cover, title, seek bar and buttons as one block (ThinBar reads its rect, so picking stays right). */
  .left { flex: none; zoom: var(--np-s, 1); width: var(--cov, 340px); display: flex; flex-direction: column; align-items: center; gap: 15px; }
  .meta-row { width: 100%; display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 2px; }
  .meta { display: flex; flex-direction: column; align-items: center; gap: 3px; min-width: 0; max-width: 100%; }
  .meta.left-align { align-items: flex-start; flex: 1; }
  .meta-acts { flex: none; display: flex; align-items: center; gap: 2px; }
  .title { font-size: calc(17px * var(--k)); font-weight: 600; max-width: 100%; display: flex; justify-content: center; }
  .meta.left-align .title { justify-content: flex-start; }
  .title.zen { font-size: calc(20px * var(--k)); }
  .by { display: flex; align-items: center; gap: 6px; min-width: 0; max-width: 100%; font-size: var(--md); color: var(--dim); }
  .pv { flex: none; font-size: var(--xs); color: var(--warn); }
  .seek-col { width: 100%; display: flex; flex-direction: column; gap: 3px; }
  .seek-line { position: relative; }
  .loop-band { position: absolute; top: 50%; height: 4px; margin-top: -2px; border-radius: 2px; background: var(--accent); opacity: .35; pointer-events: none; transition: left .15s ease-out, width .15s ease-out; }
  .loop-mark { position: absolute; top: 50%; width: 2px; height: 10px; margin: -5px 0 0 -1px; border-radius: 1px; background: var(--accent); pointer-events: none; transition: left .15s ease-out; }
  .seek-times { display: flex; justify-content: space-between; }
  .tm { font-size: var(--xs); color: var(--dim); }
  .tr { display: flex; align-items: center; gap: 16px; }
  .play { flex: none; width: 44px; height: 44px; border-radius: 50%; background: var(--text); display: grid; place-items: center; transition: opacity .12s, transform .26s var(--ease-spring); }
  .play:hover { opacity: .88; }
  .play:global(.pressing) { transform: scale(.87); transition-duration: .09s; transition-timing-function: var(--ease); }
  .vol { display: flex; align-items: center; gap: 10px; }
  .more-wrap { position: relative; flex: none; }
  .more-back { position: fixed; inset: 0; z-index: 29; }
  .more-btn { width: 30px; height: 30px; display: grid; place-items: center; border-radius: 8px; color: var(--dim); transition: background-color .12s ease-out, color .12s ease-out; }
  .more-btn:hover, .more-btn.open { background: var(--hover); color: var(--text); }
  .more-menu {
    position: absolute;
    right: 0;
    bottom: 38px;
    z-index: 31;
    min-width: 210px;
    padding: 5px;
    border-radius: 10px;
    background: #1f1f1f;
    box-shadow: 0 12px 32px rgba(0, 0, 0, .55);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .mi {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 34px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: calc(13px * var(--k));
    color: rgba(255, 255, 255, .86);
    white-space: nowrap;
    transition: background-color .12s ease-out, color .12s ease-out;
  }
  .mi:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .mi.on { color: var(--accent); }
  .mi.open { background: rgba(255, 255, 255, .08); }
  .mi-sub { position: relative; }
  .chev { margin-left: auto; display: grid; place-items: center; }
  .zen { position: relative; width: 100%; height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 20px; }
  .zen.artist-zen { align-items: flex-start; justify-content: flex-end; padding: 0 28px 28px; }
  .zen-badge {
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: min(460px, calc(100% - 24px));
    transition: transform .36s cubic-bezier(.22, 1, .36, 1), opacity .28s ease-out;
  }
  .zen-badge.bar-up {
    transform: translateY(-96px);
    opacity: 0;
    pointer-events: none;
  }
  .zb-meta { display: flex; flex-direction: column; gap: 2px; min-width: 0; text-shadow: 0 1px 10px rgba(0, 0, 0, .55); }
  .zb-title { font-size: calc(17px * var(--k)); font-weight: 600; color: #fff; min-width: 0; }
  .zb-sub { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .78); }
  .zb-dot { opacity: .6; }
  .tight { padding: 0 16px; }
  .tight .wrap { gap: 24px; }
  .tight .tr { gap: 8px; }
  .tight .vol { gap: 6px; }
  .tight .meta-row { gap: 6px; }
  .tight .title { font-size: calc(16px * var(--k)); }
  .stacked .wrap { flex-direction: column; align-items: stretch; gap: 8px; }
  .stacked .left {
    width: 100%; display: grid; grid-template-columns: auto minmax(0, 1fr);
    gap: 6px 12px; padding-top: 12px;
  }
  .stacked .cov-wrap { grid-row: span 2; }
  .stacked .tr, .stacked .vol, .stacked .np-slot { grid-column: 1 / -1; justify-self: center; }
</style>

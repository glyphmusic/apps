<script lang="ts" module>
  // The queue's radio switch lives while the app runs (app.radio in Rust).
  const ui = $state({ radio: false });
</script>

<script lang="ts">
  import ArtistLinks from "../components/ArtistLinks.svelte";
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  import { liquid } from "../glass/glass.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  // Settings-styled queue side panel (320 px). Sections use clean uppercase
  // labels (no bracketed monospace headers) and surface cards; tracks show
  // explicit ratings via SongTitle, and the radio toggle matches Settings rows.
  import { tick } from "svelte";
  import { fade, scale, slide } from "svelte/transition";
  import Cover from "../components/Cover.svelte";
  import IconButton from "../components/IconButton.svelte";
  import ToggleButton from "../components/ToggleButton.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import SongTitle from "../components/SongTitle.svelte";
  import SongBadges from "../components/SongBadges.svelte";
  import Tog from "../settings/Tog.svelte";
  import FadeScroll from "./panel/FadeScroll.svelte";
  import QueueRow from "./panel/QueueRow.svelte";
  import DriftControls from "./DriftControls.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { rating, trackKey, type Track } from "../api/types";
  import { isUnavailable, checkUnavailable } from "../unavailable.svelte";
  import { dragScroll } from "../dragscroll";

  const ROW_H = 44;
  const QUEUE_PAGE = 40;

  const up = $derived(app.upNext);
  const n = $derived(up.length);
  let queueCap = $state(QUEUE_PAGE);
  $effect(() => {
    void app.queue.index;
    if (n <= QUEUE_PAGE) queueCap = QUEUE_PAGE;
    else if (queueCap > n) queueCap = Math.max(QUEUE_PAGE, n);
  });
  const shownCount = $derived(Math.min(n, queueCap));
  const manual = $derived(Math.min(app.queue.user, n));
  const shownManual = $derived(Math.min(manual, shownCount));
  const base = $derived((app.queue.index ?? -1) + 1);
  const cur = $derived(app.player.current);
  const offline = $derived(app.backendState.kind === "offline");

  type GroupItem = { i: number; tr: Track; gapKey: number };
  type Group = { head: string; items: GroupItem[]; link?: boolean };

  // Cached row midpoints (in scroll content coordinates) during an active drag,
  // avoiding O(N) DOM queries and getBoundingClientRect() on every pointermove.
  let dragMids: number[] = [];
  let dragBaseScroll = 0;
  let dragMeasured = false;
  let dragGapH = ROW_H;
  function measureDragRows() {
    const sc = scrollEl;
    if (!sc || !listEl || !drag) { dragMids = []; dragMeasured = false; return; }
    dragBaseScroll = sc.scrollTop;
    const rows = listEl.querySelectorAll<HTMLElement>("[data-qslot]");
    const mids = new Array<number>(rows.length);
    let accGap = 0;
    for (let idx = 0; idx < rows.length; idx++) {
      const g = gaps[idx] ?? 0;
      if (g > 0.5) accGap += g;
      const rr = rows[idx].getBoundingClientRect();
      mids[idx] = rr.top + rr.height / 2 - accGap;
    }
    dragMids = mids;
    dragMeasured = true;
    if (!drag.settle) drag.slot = slotAt(drag.y);
  }

  /** Drop slot (index among the upcoming songs) for a cursor viewport y. */
  function slotAt(clientY: number): number {
    if (!dragMeasured || !dragMids.length) return drag?.slot ?? 0;
    const scrollDelta = (scrollEl?.scrollTop ?? dragBaseScroll) - dragBaseScroll;
    const y = clientY + scrollDelta;
    // Binary search over gap-aware row midpoints: rows at or below the current
    // open gap (`curSlot`) sit shifted down by dragGapH, preserving full-row
    // hysteresis so short drags never jump unintentionally.
    const curSlot = drag?.slot ?? 0;
    let lo = 0, hi = dragMids.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      const threshold = dragMids[mid] + (mid >= curSlot ? dragGapH : 0);
      if (y > threshold) lo = mid + 1;
      else hi = mid;
    }
    return Math.min(Math.max(0, lo), Math.max(0, shownCount - 1));
  }

  // ---- drag state ----
  let drag = $state<{ from: number; slot: number; y: number; grab: number; left: number; w: number; inside: boolean; settle: boolean } | null>(null);
  let gaps = $state<number[]>([]);
  let listEl: HTMLDivElement | undefined = $state();
  let scrollEl: HTMLDivElement | undefined = $state();
  let panelEl: HTMLDivElement | undefined = $state();
  let didDrag = false;

  const groups = $derived.by<Group[]>(() => {
    const out: Group[] = [];
    let slot = 0;
    if (shownManual > 0) {
      const items: GroupItem[] = [];
      for (let i = 0; i < shownManual; i++) {
        if (drag && drag.from === i) continue;
        items.push({ i, tr: up[i].track, gapKey: slot++ });
      }
      out.push({ head: tf("queue.next_n", { n: manual }), items });
    }
    if (shownCount > shownManual) {
      const rest = n - manual;
      const head = app.queue.context
        ? tf("queue.from_n", { name: app.queue.context, n: rest })
        : manual > 0
          ? tf("queue.later_n", { n: rest })
          : tf("queue.next_n", { n: rest });
      const items: GroupItem[] = [];
      for (let i = shownManual; i < shownCount; i++) {
        if (drag && drag.from === i) continue;
        items.push({ i, tr: up[i].track, gapKey: slot++ });
      }
      out.push({ head, items, link: !!app.queue.context && !!app.playingFromTarget() });
    }
    return out;
  });

  $effect(() => {
    const sc = scrollEl;
    void n;
    if (!sc) return;
    const maybeGrow = () => {
      if (queueCap >= n) return;
      if (sc.scrollHeight - sc.scrollTop - sc.clientHeight < 300) {
        const needed = Math.max(QUEUE_PAGE, Math.ceil((sc.clientHeight + 300) / ROW_H));
        queueCap = Math.min(n, queueCap + needed);
        if (drag && !drag.settle) void tick().then(measureDragRows);
      }
    };
    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(maybeGrow) : null;
    ro?.observe(sc);
    sc.addEventListener("scroll", maybeGrow, { passive: true });
    void tick().then(maybeGrow);
    return () => {
      ro?.disconnect();
      sc.removeEventListener("scroll", maybeGrow);
    };
  });

  function down(e: PointerEvent, i: number) {
    if (e.button !== 0) return;
    const row = e.currentTarget as HTMLElement, r = row.getBoundingClientRect(), startY = e.clientY;
    didDrag = false;
    let started = false;
    let auto: ReturnType<typeof dragScroll> | undefined;
    const move = (ev: PointerEvent) => {
      if (!started) {
        if (Math.abs(ev.clientY - startY) < 4) return;
        started = didDrag = true;
        dragMids = [];
        dragMeasured = false;
        // Initialize the replacement gap synchronously with the dragged item's
        // full height (including its separator border) so scrollHeight never
        // collapses or clamps scrollTop near the bottom before measurement.
        const itemEl = row.closest<HTMLElement>(".qitem");
        dragGapH = itemEl?.getBoundingClientRect().height || r.height || ROW_H;
        const slots = Math.max(0, shownCount - 1);
        const initGaps = new Array(slots + 1).fill(0);
        initGaps[Math.min(i, slots)] = dragGapH;
        gaps = initGaps;
        drag = { from: i, slot: i, y: ev.clientY, grab: startY - r.top, left: r.left, w: r.width, inside: true, settle: false };
        void tick().then(measureDragRows);
        loop();
        auto = dragScroll(scrollEl, () => { if (drag && !drag.settle) drag.slot = slotAt(drag.y); });
      }
      if (!drag || drag.settle) return;
      const pr = panelEl!.getBoundingClientRect();
      drag.y = ev.clientY;
      drag.slot = slotAt(ev.clientY);
      drag.inside = ev.clientX >= pr.left - 40 && ev.clientX <= pr.right + 40 && ev.clientY >= pr.top && ev.clientY <= pr.bottom;
      auto?.move(ev.clientY);
    };
    const stop = () => { auto?.stop(); removeEventListener("pointermove", move); removeEventListener("pointerup", end); removeEventListener("pointercancel", cancel); };
    const cancel = () => { stop(); drag = null; dragMids = []; dragMeasured = false; };
    const end = () => {
      stop();
      const d = drag;
      dragMids = [];
      dragMeasured = false;
      if (!d) return;
      if (!d.inside || d.slot === d.from) { drag = null; return; }
      // The lifted row settles into the gap, then the move is committed.
      const gap = listEl?.querySelector<HTMLElement>(`[data-slot="${d.slot}"]`);
      if (gap) d.y = gap.getBoundingClientRect().top + d.grab;
      d.settle = true;
      setTimeout(() => { app.queueMove(base + d.from, base + d.slot); drag = null; }, 150);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", cancel);
  }

  // Gaps ease towards a full row at the target slot.
  function loop() {
    let last = performance.now();
    const tick = (now: number) => {
      const d = drag;
      if (!d) { gaps = []; return; }
      const slots = shownCount - 1, dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      if (gaps.length !== slots + 1) { const v = new Array(slots + 1).fill(0); v[Math.min(d.slot, slots)] = dragGapH; gaps = v; }
      else { const k = 1 - Math.exp(-dt / 0.06); gaps = gaps.map((h, i) => h + ((i === d.slot ? dragGapH : 0) - h) * k); }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  async function removeTrack(index: number, event: MouseEvent) {
    void app.queueRemove(base + index);
    if (event.detail !== 0) return;
    await tick();
    const buttons = panelEl?.querySelectorAll<HTMLButtonElement>('[data-control="remove"]');
    const next = buttons?.[index] ?? buttons?.[index - 1] ?? panelEl?.querySelector<HTMLButtonElement>('[data-control="close-queue"]');
    next?.focus();
  }
  function jump(abs: number) { if (!didDrag) app.queueJump(abs); didDrag = false; }
  function setRadio(v: boolean) { ui.radio = v; backend().call("set_radio", { on: v }); }
  function saveQueueAsPlaylist() {
    const tracks: Track[] = [];
    if (cur) tracks.push(cur);
    for (const item of up) tracks.push(item.track);
    if (!tracks.length) return;
    app.nameDialog = { tracks, rename: null, initial: app.queue.context ?? "" };
  }
  function openQueueMenu(e: MouseEvent) {
    if (e.defaultPrevented) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, [contenteditable], button, a, [role='button'], [role='menuitem'], [role='row'], [role='switch'], [data-part='menu']")) return;
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({
      x: e.clientX,
      y: e.clientY,
      track: null,
      queueMenu: {
        canSave: Boolean(cur || n > 0),
        canClear: n > 0,
        radioOn: ui.radio,
        onSave: saveQueueAsPlaylist,
        onClear: () => app.queueClear(),
        onToggleRadio: () => setRadio(!ui.radio),
      },
    });
  }
  // The switch shows what Rust has (radio is on by default there).
  $effect(() => { backend().call<{ on: boolean } | undefined>("radio_state").then((r) => { if (r) ui.radio = r.on; }); });
  $effect(() => {
    if (cur) checkUnavailable(cur);
    const limit = Math.min(shownCount, up.length);
    for (let i = 0; i < limit; i++) checkUnavailable(up[i].track);
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="qp" data-part="queue" use:liquid={"panel"} bind:this={panelEl} oncontextmenu={openQueueMenu}>
  <div class="head">
    <div class="heading">
      <div data-part="queue-title" class="ttl">{t("queue.title")}</div>
      <div class="actions">
        {#if cur || n > 0}
          <span transition:scale={{ duration: 140, start: 0.8 }}><IconButton name="list-plus" size={15} label={t("queue.save_playlist")} onclick={saveQueueAsPlaylist} /></span>
        {/if}
        {#if n > 0}
          <span transition:scale={{ duration: 140, start: 0.8 }}><IconButton name="trash-2" size={15} label={t("queue.clear")} onclick={() => app.queueClear()} /></span>
        {/if}
        <ToggleButton name="shuffle" size={15} on={app.player.shuffle} accent="var(--accent)" onclick={() => app.toggleShuffle()} />
      </div>
    </div>
    <IconButton control="close-queue" name="x" size={16} label={t("queue.close")} onclick={() => (app.showQueue = false)} />
  </div>

  {#if cur}
    <div transition:slide={{ duration: 160 }}>
      <div class="lbl">{t("queue.now")}</div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div data-part="queue-current" class="card now" class:off={!app.isDownloaded(cur) && isUnavailable(cur)}
        oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: cur }); }}>
        <Cover track={cur} size={44} radius={6} />
        <div class="nt">
          <div class="n1"><SongTitle badges={false} rating={rating(cur)} track={cur}>{cur.title}</SongTitle></div>
          <div class="n2" style="display: flex; align-items: center; gap: 5px; min-width: 0"><ArtistLinks track={cur} /><SongBadges track={cur} rating={rating(cur)} /></div>
        </div>
      </div>
    </div>
  {/if}
  {#if n === 0}<div class="lbl">{t("queue.next")}</div>{/if}

  <FadeScroll bind:el={scrollEl} pad="0 12px 12px">
    <PluginSlot place="queue" />
    {#if ui.radio && !offline}<DriftControls />{/if}
    <div class="list" bind:this={listEl}>
      {#if offline}
        <div class="card es" transition:fade={{ duration: 160 }}><EmptyState icon="refresh-cw" title={t("status.queue_offline")} /></div>
      {:else if n === 0}
        <div class="card es" transition:fade={{ duration: 160 }}><EmptyState title={t("queue.empty")} sub={ui.radio ? t("queue.radio_next") : ""} /></div>
      {/if}
      {#each groups as g, gi (g.head)}
        <div class="sec">
          {#if g.link}
            <!-- "From <list>": opens that playlist, album, mix or artist. -->
            <button type="button" class="from trunc" onclick={() => app.openPlayingFrom()}>{g.head}</button>
          {:else}<span class="trunc">{g.head}</span>{/if}
        </div>
        <div data-part="queue-group" class="card grp">
          {#each g.items as en, ri (`${en.i}${trackKey(en.tr)}`)}
            {@const ggap = gaps[en.gapKey] ?? 0}
            {@const unavail = !app.isDownloaded(en.tr) && isUnavailable(en.tr)}
            {#if drag && ggap > 0.5}<div class="gap" data-slot={en.gapKey} style:height="{ggap}px"></div>{/if}
            <div class="qitem" data-part="queue-row" class:sep={ri > 0} data-qslot={en.gapKey} title={unavail ? t("tip.track_unavailable") : undefined}>
              <QueueRow track={en.tr} n={(en.i < manual ? en.i : en.i - manual) + 1} off={!app.allowed(en.tr) || unavail} queued={en.i < manual}
                onclick={() => jump(base + en.i)} onremove={(e) => removeTrack(en.i, e)} ondown={(e) => down(e, en.i)}
                oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: en.tr, queueIndex: base + en.i }); }} />
            </div>
          {/each}
          {#if drag && gi === groups.length - 1}
            {@const endGap = gaps[shownCount - 1] ?? 0}
            {#if endGap > 0.5}<div class="gap" data-slot={shownCount - 1} style:height="{endGap}px"></div>{/if}
          {/if}
        </div>
      {/each}
    </div>
  </FadeScroll>

  <div class="foot">
    <div class="frow">
      <span class="flab">{t("queue.radio")}</span>
      <Tog on={ui.radio} onchange={setRadio} label={t("queue.radio")} />
    </div>
  </div>
</div>

{#if drag && up[drag.from]}
  <div class="lift" class:settle={drag.settle} style:left="{drag.left}px" style:top="{drag.y - drag.grab}px" style:width="{drag.w}px">
    <QueueRow track={up[drag.from].track} n={drag.from + 1} lifted />
  </div>
{/if}

<style>
  .qp { width: 100%; height: 100%; display: flex; flex-direction: column; background: rgba(12, 12, 12, .94); border-radius: 12px; overflow: hidden; }
  .head { flex: none; display: flex; align-items: flex-start; padding: 16px 10px 8px 16px; }
  .heading { flex: 1; min-width: 0; display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
  .ttl { flex: 1 0 auto; max-width: 100%; min-height: 30px; display: flex; align-items: center; overflow-wrap: anywhere; font-size: var(--lg); font-weight: 600; color: #fff; }
  .actions { display: flex; align-items: center; }
  .lbl { flex: none; padding: 10px 16px 6px; font-size: calc(11.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .45); }
  .card { border-radius: 10px; background: rgba(255, 255, 255, .035); }
  .now { flex: none; margin: 0 12px 4px; padding: 10px; display: flex; align-items: center; gap: 12px; }
  .now.off { opacity: .4; }
  .nt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .n1 { font-size: var(--md); font-weight: 500; color: var(--accent); min-width: 0; }
  .n2 { font-size: var(--sm); color: var(--dim); }
  .list { display: flex; flex-direction: column; min-height: 100%; }
  .es { padding: 8px 14px; }
  .from { min-width: 0; font: inherit; color: inherit; text-align: left; transition: color .12s; }
  .from:hover { color: var(--text); text-decoration: underline; text-underline-offset: 2px; }
  .sec { flex: none; padding: 12px 4px 6px; display: flex; align-items: center; font-size: calc(11.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .45); }
  .grp { padding: 4px; display: flex; flex-direction: column; }
  .qitem { content-visibility: auto; contain-intrinsic-size: auto 44px; }
  .qitem.sep { border-top: 1px solid rgba(255, 255, 255, .06); }
  .gap { flex: none; }
  .foot { flex: none; padding: 12px 16px 14px; border-top: 1px solid rgba(255, 255, 255, .06); }
  .frow { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .flab { font-size: calc(13px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .88); min-width: 0; }
  .lift { position: fixed; z-index: 70; pointer-events: none; }
  .lift.settle { transition: top .15s var(--ease); }
</style>

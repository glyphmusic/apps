<script lang="ts">
  // Small card under a titlebar mark, in the tutorial card's style
  // (CoachMark.svelte: #202024, curved pointer, x to close). "mode": local
  // mode is on, says so and switches. "status": what of Glyph is down, with a
  // way to the full Settings > Status page. Closes on a click outside or Esc.
  import { liquid } from "../glass/glass.svelte";
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import { glassDrop } from "../glass/transitions";
  import { leave, smoothSize } from "../motion";
  import Icon from "../components/Icon.svelte";
  import NotifRow from "../components/NotifRow.svelte";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { gstatus } from "../glyph-status.svelte";
  import { connectionInfo, inspectConnection, modeLabel, titleHidden, type TitlePop } from "./indicators.svelte";
  import { checkDisk, disk, diskLow } from "./disk.svelte";
  import { formatBytes } from "../settings/util";
  import { onWeb } from "../web";
  import { PLAY_PARTS, partLocal, playMode, reportedDown, setPartLocal, setPlayMode, tempLocalParts } from "../play-mode.svelte";
  import { adv } from "../settings/advanced.svelte";
  import { fadeEdges, fx, tip } from "../ui.svelte";
  import { dismissNotification, markAllRead, markRead, notifUi, notificationItems, openNotification, unreadCount, type NotifItem } from "../notifications.svelte";

  let { kind, anchor, onclose }: TitlePop & { onclose: () => void } = $props();
  const info = $derived(connectionInfo());
  $effect(() => {
    if (kind === "connection") return inspectConnection();
  });

  let card: HTMLDivElement | undefined = $state();
  let pos = $state({ left: 12, top: 56, arrow: 160, width: 324 });
  const W = $derived(kind === "notifications" ? 364 : 324);

  function place() {
    const r = anchor.getBoundingClientRect();
    const width = Math.min(W, Math.max(240, window.innerWidth - 24));
    const cx = r.left + r.width / 2;
    const left = Math.max(12, Math.min(window.innerWidth - width - 12, cx - width / 2));
    const arrow = Math.max(24, Math.min(width - 24, cx - left));
    pos = { left, top: r.bottom + 14, arrow, width };
  }

  $effect(() => {
    void kind;
    void anchor;
    void W;
    place();
  });

  onMount(() => {
    place();
    const down = (e: PointerEvent) => {
      const n = e.target as Node;
      if (!card?.contains(n) && !anchor.contains(n)) onclose();
    };
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); onclose(); } };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("keydown", key, true);
    window.addEventListener("resize", place);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("resize", place);
    };
  });

  const mode = $derived(playMode());
  const data = $derived(gstatus.data);
  const svcName = (s: { id: string; name: string }) => (t(`gstatus.svc.${s.id}`) !== `gstatus.svc.${s.id}` ? t(`gstatus.svc.${s.id}`) : s.name);
  // Parts that run here only while the status page reports the server or
  // the Companion down (play-mode.svelte.ts): said above the normal choice.
  const temp = $derived(onWeb() ? [] : tempLocalParts());
  const tempBody = $derived.by(() => {
    if (!temp.length) return "";
    if (reportedDown().server) return tf("mode.temp.server", { parts: temp.map((p) => t(`mode.part.${p}`)).join(", ") });
    return t("mode.temp.companion");
  });
  const notifs = $derived(kind === "notifications" ? notificationItems() : []);
  // More than one new release becomes one row (stacked covers) at the place
  // of the newest, so people and requests are not pushed out of view.
  const rels = $derived(notifs.filter((n) => n.kind === "release"));
  const shown = $derived.by(() => {
    if (rels.length < 2) return notifs.slice(0, 6).map((item) => ({ item, group: undefined as NotifItem[] | undefined }));
    const out: { item: NotifItem; group: NotifItem[] | undefined }[] = [];
    for (const item of notifs) {
      if (item.kind !== "release") out.push({ item, group: undefined });
      else if (item === rels[0]) out.push({ item, group: rels });
    }
    return out.slice(0, 6);
  });
  function openPage(filter: typeof notifUi.filter) {
    notifUi.filter = filter;
    onclose();
    app.settingsOpen = false;
    app.navigate("notifications");
  }
  // "Check again" always answers: the warning goes with a toast, or says so.
  let stillLow = $state(false);
  async function recheckDisk() {
    stillLow = false;
    await checkDisk();
    if (diskLow()) stillLow = true;
    else app.toast(t("disk.ok"));
  }
  const unread = $derived(kind === "notifications" ? unreadCount() : 0);
  const title = $derived(
    kind === "notifications"
      ? t("notif.title")
      : kind === "connection" ? t("connection.title")
      : kind === "mode" ? modeLabel()
      : kind === "disk" ? t("disk.title")
      : data ? t(`gstatus.overall.${data.overall}`) : "",
  );
</script>

<div
  class="pop ink-light" use:liquid={"panel"}
  bind:this={card}
  use:smoothSize={{ axis: "y", clip: false }}
  role="dialog"
  aria-label={title}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  style:width="{pos.width}px"
  in:glassDrop={{ duration: fx.reduce ? 0 : 220, y: -8, from: kind === "connection" ? 1 : 0.94 }}
  out:glassDrop={{ duration: fx.reduce ? 0 : 130 }}
>
  <svg class="arrow" style:left="{pos.arrow}px" width="32" height="13" viewBox="0 0 32 13" aria-hidden="true">
    <path d="M0 13.5 L0 12.5 C7 12.5 11 1.5 16 1.5 C21 1.5 25 12.5 32 12.5 L32 13.5 Z" fill="#202024" />
    <path d="M0 12.5 C7 12.5 11 1.5 16 1.5 C21 1.5 25 12.5 32 12.5" fill="none" stroke="rgba(255, 255, 255, .07)" stroke-width="1" />
  </svg>
  <div class="head">
    <span class="title">{title}</span>
    <div class="head-r">
      {#if kind === "notifications" && unread > 0}
        <button type="button" class="mark-all" onclick={markAllRead}>{t("notif.mark_all")}</button>
      {/if}
      <button type="button" class="x" aria-label={t("common.cancel")} onclick={onclose}><Icon name="x" size={14} /></button>
    </div>
  </div>
  {#if kind === "notifications"}
    {#if notifs.length}
      <div class="nlist" use:fadeEdges>
        {#each shown as s (s.item.id)}
          <div out:leave={{ duration: fx.reduce ? 0 : 220 }}>
          <NotifRow
            item={s.item}
            releases={s.group}
            compact
            onopen={(it) => {
              if (s.group) { for (const r of s.group) markRead(r.id); openPage("releases"); }
              else { onclose(); openNotification(it); }
            }}
            onnavigate={onclose}
            ondismiss={(it) => dismissNotification(it.id)}
          />
          </div>
        {/each}
      </div>
    {:else}
      <div class="empty" in:fade={{ duration: fx.reduce ? 0 : 180 }}>
        <span class="empty-ic"><Icon name="bell" size={18} /></span>
        <span class="empty-t">{t("notif.empty")}</span>
        <span class="empty-s">{t("notif.empty.sub")}</span>
      </div>
    {/if}
    <div class="nfoot">
      <button type="button" class="more wide" onclick={() => openPage("all")}>
        {t("notif.view_all")}<Icon name="chevron-right" size={14} />
      </button>
      <button type="button" class="more sq" aria-label={t("sp.notify")} use:tip={t("sp.notify")} onclick={() => { onclose(); app.openSettings("notifications"); }}>
        <Icon name="settings" size={16} />
      </button>
    </div>
  {:else if kind === "connection"}
    <div class="svc connection">
      <span class="trunc">{info.host}</span>
      <span class="st {info.state}">{info.label}</span>
    </div>
    {#if info.ms !== undefined}
      <ul class="svcs">
        <li class="svc">{t("connection.latency")}<strong>{info.ms} ms</strong></li>
        {#if info.jitter !== undefined}
          <li class="svc">{t("connection.jitter")}<strong>{info.jitter} ms</strong></li>
          <li class="svc">{tf("connection.range", { n: info.samples.length })}<strong>{Math.min(...info.samples)} / {Math.max(...info.samples)} ms</strong></li>
        {/if}
      </ul>
    {/if}
  {:else if kind === "mode"}
    {#if temp.length}
      <p class="body temp"><Icon name="hourglass" size={14} />{tempBody}</p>
    {/if}
    {#if mode !== "server"}
      <p class="body">{t(mode === "device" ? "mode.local.body" : "mode.mixed.body")}</p>
    {:else if !temp.length}
      <p class="body">{t("mode.server.body")}</p>
    {/if}
    {#if onWeb()}
      <!-- Web playback settings are read-only here. -->
    {:else if adv.on}
      <!-- Advanced settings: each part on its own. -->
      <div class="parts">
        {#each PLAY_PARTS as part (part)}
          {@const loc = partLocal(part)}
          <div class="part">
            <span class="pl">{t(`mode.part.${part}`)}</span>
            <div class="seg" role="radiogroup" aria-label={t(`mode.part.${part}`)}>
              <button type="button" class:on={!loc} role="radio" aria-checked={!loc} onclick={() => setPartLocal(part, false)}><Icon name="server" size={13} />{t("mode.server")}</button>
              <button type="button" class:on={loc} class:loc role="radio" aria-checked={loc} onclick={() => setPartLocal(part, true)}><Icon name="monitor" size={13} />{t("mode.device")}</button>
            </div>
          </div>
        {/each}
      </div>
    {:else}
      <div class="opts" class:three={mode === "custom"} role="radiogroup" aria-label={t("sp.playback.mode")}>
        {#each ["server", "device"] as const as opt (opt)}
          {@const on = mode === opt}
          <button type="button" class="opt" class:on role="radio" aria-checked={on} onclick={() => setPlayMode(opt)}>
            <Icon name={opt === "server" ? "server" : "monitor"} size={17} color={on && opt === "device" ? "var(--local)" : undefined} />
            <span>{t(`sp.playback.mode.${opt}`)}</span>
          </button>
        {/each}
        {#if mode === "custom"}
          <button type="button" class="opt on" role="radio" aria-checked="true">
            <Icon name="sliders-horizontal" size={17} color="var(--local)" />
            <span>{t("mode.mixed")}</span>
          </button>
        {/if}
      </div>
    {/if}
  {:else if kind === "disk"}
    <p class="body">{t("disk.body")}</p>
    {#if disk.space}
      <ul class="svcs full">
        <li class="svc">{t("disk.free")}{disk.space.drive ? ` (${disk.space.drive})` : ""}<span class="space"><strong>{formatBytes(disk.space.free)}</strong> / {formatBytes(disk.space.total)}</span></li>
      </ul>
    {/if}
    {#if stillLow}<p class="body" role="status" in:fade={{ duration: fx.reduce ? 0 : 180 }}>{t("disk.still")}</p>{/if}
    <div class="acts">
      <button type="button" class="more wide" use:tip={t("title.hide")} onclick={() => { titleHidden.disk = true; onclose(); }}>{t("disk.dismiss")}</button>
      <button type="button" class="more sq" class:busy={disk.checking} disabled={disk.checking} aria-label={t("ytdlp.recheck")} use:tip={t("ytdlp.recheck")} onclick={recheckDisk}><Icon name="refresh-cw" size={15} /></button>
    </div>
  {:else if data}
    {@const bad = data.services
      .filter((s) => (s.shown_state ?? s.state) === "down" || (s.shown_state ?? s.state) === "slow")
      .sort((a, b) => ((a.shown_state ?? a.state) === "down" ? 0 : 1) - ((b.shown_state ?? b.state) === "down" ? 0 : 1))}
    {#if data.message}<p class="body">{data.message.text}</p>{/if}
    {#if bad.length}
      <ul class="svcs">
        {#each bad as s (s.id)}
          {@const st = s.shown_state ?? s.state}
          <li class="svc">
            <span class="svc-name"><span class="dot {st}" aria-hidden="true"></span><span class="trunc">{svcName(s)}</span></span>
            <span class="st {st}">{t(`gstatus.state.${st}`)}</span>
          </li>
        {/each}
      </ul>
    {/if}
    <button type="button" class="more" onclick={() => { onclose(); app.openSettings("status"); }}>
      {t("gstatus.all")}<Icon name="chevron-right" size={14} />
    </button>
  {/if}
</div>

<style>
  .pop { --local: hsl(212 95% 62%); position: fixed; z-index: 90; padding: 14px 16px 14px; border-radius: 14px; background: #202024; border: 1px solid rgba(255, 255, 255, .07); box-shadow: 0 20px 48px rgba(0, 0, 0, .72); display: flex; flex-direction: column; gap: 8px; }
  .arrow { position: absolute; top: -13px; margin-left: -16px; display: block; overflow: visible; pointer-events: none; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .head-r { display: flex; align-items: center; gap: 6px; flex: none; }
  .mark-all { height: 24px; padding: 0 8px; border-radius: 6px; font-size: calc(11.5px * var(--k)); font-weight: 500; color: var(--dim); transition: background-color .12s, color .12s; }
  .mark-all:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .nlist { display: flex; flex-direction: column; gap: 2px; max-height: min(400px, calc(100vh - 180px)); overflow-y: auto; scrollbar-width: none; margin: 2px -8px 0; padding: 0 2px; }
  .empty { display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 18px 8px 14px; text-align: center; }
  .empty-ic { width: 38px; height: 38px; border-radius: 10px; display: grid; place-items: center; background: rgba(255, 255, 255, .06); color: var(--dim); margin-bottom: 4px; }
  .empty-t { font-size: calc(13px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .9); }
  .empty-s { font-size: calc(12px * var(--k)); color: var(--dim); line-height: 1.4; }
  .nlist::-webkit-scrollbar { display: none; }
  .nfoot { display: flex; align-items: center; gap: 6px; padding-top: 8px; border-top: 1px solid rgba(255, 255, 255, .06); }
  .nfoot .more { margin-top: 0; height: 34px; }
  .more.wide { flex: 1; justify-content: center; }
  .more.sq { flex: none; width: 34px; padding: 0; justify-content: center; }
  .title { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: calc(14px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .x { width: 24px; height: 24px; border-radius: 6px; display: grid; place-items: center; color: rgba(255, 255, 255, .45); transition: background-color .12s, color .12s; flex: none; }
  .x:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .body { margin: 0; font-size: calc(12.5px * var(--k)); line-height: 1.48; color: rgba(255, 255, 255, .64); overflow-wrap: anywhere; }
  .body.temp { display: flex; gap: 8px; align-items: flex-start; color: rgba(255, 255, 255, .82); }
  .body.temp :global(.ic) { flex: none; margin-top: 2px; color: var(--local); }
  .opts { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-top: 4px; }
  .opt { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 11px 6px; border-radius: 10px; background: rgba(255, 255, 255, .04); font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .7); white-space: nowrap; min-width: 0; transition: background-color .12s, color .12s; }
  .opt:hover { background: rgba(255, 255, 255, .09); color: #fff; }
  /* No outlines (like the Settings pickers): the picked one is the lighter one. */
  .opt.on { background: rgba(255, 255, 255, .13); color: #fff; font-weight: 600; }
  .opts.three { grid-template-columns: repeat(3, 1fr); }
  .parts { display: flex; flex-direction: column; gap: 8px; margin-top: 4px; }
  .part { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .pl { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .8); min-width: 0; }
  .seg { flex: none; display: flex; padding: 2px; gap: 2px; border-radius: 8px; background: rgba(255, 255, 255, .05); }
  .seg button { display: inline-flex; align-items: center; gap: 5px; height: 26px; padding: 0 9px; border-radius: 6px; font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .55); transition: background-color .12s, color .12s; }
  .seg button:hover { color: #fff; }
  .seg button.on { background: rgba(255, 255, 255, .12); color: #fff; }
  .seg button.on.loc { color: var(--local); }
  .svcs { list-style: none; margin: 2px 0 0; padding: 0; display: flex; flex-direction: column; border-radius: 10px; background: rgba(255, 255, 255, .04); overflow: hidden; }
  .svc { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 8px 11px; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .88); }
  .svc:not(:last-child) { border-bottom: 1px solid rgba(255, 255, 255, .06); }
  .svc-name { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .dot { width: 7px; height: 7px; border-radius: 50%; flex: none; }
  .dot.down { background: var(--danger); }
  .dot.slow { background: var(--warn); }
  .st { flex: none; white-space: nowrap; font-size: calc(12px * var(--k)); font-weight: 500; }
  .st.down, .st.poor, .st.offline, .st.unreachable { color: var(--danger); }
  .st.slow { color: var(--warn); }
  .svc.connection { padding: 0; border-bottom: 0; color: var(--dim); }
  .connection .st { white-space: normal; max-width: 62%; text-align: right; }
  .connection .slow { color: #ffa047; }
  .connection .good { color: var(--ok); }
  .svc strong { font-weight: 600; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .more { align-self: flex-start; display: inline-flex; align-items: center; gap: 4px; height: 29px; margin-top: 4px; padding: 0 11px; border-radius: 8px; background: rgba(255, 255, 255, .06); font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .8); transition: background-color .12s, color .12s; }
  .more:hover { background: rgba(255, 255, 255, .11); color: #fff; }
  .more:disabled { opacity: .5; pointer-events: none; }
  .svcs.full { background: color-mix(in srgb, var(--danger) 16%, transparent); }
  .space { white-space: nowrap; color: var(--dim); font-variant-numeric: tabular-nums; }
  .space strong { color: var(--danger); }
  .acts { display: flex; gap: 6px; margin-top: 4px; }
  .acts .more { margin-top: 0; height: 34px; }
  .busy :global(.ic) { animation: spin .8s linear infinite; }
</style>

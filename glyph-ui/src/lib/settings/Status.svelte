<script lang="ts">
  // Settings > Status: is Glyph working? Reads https://status.glyph.my/api/status
  // through the shared store (glyph-status.svelte.ts), every 5 min while this
  // page is open, plus a refresh button that waits longer after each press. Overall state, the owner's message, then each part with its
  // last 24 h as 48 half-hour bars (hover or tap a bar for its details). Same
  // pieces as the other pages: Surface, Rows, SectionLabel, LinkButton, the
  // calm error card.
  import { svc } from "../service";
  import { onMount } from "svelte";
  import { t, tf, getLang } from "../i18n.svelte";
  import { tip } from "../ui.svelte";
  import Icon from "../components/Icon.svelte";
  import Button from "../components/Button.svelte";
  import ErrorCode from "../components/ErrorCode.svelte";
  import { ERROR_CODES } from "../errors";
  import Surface from "./Surface.svelte";
  import Rows from "./Rows.svelte";
  import SectionLabel from "./SectionLabel.svelte";
  import LinkButton from "./LinkButton.svelte";
  import Spin from "./Spin.svelte";
  import { whenMs } from "./util";
  import { gstatus, refreshStatus, refreshByHand, autoRefresh, PAGE_EVERY_MS, type StatusService as Service, type StatusUpdate as Update } from "../glyph-status.svelte";

  let { sub: _sub = 0 }: { sub?: number } = $props();

  const PAGE_URL = $derived(svc("/status"));
  const SLOT = 30 * 60 * 1000;
  const SLOTS = 48;

  type Slot = { from: number; to: number; state: "up" | "slow" | "down" | "none"; runs: number; down: number; slow: number; ms: number[]; note: string; incident: Update | null };

  const st = $derived(gstatus.data);
  const failed = $derived(gstatus.failed);
  const loading = $derived(gstatus.loading);
  let now = $state(Date.now());

  async function load() {
    await refreshStatus();
    now = Date.now();
  }

  // Opening the page asks only when the last answer is older than a minute.
  onMount(() => {
    if (!gstatus.data || Date.now() - gstatus.at > 60000) void load();
    const stop = autoRefresh(PAGE_EVERY_MS);
    const clock = setInterval(() => { now = Date.now(); }, 1000);
    return () => { stop(); clearInterval(clock); };
  });
  const coolLeft = $derived(Math.max(0, Math.ceil((gstatus.coolUntil - now) / 1000)));
  function press() { if (refreshByHand()) now = Date.now(); }

  const name = (s: Service) => (t(`gstatus.svc.${s.id}`) !== `gstatus.svc.${s.id}` ? t(`gstatus.svc.${s.id}`) : s.name);
  const ago = (iso: string) => whenMs(Date.parse(iso), t, tf);
  const hm = (ms: number) => new Date(ms).toLocaleTimeString(getLang(), { hour: "2-digit", minute: "2-digit" });

  // The 48 half-hour bars of each part, on the clock (the last one is now).
  const slots = $derived.by(() => {
    const out: Record<string, Slot[]> = {};
    if (!st) return out;
    const first = Math.floor(now / SLOT) * SLOT - (SLOTS - 1) * SLOT;
    for (const s of st.services) {
      out[s.id] = Array.from({ length: SLOTS }, (_, i) => ({ from: first + i * SLOT, to: first + (i + 1) * SLOT, state: "none" as const, runs: 0, down: 0, slow: 0, ms: [], note: "", incident: null }));
    }
    for (const c of st.checks ?? []) {
      const i = Math.floor((Date.parse(c.t) - first) / SLOT);
      if (i < 0 || i >= SLOTS) continue;
      for (const s of st.services) {
        const code = c.s[s.id];
        if (!code || code === "-") continue;
        const b = out[s.id][i];
        b.runs++;
        if (code === "d") b.down++;
        if (code === "s") b.slow++;
        const m = c.m?.[s.id];
        if (m != null) b.ms.push(m);
        if (c.n?.[s.id]) b.note = c.n[s.id];
      }
    }
    for (const id in out) for (const b of out[id]) {
      b.state = !b.runs ? "none" : b.down ? "down" : b.slow ? "slow" : "up";
      b.incident = incidentIn(b.from, Math.min(b.to, now));
    }
    return out;
  });

  // The owner's message that was up during [from, to), as it read then.
  function incidentIn(from: number, to: number): Update | null {
    for (const i of st?.incidents ?? []) {
      const s = Date.parse(i.start), e = i.end ? Date.parse(i.end) : now;
      if (s >= to || e <= from) continue;
      let u = i.updates[0];
      for (const x of i.updates) if (Date.parse(x.t) < to) u = x;
      return u ?? { t: i.start, level: i.level, text: i.text };
    }
    return null;
  }

  function slotTip(b: Slot): string {
    const parts = [`${hm(b.from)} – ${b.to > now ? t("gstatus.now") : hm(b.to)}`, t(`gstatus.state.${b.state}`)];
    if (b.note && b.state !== "up") parts.push(b.note);
    if (b.runs) parts.push(b.down ? tf("gstatus.checks_down", { n: b.down, all: b.runs }) : b.slow ? tf("gstatus.checks_slow", { n: b.slow, all: b.runs }) : tf("gstatus.checks_fine", { all: b.runs }));
    if (b.ms.length) parts.push(tf("gstatus.answer_ms", { ms: Math.round(b.ms.reduce((a, x) => a + x, 0) / b.ms.length) }));
    if (b.incident) parts.push(`${t(`gstatus.level.${b.incident.level}`)}: ${b.incident.text}`);
    return parts.join(" · ");
  }
</script>

<div class="col">
  {#if !st && failed}
    <div class="err">
      <Icon name="circle-alert" size={18} color="rgba(255,255,255,.7)" />
      <div class="et">{t("gstatus.error")} <ErrorCode code={ERROR_CODES.GX_NET_009} compact /></div>
      <Button onclick={press} disabled={loading || coolLeft > 0}>{coolLeft > 0 ? tf("gstatus.wait", { t: coolLeft < 60 ? `${coolLeft} s` : `${Math.ceil(coolLeft / 60)} min` }) : t("gstatus.retry")}</Button>
    </div>
  {:else if !st}
    <div class="wait"><Spin label={t("gstatus.loading")} /></div>
  {:else}
    <Surface pad={16}>
      <div class="overall"><span class="dot {st.overall}"></span><span>{t(`gstatus.overall.${st.overall}`)}</span></div>
    </Surface>

    {#if st.message}
      <div class="gap"></div>
      <Surface pad={16}>
        <div class="msg">
          <Icon name={st.message.level === "info" ? "info" : "circle-alert"} size={16} color={st.message.level === "down" ? "var(--danger, hsl(0 75% 64%))" : st.message.level === "issue" ? "var(--warn)" : "var(--accent, #ff5fd2)"} />
          <div class="mt">
            <div class="ml">{t(`gstatus.level.${st.message.level}`)}{#if st.message.since}{" · "}{ago(st.message.since)}{/if}</div>
            <div class="mx">{st.message.text}</div>
          </div>
        </div>
      </Surface>
    {/if}

    <div class="meta">
      <span>{#if st.checked_at}{tf("gstatus.checked", { t: ago(st.checked_at) })}{/if}{#if failed}<span class="stale">{" · "}{t("gstatus.error")}</span>{/if}</span>
      <button class="rf" onclick={press} disabled={coolLeft > 0 || loading}>
        {#if loading}<Spin />{:else}<Icon name="refresh-cw" size={13} />{/if}
        <span>{coolLeft > 0 ? tf("gstatus.wait", { t: coolLeft < 60 ? `${coolLeft} s` : `${Math.ceil(coolLeft / 60)} min` }) : t("gstatus.refresh")}</span>
      </button>
    </div>

    <SectionLabel text={t("gstatus.parts")} />
    <Rows>
      {#each st.services as s (s.id)}
        <div class="srow svc">
          <div class="top">
            <span class="lab">{name(s)}</span>
            <span class="chip">
              <span class="dot {s.state === 'up' ? 'ok' : s.state === 'slow' ? 'partial' : s.state === 'down' ? 'major' : 'unknown'}"></span>
              <span>{t(`gstatus.state.${s.state}`)}</span>
              {#if s.since && s.state !== "up" && s.state !== "unknown"}<span class="dim">{tf("gstatus.since", { t: ago(s.since) })}</span>{/if}
            </span>
          </div>
          <div class="bars">
            {#each slots[s.id] ?? [] as b, i (i)}
              <span class="b {b.state}" class:inc={!!b.incident} use:tip={{ label: slotTip(b), wrap: true }}></span>
            {/each}
          </div>
          <div class="axis">
            <span>{t("gstatus.ago_24h")}</span>
            {#if s.uptime_24h != null}<span>{tf("gstatus.uptime", { p: s.uptime_24h })}</span>{/if}
            <span>{t("gstatus.now")}</span>
          </div>
        </div>
      {/each}
    </Rows>
  {/if}

  <div class="links">
    <LinkButton icon="activity" label={t("gstatus.open")} url={PAGE_URL} />
  </div>
</div>

<style>
  .col { display: flex; flex-direction: column; }
  .gap { height: 8px; }
  .wait { padding: 24px 0; display: flex; justify-content: center; }
  .err { padding: 22px 16px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .035); display: flex; flex-direction: column; align-items: center; gap: 10px; text-align: center; }
  .et { font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .75); }
  .overall { display: flex; align-items: center; gap: 10px; font-size: calc(15px * var(--k)); font-weight: 600; color: #fff; }
  .dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: rgba(255, 255, 255, .3); }
  .overall .dot { width: 10px; height: 10px; }
  .dot.ok { background: var(--ok); }
  .dot.partial { background: var(--warn); }
  .dot.major { background: var(--danger, hsl(0 75% 64%)); }
  .msg { display: flex; align-items: flex-start; gap: 10px; }
  .msg :global(svg), .msg > :global(*:first-child) { margin-top: 2px; }
  .mt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .ml { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); }
  .mx { font-size: calc(13.5px * var(--k)); line-height: 1.5; color: rgba(255, 255, 255, .88); white-space: pre-line; overflow-wrap: anywhere; }
  .meta { padding: 10px 0 0; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px 12px; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .5); }
  /* Refresh: small rounded square (h 28, radius 8), waits longer after each press. */
  .rf { flex: none; height: 28px; padding: 0 10px; display: inline-flex; align-items: center; gap: 6px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .07); font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .85); transition: background-color .12s, transform .12s; }
  .rf:hover:not(:disabled) { background: rgba(255, 255, 255, .12); color: #fff; }
  .rf:active:not(:disabled) { transform: scale(.96); }
  .rf:disabled { background: rgba(255, 255, 255, .04); color: rgba(255, 255, 255, .4); cursor: default; }
  .stale { color: var(--warn); }
  .svc { padding: 14px 0 12px; display: flex; flex-direction: column; gap: 10px; }
  .top { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px 16px; }
  .lab { font-size: calc(14px * var(--k)); font-weight: 500; color: #fff; }
  .chip { height: 24px; padding: 0 9px; display: inline-flex; align-items: center; gap: 7px; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .07); font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .85); white-space: nowrap; }
  .chip .dim { color: rgba(255, 255, 255, .5); }
  .bars { display: flex; gap: 2px; height: 22px; padding-bottom: 4px; box-sizing: content-box; }
  .b { position: relative; flex: 1; min-width: 0; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .07); transition: filter .12s ease-out; }
  .b:hover { filter: brightness(1.45); }
  .b.up { background: hsl(145 45% 45% / .75); }
  .b.slow { background: var(--warn); }
  .b.down { background: var(--danger, hsl(0 75% 64%)); }
  .b.none:hover { background: rgba(255, 255, 255, .18); filter: none; }
  /* A pink line under a bar: the owner's message was up then. */
  .b.inc::after { content: ""; position: absolute; left: 0; right: 0; bottom: -4px; height: 2px; border-radius: var(--corner-sm); background: var(--accent, #ff5fd2); }
  .axis { display: flex; justify-content: space-between; font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .4); }
  .links { padding: 20px 0 8px; display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  @media (max-width: 560px) { .bars { gap: 1px; height: 20px; } .b { border-radius: var(--corner-sm); } }
</style>

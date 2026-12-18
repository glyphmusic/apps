<script lang="ts">
  // One notification, in the bell's card and on the full Notifications page.
  // People show with their picture (a small badge says what happened), names
  // and codes sit inline in the text (codes with a copy button), and a
  // request (Jam knock, AI access) is answered right in the row. With
  // `releases`, one row stands for several new releases (stacked covers).
  import Icon from "./Icon.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { avatarByHandle, avatarOf } from "../collab.svelte";
  import { copyText } from "../settings/util";
  import { jam } from "../jam.svelte";
  import { app } from "../state.svelte";
  import { getLang, t, tf } from "../i18n.svelte";
  import { NOTIF_GROUP, openNotifPerson, openNotifPlaylist, type NotifItem } from "../notifications.svelte";
  import { drag, shouldClose } from "../compact/cstate.svelte";
  import { fx } from "../ui.svelte";

  let {
    item,
    releases,
    compact = false,
    onopen,
    onnavigate,
    ondismiss,
  }: {
    item: NotifItem;
    releases?: NotifItem[];
    compact?: boolean;
    onopen: (item: NotifItem) => void;
    onnavigate?: () => void;
    ondismiss?: (item: NotifItem) => void;
  } = $props();

  const canOpenPerson = $derived(!!item.person?.handle?.trim());
  const canOpenPlaylist = $derived(
    (item.kind === "collab_joined" && !!item.playlistId) || (item.kind === "invite" && !!item.code),
  );

  function goPerson(e: MouseEvent) {
    e.stopPropagation();
    onnavigate?.();
    openNotifPerson(item);
  }

  function goPlaylist(e: MouseEvent) {
    e.stopPropagation();
    onnavigate?.();
    openNotifPlaylist(item);
  }

  type Part = { k: "text" | "who" | "code" | "name"; v: string };

  /** Splits a translated line at {who}, {code}, {name} / {client}. */
  function parts(tpl: string, vals: Partial<Record<"who" | "code" | "name", string>>): Part[] {
    const out: Part[] = [];
    const re = /\{(who|code|name)\}/g;
    let last = 0;
    for (let m = re.exec(tpl); m; m = re.exec(tpl)) {
      if (m.index > last) out.push({ k: "text", v: tpl.slice(last, m.index) });
      out.push({ k: m[1] as Part["k"], v: vals[m[1] as "who" | "code" | "name"] ?? "" });
      last = m.index + m[0].length;
    }
    if (last < tpl.length) out.push({ k: "text", v: tpl.slice(last) });
    return out;
  }

  const line = $derived.by((): Part[] => {
    const who = item.person?.handle ?? "";
    switch (item.kind) {
      case "follow": return parts(t("notif.follow_row"), { who });
      case "mutual": return parts(t("notif.mutual_row"), { who });
      case "follow_request": return parts(t("notif.follow_request_row"), { who });
      case "invite": return parts(t("notif.invite_row"), { who, name: item.target });
      case "collab_joined": return parts(t("notif.joined_row"), { who, name: item.target });
      case "jam_joined": return parts(t(item.wasHost ? "notif.jam_joined_row" : "notif.jam_joined_neutral"), { who, code: item.code });
      case "jam_knock": return parts(t("notif.jam_knock_row"), { who });
      case "access": return parts(t("notif.access_row").replace("{client}", "{name}"), { name: item.target, code: item.code });
      case "update": return parts(t("notif.update_row").replace("{v}", "{name}"), { name: item.target });
      default: return [];
    }
  });

  const BADGE: Record<string, string> = { follow: "user", mutual: "users", follow_request: "user-round", invite: "music-2", collab_joined: "users", jam_joined: "radio", jam_knock: "radio" };
  const group = $derived(NOTIF_GROUP[item.kind]);
  const groupLabel = $derived(
    group === "invites" ? t("notif.filter.invites") : group === "activity" ? t("notif.filter.activity") : group === "releases" ? t("notif.filter.releases") : t("notif.kind.update"),
  );

  function when(at: number): string {
    const s = (Date.now() - at) / 1000;
    if (s < 60) return t("jam.now");
    const rtf = new Intl.RelativeTimeFormat(getLang(), { numeric: "auto", style: "short" });
    if (s < 3600) return rtf.format(-Math.floor(s / 60), "minute");
    if (s < 86400) return rtf.format(-Math.floor(s / 3600), "hour");
    if (s < 86400 * 30) return rtf.format(-Math.floor(s / 86400), "day");
    return new Date(at).toLocaleDateString(getLang(), { day: "numeric", month: "short" });
  }
  /** Jam rows: does that Jam still run here? Ended ones are greyed out. */
  const isJam = $derived(item.kind === "jam_joined" || item.kind === "jam_knock");
  // Jam supplies asset URLs directly. Playlist people carry image hashes.
  const avatarSrc = $derived(isJam
    ? item.person?.avatar || avatarByHandle(item.person?.handle)
    : avatarOf(item.person));
  const jamLive = $derived(isJam && !!item.code && jam.state?.code === item.code);
  const meta = $derived(item.live || !item.at ? groupLabel : `${groupLabel} · ${when(item.at)}`);

  let copied = $state(false);
  let copiedTimer = 0;
  async function copy(e: MouseEvent, code: string) {
    e.stopPropagation();
    e.preventDefault();
    if (!(await copyText(code))) return;
    copied = true;
    app.toast(`${t("jam.copied")} · ${code}`, "plain");
    clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => (copied = false), 1600);
  }

  const artists = $derived(releases ? [...new Set(releases.map((r) => r.release?.artist ?? ""))].filter(Boolean) : []);
  const unread = $derived(releases ? releases.some((r) => r.unread) : item.unread);

  // Removable rows: an x button, and (mostly on phones) a swipe to either side.
  const canDismiss = $derived(!!ondismiss && !releases && !item.ask && item.kind !== "invite");
  let rowEl = $state<HTMLElement>();
  let dx = $state(0);
  let settle = $state(true);
  let gone = false;
  function dismiss() {
    if (gone) return;
    gone = true;
    ondismiss?.(item);
  }
  function swipeEnd(x: number, vx: number) {
    const w = rowEl?.offsetWidth ?? 320;
    const dir = Math.sign(x) || 1;
    if (shouldClose(Math.abs(x), vx * dir, w * 0.35)) {
      settle = true;
      dx = dir * (w + 24);
      window.setTimeout(dismiss, fx.reduce ? 0 : 170);
      return;
    }
    settle = true;
    dx = 0;
  }
</script>

<div
  class="row"
  class:compact
  class:unread
  class:old={item.kind === "jam_joined" && !jamLive}
  class:settle
  bind:this={rowEl}
  style:transform={dx ? `translateX(${dx}px)` : undefined}
  style:opacity={dx ? Math.max(0.15, 1 - Math.abs(dx) / ((rowEl?.offsetWidth ?? 320) * 0.9)) : undefined}
  use:drag={{
    axis: "x",
    move: (x) => { if (!canDismiss) return; settle = false; dx = x; },
    end: (x, _y, vx) => { if (canDismiss) swipeEnd(x, vx); },
  }}
>
  <div
    class="main"
    role="button"
    tabindex="0"
    onclick={() => onopen(item)}
    onkeydown={(e) => { if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); onopen(item); } }}
  >
    <span class="lead">
      {#if releases}
        <span class="stack">
          {#each releases.slice(0, 3) as r, i (r.id)}
            {#if r.release?.cover}
              <img class="cov st" style:--i={i} src={r.release.cover} alt="" draggable="false" />
            {:else}
              <span class="cov st ph" style:--i={i}><Icon name="disc-3" size={14} /></span>
            {/if}
          {/each}
        </span>
      {:else if item.kind === "release"}
        {#if item.release?.cover}
          <img class="cov" src={item.release.cover} alt="" draggable="false" />
        {:else}
          <span class="cov ph"><Icon name="disc-3" size={16} /></span>
        {/if}
      {:else if item.person}
        {#if canOpenPerson}
          <button
            type="button"
            class="pfp pfp-link"
            aria-label={`@${item.person.handle}`}
            onclick={goPerson}
          >
            <Avatar src={avatarSrc} size={compact ? 34 : 38} flat />
            <span class="badge"><Icon name={BADGE[item.kind] ?? "bell"} size={10} /></span>
          </button>
        {:else}
          <span class="pfp">
            <Avatar src={avatarSrc} size={compact ? 34 : 38} flat />
            <span class="badge"><Icon name={BADGE[item.kind] ?? "bell"} size={10} /></span>
          </span>
        {/if}
      {:else if item.kind === "access"}
        <span class="ic accent"><Icon name="bot" size={17} /></span>
      {:else}
        <span class="ic ok"><Icon name="arrow-up" size={17} /></span>
      {/if}
    </span>

    <span class="tx">
      {#if releases}
        <span class="line"><b>{tf("notif.releases_group", { n: releases.length })}</b></span>
        <span class="meta trunc">{artists.join(", ")}</span>
      {:else if item.kind === "release" && item.release}
        <span class="line"><b>{item.release.title}</b></span>
        <span class="meta trunc">{tf("notif.release_row", { artist: item.release.artist })}{item.at ? ` · ${when(item.at)}` : ""}</span>
      {:else}
        <span class="line">
          {#each line as p, i (i)}
            {#if p.k === "who"}
              {#if canOpenPerson}
                <button type="button" class="mention inline-link" onclick={goPerson}>@{p.v}</button>
              {:else}
                <span class="mention">@{p.v}</span>
              {/if}
            {:else if p.k === "name"}
              {#if canOpenPlaylist}
                <button type="button" class="target-link inline-link" onclick={goPlaylist}>{p.v}</button>
              {:else}
                <b>{p.v}</b>
              {/if}
            {:else if p.k === "code"}<span class="code-chip"><span class="mono">{p.v}</span><button type="button" class="copy" class:copied aria-label={t(copied ? "jam.copied" : "jam.copy")} onclick={(e) => copy(e, p.v)}><Icon name={copied ? "check" : "copy"} size={11} /></button></span>{:else}{p.v}{/if}
          {/each}
        </span>
        <span class="meta">
          {#if isJam}
            {#if jamLive}<span class="pill live"><span class="pulse" aria-hidden="true"></span>{t("notif.jam.live")}</span>{:else}<span class="pill">{t("notif.jam.ended")}</span>{/if}
          {/if}
          {meta}
        </span>
      {/if}
      {#if item.ask && !releases}
        <span class="ask">
          <button type="button" class="btn pri" onclick={(e) => { e.stopPropagation(); item.ask?.allow(); }}>{item.ask.allowLabel}</button>
          <button type="button" class="btn" onclick={(e) => { e.stopPropagation(); item.ask?.deny(); }}>{item.ask.denyLabel}</button>
        </span>
      {/if}
    </span>

    {#if unread}<span class="dot" aria-hidden="true"></span>{/if}
  </div>

  {#if canDismiss}
    <button type="button" class="dismiss" aria-label={t("notif.dismiss")} onclick={(e) => { e.stopPropagation(); dismiss(); }}>
      <Icon name="x" size={13} />
    </button>
  {/if}
</div>

<style>
  .row { position: relative; border-radius: var(--corner-control); transition: background-color .14s ease-out; touch-action: pan-y; }
  .row.settle { transition: background-color .14s ease-out, transform .17s var(--ease), opacity .17s var(--ease); }
  .row:hover { background: rgba(255, 255, 255, .06); }
  .main { display: flex; align-items: flex-start; gap: 12px; padding: 11px 12px; text-align: left; cursor: pointer; border-radius: inherit; outline: none; }
  .main:focus-visible { background: rgba(255, 255, 255, .06); }
  .row.compact .main { padding: 9px 10px; gap: 11px; }
  .lead { flex: none; display: inline-flex; align-items: center; justify-content: center; width: 38px; }
  .row.compact .lead { width: 34px; }
  .cov { width: 38px; height: 38px; border-radius: var(--corner-md); object-fit: cover; background: rgba(255, 255, 255, .08); display: grid; place-items: center; color: var(--dim); }
  .row.compact .cov { width: 34px; height: 34px; }
  .stack { position: relative; width: 38px; height: 38px; }
  .row.compact .stack { width: 34px; height: 34px; }
  .cov.st { position: absolute; width: 28px; height: 28px; top: calc(var(--i) * 4px); left: calc(var(--i) * 4px); border-radius: var(--corner-control); box-shadow: 0 0 0 2px var(--notif-ring, #202024); }
  .pfp { position: relative; display: inline-flex; }
  .pfp-link { padding: 0; border-radius: 50%; cursor: pointer; transition: filter .12s ease-out; }
  .pfp-link:hover, .pfp-link:focus-visible { filter: brightness(1.12); }
  .pfp :global(img), .pfp :global(.av) { border-radius: 50%; }
  .badge { position: absolute; right: -3px; bottom: -3px; width: 17px; height: 17px; border-radius: 50%; display: grid; place-items: center; background: var(--accent); color: #fff; box-shadow: 0 0 0 2px var(--notif-ring, #202024); }
  .ic { width: 38px; height: 38px; border-radius: 50%; display: grid; place-items: center; background: rgba(255, 255, 255, .08); color: rgba(255, 255, 255, .85); }
  .row.compact .ic { width: 34px; height: 34px; }
  .ic.accent { background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--accent); }
  .ic.ok { background: color-mix(in srgb, var(--ok) 16%, transparent); color: var(--ok); }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; padding-top: 1px; }
  .line { font-size: calc(13px * var(--k)); line-height: 1.45; color: rgba(255, 255, 255, .72); overflow-wrap: anywhere; }
  .row.unread .line { color: rgba(255, 255, 255, .9); }
  .line b { font-weight: 600; color: rgba(255, 255, 255, .96); }
  .meta { font-size: calc(11.5px * var(--k)); color: var(--dim); }
  .trunc { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mention { font-weight: 600; color: #fff; }
  .target-link { font-weight: 600; color: rgba(255, 255, 255, .96); }
  .inline-link { display: inline; padding: 0; border: 0; background: none; font-size: inherit; line-height: inherit; text-align: left; cursor: pointer; border-radius: var(--corner-sm); }
  .inline-link:hover, .inline-link:focus-visible { text-decoration: underline; text-underline-offset: 2px; color: #fff; }
  .code-chip { display: inline-flex; align-items: center; gap: 2px; padding: 0 2px 0 6px; margin: 0 1px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .1); color: #fff; font-weight: 600; letter-spacing: .04em; vertical-align: baseline; line-height: 1.5; }
  .copy { width: 18px; height: 18px; border-radius: var(--corner-sm); display: inline-grid; place-items: center; color: var(--dim); transition: background-color .12s, color .12s; }
  .copy:hover { background: rgba(255, 255, 255, .12); color: #fff; }
  .copy.copied { color: var(--accent); }
  .ask { display: flex; gap: 6px; margin-top: 6px; }
  .btn { height: 28px; padding: 0 12px; border-radius: var(--corner-control); font-size: calc(12px * var(--k)); font-weight: 600; background: rgba(255, 255, 255, .08); color: rgba(255, 255, 255, .85); transition: background-color .12s, filter .12s; }
  .btn:hover { background: rgba(255, 255, 255, .14); }
  .btn.pri { background: var(--accent); color: #fff; }
  .btn.pri:hover { filter: brightness(1.1); }
  .meta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .pill { display: inline-flex; align-items: center; gap: 5px; height: 18px; padding: 0 7px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .07); font-size: calc(10.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .5); }
  .pill.live { background: color-mix(in srgb, var(--ok) 15%, transparent); color: var(--ok); }
  .pulse { width: 6px; height: 6px; border-radius: 50%; background: currentColor; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 0%, 100% { opacity: 1; } 50% { opacity: .35; } }
  @media (prefers-reduced-motion: reduce) { .pulse { animation: none; } }
  .old .line { color: rgba(255, 255, 255, .5); }
  .old .mention { color: rgba(255, 255, 255, .7); }
  .old .code-chip { background: rgba(255, 255, 255, .05); color: rgba(255, 255, 255, .5); text-decoration: line-through; text-decoration-color: rgba(255, 255, 255, .3); }
  .old .pfp { filter: grayscale(1); opacity: .6; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--accent); flex: none; margin-top: 6px; }
  .dismiss { position: absolute; top: 8px; right: 8px; width: 26px; height: 26px; border-radius: var(--corner-control); display: grid; place-items: center; background: #2a2a2f; color: rgba(255, 255, 255, .5); opacity: 0; transition: opacity .12s ease-out, background-color .12s ease-out, color .12s ease-out; }
  .row:hover .dismiss, .dismiss:focus-visible { opacity: 1; }
  .dismiss:hover { background: #34343a; color: #fff; }
  /* Phones: no hover, so the x stays visible (quiet, beside the text). */
  @media (hover: none) {
    .dismiss { opacity: 1; top: 50%; transform: translateY(-50%); right: 6px; background: transparent; color: rgba(255, 255, 255, .4); }
    .row:has(.dismiss) .main { padding-right: 40px; }
  }
</style>

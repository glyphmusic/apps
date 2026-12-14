<script lang="ts">
  // Server dashboard (admins only, sidebar "Server"), built from the stats
  // page's pieces. The overview keeps the important bits: four tiles, two
  // ring charts (where the space goes, space per person), 30 days of history,
  // the five people seen last, the main settings, both update channels,
  // cache and bans. "All" opens a sub page (/server/people, /server/settings,
  // /server/versions); back returns to the overview. On phones the role and
  // refresh sit in the top bar next to back (compact/Compact.svelte).
  // Everything goes through the server's admin API with the app sign-in.
  import { slide } from "svelte/transition";
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import Button from "../components/Button.svelte";
  import IconButton from "../components/IconButton.svelte";
  import Icon from "../components/Icon.svelte";
  import Chip from "../components/Chip.svelte";
  import FilterButton from "../components/FilterButton.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import ErrorCard from "../components/ErrorCard.svelte";
  import SectionTitle from "../components/SectionTitle.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import Segmented from "../settings/Segmented.svelte";
  import Field from "../settings/Field.svelte";
  import Tog from "../settings/Tog.svelte";
  import { whenMs } from "../settings/util";
  import { platformIconFor } from "../connect";
  import BackPill from "./lists/BackPill.svelte";
  import Tile from "./stats/Tile.svelte";
  import Donut from "./server/Donut.svelte";
  import Trend from "./server/Trend.svelte";
  import { admin, adminCall, type AdminSub } from "../admin/admin.svelte";
  import {
    fmtBytes, OTHER, SERIES,
    type ActiveBlock, type AdminAccount, type AdminAccountRow, type AdminDevice, type AdminJam, type AppRelease, type Ban, type BlockReason, type DayStats, type Limits, type ServerStats, type Slice,
  } from "../admin/api";

  type Metric = "accounts" | "active" | "space";

  let stats = $state<ServerStats | null>(null);
  let days = $state<DayStats[]>([]);
  let people = $state<AdminAccountRow[]>([]);
  let total = $state(0);
  let limits = $state<Limits | null>(null);
  let draft = $state<Limits | null>(null);
  let bans = $state<Ban[]>([]);
  let blocks = $state<ActiveBlock[]>([]);
  let jams = $state<AdminJam[]>([]);
  let releases = $state<AppRelease[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let metric = $state<Metric>("accounts");
  let query = $state("");
  let open = $state<string | null>(null);
  let detail = $state<AdminAccount | null>(null);
  let busy = $state(false);
  let imgUrls = $state<Record<string, string | null>>({});
  const imgLoading = new Set<string>();

  function loadImage(handle: string, sha?: string | null) {
    if (!sha || sha in imgUrls || imgLoading.has(sha)) return;
    imgLoading.add(sha);
    backend()
      .call<string | null>("profile_image", { handle, sha })
      .then((url) => { imgUrls[sha] = url || null; })
      .catch(() => { imgUrls[sha] = null; })
      .finally(() => { imgLoading.delete(sha); });
  }

  let inFlight = false;
  async function load() {
    if (inFlight) return;
    inFlight = true;
    loading = true;
    error = null;
    // Each part shows as soon as it is there; the page no longer waits for
    // the slowest call (GitHub releases, table counts) before showing anything.
    const parts = [
      adminCall<{ days: DayStats[] }>("GET", "history").then((h) => { days = h.days ?? []; }, () => { days = []; }),
      adminCall<{ accounts: AdminAccountRow[]; total: number }>("GET", "accounts?limit=500").then((a) => {
        people = a.accounts ?? [];
        total = a.total ?? people.length;
      }, () => { people = []; total = 0; }),
      adminCall<Limits>("GET", "limits").then((l) => { limits = l; draft = l ? { ...l } : null; }, () => { limits = null; draft = null; }),
      adminCall<{ bans: Ban[] }>("GET", "bans").then((b) => { bans = b.bans ?? []; }, () => { bans = []; }),
      adminCall<{ blocks: ActiveBlock[] }>("GET", "blocks").then((bl) => { blocks = bl.blocks ?? []; }, () => { blocks = []; }),
      adminCall<{ jams: AdminJam[]; total: number }>("GET", "jams").then((jm) => { jams = jm.jams ?? []; }, () => { jams = []; }),
      adminCall<{ releases: AppRelease[] }>("GET", "app-releases").then((r) => { releases = r.releases ?? []; }, () => { releases = []; }),
    ];
    try {
      stats = await adminCall<ServerStats>("GET", "stats");
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      loading = false;
    }
    await Promise.allSettled(parts);
    inFlight = false;
  }
  $effect(() => admin.check(app.account?.handle, app.backendState.kind === "ready"));
  // `admin.reload` is bumped by the refresh button (also the phone's top bar).
  $effect(() => { void admin.reload; if (admin.on) void load(); });

  const sub = $derived(admin.sub);
  const SUB_TITLE: Record<AdminSub, string> = { "": "admin.title", people: "admin.people.title", settings: "admin.limits", versions: "admin.versions" };
  function go(s: AdminSub) {
    admin.sub = s;
    open = null;
    detail = null;
    document.getElementById("main-scroll")?.scrollTo({ top: 0 });
    document.querySelector("[data-part='page-scroll']")?.scrollTo({ top: 0 });
  }

  /** Error codes as words; unknown ones keep the server's text in the details. */
  function words(code: string): string {
    if (code === "owner_only") return t("admin.err.owner_only");
    if (code === "not_admin") return t("admin.err.not_admin");
    if (code.startsWith("bad_request: ")) return code.slice(13);
    return t("admin.err.generic");
  }
  async function act<T>(run: () => Promise<T>, ok?: string): Promise<T | null> {
    busy = true;
    try {
      const r = await run();
      if (ok) app.toast(ok);
      return r;
    } catch (e) {
      app.toastProblem(words(String((e as Error).message ?? e)));
      return null;
    } finally {
      busy = false;
    }
  }

  // ---- tiles
  const acc = $derived(stats?.accounts ?? null);
  const st = $derived(stats?.storage ?? null);
  const used = $derived((st?.audio_bytes ?? 0) + (st?.db_bytes ?? 0));
  const uptime = $derived.by(() => {
    const s = stats?.uptime_s;
    if (s == null) return null;
    const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600);
    return d > 0 ? tf("admin.uptime_d", { d, h }) : tf("admin.uptime_h", { h, m: Math.floor((s % 3600) / 60) });
  });

  // ---- ring charts
  const space = $derived<Slice[]>(st ? [
    { label: t("admin.space.songs"), value: st.audio_bytes ?? 0, color: SERIES[0] },
    { label: t("admin.space.sync"), value: st.sync_bytes ?? 0, color: SERIES[1] },
    { label: t("admin.space.db"), value: Math.max(0, (st.db_bytes ?? 0) - (st.sync_bytes ?? 0)), color: SERIES[2] },
  ] : []);
  const perPerson = $derived.by<Slice[]>(() => {
    const sorted = [...people].sort((a, b) => b.sync_bytes - a.sync_bytes);
    const top = sorted.slice(0, 5).filter((p) => p.sync_bytes > 0);
    const rest = sorted.slice(top.length).reduce((n, p) => n + p.sync_bytes, 0);
    const out = top.map((p, i) => ({ label: `@${p.handle}`, value: p.sync_bytes, color: SERIES[i] }));
    if (rest > 0) out.push({ label: tf("admin.space.others", { n: sorted.length - top.length }), value: rest, color: OTHER });
    return out;
  });
  const personTotal = $derived(people.reduce((n, p) => n + p.sync_bytes, 0));

  // ---- history (last 30 days, plus today live)
  const series = $derived.by(() => {
    const list = days.slice(-29);
    const today = new Date().toISOString().slice(0, 10);
    const live: DayStats | null = acc && st ? {
      day: today, accounts: acc.accounts, devices: acc.devices, active_1d: acc.active_1d,
      audio_bytes: st.audio_bytes ?? 0, db_bytes: st.db_bytes ?? 0, sync_bytes: st.sync_bytes ?? 0,
    } : null;
    const all = live && list.at(-1)?.day !== today ? [...list, live] : list;
    const pick = (d: DayStats) => (metric === "accounts" ? d.accounts : metric === "active" ? d.active_1d : d.audio_bytes + d.db_bytes);
    return { days: all.map((d) => d.day), values: all.map(pick) };
  });
  const metricOptions = $derived([
    { value: "accounts" as Metric, label: t("admin.metric.accounts") },
    { value: "active" as Metric, label: t("admin.metric.active") },
    { value: "space" as Metric, label: t("admin.metric.space") },
  ]);
  const fmtMetric = (v: number) => (metric === "space" ? fmtBytes(v) : String(v));

  // ---- people
  const PREVIEW = 5;
  const recent = $derived([...people].sort((a, b) => (b.last_seen ?? 0) - (a.last_seen ?? 0)).slice(0, PREVIEW));
  type PeopleFilter = "all" | "today" | "admins" | "banned" | "blocked";
  let peopleFilter = $state<PeopleFilter>("all");
  const PEOPLE_FILTERS = $derived(
    ([["all", "users"], ["today", "clock"], ["admins", "badge-check"], ["banned", "ban"], ["blocked", "circle-alert"]] as [PeopleFilter, string][])
      .map(([value, icon]) => ({ value, icon, label: t(`admin.filter.${value}`) })),
  );
  function matches(p: AdminAccountRow, f: PeopleFilter): boolean {
    if (f === "today") return (p.last_seen ?? 0) > Date.now() - 86_400_000;
    if (f === "admins") return p.admin;
    if (f === "banned") return p.banned || hasDeviceBan(p);
    if (f === "blocked") return personBlocks(p).length > 0;
    return true;
  }
  const shown = $derived.by(() => {
    const q = query.trim().replace(/^@/, "").toLowerCase();
    return people.filter((p) => matches(p, peopleFilter) && (!q || p.handle.toLowerCase().includes(q)));
  });
  const capBytes = $derived((limits?.account_max_mb ?? 0) * 1e6);
  $effect(() => {
    const list = sub === "people" ? shown : recent;
    for (const p of list) {
      if (p.avatar) loadImage(p.handle, p.avatar);
    }
  });
  $effect(() => {
    if (!detail) return;
    if (detail.avatar) loadImage(detail.handle, detail.avatar);
    if (detail.banner) loadImage(detail.handle, detail.banner);
  });
  async function toggle(p: AdminAccountRow) {
    if (open === p.handle) { open = null; detail = null; return; }
    open = p.handle;
    detail = null;
    detail = await act(() => adminCall<AdminAccount>("GET", `accounts/${encodeURIComponent(p.handle)}`));
  }
  function updateRow(a: AdminAccount) {
    detail = a;
    people = people.map((p) => (p.id === a.id ? {
      ...p, banned: a.banned, devices: a.devices.length, device_limit: a.device_limit, device_limit_set: a.device_limit_set,
      avatar: a.avatar ?? null, banner: a.banner ?? null,
    } : p));
  }
  function resetProfile(p: AdminAccountRow, which: { avatar?: boolean; banner?: boolean }) {
    const isBanner = !!which.banner && !which.avatar;
    app.ask({
      title: tf(isBanner ? "admin.profile.reset_banner.title" : "admin.profile.reset_avatar.title", { handle: p.handle }),
      body: t(isBanner ? "admin.profile.reset_banner.body" : "admin.profile.reset_avatar.body"),
      ok: t("admin.profile.reset.ok"),
      danger: true,
      run: async () => {
        const a = await act(
          () => adminCall<AdminAccount>("POST", `accounts/${encodeURIComponent(p.handle)}/profile/reset`, { avatar: !!which.avatar, banner: !!which.banner }),
          t("admin.done"),
        );
        if (a) {
          updateRow(a);
          if (p.handle === app.account?.handle) void app.ensureOwnProfile(true);
        }
      },
    });
  }
  function signOut(p: AdminAccountRow) {
    app.ask({
      title: tf("admin.signout.title", { handle: p.handle }), body: t("admin.signout.body"), ok: t("admin.signout.ok"), danger: true,
      run: async () => {
        const a = await act(() => adminCall<AdminAccount>("POST", `accounts/${encodeURIComponent(p.handle)}/revoke`, {}), t("admin.done"));
        if (a) updateRow(a);
      },
    });
  }
  function signOutDevice(p: AdminAccountRow, d: AdminDevice) {
    app.ask({
      title: tf("admin.signout.device.title", { device: d.name }),
      body: tf("admin.signout.device.body", { handle: p.handle }),
      ok: t("admin.signout.ok"),
      danger: true,
      run: async () => {
        const a = await act(() => adminCall<AdminAccount>("POST", `accounts/${encodeURIComponent(p.handle)}/revoke`, { device: d.id }), t("admin.done"));
        if (a) updateRow(a);
      },
    });
  }
  function ban(p: AdminAccountRow) {
    app.ask({
      title: tf("admin.ban.title", { handle: p.handle }), body: t("admin.ban.body"), ok: t("admin.ban.ok"), danger: true,
      run: async () => {
        const r = await act(() => adminCall<{ bans: Ban[] }>("POST", "bans", { target: "account", value: p.handle }), t("admin.done"));
        if (r) { bans = r.bans; people = people.map((x) => (x.id === p.id ? { ...x, banned: true } : x)); if (detail?.id === p.id) detail = { ...detail, banned: true }; }
      },
    });
  }
  async function unban(target: string) {
    const r = await act(() => adminCall<{ bans: Ban[] }>("POST", "bans/remove", { target }), t("admin.done"));
    if (r) {
      bans = r.bans;
      // The answer is the full list: every person's badge follows it at once,
      // whichever row (account, device, IP) was removed.
      const banned = (id: string) => r.bans.some((b) => b.kind === "account" && b.value === id);
      people = people.map((x) => (x.banned === banned(x.id) ? x : { ...x, banned: banned(x.id) }));
      if (detail) detail = { ...detail, banned: banned(detail.id) };
    }
  }
  // One row per banned person: an account ban and the device/IP bans made
  // with it share the account id. Removing the row lifts all of them.
  interface BanRow { key: string; ban: Ban; extra: number; target: string }
  const banRows = $derived.by(() => {
    const rows = new Map<string, BanRow>();
    for (const b of bans) {
      const key = b.kind === "account" ? b.value : (b.origin ?? b.id);
      const row = rows.get(key);
      if (!row) {
        rows.set(key, { key, ban: b, extra: 0, target: b.id });
        continue;
      }
      row.extra += 1;
      if (b.kind === "account") row.ban = b;
    }
    for (const row of rows.values()) {
      if (row.extra === 0) continue;
      const handle = people.find((x) => x.id === row.key)?.handle ?? row.ban.label?.match(/^@([^\s/]+)/)?.[1];
      if (handle) row.target = handle;
    }
    return [...rows.values()];
  });
  const GIVEN_BADGES = ["team", "plugin", "supporter"] as const;
  async function toggleBadge(p: AdminAccountRow, b: string) {
    const cur = detail?.badges ?? [];
    const next = cur.includes(b) ? cur.filter((x) => x !== b) : [...cur, b];
    const a = await act(() => adminCall<AdminAccount>("POST", `accounts/${encodeURIComponent(p.handle)}/badges`, { badges: next }));
    if (a) updateRow(a);
  }
  async function setCompanion(p: AdminAccountRow, allowed: boolean) {
    const a = await act(() => adminCall<AdminAccount>("POST", `accounts/${encodeURIComponent(p.handle)}/companion`, { blocked: !allowed }), t("admin.done"));
    if (a) updateRow(a);
  }
  async function setDevices(p: AdminAccountRow, n: number | null) {
    const a = await act(() => adminCall<AdminAccount>("PUT", `accounts/${encodeURIComponent(p.handle)}`, { device_limit: n }));
    if (a) updateRow(a);
  }

  // ---- settings (all on the sub page, the main ones on the overview)
  type Flag = "require_account" | "youtube_require_account" | "companion_enabled" | "mcp_relay";
  const TOGS: [Flag, string][] = [
    ["require_account", "admin.limit.require_account"],
    ["youtube_require_account", "admin.limit.youtube_account"],
    ["companion_enabled", "admin.limit.companion"],
    ["mcp_relay", "admin.limit.mcp"],
  ];
  const NUMS: [keyof Limits, string][] = [
    ["max_accounts", "admin.limit.max_accounts"],
    ["account_max_mb", "admin.limit.account_mb"],
    ["rate_limit_per_min", "admin.limit.rate"],
    ["youtube_per_day", "admin.limit.youtube_day"],
    ["youtube_daily_budget_units", "admin.limit.youtube_budget"],
    ["playlist_max_tracks", "admin.limit.playlist"],
    ["import_max_pages", "admin.limit.import"],
    ["audio_cache_max_gb", "admin.limit.cache_gb"],
    ["audio_cache_days", "admin.limit.cache_days"],
    ["d1_max_mb", "admin.limit.db_mb"],
  ];
  const MAIN_TOGS = new Set<Flag>(["require_account", "companion_enabled"]);
  const MAIN_NUMS = new Set<keyof Limits>(["max_accounts", "account_max_mb"]);
  const dirty = $derived(!!draft && !!limits && JSON.stringify(draft) !== JSON.stringify(limits));
  function num(key: keyof Limits, v: string) {
    if (!draft) return;
    const n = Number.parseInt(v.replace(/\D/g, ""), 10);
    (draft as unknown as Record<string, unknown>)[key] = Number.isFinite(n) ? n : 0;
  }
  async function saveLimits() {
    if (!draft) return;
    const l = await act(() => adminCall<Limits>("PUT", "limits", draft), t("admin.saved"));
    if (l) { limits = l; draft = { ...l }; }
  }

  // ---- versions: which app release each update channel offers
  type Channel = "stable_app_version" | "latest_app_version";
  async function pick(ch: Channel, version: string | null) {
    if (!limits) return;
    const l = await act(() => adminCall<Limits>("PUT", "limits", { ...limits, [ch]: version ?? "" }), t("admin.saved"));
    if (l) { limits = l; draft = { ...l, min_app_version: draft?.min_app_version ?? l.min_app_version }; }
  }
  const newestStable = $derived(releases.find((r) => !r.prerelease)?.version ?? null);
  const newest = $derived(releases[0]?.version ?? null);
  const CHANS: [Channel, string, string][] = [
    ["stable_app_version", "admin.versions.stable", "admin.versions.auto_stable"],
    ["latest_app_version", "admin.versions.latest", "admin.versions.auto_latest"],
  ];
  const day = (iso?: string | null) => (iso ? new Date(iso).toLocaleDateString() : "");

  // ---- cache
  const hitRate = $derived(stats?.cache && stats.cache.hits + stats.cache.misses > 0 ? stats.cache.hits / (stats.cache.hits + stats.cache.misses) : null);
  function clearCache() {
    app.ask({
      title: t("admin.cache.clear.title"), body: t("admin.cache.clear.body"), ok: t("admin.cache.clear"), danger: true,
      run: async () => { if (await act(() => adminCall("POST", "cache/clear", {}), t("admin.done"))) void load(); },
    });
  }

  const initial = (h: string) => h.slice(0, 1).toUpperCase();

  // ---- active API blocks & rate limits
  async function clearBlock(id: string) {
    const r = await act(() => adminCall<{ blocks: ActiveBlock[] }>("POST", "blocks/clear", { id }), t("admin.done"));
    if (r) blocks = r.blocks ?? [];
  }
  function blockLabel(reason: BlockReason): string {
    if (reason === "abuse_block") return t("admin.blocks.abuse");
    if (reason === "rate_limited") return t("admin.blocks.rate");
    if (reason === "youtube_limit") return t("admin.blocks.youtube");
    return t("admin.blocks.login");
  }
  function fmtLeft(expiresAt: number): string {
    const s = Math.max(1, Math.ceil((expiresAt - Date.now()) / 1000));
    if (s < 90) return tf("admin.blocks.left_s", { n: s });
    const m = Math.ceil(s / 60);
    if (m < 120) return tf("admin.blocks.left_m", { n: m });
    return tf("admin.blocks.left_h", { n: Math.ceil(m / 60) });
  }
  const personBlocks = (p: AdminAccountRow) => blocks.filter((b) => b.user_id === p.id || b.handle === p.handle);
  const hasDeviceBan = (p: AdminAccountRow) => !p.banned && bans.some((b) => b.origin === p.id && b.kind !== "account");

  // ---- active jam rooms
  type JamFilter = "all" | "short" | "long";
  let jamFilter = $state<JamFilter>("all");
  const JAM_FILTERS = $derived([
    { value: "all" as JamFilter, icon: "radio", label: t("admin.filter.all") },
    { value: "short" as JamFilter, icon: "timer", label: t("admin.filter.under_hour") },
    { value: "long" as JamFilter, icon: "clock", label: t("admin.filter.over_hour") },
  ]);
  const nowTick = $derived.by(() => { void app.clock; return Date.now(); });
  function fmtJamDur(createdAt: number, now: number): string {
    const mins = Math.floor(Math.max(0, now - createdAt) / 60_000);
    if (mins < 1) return t("admin.jams.dur_lt_min");
    if (mins < 60) return tf("admin.jams.dur_m", { m: mins });
    return tf("admin.jams.dur_hm", { h: Math.floor(mins / 60), m: mins % 60 });
  }
  // Rooms have no name here, only a number (oldest is 1) and their age.
  const shownJams = $derived(
    jams
      .map((j, i) => ({ ...j, n: jams.length - i }))
      .filter((j) => jamFilter === "all" || (nowTick - j.created_at >= 3_600_000) === (jamFilter === "long")),
  );

  // ---- version list filter
  type RelFilter = "all" | "stable" | "pre";
  let relFilter = $state<RelFilter>("all");
  const REL_FILTERS = $derived([
    { value: "all" as RelFilter, icon: "list-music", label: t("admin.filter.all") },
    { value: "stable" as RelFilter, icon: "badge-check", label: t("admin.versions.stable") },
    { value: "pre" as RelFilter, icon: "sparkles", label: t("admin.versions.pre") },
  ]);
  const shownReleases = $derived(releases.filter((r) => relFilter === "all" || r.prerelease === (relFilter === "pre")));
</script>

{#snippet more(label: string, to: AdminSub)}
  <button class="more-link" onclick={() => go(to)}>{label}<Icon name="chevron-right" size={14} color="var(--dim)" /></button>
{/snippet}

{#snippet person(p: AdminAccountRow)}
  {@const share = capBytes > 0 ? Math.min(1, p.sync_bytes / capBytes) : 0}
  {@const avSrc = p.avatar ? imgUrls[p.avatar] : null}
  {@const pBlocks = personBlocks(p)}
  {@const topBlock = pBlocks[0] ?? null}
  <button class="prow" class:open={open === p.handle} onclick={() => toggle(p)}>
    <span class="av" class:adm={p.admin && !avSrc} class:pic={!!avSrc}>
      {#if avSrc}
        <img src={avSrc} alt="" draggable="false" onerror={() => { if (p.avatar) imgUrls[p.avatar] = null; }} />
      {:else}
        {initial(p.handle)}
      {/if}
    </span>
    <span class="who">
      <span class="hd trunc">@{p.handle}</span>
      <span class="sub trunc">{p.last_seen ? whenMs(p.last_seen, t, tf) : t("admin.people.never")} · {tf("admin.people.devices", { n: p.devices, max: p.device_limit })}</span>
    </span>
    {#if p.admin}<span class="badge">{t("admin.badge.admin")}</span>{/if}
    {#if p.banned}<span class="badge bad">{t("admin.badge.banned")}</span>{/if}
    {#if hasDeviceBan(p)}<span class="badge bad">{t("admin.badge.device_banned")}</span>{/if}
    {#if topBlock}<span class="badge" class:bad={topBlock.reason === "abuse_block" || topBlock.reason === "login_lockout"} class:warn={topBlock.reason === "rate_limited" || topBlock.reason === "youtube_limit"}>{blockLabel(topBlock.reason)}</span>{/if}
    {#if !app.compact}<span class="track"><span class="fill" class:full={share >= 0.9} style:width="{share * 100}%"></span></span>{/if}
    <span class="sz mono">{fmtBytes(p.sync_bytes)}</span>
    <span class="chev"><Icon name="chevron-down" size={14} color="var(--faint)" /></span>
  </button>
  {#if open === p.handle}
    <div class="more" transition:slide={{ duration: 180 }}>
      {#if !detail}
        <Skeleton w="100%" h={60} radius={8} id="admin-d" />
      {:else}
        {@const may = !p.admin || !!admin.me?.owner || p.handle === admin.me?.handle}
        {@const banSrc = detail.banner ? imgUrls[detail.banner] : null}
        {#if banSrc}
          <div class="pban">
            <img src={banSrc} alt="" draggable="false" onerror={() => { if (detail?.banner) imgUrls[detail.banner] = null; }} />
          </div>
        {/if}
        {#each pBlocks as blk (blk.id)}
          <div class="blk">
            <Icon name="circle-alert" size={14} color={blk.reason === "abuse_block" || blk.reason === "login_lockout" ? "var(--danger)" : "#e5a93b"} />
            <span class="badge sm" class:bad={blk.reason === "abuse_block" || blk.reason === "login_lockout"} class:warn={blk.reason === "rate_limited" || blk.reason === "youtube_limit"}>{blockLabel(blk.reason)}</span>
            <span class="dm">{#if blk.scope}{blk.scope} · {/if}{blk.hits}× · {fmtLeft(blk.expires_at)}</span>
            {#if blk.clearable && may}<Button kind="text" onclick={() => clearBlock(blk.id)} disabled={busy}>{t("admin.blocks.clear")}</Button>{/if}
          </div>
        {/each}
        {#each detail.devices as d (d.id)}
          <div class="dev">
            <Icon name={platformIconFor(d.platform, d.name)} size={14} color="var(--dim)" />
            <span class="dn trunc">{d.name}</span>
            {#if d.app_version}<span class="badge sm mono">v{d.app_version}</span>{/if}
            <span class="dm">{d.platform} · {whenMs(d.last_seen, t, tf)}</span>
            {#if may}<IconButton name="log-out" size={14} box={26} label={t("admin.signout.ok")} disabled={busy} onclick={() => signOutDevice(p, d)} />{/if}
          </div>
        {:else}
          <div class="na">{t("admin.people.no_devices")}</div>
        {/each}
        {#if may}
          <div class="lim">
            <span class="ll">{t("admin.people.limit")}</span>
            <IconButton name="minus" label={t("admin.people.fewer")} disabled={busy || detail.device_limit <= 1} onclick={() => setDevices(p, detail!.device_limit - 1)} />
            <span class="lv mono">{detail.device_limit}</span>
            <IconButton name="plus" label={t("admin.people.more")} disabled={busy || detail.device_limit >= 100} onclick={() => setDevices(p, detail!.device_limit + 1)} />
            {#if detail.device_limit_set != null}<Button kind="text" onclick={() => setDevices(p, null)} disabled={busy}>{t("admin.people.default")}</Button>{/if}
          </div>
          <div class="lim">
            <span class="ll">{t("admin.people.badges")}</span>
            {#each GIVEN_BADGES as b (b)}
              <Chip on={(detail.badges ?? []).includes(b)} onclick={() => { if (!busy) void toggleBadge(p, b); }}>{t(`profile.badge.${b}`)}</Chip>
            {/each}
          </div>
          <div class="lim">
            <span class="ll">{t("admin.people.companion")}</span>
            <Tog on={!detail.companion_blocked} onchange={(v) => { if (!busy) void setCompanion(p, v); }} label={t("admin.people.companion")} />
          </div>
          <div class="acts">
            <Button icon="log-out" onclick={() => signOut(p)} disabled={busy || !detail.devices.length}>{t("admin.signout.ok")}</Button>
            {#if detail.avatar}
              <Button icon="rotate-ccw" onclick={() => resetProfile(p, { avatar: true })} disabled={busy}>{t("admin.profile.reset_avatar")}</Button>
            {/if}
            {#if detail.banner}
              <Button icon="rotate-ccw" onclick={() => resetProfile(p, { banner: true })} disabled={busy}>{t("admin.profile.reset_banner")}</Button>
            {/if}
            {#if detail.banned}
              <Button icon="ban" onclick={() => unban(p.handle)} disabled={busy}>{t("admin.unban")}</Button>
            {:else}
              <Button kind="danger" icon="ban" onclick={() => ban(p)} disabled={busy}>{t("admin.ban.ok")}</Button>
            {/if}
          </div>
        {:else}
          <span class="note">{t("admin.people.other_admin")}</span>
        {/if}
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet chans()}
  <div class="chans">
    {#each CHANS as [ch, label, autoLabel] (ch)}
      {@const set = limits?.[ch]}
      {@const auto = ch === "stable_app_version" ? newestStable : newest}
      <div class="card chan">
        <span class="ct">
          <span class="cl">{t(label)}</span>
          <span class="cv mono">{set ?? auto ?? "–"}</span>
          <span class="cs">{set ? t("admin.versions.picked") : t(autoLabel)}</span>
        </span>
        {#if set}<Button kind="text" onclick={() => pick(ch, null)} disabled={busy}>{t("admin.versions.unpin")}</Button>{/if}
      </div>
    {/each}
  </div>
{/snippet}

{#snippet jamsCard()}
  <div class="card cbox">
    <div class="ch row">
      <SectionTitle icon="radio" title={tf("admin.jams", { n: jams.length })} />
      {#if jams.length}<FilterButton value={jamFilter} options={JAM_FILTERS} onpick={(v) => (jamFilter = v)} />{/if}
    </div>
    {#each shownJams as j (j.n)}
      <div class="kv"><span>{tf("admin.jams.room", { n: j.n })}</span><span class="mono">{fmtJamDur(j.created_at, nowTick)}</span></div>
    {:else}
      <div class="na">{jams.length ? t("admin.filter.none") : t("admin.jams.none")}</div>
    {/each}
  </div>
{/snippet}

{#snippet blocksCard(max: number)}
  <div class="card cbox">
    <div class="ch"><SectionTitle icon="circle-alert" title={tf("admin.blocks", { n: blocks.length })} /></div>
    {#each blocks.slice(0, max) as b (b.id)}
      <div class="ban">
        <span class="bl trunc">{b.label}</span>
        <span class="badge sm" class:bad={b.reason === "abuse_block" || b.reason === "login_lockout"} class:warn={b.reason === "rate_limited" || b.reason === "youtube_limit"}>{blockLabel(b.reason)}</span>
        <span class="bm">{#if b.scope}{b.scope} · {/if}{b.hits}× · {fmtLeft(b.expires_at)}</span>
        {#if b.clearable}<Button kind="text" onclick={() => clearBlock(b.id)} disabled={busy}>{t("admin.blocks.clear")}</Button>{/if}
      </div>
    {:else}
      <div class="na">{t("admin.blocks.none")}</div>
    {/each}
  </div>
{/snippet}

{#snippet bansCard(max: number)}
  <div class="card cbox">
    <div class="ch"><SectionTitle icon="ban" title={tf("admin.bans", { n: banRows.length })} /></div>
    {#each banRows.slice(0, max) as row (row.key)}
      {@const b = row.ban}
      <div class="ban">
        <span class="bl trunc">{(b.kind === "account" ? b.label : b.label?.split(" / ")[0]) ?? `${b.kind} ${b.value.slice(0, 12)}`}</span>
        <span class="bm">{#if row.extra > 0}{tf("admin.bans.devices", { n: row.extra })} · {/if}{b.expires_at ? tf("admin.bans.until", { d: new Date(b.expires_at).toLocaleDateString() }) : t("admin.bans.forever")}</span>
        <Button kind="text" onclick={() => unban(row.target)} disabled={busy}>{t("admin.unban")}</Button>
      </div>
    {:else}
      <div class="na">{t("admin.bans.none")}</div>
    {/each}
  </div>
{/snippet}

{#snippet cacheCard()}
  <div class="card cbox">
    <div class="ch row">
      <SectionTitle icon="database" title={t("admin.cache")} />
      <Button kind="danger" icon="trash-2" onclick={clearCache} disabled={busy}>{t("admin.cache.clear")}</Button>
    </div>
    {#if stats?.cache}
      <div class="kv"><span>{t("admin.cache.entries")}</span><span class="mono">{stats.cache.entries}</span></div>
      <div class="kv"><span>{t("admin.cache.hits")}</span><span class="mono">{hitRate != null ? `${Math.round(hitRate * 100)} %` : "–"}</span></div>
    {/if}
    {#if st?.audio_files != null}<div class="kv"><span>{t("admin.cache.songs")}</span><span class="mono">{st.audio_files} · {fmtBytes(st.audio_bytes)}</span></div>{/if}
  </div>
{/snippet}

{#snippet settingsRows(all: boolean)}
  {#if draft}
    <div class="card list">
      {#each TOGS.filter(([k]) => all || MAIN_TOGS.has(k)) as [key, label] (key)}
        <div class="lrow">
          <span class="lt"><span class="lname">{t(label)}</span><span class="linfo">{t(`${label}.info`)}</span></span>
          <Tog on={draft[key]} onchange={(v) => (draft![key] = v)} label={t(label)} />
        </div>
      {/each}
      {#each NUMS.filter(([k]) => all || MAIN_NUMS.has(k)) as [key, label] (key)}
        <div class="lrow">
          <span class="lt"><span class="lname">{t(label)}</span><span class="linfo">{t(`${label}.info`)}</span></span>
          <Field value={String(draft[key] ?? "")} width={84} oninput={(v) => num(key, v)} label={t(label)} />
        </div>
      {/each}
      <div class="lrow">
        <span class="lt"><span class="lname">{t("admin.limit.min_version")}</span><span class="linfo">{t("admin.limit.min_version.info")}</span></span>
        <Field value={draft.min_app_version ?? ""} width={84} placeholder="–" oninput={(v) => (draft!.min_app_version = v.trim() || null)} label={t("admin.limit.min_version")} />
      </div>
      {#if dirty}
        <div class="lfoot" transition:slide={{ duration: 150 }}>
          <Button kind="text" disabled={busy} onclick={() => (draft = limits ? { ...limits } : null)}>{t("admin.reset")}</Button>
          <Button kind="primary" disabled={busy} onclick={saveLimits}>{t("admin.save")}</Button>
        </div>
      {/if}
    </div>
  {/if}
{/snippet}

<div class="pg">
  {#if sub}
    {#if !app.compact}<div class="bp"><Button kind="back" icon="arrow-left" onclick={() => go("")}>{t("admin.title")}</Button></div>{/if}
  {:else}
    <BackPill />
  {/if}

  <div class="head">
    {#if !app.compact}
      <SectionTitle heading title={t(SUB_TITLE[sub])} />
      <div class="hr">
        {#if admin.me}<span class="role">{admin.me.owner ? t("admin.role.owner") : tf("admin.role.admin", { handle: admin.me.handle ?? "" })}</span>{/if}
        <IconButton name="refresh-cw" label={t("admin.refresh")} onclick={() => { if (!admin.on && app.account?.handle) admin.refresh(app.account.handle); else admin.reload++; }} disabled={loading} />
      </div>
    {/if}
  </div>

  {#if !admin.on && (admin.pending || app.backendState.kind === "connecting")}
    <div class="tiles">{#each [0, 1, 2, 3] as i (i)}<div class="sk"><Skeleton w="100%" h={92} radius={12} id="admin-{i}" /></div>{/each}</div>
  {:else if !admin.on}
    <EmptyState icon="server" title={t("admin.err.not_admin")} sub={t("admin.err.not_admin.sub")} />
  {:else if error && !stats}
    <ErrorCard title={t("admin.err.title")} body={words(error)} detail={error} onretry={() => load()} />
  {:else if loading && !stats}
    <div class="tiles">{#each [0, 1, 2, 3] as i (i)}<div class="sk"><Skeleton w="100%" h={92} radius={12} id="admin-{i}" /></div>{/each}</div>
    <div class="two">{#each [0, 1] as i (i)}<div class="sk"><Skeleton w="100%" h={200} radius={12} id="admin-r{i}" /></div>{/each}</div>
  {:else if stats && sub === "people"}
    <!-- ---- all people -->
    <div class="searchrow">
      <div class="grow"><Field bind:value={query} placeholder={t("admin.people.search")} icon="search" width="100%" mono={false} /></div>
      <FilterButton value={peopleFilter} options={PEOPLE_FILTERS} onpick={(v) => (peopleFilter = v)} />
    </div>
    <div class="card list">
      {#each shown as p (p.id)}
        {@render person(p)}
      {:else}
        <div class="na pad">{query ? t("admin.people.no_match") : peopleFilter !== "all" ? t("admin.filter.none") : t("admin.people.none")}</div>
      {/each}
    </div>
    {@render blocksCard(100)}
    {@render bansCard(100)}
  {:else if stats && sub === "settings"}
    <!-- ---- all settings -->
    {@render settingsRows(true)}
    {@render cacheCard()}
  {:else if stats && sub === "versions"}
    <!-- ---- version manager -->
    {@render chans()}
    <div class="filters"><FilterButton value={relFilter} options={REL_FILTERS} onpick={(v) => (relFilter = v)} /></div>
    <div class="card list">
      {#each shownReleases as r (r.version)}
        {@const isStable = (limits?.stable_app_version ?? newestStable) === r.version}
        {@const isLatest = (limits?.latest_app_version ?? newest) === r.version}
        <div class="rel">
          <span class="rinfo">
            <span class="rv mono">{r.version}</span>
            <span class="rmeta">
              <span class="rd">{day(r.published_at)}</span>
              {#if r.prerelease}<span class="badge sm">{t("admin.versions.pre")}</span>{/if}
              {#if limits?.min_app_version === r.version}<span class="badge sm bad">{t("admin.versions.min")}</span>{/if}
            </span>
          </span>
          <span class="pills">
            <button class="pill" class:on={isStable} disabled={busy} aria-pressed={isStable} onclick={() => pick("stable_app_version", isStable && limits?.stable_app_version ? null : r.version)}>
              <Icon name="badge-check" size={13} color={isStable ? "#000" : "var(--dim)"} />{t("admin.versions.stable")}
            </button>
            <button class="pill" class:on={isLatest} disabled={busy} aria-pressed={isLatest} onclick={() => pick("latest_app_version", isLatest && limits?.latest_app_version ? null : r.version)}>
              <Icon name="sparkles" size={13} color={isLatest ? "#000" : "var(--dim)"} />{t("admin.versions.latest")}
            </button>
          </span>
        </div>
      {:else}
        <div class="na pad">{releases.length ? t("admin.filter.none") : t("admin.versions.none")}</div>
      {/each}
    </div>
    <div class="note">{t("admin.versions.note")}</div>
  {:else if stats}
    <!-- ---- overview -->
    <div class="tiles">
      <Tile label={t("admin.tile.accounts")} value={String(acc?.accounts ?? total)} sub={stats.max_accounts ? tf("admin.tile.of", { n: stats.max_accounts }) : t("admin.tile.no_cap")} />
      <Tile label={t("admin.tile.active")} value={String(acc?.active_1d ?? 0)} sub={tf("admin.tile.active_sub", { w: acc?.active_7d ?? 0, m: acc?.active_30d ?? 0 })} delay={40} />
      <Tile label={t("admin.tile.devices")} value={String(acc?.devices ?? 0)} sub={tf("admin.tile.bans", { n: stats.bans })} delay={80} />
      <Tile label={t("admin.tile.jams")} value={String(jams.length)} sub={jams.length ? null : t("admin.jams.idle")} delay={120} />
      <Tile label={t("admin.tile.space")} value={st ? fmtBytes(used) : "–"} sub={uptime ?? (st?.audio_files != null ? tf("admin.tile.files", { n: st.audio_files }) : null)} delay={160} />
    </div>

    {@render jamsCard()}

    <div class="two">
      <div class="card cbox">
        <div class="ch"><SectionTitle icon="hard-drive" title={t("admin.space.title")} /></div>
        {#if st}
          <Donut slices={space} total={fmtBytes(used)} />
          <div class="caps">
            {#if st.audio_cap_bytes}<span>{tf("admin.space.songs_cap", { used: fmtBytes(st.audio_bytes), cap: fmtBytes(st.audio_cap_bytes) })}</span>{/if}
            {#if st.db_cap_bytes}<span>{tf("admin.space.db_cap", { used: fmtBytes(st.db_bytes), cap: fmtBytes(st.db_cap_bytes) })}</span>{/if}
          </div>
        {:else}
          <div class="na">{t("admin.space.unknown")}</div>
        {/if}
      </div>
      <div class="card cbox">
        <div class="ch"><SectionTitle icon="users" title={t("admin.people_space")} /></div>
        {#if perPerson.length}
          <Donut slices={perPerson} total={fmtBytes(personTotal)} />
        {:else}
          <div class="na">{t("admin.people_space.none")}</div>
        {/if}
      </div>
    </div>

    <div class="card cbox">
      <div class="ch row">
        <SectionTitle icon="chart-column" title={t("admin.history")} />
        <Segmented value={metric} options={metricOptions} onpick={(v) => (metric = v)} fill={app.compact} />
      </div>
      {#if series.values.length > 1}
        <Trend days={series.days} values={series.values} fmt={fmtMetric} />
      {:else}
        <div class="na">{t("admin.history.soon")}</div>
      {/if}
    </div>

    <section class="sec">
      <div class="ch row">
        <SectionTitle icon="user-round" title={tf("admin.people", { n: total })} />
        {@render more(t("admin.all"), "people")}
      </div>
      <div class="card list">
        {#each recent as p (p.id)}
          {@render person(p)}
        {:else}
          <div class="na pad">{t("admin.people.none")}</div>
        {/each}
        {#if total > PREVIEW}
          <button class="all-row" onclick={() => go("people")}>{tf("admin.people.all", { n: total })}<Icon name="chevron-right" size={14} color="var(--dim)" /></button>
        {/if}
      </div>
    </section>

    <section class="sec">
      <div class="ch row">
        <SectionTitle icon="sliders-horizontal" title={t("admin.limits")} />
        {@render more(t("admin.all"), "settings")}
      </div>
      {@render settingsRows(false)}
    </section>

    <section class="sec">
      <div class="ch row">
        <SectionTitle icon="github" title={t("admin.versions")} />
        {@render more(t("admin.versions.manage"), "versions")}
      </div>
      {@render chans()}
    </section>

    <div class="two">
      {@render blocksCard(5)}
      {@render bansCard(3)}
    </div>

    {@render cacheCard()}

    <div class="note">{admin.me?.owner ? t("admin.note.owner") : t("admin.note.admin")}</div>
  {/if}
</div>

<style>
  .pg { display: flex; flex-direction: column; gap: 24px; }
  .bp { flex: none; display: flex; align-self: flex-start; }
  .head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; }
  .hr { display: flex; align-items: center; gap: 8px; margin-left: auto; }
  .role { height: 26px; padding: 0 10px; border-radius: 13px; background: rgba(255, 255, 255, .06); display: inline-flex; align-items: center; font-size: var(--xs); color: var(--dim); white-space: nowrap; }
  .tiles { display: flex; flex-wrap: wrap; gap: 10px; }
  .sk { flex: 1; min-width: 150px; }
  :global(html.compact) .tiles :global(.tile) { min-width: calc(50% - 5px); }
  .two { display: flex; flex-wrap: wrap; gap: 12px; }
  .two > :global(*) { flex: 1; min-width: 320px; }
  :global(html.compact) .two > :global(*) { min-width: 0; flex-basis: 100%; }
  .card { background: var(--card); border-radius: 12px; }
  .cbox { padding: 16px 18px; display: flex; flex-direction: column; gap: 14px; animation: rise-in .3s var(--ease) both; }
  .ch :global(.sec) { font-size: var(--md); }
  .ch.row { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  :global(html.compact) .cbox .ch.row :global(.seg) { width: 100%; }
  .sec { display: flex; flex-direction: column; gap: 12px; }
  .more-link { display: inline-flex; align-items: center; gap: 4px; height: 28px; padding: 0 6px 0 10px; border-radius: 8px; font-size: var(--sm); color: var(--dim); transition: background-color .12s ease-out, color .12s; }
  .more-link:hover { background: rgba(255, 255, 255, .06); color: var(--text); }
  .all-row { display: flex; align-items: center; justify-content: center; gap: 6px; height: 40px; border-radius: 8px; font-size: var(--sm); color: var(--dim); transition: background-color .12s ease-out; }
  .all-row:hover { background: rgba(255, 255, 255, .05); color: var(--text); }
  .caps { display: flex; flex-wrap: wrap; gap: 6px 16px; font-size: var(--xs); color: var(--faint); }
  .na { font-size: var(--sm); color: var(--faint); }
  .na.pad { padding: 14px 10px; }
  .list { display: flex; flex-direction: column; gap: 2px; padding: 8px; }
  .prow { display: flex; align-items: center; gap: 12px; min-height: 52px; padding: 0 10px; border-radius: 8px; text-align: left; transition: background-color .12s ease-out; }
  .prow:hover, .prow.open { background: rgba(255, 255, 255, .05); }
  .av { flex: none; width: 32px; height: 32px; border-radius: 50%; background: rgba(255, 255, 255, .08); display: grid; place-items: center; font-size: var(--sm); font-weight: 600; color: var(--dim); overflow: hidden; }
  .av.adm { background: var(--accent); color: #000; }
  .av.pic { background: rgba(255, 255, 255, .06); }
  .av img { width: 100%; height: 100%; object-fit: cover; display: block; animation: fade-in .25s var(--ease) both; }
  .pban { width: 100%; height: 76px; border-radius: 6px; overflow: hidden; background: rgba(255, 255, 255, .05); }
  .pban img { width: 100%; height: 100%; object-fit: cover; display: block; animation: fade-in .25s var(--ease) both; }
  .who { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .hd { font-size: var(--md); font-weight: 500; color: var(--text); }
  .sub { font-size: var(--xs); color: var(--faint); }
  .badge { flex: none; height: 20px; padding: 0 8px; border-radius: 10px; background: rgba(255, 255, 255, .08); font-size: calc(11px * var(--k)); font-weight: 600; color: var(--dim); display: inline-flex; align-items: center; white-space: nowrap; }
  .badge.sm { height: 18px; padding: 0 7px; font-size: calc(10.5px * var(--k)); }
  .badge.bad { color: var(--danger); }
  .badge.warn { color: #e5a93b; }
  .blk { display: flex; align-items: center; gap: 8px; font-size: var(--sm); min-width: 0; }
  .track { flex: none; width: 160px; height: 4px; border-radius: 2px; background: rgba(255, 255, 255, .07); overflow: hidden; }
  .fill { display: block; height: 100%; border-radius: 2px; background: var(--accent); transform-origin: left; animation: fillin .35s var(--ease) both; }
  .fill.full { background: var(--danger); }
  @keyframes fillin { from { transform: scaleX(0); } to { transform: scaleX(1); } }
  .chev { flex: none; display: grid; transition: transform .2s var(--ease); }
  .prow.open .chev { transform: rotate(180deg); }
  .sz { flex: none; width: 64px; text-align: right; font-size: var(--sm); color: var(--dim); }
  .more { margin: 2px 0 8px 54px; padding: 10px 12px; border-radius: 8px; background: rgba(255, 255, 255, .03); display: flex; flex-direction: column; gap: 8px; }
  :global(html.compact) .more { margin-left: 0; }
  .dev { display: flex; align-items: center; gap: 8px; font-size: var(--sm); min-width: 0; }
  .dn { color: var(--text); min-width: 0; }
  .dm { margin-left: auto; flex: none; font-size: var(--xs); color: var(--faint); }
  .lim { display: flex; align-items: center; gap: 4px; }
  .ll { font-size: var(--sm); color: var(--dim); margin-right: 4px; }
  .lv { width: 24px; text-align: center; font-size: var(--sm); }
  .acts { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  .lrow { display: flex; align-items: center; gap: 16px; min-height: 56px; padding: 6px 10px; }
  .lt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .lname { font-size: var(--md); color: var(--text); }
  .linfo { font-size: var(--xs); color: var(--faint); }
  .lfoot { display: flex; justify-content: flex-end; gap: 8px; padding: 8px 10px 4px; }
  .kv { display: flex; justify-content: space-between; font-size: var(--sm); color: var(--dim); }
  .kv .mono { color: var(--text); }
  .ban { display: flex; align-items: center; gap: 10px; font-size: var(--sm); }
  .bl { flex: 1; min-width: 0; color: var(--text); }
  .bm { flex: none; font-size: var(--xs); color: var(--faint); }
  .searchrow { display: flex; align-items: center; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .filters { display: flex; justify-content: flex-end; margin-bottom: -16px; }
  .chans { display: flex; flex-wrap: wrap; gap: 10px; }
  .chan { flex: 1; min-width: 220px; padding: 14px 18px; display: flex; align-items: center; gap: 8px; animation: rise-in .3s var(--ease) both; }
  :global(html.compact) .chan { min-width: calc(50% - 5px); padding: 12px 14px; flex-direction: column; align-items: flex-start; }
  :global(html.compact) .chan :global(.btn) { height: 26px; padding: 0; }
  .ct { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .cl { font-size: var(--sm); font-weight: 500; color: var(--dim); }
  .cv { font-size: calc(22px * var(--k)); font-weight: 700; color: var(--text); }
  .cs { font-size: var(--xs); color: var(--faint); }
  .rel { display: flex; align-items: center; gap: 12px; min-height: 52px; padding: 6px 10px; border-radius: 8px; }
  .rel:hover { background: rgba(255, 255, 255, .03); }
  .rinfo { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .rv { font-size: var(--md); font-weight: 600; color: var(--text); }
  .rmeta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .rd { font-size: var(--xs); color: var(--faint); }
  .pills { flex: none; display: flex; gap: 6px; }
  .pill { height: 28px; padding: 0 11px; border-radius: 14px; display: inline-flex; align-items: center; gap: 5px; background: rgba(255, 255, 255, .06); font-size: var(--xs); font-weight: 600; color: var(--dim); white-space: nowrap; transition: background-color .12s ease-out, transform .15s var(--ease); }
  .pill:hover { background: rgba(255, 255, 255, .1); }
  .pill.on { background: var(--text); color: #000; }
  .pill.on:active { transform: scale(.94); }
  .pill:disabled { opacity: .5; }
  .note { font-size: var(--xs); color: var(--faint); }
</style>

<script lang="ts">
  // Server dashboard. The overview is a few large cards; what is behind the
  // storage and status cards opens in a dialog. People, protection (limits,
  // bans, exceptions), badges, settings and release channels have their own
  // routes. Settings are one row per topic, edited in a dialog.
  // Everything goes through the server's admin API with the app sign-in.
  import { tick } from "svelte";
  import { slide } from "svelte/transition";
  import type { Snippet } from "svelte";
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { getLang, t, tf } from "../i18n.svelte";
  import BadgeFrame from "./profile/BadgeFrame.svelte";
  import DetailDialog from "./lists/DetailDialog.svelte";
  import { fadeEdges, tip } from "../ui.svelte";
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
  import { copyText, whenMs } from "../settings/util";
  import { platformIconFor } from "../connect";
  import Tile from "./stats/Tile.svelte";
  import Donut from "./server/Donut.svelte";
  import Trend from "./server/Trend.svelte";
  import StayDetails from "./server/StayDetails.svelte";
  import ChartButton from "./share/ChartButton.svelte";
  import type { ChartCard } from "./share/chart-card";
  import AccessDialog from "./server/AccessDialog.svelte";
  import Messages from "./server/Messages.svelte";
  import { stayedFor, stayShare } from "../admin/retention";
  import { admin, adminCall, ADMIN_SUBS, ADMIN_TITLES, type AdminSub } from "../admin/admin.svelte";
  import {
    fmtBytes, OTHER, SERIES,
    type AccessAsk, type ActiveBlock, type AdminAccount, type AdminBadge, type AdminAccountRow, type AdminDevice, type AdminJam, type AnnouncementsResponse, type AppRelease, type KeptAnnouncement, type Ban, type BanRequest, type BlockReason, type CloudflarePlan, type CompanionStatus, type DayStats, type Grace, type GraceRequest, type Limits, type ServerStats, type ServerStatus, type Slice,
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
  /** `null` = an older server without exceptions. */
  let graces = $state<Grace[] | null>(null);
  let status = $state<ServerStatus | null>(null);
  /** `down` = the server asked it and got no answer; `null` = cannot tell. */
  let helper = $state<CompanionStatus | "down" | null>(null);
  /** Device limit of accounts without their own. */
  let devices = $state<number | null>(null);
  let devicesDraft = $state<number | null>(null);
  /** Messages to every app kept for people who open Glyph later; `null` = this server cannot send any. */
  let kept = $state<KeptAnnouncement[] | null>(null);
  /** Open ban / exception dialog. */
  let ask = $state<AccessAsk | null>(null);
  /** Details behind an overview card. */
  let info = $state<"space" | "status" | "stay" | null>(null);
  let stayView = $state<StayDetails>();
  let loading = $state(true);
  let error = $state<string | null>(null);
  let metric = $state<Metric>("accounts");
  let query = $state("");
  let selectedId = $state<string | null>(null);
  const selected = $derived(people.find(p => p.id === selectedId));
  let detail = $state<AdminAccount | null>(null);
  let request = 0;
  let listTop = 0;
  let origin = "";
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
  async function loadPeople() {
    type Page = { accounts: AdminAccountRow[]; total: number };
    const first = await adminCall<Page>("GET", "accounts?limit=500");
    const rows = first.accounts ?? [];
    total = first.total ?? rows.length;
    people = rows;
    // Older, inactive accounts tend to be on the last pages.
    while (rows.length && rows.length < total) {
      const page = await adminCall<Page>("GET", `accounts?limit=500&offset=${rows.length}`);
      if (!page.accounts.length) break;
      rows.push(...page.accounts);
    }
    people = [...new Map(rows.map((row) => [row.id, row])).values()];
  }

  async function load() {
    if (inFlight) return;
    inFlight = true;
    loading = true;
    error = null;
    // Each part shows as soon as it is there; the page no longer waits for
    // the slowest call (GitHub releases, table counts) before showing anything.
    const parts = [
      adminCall<{ days: DayStats[] }>("GET", "history").then((h) => { days = h.days ?? []; }, () => { days = []; }),
      loadPeople().catch((e) => { error = String((e as Error).message ?? e); }),
      adminCall<Limits>("GET", "limits").then((l) => { const keep = limitsDirty; limits = l; if (!keep) draft = l ? { ...l } : null; }, () => { limits = null; draft = null; }),
      adminCall<{ device_limit: number }>("GET", "account-defaults").then((d) => { const keep = devicesDirty; devices = d.device_limit; if (!keep) devicesDraft = devices; }, () => { devices = devicesDraft = null; }),
      adminCall<{ graces: Grace[] }>("GET", "grace").then((g) => { graces = g.graces ?? []; }, () => { graces = null; }),
      adminCall<ServerStatus>("GET", "status").then((x) => { status = x; }, () => { status = null; }),
      adminCall<CompanionStatus>("GET", "companion/status").then((c) => { helper = c; }, (e) => { helper = (e as Error).message === "host_error" ? "down" : null; }),
      adminCall<{ bans: Ban[] }>("GET", "bans").then((b) => { bans = b.bans ?? []; }, () => { bans = []; }),
      adminCall<{ blocks: ActiveBlock[] }>("GET", "blocks").then((bl) => { blocks = bl.blocks ?? []; }, () => { blocks = []; }),
      adminCall<{ jams: AdminJam[]; total: number }>("GET", "jams").then((jm) => { jams = jm.jams ?? []; }, () => { jams = []; }),
      adminCall<{ releases: AppRelease[] }>("GET", "app-releases").then((r) => { releases = r.releases ?? []; }, () => { releases = []; }),
      // Older servers have no badge list: the four built-in badges then.
      adminCall<AdminBadge[]>("GET", "badges").then((b) => { badgeList = Array.isArray(b) ? b : null; }, () => { badgeList = null; }),
      // Only servers connected to a status service can send messages.
      adminCall<AnnouncementsResponse>("GET", "announcements").then((r) => { kept = r.announcements ?? []; }, (e) => { if (["not_supported", "not_found"].includes((e as Error).message)) kept = null; else kept ??= []; }),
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
  const sections: AdminSub[] = ["", ...ADMIN_SUBS];
  const sectionOptions = $derived(sections.filter((s) => (s !== "badges" || badgeList) && (s !== "messages" || kept)).map(value => ({
    value, label: t(value ? ADMIN_TITLES[value] : "sp.sub.overview"),
  })));
  // Phones: the tabs scroll sideways; keep the open one in sight.
  let tabs = $state<HTMLElement>();
  $effect(() => {
    void sub;
    const el = tabs;
    if (!el) return;
    void tick().then(() => {
      const on = el.querySelector<HTMLElement>("[aria-current=page]");
      if (on) el.scrollTo({ left: on.offsetLeft - (el.clientWidth - on.offsetWidth) / 2 });
    });
  });
  function go(s: AdminSub) {
    info = null;
    if (selected && s === sub) { void returnToList(); return; }
    admin.sub = s;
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

  // ---- what needs attention, in plain words
  interface Notice { icon: string; text: string; to?: AdminSub; bad?: boolean }
  const FULL = 0.9;
  const paused = $derived((status?.providers ?? []).filter((p) => p.enabled && p.skipped));
  const helperDown = $derived(!!stats?.companion_enabled && (helper === "down" || (!!helper && !helper.ready)));
  const notices = $derived.by(() => {
    const out: Notice[] = [];
    if (helperDown) out.push({ icon: "circle-alert", bad: true, text: t("admin.now.companion") });
    const db = st?.db_bytes ?? 0, cap = st?.db_cap_bytes ?? 0;
    if (cap && db >= cap * FULL) out.push({ icon: "database", bad: true, text: tf("admin.now.db", { used: fmtBytes(db), cap: fmtBytes(cap) }), to: "settings" });
    const max = stats?.max_accounts ?? 0, n = acc?.accounts ?? 0;
    if (max && n >= max * FULL) out.push({ icon: "users", text: tf("admin.now.accounts", { used: n, max }), to: "settings" });
    if (liveBlocks.some((b) => b.reason === "login_lockout")) out.push({ icon: "lock", bad: true, text: t("admin.now.login"), to: "access" });
    const out15 = liveBlocks.filter((b) => b.reason === "abuse_block").length;
    if (out15) out.push({ icon: "timer", text: tf("admin.now.blocks", { n: out15 }), to: "access" });
    if (paused.length) out.push({ icon: "hourglass", text: tf("admin.now.sources", { names: paused.map((p) => p.name).join(", ") }) });
    return out;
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
  const heroValue = $derived(metric === "accounts" ? String(acc?.accounts ?? total) : metric === "active" ? String(acc?.active_1d ?? 0) : fmtBytes(used));
  const heroLabel = $derived(t(metric === "accounts" ? "admin.tile.accounts" : metric === "active" ? "admin.tile.active" : "admin.tile.space"));
  const growth = $derived((series.values.at(-1) ?? 0) - (series.values[0] ?? 0));
  const spaceCap = $derived((st?.audio_cap_bytes ?? 0) + (st?.db_cap_bytes ?? 0));
  const fmtMetric = (v: number) => (metric === "space" ? fmtBytes(v) : String(v));

  // ---- charts as pictures
  function historyCard(): ChartCard {
    return {
      title: heroLabel, value: heroValue, sub: growth > 0 ? `${t("admin.history")}: +${fmtMetric(growth)}` : t("admin.history"),
      chart: { kind: "line", ...series, fmt: metric === "space" ? fmtBytes : String },
    };
  }
  function spaceCard(): ChartCard {
    return { title: t("admin.space.title"), chart: { kind: "ring", slices: space, fmt: fmtBytes, total: fmtBytes(used) } };
  }
  // The picture leaves the dashboard: numbers instead of people's names.
  function peopleSpaceCard(): ChartCard {
    const slices = perPerson.map((s, i) => (s.color === OTHER ? s : { ...s, label: `#${i + 1}` }));
    return { title: t("admin.people_space"), chart: { kind: "ring", slices, fmt: fmtBytes, total: fmtBytes(personTotal) } };
  }

  // ---- who stays (needs the whole account list, so not before it is all here)
  let loadedAt = $state(Date.now());
  $effect(() => { void people; loadedAt = Date.now(); });
  const stays = $derived(people.length && people.length >= total ? [
    { label: t("admin.stay.d1"), s: stayedFor(people, 1, loadedAt) },
    { label: t("admin.stay.w1"), s: stayedFor(people, 7, loadedAt) },
    { label: t("admin.stay.m1"), s: stayedFor(people, 30, loadedAt) },
  ] : []);

  // ---- people
  const PREVIEW = 6;
  const recent = $derived([...people].sort((a, b) => (b.last_seen ?? 0) - (a.last_seen ?? 0)).slice(0, PREVIEW));
  type PeopleFilter = "all" | "today" | "inactive" | "trial" | "admins" | "banned" | "blocked";
  let peopleFilter = $state<PeopleFilter>("all");
  // Every filter says how many it finds; empty ones are left out.
  const PEOPLE_FILTERS = $derived(
    (["all", "today", "inactive", "trial", "admins", "banned", "blocked"] as PeopleFilter[])
      .map((value) => ({ value, n: people.filter((p) => matches(p, value)).length }))
      .filter((f) => f.n > 0 || f.value === "all" || f.value === peopleFilter),
  );
  type PeopleSort = "recent" | "name" | "space" | "new";
  let peopleSort = $state<PeopleSort>("recent");
  const PEOPLE_SORTS = $derived(
    ([["recent", "clock"], ["name", "user-round"], ["space", "hard-drive"], ["new", "sparkles"]] as [PeopleSort, string][])
      .map(([value, icon]) => ({ value, icon, label: t(`admin.sort.${value}`) })),
  );
  const BY: Record<PeopleSort, (a: AdminAccountRow, b: AdminAccountRow) => number> = {
    recent: (a, b) => (b.last_seen ?? 0) - (a.last_seen ?? 0),
    name: (a, b) => a.handle.localeCompare(b.handle),
    space: (a, b) => b.sync_bytes - a.sync_bytes,
    new: (a, b) => b.created_at - a.created_at,
  };
  function matches(p: AdminAccountRow, f: PeopleFilter): boolean {
    if (f === "today") return (p.last_seen ?? 0) > Date.now() - 86_400_000;
    if (f === "inactive" || f === "trial") {
      const day = 86_400_000;
      if ((p.last_seen ?? p.created_at) > Date.now() - 3 * day) return false;
      return f === "inactive" || (p.last_seen != null && p.last_seen >= p.created_at && p.last_seen < p.created_at + day);
    }
    if (f === "admins") return p.admin;
    if (f === "banned") return p.banned || hasDeviceBan(p);
    if (f === "blocked") return personBlocks(p).length > 0;
    return true;
  }
  const shown = $derived.by(() => {
    const q = query.trim().replace(/^@/, "").toLowerCase();
    return people.filter((p) => matches(p, peopleFilter) && (!q || p.handle.toLowerCase().includes(q))).sort(BY[peopleSort]);
  });
  // Long lists come in pages, so a big server stays quick.
  const PAGE = 50;
  let pages = $state(1);
  $effect(() => { void query; void peopleFilter; void peopleSort; pages = 1; });
  const visible = $derived(shown.slice(0, pages * PAGE));
  const neighbors = $derived(sub === "people" ? shown : recent);
  const position = $derived(neighbors.findIndex(p => p.id === selectedId));
  const capBytes = $derived((limits?.account_max_mb ?? 0) * 1e6);
  $effect(() => {
    const list = sub === "people" ? visible : recent;
    for (const p of list) {
      if (p.avatar) loadImage(p.handle, p.avatar);
    }
  });
  $effect(() => {
    if (!detail) return;
    if (detail.avatar) loadImage(detail.handle, detail.avatar);
    if (detail.banner) loadImage(detail.handle, detail.banner);
  });
  function scroller() {
    return document.getElementById("main-scroll") ?? document.querySelector<HTMLElement>("[data-part='page-scroll']");
  }
  function closePerson() {
    request++;
    selectedId = null;
    detail = null;
  }
  async function returnToList() {
    closePerson();
    await tick();
    scroller()?.scrollTo({ top: listTop });
    document.querySelectorAll<HTMLButtonElement>(".prow").forEach(row => {
      if (row.dataset.account === origin) row.focus({ preventScroll: true });
    });
  }
  $effect(() => { void sub; void admin.reload; void admin.on; closePerson(); });
  $effect(() => {
    if (!selected) return;
    admin.closeProfile = returnToList;
    return () => { admin.closeProfile = null; };
  });

  async function showPerson(p: AdminAccountRow) {
    if (!selected) {
      listTop = scroller()?.scrollTop ?? 0;
      origin = p.id;
    }
    selectedId = p.id;
    detail = null;
    const id = ++request;
    await tick();
    if (id !== request) return;
    scroller()?.scrollTo({ top: 0 });
    document.querySelector<HTMLButtonElement>(".tab[aria-current]")?.focus({ preventScroll: true });
    try {
      const account = await adminCall<AdminAccount>("GET", `accounts/${encodeURIComponent(p.handle)}`);
      if (id !== request) return;
      if (account.id !== p.id) {
        void returnToList();
        app.toastProblem(t("admin.err.generic"));
        return;
      }
      detail = account;
      // Older admin APIs omit visibility. Leave it unknown if the profile is unavailable.
      if (account.private == null) {
        const profile = await backend().call<{ private?: boolean } | null>("profile", { handle: p.handle }).catch(() => null);
        if (id === request && detail?.id === p.id && profile?.private != null) detail.private = profile.private;
      }
    } catch (e) {
      if (id !== request) return;
      void returnToList();
      app.toastProblem(words(String((e as Error).message ?? e)));
    }
  }
  function updateRow(a: AdminAccount) {
    if (detail?.id === a.id) detail = { ...a, private: a.private ?? detail.private };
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
  // The server's answer is the full list: every person's badge follows it at
  // once, whichever row (account, device, address) was added or removed.
  function applyBans(list: Ban[]) {
    bans = list;
    const banned = (id: string) => list.some((b) => b.kind === "account" && b.value === id);
    people = people.map((x) => (x.banned === banned(x.id) ? x : { ...x, banned: banned(x.id) }));
    if (detail) detail = { ...detail, banned: banned(detail.id) };
  }
  async function saveBan(b: BanRequest) {
    const r = await act(() => adminCall<{ bans: Ban[] }>("POST", "bans", b), t("admin.done"));
    if (!r) return;
    ask = null;
    applyBans(r.bans);
    // A ban signs devices out: show what is left.
    const open = selected, id = request;
    if (!open || b.target === "ip") return;
    const a = await adminCall<AdminAccount>("GET", `accounts/${encodeURIComponent(open.handle)}`).catch(() => null);
    if (a && id === request && a.id === open.id) updateRow(a);
  }
  async function unban(target: string) {
    const r = await act(() => adminCall<{ bans: Ban[] }>("POST", "bans/remove", { target }), t("admin.done"));
    if (r) applyBans(r.bans);
  }

  // ---- exceptions from the automatic limits
  const liveGraces = $derived((graces ?? []).filter((g) => g.expires_at > nowTick));
  const personGrace = (p: AdminAccountRow) => liveGraces.find((g) => g.kind === "account" && g.value === p.id);
  async function saveGrace(g: GraceRequest) {
    const r = await act(() => adminCall<{ graces: Grace[] }>("POST", "grace", g), t("admin.done"));
    if (r) { graces = r.graces; ask = null; }
  }
  async function endGrace(g: Grace) {
    const r = await act(() => adminCall<{ graces: Grace[] }>("POST", "grace/remove", { target: g.id }), t("admin.done"));
    if (r) graces = r.graces;
  }

  // ---- what only the owner may do: the command to copy
  async function copyCommand(cmd: string) {
    if (await copyText(cmd)) app.toast(t("admin.owner.copied"), "ok");
  }
  const ownerCommands = $derived.by(() => {
    const can = status?.capabilities;
    const out: [string, string][] = [];
    if (can?.set_keys) out.push([t("admin.owner.keys"), "glyph keys"]);
    if (can?.logs) out.push([t("admin.owner.logs"), "glyph logs -f"]);
    if (can?.update) out.push([t("admin.owner.update"), "glyph update server"]);
    return out;
  });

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
  // ---- badges: the server keeps the list (names, picture, avatar frame), so
  // new ones show in the apps without an update. `early` comes from the
  // account age and cannot be given.
  let badgeList = $state<AdminBadge[] | null>(null);
  const BUILTIN_GIVEN = ["team", "plugin", "supporter", "bugcatcher"];
  const givenBadges = $derived(badgeList ? badgeList.map((b) => b.id).filter((id) => id !== "early") : BUILTIN_GIVEN);
  function badgeLabel(id: string): string {
    const b = badgeList?.find((x) => x.id === id);
    const lang = getLang();
    const key = `profile.badge.${id}`;
    const label = b?.name?.[lang] || b?.name?.[lang.split("-")[0]] || b?.name?.en || t(key);
    return label === key ? Object.values(b?.name ?? {}).find(Boolean) || id : label;
  }
  async function toggleBadge(p: AdminAccountRow, b: string) {
    const cur = detail?.badges ?? [];
    const next = cur.includes(b) ? cur.filter((x) => x !== b) : [...cur, b];
    // `all`: this list is the whole set (older servers ignore it).
    const a = await act(() => adminCall<AdminAccount>("POST", `accounts/${encodeURIComponent(p.handle)}/badges`, { badges: next, all: true }));
    if (a) updateRow(a);
  }
  /** Badge being edited (`id` empty = a new one). */
  let badgeEdit = $state<{ id: string; isNew: boolean; en: string; de: string; desc: string; color: string } | null>(null);
  function editBadge(b: AdminBadge | null) {
    frameDraft = null;
    badgeEdit = b
      ? { id: b.id, isNew: false, en: b.name?.en ?? "", de: b.name?.de ?? "", desc: b.desc?.en ?? "", color: b.color ?? "" }
      : { id: "", isNew: true, en: "", de: "", desc: "", color: "" };
  }
  async function saveBadge() {
    const e = badgeEdit;
    if (!e) return;
    const id = e.id.trim().toLowerCase();
    const old = badgeList?.find((b) => b.id === id);
    const name: Record<string, string> = { ...(old?.name ?? {}), en: e.en.trim(), de: e.de.trim() };
    const desc: Record<string, string> = { ...(old?.desc ?? {}), en: e.desc.trim() };
    const r = await act(() => adminCall<AdminBadge[]>("PUT", `badges/${encodeURIComponent(id)}`, { name, desc, color: e.color.trim() || null }), t("admin.done"));
    if (r) { badgeList = r; badgeEdit = null; }
  }
  function deleteBadge(b: AdminBadge) {
    app.ask({
      title: tf("admin.badges.delete.title", { name: badgeLabel(b.id) }),
      body: t("admin.badges.delete.body"),
      ok: t("admin.badges.delete"),
      danger: true,
      run: async () => {
        const r = await act(() => adminCall<AdminBadge[]>("POST", `badges/${encodeURIComponent(b.id)}/delete`), t("admin.done"));
        if (r) { badgeList = r; if (badgeEdit?.id === b.id) badgeEdit = null; }
      },
    });
  }
  let frameDraft = $state<{ badge: AdminBadge; image: HTMLImageElement } | null>(null);
  function pickBadgeImage(b: AdminBadge, frame: boolean) {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "image/png,image/webp,image/jpeg,image/gif";
    input.onchange = () => {
      const file = input.files?.[0];
      if (!file) return;
      if (file.size > 2 * 1024 * 1024) { app.toastProblem(t("profile.image.too_big")); return; }
      const reader = new FileReader();
      reader.onerror = () => app.toastProblem(t("admin.badges.invalid"));
      reader.onload = async () => {
        if (!frame) return setBadgeImage(b, false, String(reader.result));
        const image = new Image();
        image.src = String(reader.result);
        try {
          await image.decode();
          if (Math.max(image.naturalWidth, image.naturalHeight) > 4096) {
            app.toastProblem(t("profile.image.too_big"));
            return;
          }
          badgeEdit = null;
          frameDraft = { badge: b, image };
        } catch {
          app.toastProblem(t("admin.badges.invalid"));
        }
      };
      reader.readAsDataURL(file);
    };
    input.click();
  }
  async function setBadgeImage(b: AdminBadge, frame: boolean, image: string | null) {
    const r = await act(() => adminCall<AdminBadge[]>("PUT", `badges/${encodeURIComponent(b.id)}/${frame ? "frame" : "icon"}`, { image }), t("admin.done"));
    if (r) {
      badgeList = r;
      if (frame) frameDraft = null;
    }
  }
  async function setCompanion(p: AdminAccountRow, allowed: boolean) {
    const a = await act(() => adminCall<AdminAccount>("POST", `accounts/${encodeURIComponent(p.handle)}/companion`, { blocked: !allowed }), t("admin.done"));
    if (a) updateRow(a);
  }
  async function setDevices(p: AdminAccountRow, n: number | null) {
    const a = await act(() => adminCall<AdminAccount>("PUT", `accounts/${encodeURIComponent(p.handle)}`, { device_limit: n }));
    if (a) updateRow(a);
  }

  type Flag = "require_account" | "companion_enabled" | "mcp_relay";
  type Numeric = { [K in keyof Limits]-?: Limits[K] extends number ? K : never }[keyof Limits];
  /** One line: a switch, a number with the range the server takes, or a special one. */
  type SettingRow = { flag: Flag; text: string } | { num: Numeric; text: string; min: number; max: number } | { special: "devices" | "plan" };
  interface Group { id: string; icon: string; color: string; title: string; rows: SettingRow[] }
  const GROUPS: Group[] = [
    {
      id: "access", icon: "users", color: "#e0457b", title: "admin.set.access", rows: [
        { flag: "require_account", text: "require_account" },
        { num: "max_accounts", text: "max_accounts", min: 0, max: 1_000_000 },
        { num: "rate_limit_per_min", text: "rate", min: 1, max: 10_000 },
      ],
    },
    {
      id: "account", icon: "user-round", color: "#3987e5", title: "admin.set.account", rows: [
        { special: "devices" },
        { num: "account_max_mb", text: "account_mb", min: 1, max: 10_000 },
        { num: "playlist_max_tracks", text: "playlist", min: 1, max: 50_000 },
        { num: "import_max_pages", text: "import", min: 1, max: 50 },
      ],
    },
    {
      id: "youtube", icon: "play", color: "#e5484d", title: "admin.set.youtube", rows: [
        { flag: "companion_enabled", text: "companion" },
        { num: "youtube_per_day", text: "youtube_day", min: 0, max: 100_000 },
        { num: "youtube_daily_budget_units", text: "youtube_budget", min: 100, max: 1_000_000 },
      ],
    },
    {
      id: "storage", icon: "hard-drive", color: "#199e70", title: "account.storage", rows: [
        { num: "audio_cache_max_gb", text: "cache_gb", min: 1, max: 1000 },
        { num: "audio_cache_days", text: "cache_days", min: 1, max: 365 },
        { num: "d1_max_mb", text: "db_mb", min: 64, max: 4000 },
      ],
    },
  ];
  const MORE: Group = { id: "more", icon: "settings", color: "#6b6b72", title: "sp.advanced", rows: [{ special: "plan" }] };
  /** What is set now, in a few words behind the row. */
  function summary(id: string): string {
    if (!limits) return "";
    if (id === "access") return t(limits.require_account ? "admin.sum.closed" : "admin.sum.open");
    if (id === "account") return [devices != null ? tf("admin.sum.devices", { n: devices }) : "", fmtBytes(limits.account_max_mb * 1e6)].filter(Boolean).join(", ");
    if (id === "youtube") return t(limits.companion_enabled ? "common.on" : "common.off");
    return id === "storage" ? fmtBytes(limits.audio_cache_max_gb * 1e9) : "";
  }
  /** Topic open in the dialog. Every change is saved or dropped there. */
  let topic = $state<Group | null>(null);
  // Escape and the phone's back gesture close an open dialog, not the page.
  $effect(() => {
    const close = app.chartCard ? () => (app.chartCard = null) : frameDraft ? () => (frameDraft = null) : ask ? () => (ask = null) : topic ? () => openTopic(null)
      : info ? () => (info = null) : badgeEdit ? () => (badgeEdit = null) : null;
    admin.closeDialog = close;
    // Also while typing in a field, where the app's own keys stay quiet.
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !close || e.isComposing || app.confirm || app.controlMenu) return;
      e.preventDefault();
      e.stopPropagation();
      close();
    };
    window.addEventListener("keydown", key, true);
    return () => { admin.closeDialog = null; window.removeEventListener("keydown", key, true); };
  });
  function openTopic(g: Group | null) {
    undoSettings();
    topic = g;
  }
  const changedLimits = $derived(draft && limits ? (Object.keys(draft) as (keyof Limits)[]).filter((k) => JSON.stringify(draft![k]) !== JSON.stringify(limits![k])) : []);
  const limitsDirty = $derived(changedLimits.length > 0);
  const devicesDirty = $derived(devicesDraft !== devices);
  const outside = (n: number | null | undefined, min: number, max: number) => n == null || n < min || n > max;
  const badRow = (row: SettingRow) => "num" in row ? !!draft && outside(draft[row.num], row.min, row.max)
    : "special" in row && row.special === "devices" && devices != null && outside(devicesDraft, 1, 100);
  const invalid = $derived(!!topic?.rows.some(badRow));
  // Cloudflare plan (Worker only): what one request may do follows it.
  const cfOptions = $derived<{ value: CloudflarePlan; label: string }[]>([
    { value: "auto", label: t("admin.limit.cf_plan.auto") },
    { value: "free", label: t("admin.limit.cf_plan.free") },
    { value: "paid", label: t("admin.limit.cf_plan.paid") },
  ]);
  const cfInfo = $derived.by(() => {
    const plan = draft?.cloudflare_plan ?? "auto";
    if (plan !== "auto") return t(`admin.limit.cf_plan.info_${plan}`);
    const found = draft?.cloudflare?.detected;
    return found ? tf("admin.limit.cf_plan.info_found", { plan: t(`admin.limit.cf_plan.${found}`) }) : t("admin.limit.cf_plan.info_unchecked");
  });
  function digits(v: string): number {
    const n = Number.parseInt(v.replace(/\D/g, ""), 10);
    return Number.isFinite(n) ? n : 0;
  }
  function undoSettings() {
    draft = limits ? { ...limits } : null;
    devicesDraft = devices;
  }
  async function saveSettings() {
    if (invalid || busy) return;
    if (draft && limitsDirty) {
      const l = await act(() => adminCall<Limits>("PUT", "limits", draft));
      if (!l) return;
      limits = l;
      draft = { ...l };
    }
    if (devicesDirty) {
      const d = await act(() => adminCall<{ device_limit: number }>("PUT", "account-defaults", { device_limit: devicesDraft }));
      if (!d) return;
      devices = devicesDraft = d.device_limit;
      people = people.map((p) => (p.device_limit_set == null ? { ...p, device_limit: d.device_limit } : p));
    }
    topic = null;
    app.toast(t("admin.saved"));
  }
  /** Saves a few limits at once, without the dialog. */
  async function patchLimits(patch: Record<string, unknown>) {
    if (!limits) return;
    const l = await act(() => adminCall<Limits>("PUT", "limits", { ...limits, ...patch }), t("admin.saved"));
    if (l) { limits = l; draft = { ...l }; }
  }

  // ---- versions: which app release each update channel offers
  type Channel = "stable_app_version" | "latest_app_version";
  const pick = (ch: Channel | "min_app_version", version: string | null) => patchLimits({ [ch]: version ?? "" });
  const newestStable = $derived(releases.find((r) => !r.prerelease)?.version ?? null);
  const newest = $derived(releases[0]?.version ?? null);
  const CHANS: [Channel, string, string][] = [
    ["stable_app_version", "admin.versions.stable", "admin.versions.auto_stable"],
    ["latest_app_version", "admin.versions.latest", "admin.versions.auto_latest"],
  ];
  // Oldest version the server still accepts: typed, then confirmed.
  let minDraft = $state("");
  $effect(() => { minDraft = limits?.min_app_version ?? ""; });
  const minTyped = $derived(minDraft.trim().replace(/^v/i, ""));
  const minOk = $derived(!minTyped || /^\d+(\.\d+){0,2}([-+][a-z0-9.+-]*)?$/i.test(minTyped));
  function saveMin() {
    const v = minTyped;
    if (!minOk || v === (limits?.min_app_version ?? "")) return;
    if (!v) { void pick("min_app_version", null); return; }
    app.ask({
      title: tf("admin.versions.min.title", { v }), body: t("admin.versions.min.body"), ok: t("admin.save"), danger: true,
      run: () => void pick("min_app_version", v),
    });
  }
  const day = (iso?: string | null) => (iso ? new Date(iso).toLocaleDateString(getLang(), { dateStyle: "medium" }) : "");

  // ---- cache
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
    const s = Math.max(1, Math.ceil((expiresAt - nowTick) / 1000));
    if (s < 90) return tf("admin.blocks.left_s", { n: s });
    const m = Math.ceil(s / 60);
    if (m < 120) return tf("admin.blocks.left_m", { n: m });
    const h = Math.ceil(m / 60);
    return h <= 48 ? tf("admin.blocks.left_h", { n: h }) : tf("admin.blocks.left_d", { n: Math.ceil(h / 24) });
  }
  const liveBlocks = $derived(blocks.filter((b) => b.expires_at > nowTick));
  const personBlocks = (p: AdminAccountRow) => liveBlocks.filter((b) => b.user_id === p.id || b.handle === p.handle);
  const hasDeviceBan = (p: AdminAccountRow) => !p.banned && bans.some((b) => b.origin === p.id && b.kind !== "account");

  // ---- active jam rooms
  // Its own clock: the one of the app stands still while no song plays.
  let nowTick = $state(Date.now());
  $effect(() => {
    const id = setInterval(() => (nowTick = Date.now()), 1000);
    return () => clearInterval(id);
  });
  function fmtJamDur(createdAt: number, now: number): string {
    const mins = Math.floor(Math.max(0, now - createdAt) / 60_000);
    if (mins < 1) return t("admin.jams.dur_lt_min");
    if (mins < 60) return tf("admin.jams.dur_m", { m: mins });
    return tf("admin.jams.dur_hm", { h: Math.floor(mins / 60), m: mins % 60 });
  }
  // Rooms have no name here, only a number (oldest is 1) and their age.
  const rooms = $derived(jams.map((j, i) => ({ ...j, n: jams.length - i })));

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

{#snippet avatar(p: AdminAccountRow)}
  {@const avSrc = p.avatar ? imgUrls[p.avatar] : null}
  <span class="av" class:adm={p.admin && !avSrc} class:pic={!!avSrc}>
    {#if avSrc}
      <img src={avSrc} alt="" draggable="false" onerror={() => { if (p.avatar) imgUrls[p.avatar] = null; }} />
    {:else}
      {initial(p.handle)}
    {/if}
  </span>
{/snippet}

{#snippet person(p: AdminAccountRow)}
  {@const share = capBytes > 0 ? Math.min(1, p.sync_bytes / capBytes) : 0}
  {@const topBlock = personBlocks(p)[0]}
  <button class="prow" data-account={p.id} onclick={() => showPerson(p)}>
    {@render avatar(p)}
    <span class="who">
      <span class="person-name">
        <span class="hd trunc">@{p.handle}</span>
        {#if p.admin || p.banned || hasDeviceBan(p) || topBlock}
          <span class="statuses">
            {#if p.admin}<span class="badge">{t("admin.badge.admin")}</span>{/if}
            {#if p.banned}<span class="badge bad">{t("admin.badge.banned")}</span>{/if}
            {#if hasDeviceBan(p)}<span class="badge bad">{t("admin.badge.device_banned")}</span>{/if}
            {#if topBlock}<span class="badge" class:bad={topBlock.reason === "abuse_block" || topBlock.reason === "login_lockout"} class:warn={topBlock.reason === "rate_limited" || topBlock.reason === "youtube_limit"}>{blockLabel(topBlock.reason)}</span>{/if}
          </span>
        {/if}
      </span>
      <span class="sub trunc">{p.last_seen ? whenMs(p.last_seen, t, tf) : t("admin.people.never")} · {tf("admin.people.devices", { n: p.devices, max: p.device_limit })}</span>
    </span>
    {#if !app.compact}<span class="track"><span class="fill" class:full={share >= 0.9} style:width="{share * 100}%"></span></span>{/if}
    <span class="sz mono">{fmtBytes(p.sync_bytes)}</span>
    <span class="chev"><Icon name="chevron-right" size={14} color="var(--faint)" /></span>
  </button>
{/snippet}

{#snippet profile(p: AdminAccountRow)}
  {@const prev = neighbors[position - 1]}
  {@const next = position >= 0 ? neighbors[position + 1] : undefined}
  <div class="head">
    <div class="hr">
      {#if position >= 0}<span class="count mono">{position + 1} / {neighbors.length}</span>{/if}
      <IconButton name="chevron-left" label={t("tip.skip-back")} disabled={!prev} onclick={() => prev && showPerson(prev)} />
      <IconButton name="chevron-right" label={t("tip.skip-forward")} disabled={!next} onclick={() => next && showPerson(next)} />
    </div>
  </div>
  {@const banner = p.banner ? imgUrls[p.banner] : null}
  <div class="identity" class:covered={!!banner}>
    {#if banner}<img class="cover" src={banner} alt="" draggable="false" onerror={() => { if (p.banner) imgUrls[p.banner] = null; }} />{/if}
    {@render avatar(p)}
    <div class="who">
      <div class="name">
        <SectionTitle heading title={`@${p.handle}`}>
          <button class="profile-link" onclick={() => app.openProfilePage(p.handle)}>@{p.handle}</button>
        </SectionTitle>
        {#if detail?.private != null}<span class="badge">{t(detail.private ? "profile.badge.private" : "profile.public")}</span>{/if}
        {#if p.admin}<span class="badge">{t("admin.badge.admin")}</span>{/if}
        {#if p.banned}<span class="badge bad">{t("admin.badge.banned")}</span>{/if}
        {#if hasDeviceBan(p)}<span class="badge bad">{t("admin.badge.device_banned")}</span>{/if}
        {#each detail?.badges ?? [] as id (id)}
          {@const badge = badgeList?.find((b) => b.id === id)}
          {#if badge || !badgeList}
            <span class="badge awarded" style:--accent={badge?.color || "#62d9bc"}>
              {#if badge?.icon}<img src={badge.icon} alt="" draggable="false" />{:else}<Icon name="badge-check" size={13} color="currentColor" />{/if}
              <span class="trunc">{badgeLabel(id)}</span>
            </span>
          {/if}
        {/each}
      </div>
      <div class="meta">
        {#if p.created_at}<span>{tf("profile.joined", { date: new Date(p.created_at).toLocaleDateString(getLang(), { dateStyle: "medium" }) })}</span>{/if}
        <span>{p.last_seen ? tf("sp.mcp.sessions.last_used", { when: whenMs(p.last_seen, t, tf) }) : t("admin.people.never")}</span>
        {#if detail?.followers != null}<span>{detail.followers.toLocaleString(getLang())} {t("profile.followers")}</span>{/if}
      </div>
    </div>
  </div>
  {#if !detail}
    <Skeleton w="100%" h={92} radius={12} id="admin-d" />
  {:else}
    {@const may = !detail.admin || !!admin.me?.owner || p.handle === admin.me?.handle}
    {@const pBlocks = personBlocks(p)}
    {@const pGrace = personGrace(p)}
    {@const self = p.handle === admin.me?.handle}
    <div class="tiles profile-tiles">
      <Tile label={t("admin.tile.space")} value={capBytes ? Math.round(detail.used_bytes / capBytes * 100) + "%" : fmtBytes(detail.used_bytes)} sub={capBytes ? tf("account.storage.used", { used: (detail.used_bytes / 1e6).toLocaleString(getLang(), { maximumFractionDigits: 1 }), max: capBytes / 1e6 }) : null} ring={capBytes ? detail.used_bytes / capBytes : null} />
      <Tile label={t("admin.tile.devices")} value={String(detail.devices.length)} sub={tf("admin.tile.of", { n: detail.device_limit })} ring={detail.devices.length / detail.device_limit} delay={40} />
    </div>
    {#if pBlocks.length}
      <div class="card cbox">
        {#each pBlocks as blk (blk.id)}
          <div class="blk">
            <Icon name="circle-alert" size={14} color={blk.reason === "abuse_block" || blk.reason === "login_lockout" ? "var(--danger)" : "#e5a93b"} />
            <span class="badge sm" class:bad={blk.reason === "abuse_block" || blk.reason === "login_lockout"} class:warn={blk.reason === "rate_limited" || blk.reason === "youtube_limit"}>{blockLabel(blk.reason)}</span>
            <span class="dm">{fmtLeft(blk.expires_at)} · {blk.hits}×</span>
            {#if blk.clearable && may}<Button kind="text" onclick={() => clearBlock(blk.id)} disabled={busy}>{t("admin.blocks.clear")}</Button>{/if}
          </div>
        {/each}
      </div>
    {/if}
    <div class="profile-grid">
      <section class="sec">
        <SectionTitle icon="smartphone" title={t("sp.sub.devices")} />
        <div class="card cbox">
          {#each detail.devices as d (d.id)}
            <div class="dev">
              <Icon name={platformIconFor(d.platform, d.name)} size={18} color="var(--dim)" />
              <div class="who">
                <span class="dn">{d.name}</span>
                <span class="sub">{d.platform} · {whenMs(d.last_seen, t, tf)}</span>
              </div>
              {#if d.app_version}<span class="badge sm mono">v{d.app_version}</span>{/if}
              {#if may}
                <span class="devacts">
                  <IconButton name="log-out" size={15} box={32} label={t("admin.signout.ok")} disabled={busy} onclick={() => signOutDevice(p, d)} />
                  {#if !self}<IconButton name="ban" size={15} box={32} label={t("admin.ban.device")} disabled={busy} onclick={() => (ask = { mode: "ban", who: "device", handle: p.handle, device: d })} />{/if}
                </span>
              {/if}
            </div>
          {:else}
            <div class="na">{t("admin.people.no_devices")}</div>
          {/each}
        </div>
      </section>
      {#if may}
        <section class="sec">
          <SectionTitle icon="sliders-horizontal" title={t("nav.settings")} />
          <div class="card cbox">
            <div class="opt">
              <span class="lt"><span class="lname">{t("admin.people.limit")}</span><span class="linfo">{t("admin.person.devices.info")}</span></span>
              <span class="ctl">
                {#if detail.device_limit_set != null}<Button kind="text" onclick={() => setDevices(p, null)} disabled={busy}>{t("admin.people.default")}</Button>{/if}
                <IconButton name="minus" label={t("admin.people.fewer")} disabled={busy || detail.device_limit <= 1} onclick={() => setDevices(p, detail!.device_limit - 1)} />
                <span class="lv mono">{detail.device_limit}</span>
                <IconButton name="plus" label={t("admin.people.more")} disabled={busy || detail.device_limit >= 100} onclick={() => setDevices(p, detail!.device_limit + 1)} />
              </span>
            </div>
            <div class="opt">
              <span class="lt"><span class="lname">{t("admin.people.companion")}</span><span class="linfo">{t("admin.person.companion.info")}</span></span>
              <Tog on={!detail.companion_blocked} onchange={(v) => { if (!busy) void setCompanion(p, v); }} label={t("admin.people.companion")} />
            </div>
            {#if graces}
              <div class="opt">
                <span class="lt"><span class="lname">{t("admin.person.grace")}</span><span class="linfo">{pGrace ? fmtLeft(pGrace.expires_at) : t("admin.person.grace.info")}</span></span>
                {#if pGrace}
                  <Button onclick={() => endGrace(pGrace)} disabled={busy}>{t("admin.grace.end")}</Button>
                {:else}
                  <Button onclick={() => (ask = { mode: "grace", handle: p.handle })} disabled={busy}>{t("admin.grace.give")}</Button>
                {/if}
              </div>
            {/if}
            <div class="lim">
              <span class="lname badges-label">{t("admin.people.badges")}</span>
              {#each givenBadges as b (b)}
                <Chip on={(detail.badges ?? []).includes(b)} onclick={() => { if (!busy) void toggleBadge(p, b); }}>{badgeLabel(b)}</Chip>
              {/each}
            </div>
          </div>
        </section>
      {:else}
        <span class="note">{t("admin.people.other_admin")}</span>
      {/if}
    </div>
    {#if may}
      <section class="sec">
        <SectionTitle icon="user-round" title={t("sp.account")} />
        <div class="card cbox">
          <div class="opt">
            <span class="lt"><span class="lname">{t("admin.person.signout")}</span><span class="linfo">{t("admin.person.signout.info")}</span></span>
            <Button icon="log-out" onclick={() => signOut(p)} disabled={busy || !detail.devices.length}>{t("admin.signout.ok")}</Button>
          </div>
          {#if detail.avatar || detail.banner}
            <div class="opt">
              <span class="lt"><span class="lname">{t("admin.person.pictures")}</span><span class="linfo">{t("admin.person.pictures.info")}</span></span>
              <span class="ctl">
                {#if detail.avatar}<Button icon="rotate-ccw" onclick={() => resetProfile(p, { avatar: true })} disabled={busy}>{t("admin.profile.reset_avatar")}</Button>{/if}
                {#if detail.banner}<Button icon="rotate-ccw" onclick={() => resetProfile(p, { banner: true })} disabled={busy}>{t("admin.profile.reset_banner")}</Button>{/if}
              </span>
            </div>
          {/if}
          {#if detail.banned || hasDeviceBan(p) || !self}
            <div class="opt">
              <span class="lt"><span class="lname">{t("admin.person.ban")}</span><span class="linfo">{t(detail.banned ? "admin.person.banned.info" : "admin.person.ban.info")}</span></span>
              <span class="ctl">
                {#if detail.banned || hasDeviceBan(p)}<Button onclick={() => unban(p.handle)} disabled={busy}>{t("admin.unban")}</Button>{/if}
                {#if !detail.banned && !self}<Button kind="danger" icon="ban" onclick={() => (ask = { mode: "ban", who: "account", handle: p.handle })} disabled={busy}>{t("admin.ban.ok")}</Button>{/if}
              </span>
            </div>
          {/if}
        </div>
      </section>
    {/if}
    {@render ownerCard([
      [t(detail.admin ? "admin.owner.unrole" : "admin.owner.role"), `glyph accounts admin ${p.handle}${detail.admin ? " --off" : ""}`],
      [t("admin.owner.delete"), `glyph accounts delete ${p.handle} --dry-run`],
    ])}
  {/if}
{/snippet}

{#snippet ownerCard(commands: [string, string][])}
  {#if commands.length}
    <section class="sec">
      <SectionTitle icon="lock" title={t("admin.owner")} />
      <div class="card list">
        {#each commands as [label, cmd] (cmd)}
          <button class="cmd" onclick={() => copyCommand(cmd)}>
            <span class="lt"><span class="lname">{label}</span><span class="linfo mono">{cmd}</span></span>
            <Icon name="copy" size={15} color="var(--dim)" />
          </button>
        {/each}
      </div>
      <div class="note">{t("admin.owner.note")}</div>
    </section>
  {/if}
{/snippet}

{#snippet statusBody()}
  {#if notices.length}
    <div class="lines">
      {#each notices as n (n.text)}
        <div class="nrow">
          <Icon name={n.icon} size={17} color={n.bad ? "var(--danger)" : "#e5a93b"} />
          <span class="nt">{n.text}</span>
          {#if n.to}{@render more(t("admin.now.view"), n.to)}{/if}
        </div>
      {/each}
    </div>
  {/if}
  <div class="lines">
    {#if status}<div class="kv"><span>{t("admin.status.version")}</span><span class="mono">{status.server_version}</span></div>{/if}
    {#if stats && (!stats.companion_enabled || helper)}
      <div class="kv">
        <span>{t("admin.status.helper")}</span>
        <span class="st"><span class="dot" class:ok={stats.companion_enabled && !helperDown} class:bad={helperDown}></span>{t(!stats.companion_enabled ? "admin.status.off" : helperDown ? "admin.status.down" : "admin.status.ready")}</span>
      </div>
    {/if}
    {#each status?.providers ?? [] as p (p.id)}
      <div class="kv">
        <span>{p.name}</span>
        <span class="st"><span class="dot" class:ok={p.enabled && !p.skipped} class:warn={p.enabled && p.skipped}></span>{t(p.enabled ? (p.skipped ? "admin.status.paused" : "admin.status.ready") : p.needs_key ? "admin.status.no_key" : "admin.status.off")}</span>
      </div>
    {/each}
  </div>
  <div class="lines">
    <div class="kv"><span>{tf("admin.jams", { n: jams.length })}</span></div>
    {#each rooms as j (j.n)}
      <div class="kv"><span class="dimmed">{tf("admin.jams.room", { n: j.n })}</span><span>{fmtJamDur(j.created_at, nowTick)}</span></div>
    {/each}
  </div>
  {#if uptime}<div class="note">{uptime}</div>{/if}
{/snippet}

{#snippet spaceBody()}
  {#if st}
    <Donut size={128} slices={space} total={fmtBytes(used)} />
    <div class="caps">
      {#if st.audio_cap_bytes}<span>{tf("admin.space.songs_cap", { used: fmtBytes(st.audio_bytes), cap: fmtBytes(st.audio_cap_bytes) })}</span>{/if}
      {#if st.db_cap_bytes}<span>{tf("admin.space.db_cap", { used: fmtBytes(st.db_bytes), cap: fmtBytes(st.db_cap_bytes) })}</span>{/if}
    </div>
  {:else}
    <div class="na">{t("admin.space.unknown")}</div>
  {/if}
  <div class="krow">
    <h3 class="dh">{t("admin.people_space")}</h3>
    {#if perPerson.length}<ChartButton card={peopleSpaceCard} />{/if}
  </div>
  {#if perPerson.length}
    <Donut size={128} slices={perPerson} total={fmtBytes(personTotal)} />
  {:else}
    <div class="na">{t("admin.people_space.none")}</div>
  {/if}
{/snippet}

{#snippet chans()}
  <div class="chans">
    {#each CHANS as [ch, label, autoLabel] (ch)}
      {@const set = limits?.[ch]}
      {@const auto = ch === "stable_app_version" ? newestStable : newest}
      <div class="card chan">
        <span class="ct">
          <span class="cl"><Icon name={ch === "stable_app_version" ? "badge-check" : "sparkles"} size={16} color="var(--accent)" />{t(label)}</span>
          <span class="cv mono">{set ?? auto ?? t("admin.versions.none")}</span>
          <span class="cs">{set ? t("admin.versions.picked") : t(autoLabel)}</span>
        </span>
        {#if set}<Button kind="text" onclick={() => pick(ch, null)} disabled={busy}>{t("admin.versions.unpin")}</Button>{/if}
      </div>
    {/each}
    <div class="card chan">
      <span class="ct">
        <span class="cl"><Icon name="history" size={16} color="var(--accent)" />{t("admin.versions.min")}</span>
        <span class="minrow">
          <Field bind:value={minDraft} width={110} placeholder={t("admin.versions.every")} label={t("admin.versions.min")} onenter={saveMin} />
          {#if minTyped !== (limits?.min_app_version ?? "")}<Button kind="primary" disabled={busy || !minOk} onclick={saveMin}>{t("admin.save")}</Button>{/if}
        </span>
        <span class="cs">{t("admin.limit.min_version.info")}</span>
      </span>
    </div>
  </div>
{/snippet}

{#snippet badgesCard(list: AdminBadge[])}
  <section class="sec">
    <SectionTitle icon="badge-check" title={tf("admin.badges", { n: list.length })}>
      <IconButton name="plus" label={t("admin.badges.add")} disabled={busy} onclick={() => editBadge(null)} />
    </SectionTitle>
    <div class="list flat">
      {#each list as b (b.id)}
        {@const accent = b.color || (b.builtin ? "#88baff" : "#62d9bc")}
        <div class="brow">
          <button class="bpic" style:--badge={accent} disabled={busy} use:tip={t("admin.badges.icon")}
            aria-label={`${t("admin.badges.icon")} · ${badgeLabel(b.id)}`} onclick={() => pickBadgeImage(b, false)}>
            {#if b.icon}<img src={b.icon} alt="" draggable="false" />{:else}<Icon name="badge-check" size={19} color="currentColor" />{/if}
          </button>
          <button class="binfo" disabled={busy} onclick={() => editBadge(b)}>
            <span class="bn">{badgeLabel(b.id)}</span>
            <span class="bid mono">{b.id}{b.builtin ? ` · ${t("admin.badges.builtin")}` : ""}</span>
          </button>
          <button class="bpic frame" style:--badge="#b7a3ff" disabled={busy} use:tip={t("admin.badges.frame")}
            aria-label={`${t("admin.badges.frame")} · ${badgeLabel(b.id)}`} onclick={() => pickBadgeImage(b, true)}>
            {#if b.frame}<img src={b.frame} alt="" draggable="false" />{:else}<Icon name="circle" size={18} color="currentColor" />{/if}
          </button>
          <IconButton name="pencil" color="#88baff" label={t("admin.badges.edit")} disabled={busy} onclick={() => editBadge(b)} />
        </div>
      {/each}
    </div>
    <div class="note">{t("admin.badges.note")}</div>
  </section>
{/snippet}

{#snippet blocksCard()}
  <section class="sec">
    <SectionTitle icon="circle-alert" title={tf("admin.blocks", { n: liveBlocks.length })} />
    <div class="note">{t("admin.blocks.note")}</div>
    <div class="card cbox">
      {#each liveBlocks as b (b.id)}
        <div class="ban">
          <span class="lt">
            <span class="bl">{b.label}</span>
            <span class="bm">{fmtLeft(b.expires_at)} · {b.hits}×</span>
          </span>
          <span class="badge sm" class:bad={b.reason === "abuse_block" || b.reason === "login_lockout"} class:warn={b.reason === "rate_limited" || b.reason === "youtube_limit"}>{blockLabel(b.reason)}</span>
          {#if b.clearable}<Button kind="text" onclick={() => clearBlock(b.id)} disabled={busy}>{t("admin.blocks.clear")}</Button>{/if}
        </div>
      {:else}
        <div class="na">{t("admin.blocks.none")}</div>
      {/each}
    </div>
  </section>
{/snippet}

{#snippet bansCard()}
  <section class="sec">
    <SectionTitle icon="ban" title={tf("admin.bans", { n: banRows.length })}>
      <Button icon="plus" onclick={() => (ask = { mode: "ban", who: "ip" })} disabled={busy}>{t("admin.bans.add")}</Button>
    </SectionTitle>
    <div class="note">{t("admin.bans.note")}</div>
    <div class="card cbox">
      {#each banRows as row (row.key)}
        {@const b = row.ban}
        <div class="ban">
          <span class="lt">
            <span class="bl">{(b.kind === "account" ? b.label : b.label?.split(" / ")[0]) ?? (b.kind === "ip" ? b.value : `${b.kind} ${b.value.slice(0, 12)}`)}</span>
            <span class="bm">{#if row.extra > 0}{tf("admin.bans.devices", { n: row.extra })} · {/if}{b.expires_at ? tf("admin.bans.until", { d: new Date(b.expires_at).toLocaleDateString() }) : t("admin.bans.forever")}{#if b.reason}{" · "}{b.reason}{/if}</span>
          </span>
          <Button kind="text" onclick={() => unban(row.target)} disabled={busy}>{t("admin.unban")}</Button>
        </div>
      {:else}
        <div class="na">{t("admin.bans.none")}</div>
      {/each}
    </div>
  </section>
{/snippet}

{#snippet gracesCard(list: Grace[])}
  <section class="sec">
    <SectionTitle icon="hourglass" title={tf("admin.grace", { n: list.length })}>
      <Button icon="plus" onclick={() => (ask = { mode: "grace" })} disabled={busy}>{t("admin.grace.add")}</Button>
    </SectionTitle>
    <div class="note">{t("admin.grace.note")}</div>
    <div class="card cbox">
      {#each list as g (g.id)}
        <div class="ban">
          <span class="lt">
            <span class="bl">{g.label ?? g.value}</span>
            <span class="bm">{fmtLeft(g.expires_at)}{#if g.note}{" · "}{g.note}{/if}</span>
          </span>
          <Button kind="text" onclick={() => endGrace(g)} disabled={busy}>{t("admin.grace.end")}</Button>
        </div>
      {:else}
        <div class="na">{t("admin.grace.none")}</div>
      {/each}
    </div>
  </section>
{/snippet}

{#snippet line(label: string, info: string, wrong: string | null, control: Snippet)}
  <div class="set">
    <div class="sl">
      <span class="sn">{label}</span>
      <span class="linfo" class:wrong={!!wrong}>{wrong ?? info}</span>
    </div>
    {@render control()}
  </div>
{/snippet}

{#snippet numberLine(label: string, value: number, min: number, max: number, set: (n: number) => void)}
  <!-- "Song cache (GB)": the unit goes next to the number. -->
  {@const parts = /^(.*) \(([^()]+)\)$/.exec(t(label))}
  {#snippet control()}
    <span class="sv">
      {#if parts}<span class="su">{parts[2]}</span>{/if}
      <Field value={String(value)} width={84} oninput={(v) => set(digits(v))} label={t(label)} onenter={saveSettings} />
    </span>
  {/snippet}
  {@render line(parts?.[1] ?? t(label), t(`${label}.info`),
    outside(value, min, max) ? tf("admin.limit.range", { min: min.toLocaleString(getLang()), max: max.toLocaleString(getLang()) }) : null, control)}
{/snippet}

{#snippet settingLine(row: SettingRow)}
  {#if draft}
    {#if "flag" in row}
      {@const label = `admin.limit.${row.text}`}
      {#snippet control()}<Tog on={draft![row.flag]} onchange={(v) => (draft![row.flag] = v)} label={t(label)} />{/snippet}
      {@render line(t(label), t(`${label}.info`), null, control)}
    {:else if "num" in row}
      {@render numberLine(`admin.limit.${row.text}`, draft[row.num], row.min, row.max, (n) => (draft![row.num] = n))}
    {:else if row.special === "devices"}
      {#if devicesDraft != null}{@render numberLine("admin.limit.devices", devicesDraft, 1, 100, (n) => (devicesDraft = n))}{/if}
    {:else if draft.cloudflare}
      {#snippet control()}<Segmented value={draft!.cloudflare_plan ?? "auto"} options={cfOptions} onpick={(v) => (draft!.cloudflare_plan = v)} />{/snippet}
      {@render line(t("admin.limit.cf_plan"), cfInfo, null, control)}
    {/if}
  {/if}
{/snippet}

{#snippet topicRow(g: Group)}
  <button class="trow" onclick={() => openTopic(g)}>
    <span class="sq" style:background={g.color}><Icon name={g.icon} size={17} color="#fff" /></span>
    <span class="tn">{t(g.title)}</span>
    <span class="ts trunc">{summary(g.id)}</span>
    <Icon name="chevron-right" size={16} color="var(--faint)" />
  </button>
{/snippet}

<div class="pg" class:home={!sub && !selected}>
  {#if !app.compact || !selected}
    {#if !app.compact && !selected}
      <div class="head">
        <div class="name">
          <SectionTitle heading title={t(ADMIN_TITLES[sub])} />
          {#if admin.me}<span class="badge">{admin.me.owner ? t("admin.role.owner") : tf("admin.role.admin", { handle: admin.me.handle ?? "" })}</span>{/if}
        </div>
        <IconButton name="refresh-cw" label={t("admin.refresh")} onclick={() => { if (!admin.on && app.account?.handle) admin.refresh(app.account.handle); else admin.reload++; }} disabled={loading} />
      </div>
    {/if}
    {#if admin.on}
      <nav class="tabs" bind:this={tabs} use:fadeEdges={{ axis: "x", active: app.compact }} aria-label={t("admin.title")}>
        {#each sectionOptions as o (o.value)}
          <button class="tab" aria-current={o.value === sub ? "page" : undefined} onclick={() => go(o.value)}>{o.label}</button>
        {/each}
      </nav>
    {/if}
  {/if}

  {#if !admin.on && (admin.pending || app.backendState.kind === "connecting")}
    <div class="tiles">{#each [0, 1, 2, 3] as i (i)}<div class="sk"><Skeleton w="100%" h={92} radius={12} id="admin-{i}" /></div>{/each}</div>
  {:else if !admin.on}
    <EmptyState icon="server" title={t("admin.err.not_admin")} sub={t("admin.err.not_admin.sub")} />
  {:else if error && !stats}
    <ErrorCard title={t("admin.err.title")} body={words(error)} detail={error} onretry={() => load()} />
  {:else if loading && !stats}
    <div class="tiles">{#each [0, 1, 2, 3] as i (i)}<div class="sk"><Skeleton w="100%" h={92} radius={12} id="admin-{i}" /></div>{/each}</div>
    <div class="two">{#each [0, 1] as i (i)}<div class="sk"><Skeleton w="100%" h={200} radius={12} id="admin-r{i}" /></div>{/each}</div>
  {:else if stats && selected}
    {@render profile(selected)}
  {:else if stats && sub === "people"}
    <!-- ---- all people -->
    <section class="sec">
      <div class="find">
        <Field bind:value={query} placeholder={t("admin.people.search")} icon="search" width="100%" height={40} mono={false} />
        <FilterButton value={peopleSort} options={PEOPLE_SORTS} onpick={(v) => (peopleSort = v)} title={t("admin.sort.title")} />
      </div>
      <div class="chips">
        {#each PEOPLE_FILTERS as f (f.value)}
          <Chip on={peopleFilter === f.value} onclick={() => (peopleFilter = f.value)}>{t(`admin.filter.${f.value}`)}<span class="cn">{f.n}</span></Chip>
        {/each}
      </div>
      <div class="list flat">
        {#each visible as p (p.id)}
          {@render person(p)}
        {:else}
          <div class="na pad">{query ? t("admin.people.no_match") : peopleFilter !== "all" ? t("admin.filter.none") : t("admin.people.none")}</div>
        {/each}
      </div>
      {#if visible.length < shown.length}
        <div class="showmore"><Button onclick={() => pages++}>{tf("admin.people.show_more", { n: Math.min(PAGE, shown.length - visible.length) })}</Button></div>
      {/if}
    </section>
  {:else if stats && sub === "access"}
    <!-- ---- automatic limits, bans, exceptions -->
    <div class="two access">
      {@render blocksCard()}
      {@render bansCard()}
      {#if graces}{@render gracesCard(liveGraces)}{/if}
    </div>
  {:else if stats && sub === "badges"}
    {#if badgeList}{@render badgesCard(badgeList)}{/if}
  {:else if stats && sub === "messages"}
    {#if kept}<Messages bind:kept {busy} {act} />{/if}
  {:else if stats && sub === "settings"}
    <!-- ---- all settings -->
    {#if limits}
      <div class="topics">
        {#each GROUPS as g (g.id)}{@render topicRow(g)}{/each}
        <div class="trow plain">
          <span class="sq" style:background="#9085e9"><Icon name="bot" size={17} color="#fff" /></span>
          <span class="tn">{t("admin.limit.mcp")}<span class="linfo">{t("admin.limit.mcp.info")}</span></span>
          <Tog on={limits.mcp_relay} onchange={(v) => { if (!busy) void patchLimits({ mcp_relay: v }); }} label={t("admin.limit.mcp")} />
        </div>
        {@render topicRow(MORE)}
      </div>
    {/if}
  {:else if stats && sub === "versions"}
    <!-- ---- version manager -->
    <section class="sec">
      {@render chans()}
      <div class="note">{t("admin.versions.note")}</div>
    </section>
    <section class="sec">
      <SectionTitle icon="list-music" title={t("sp.link.releases")}>
        <FilterButton value={relFilter} options={REL_FILTERS} onpick={(v) => (relFilter = v)} />
      </SectionTitle>
      <div class="list flat">
        {#each shownReleases as r (r.version)}
          {@const isStable = (limits?.stable_app_version ?? newestStable) === r.version}
          {@const isLatest = (limits?.latest_app_version ?? newest) === r.version}
          <div class="rel" class:current={isStable || isLatest}>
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
                <Icon name="badge-check" size={13} color={isStable ? "currentColor" : "var(--dim)"} />{t("admin.versions.stable")}
              </button>
              <button class="pill" class:on={isLatest} disabled={busy} aria-pressed={isLatest} onclick={() => pick("latest_app_version", isLatest && limits?.latest_app_version ? null : r.version)}>
                <Icon name="sparkles" size={13} color={isLatest ? "currentColor" : "var(--dim)"} />{t("admin.versions.latest")}
              </button>
            </span>
          </div>
        {:else}
          <div class="na pad">{releases.length ? t("admin.filter.none") : t("admin.versions.none")}</div>
        {/each}
      </div>
    </section>
  {:else if stats}
    <!-- ---- overview -->
    <div class="bento">
      <section class="k hero">
        <div class="htop">
          <div>
            <div class="big">{heroValue}</div>
            <div class="klabel">{heroLabel}{#if growth > 0}{" · "}{t("admin.history")}: +{fmtMetric(growth)}{/if}</div>
          </div>
          <div class="hacts">
            <Segmented value={metric} options={metricOptions} onpick={(v) => (metric = v)} />
            {#if series.values.length > 1}<ChartButton card={historyCard} />{/if}
          </div>
        </div>
        {#if series.values.length > 1}
          <Trend bare height={170} days={series.days} values={series.values} fmt={fmtMetric} />
        {:else}
          <div class="na soon">{t("admin.history.soon")}</div>
        {/if}
      </section>
      <button class="k pinkk" onclick={() => { peopleFilter = "today"; go("people"); }}>
        <span class="klabel">{t("admin.tile.active")}</span>
        <span class="mid">{acc?.active_1d ?? 0}</span>
        <span class="ksub">{tf("admin.tile.active_sub", { w: acc?.active_7d ?? 0, m: acc?.active_30d ?? 0 })}</span>
      </button>
      <div class="k">
        <span class="klabel">{t("admin.tile.devices")}</span>
        <span class="mid">{acc?.devices ?? 0}</span>
        {#if stats.guests_1d != null}<span class="ksub">{t("admin.tile.guests")}: ≈ {stats.guests_1d.toLocaleString(getLang())}</span>{/if}
      </div>
      <button class="k w2" onclick={() => (info = "space")}>
        <span class="krow"><span class="klabel">{t("admin.tile.space")}</span><span class="kv2">{st ? fmtBytes(used) : "?"}{#if spaceCap}{" / "}{fmtBytes(spaceCap)}{/if}</span></span>
        {#if spaceCap}<span class="kbar"><i class:full={used >= spaceCap * FULL} style:width="{Math.min(100, (used / spaceCap) * 100)}%"></i></span>{/if}
      </button>
      {#if stays.length}
        <button class="k w4" onclick={() => (info = "stay")}>
          <span class="krow"><span class="klabel">{t("admin.stay")}</span><Icon name="chevron-right" size={16} color="var(--faint)" /></span>
          <span class="stays">
            {#each stays as { label, s } (s.days)}
              {@const share = stayShare(s)}
              <span class="stay">
                <span class="spct" class:none={share == null}>{share == null ? t("admin.stay.soon") : `${Math.round(share * 100)}%`}</span>
                <span class="kbar"><i style:width="{(share ?? 0) * 100}%"></i></span>
                <span class="ksub sfoot"><span>{label}</span>{#if share != null}<span>{tf("admin.stay.of", { n: s.stayed, m: s.of })}</span>{/if}</span>
              </span>
            {/each}
          </span>
        </button>
      {/if}
      <button class="k w2 krow" onclick={() => { peopleFilter = "all"; go("people"); }}>
        <span class="faces">{#each recent as p (p.id)}{@render avatar(p)}{/each}</span>
        <span class="kv2">{tf("admin.people.all", { n: total })}</span>
      </button>
      <button class="k w2 krow" onclick={() => (info = "status")}>
        <span class="now"><span class="dot" class:ok={!notices.length} class:warn={notices.length && !notices.some((n) => n.bad)} class:bad={notices.some((n) => n.bad)}></span>
          <span class="nt">{notices[0]?.text ?? t("admin.now.ok")}</span></span>
        {#if notices.length > 1}<span class="badge">{notices.length}</span>{/if}
        <Icon name="chevron-right" size={16} color="var(--faint)" />
      </button>
    </div>
  {/if}
</div>

{#if info}
  <DetailDialog title={t(info === "space" ? "admin.space.title" : info === "stay" ? "admin.stay" : "admin.status")} close={() => (info = null)}>
    {#snippet actions()}
      {#if (info === "space" && st) || info === "stay"}
        <ChartButton box={app.compact ? 44 : 34} card={() => (info === "space" ? spaceCard() : stayView?.stepsCard())} />
      {/if}
    {/snippet}
    <div class="dbody">{#if info === "space"}{@render spaceBody()}{:else if info === "stay"}<StayDetails bind:this={stayView} {people} now={loadedAt} />{:else}{@render statusBody()}{/if}</div>
  </DetailDialog>
{/if}

{#if topic}
  <DetailDialog title={t(topic.title)} close={() => openTopic(null)}>
    {#snippet leading()}<span class="sq" style:background={topic?.color}><Icon name={topic?.icon ?? "settings"} size={17} color="#fff" /></span>{/snippet}
    <div class="dbody">
      <div class="lines">
        {#each topic.rows as row, i (i)}{@render settingLine(row)}{/each}
        {#if topic.id === "more"}
          {#snippet clear()}<Button onclick={clearCache} disabled={busy}>{t("admin.cache.clear")}</Button>{/snippet}
          {@render line(t("admin.cache"), t("admin.cache.clear.body"), null, clear)}
        {/if}
      </div>
      {#if topic.id === "more"}{@render ownerCard(ownerCommands)}{/if}
    </div>
    {#if topic.id !== "more" || draft?.cloudflare}
      <div class="bfoot">
        <span class="sp"></span>
        <Button kind="text" onclick={() => openTopic(null)}>{t("common.cancel")}</Button>
        <Button kind="primary" disabled={busy || invalid || !(limitsDirty || devicesDirty)} onclick={saveSettings}>{t("admin.save")}</Button>
      </div>
    {/if}
  </DetailDialog>
{/if}

{#if badgeEdit}
  {@const edit = badgeEdit}
  {@const current = edit.isNew ? null : badgeList?.find((b) => b.id === edit.id) ?? null}
  {@const accent = /^#[0-9a-f]{6}$/i.test(edit.color) ? edit.color : (current?.builtin ? "#88baff" : "#62d9bc")}
  <DetailDialog title={edit.isNew ? t("admin.badges.add") : badgeLabel(edit.id)} close={() => (badgeEdit = null)}>
    {#snippet leading()}
      <span class="bpic still" style:--badge={accent}>
        {#if current?.icon}<img src={current.icon} alt="" draggable="false" />{:else}<Icon name="badge-check" size={19} color="currentColor" />{/if}
      </span>
    {/snippet}
    <div class="bmodal">
      <div class="lim"><span class="ll">{t("admin.badges.id")}</span><Field bind:value={badgeEdit.id} placeholder="dj" disabled={!edit.isNew} width={220} /></div>
      <div class="lim"><span class="ll">{t("admin.badges.name")} (English)</span><Field bind:value={badgeEdit.en} width={220} mono={false} /></div>
      <div class="lim"><span class="ll">{t("admin.badges.name")} (Deutsch)</span><Field bind:value={badgeEdit.de} width={220} mono={false} /></div>
      <div class="lim"><span class="ll">{t("admin.badges.desc")}</span><Field bind:value={badgeEdit.desc} width={220} mono={false} /></div>
      <div class="lim"><span class="ll">{t("admin.badges.color")}</span><input class="swatch" aria-label={t("admin.badges.color")} type="color" value={/^#[0-9a-f]{6}$/i.test(edit.color) ? edit.color : "#b7a3ff"} oninput={(e) => { edit.color = e.currentTarget.value; }} /><Field bind:value={badgeEdit.color} placeholder="#f472b6" width={220} /></div>
      {#if current}
        <div class="lim">
          <span class="ll">{t("admin.badges.picture")}</span>
          {#if current.icon}<IconButton name="x" label={t("admin.badges.icon.remove")} disabled={busy} onclick={() => setBadgeImage(current, false, null)} />{/if}
          <Button disabled={busy} icon="image" onclick={() => pickBadgeImage(current, false)}>{t("admin.badges.icon")}</Button>
        </div>
        <div class="lim">
          <span class="ll">{t("admin.badges.frame.label")}</span>
          {#if current.frame}<IconButton name="x" label={t("admin.badges.frame.remove")} disabled={busy} onclick={() => setBadgeImage(current, true, null)} />{/if}
          <Button disabled={busy} icon="circle" onclick={() => pickBadgeImage(current, true)}>{t("admin.badges.frame")}</Button>
        </div>
      {/if}
    </div>
    <div class="bfoot">
      {#if current && !current.builtin}<Button kind="danger" icon="trash-2" disabled={busy} onclick={() => deleteBadge(current)}>{t("admin.badges.delete")}</Button>{/if}
      <span class="sp"></span>
      <Button kind="text" onclick={() => (badgeEdit = null)}>{t("common.cancel")}</Button>
      <Button kind="primary" disabled={busy || !edit.id.trim() || (edit.isNew && !edit.en.trim())} onclick={() => void saveBadge()}>{t("common.save")}</Button>
    </div>
  </DetailDialog>
{/if}

{#if ask}
  <AccessDialog {ask} {busy} close={() => (ask = null)} ban={saveBan} grace={saveGrace} />
{/if}

{#if frameDraft}
  {@const draft = frameDraft}
  <BadgeFrame image={draft.image} {busy} cancel={() => (frameDraft = null)} save={(png) => void setBadgeImage(draft.badge, true, png)} />
{/if}

<style>
  /* Like a playlist: a wash of colour at the top that runs out to nothing
     (same steps as ListView's hero), everything below lies on the page. */
  .pg { --card: rgba(255, 255, 255, .045); --faint: var(--dim); display: flex; flex-direction: column; gap: 18px; container-type: inline-size; margin: -12px calc(-1 * var(--page-x)) 0; padding: 20px var(--page-x) 0; border-radius: 14px 14px 0 0; background: linear-gradient(180deg, rgba(78, 110, 235, .34) 0%, rgba(78, 110, 235, .12) 58%, rgba(78, 110, 235, 0) 100%) 0 0 / 100% 300px no-repeat; }
  /* The overview's cards stand on the page itself, solid. */
  .pg.home { --card: #141416; background: none; }
  :global(html.compact) .pg { margin: 0; padding: 0; background: none; border-radius: 0; }
  .bento { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 14px; }
  .k { position: relative; min-width: 0; padding: 20px 22px; border-radius: 22px; background: var(--card); display: flex; flex-direction: column; text-align: left; color: var(--text); overflow: hidden; animation: rise-in .3s var(--ease) both; transition: background-color .15s ease-out; }
  button.k:hover { background: #1b1b1e; }
  button.k:focus-visible, .trow:focus-visible, .tab:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .hero { grid-column: span 2; grid-row: span 2; min-height: 326px; padding: 0; justify-content: space-between; }
  .htop { display: flex; flex-wrap: wrap; align-items: flex-start; justify-content: space-between; gap: 12px; padding: 22px 22px 0 26px; }
  .hacts { display: flex; align-items: center; gap: 6px; }
  .big { font-size: calc(58px * var(--k)); font-weight: 800; line-height: 1.05; letter-spacing: -.03em; }
  .mid { margin-top: auto; padding-top: 26px; font-size: calc(46px * var(--k)); font-weight: 800; line-height: 1.1; letter-spacing: -.03em; }
  .klabel { font-size: var(--md); font-weight: 500; color: var(--dim); }
  .ksub { font-size: var(--xs); color: var(--dim); }
  .pinkk, button.pinkk:hover { background: var(--accent); }
  .pinkk, .pinkk .klabel, .pinkk .ksub { color: #000; }
  button.pinkk:hover { filter: brightness(1.07); }
  .w2 { grid-column: span 2; }
  .w4 { grid-column: 1 / -1; }
  .stays { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 28px; margin-top: 14px; }
  .stay { min-width: 0; display: flex; flex-direction: column; }
  .sfoot { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 0 8px; }
  :global(html.compact) .sfoot { flex-direction: column; }
  .stay .kbar { margin: 10px 0 9px; height: 8px; }
  .spct { min-height: calc(40px * var(--k)); display: flex; align-items: flex-end; font-size: calc(34px * var(--k)); font-weight: 800; line-height: 1.1; letter-spacing: -.02em; }
  .spct.none { font-size: var(--md); font-weight: 600; letter-spacing: 0; color: var(--dim); }
  :global(html.compact) .stays { gap: 14px; }
  :global(html.compact) .spct { font-size: calc(26px * var(--k)); }
  :global(html.compact) .spct.none { font-size: var(--sm); }
  .krow { display: flex; flex-direction: row; align-items: center; justify-content: space-between; gap: 12px; }
  .kv2 { font-size: var(--md); font-weight: 600; }
  .k:has(.kbar) { justify-content: center; }
  .find { display: flex; align-items: center; gap: 8px; }
  .find > :global(.box) { flex: 1; }
  .kbar { margin-top: 20px; height: 10px; border-radius: 5px; background: rgba(255, 255, 255, .09); overflow: hidden; }
  .kbar i { display: block; height: 100%; border-radius: 5px; background: var(--accent); transform-origin: left; animation: fillin .45s var(--ease) both; }
  .kbar i.full { background: var(--danger); }
  .faces { display: flex; }
  .faces .av { position: relative; width: 42px; height: 42px; font-size: var(--md); background: #2a2a2e; box-shadow: 0 0 0 3px var(--card); }
  .faces .av.adm { background: var(--accent); }
  .faces .av + .av, .faces :global(.av + .av) { margin-left: -9px; }
  .soon { padding: 0 26px 26px; }
  @container (max-width: 760px) {
    .bento { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
  }
  :global(html.compact) .k:not(.hero) { padding: 16px 18px; }
  :global(html.compact) .htop { padding: 18px 16px 0 18px; }
  :global(html.compact) .hero { min-height: 290px; }
  :global(html.compact) .faces .av { width: 36px; height: 36px; }
  .topics { display: flex; flex-direction: column; padding: 4px 18px; border-radius: 16px; background: rgba(255, 255, 255, .045); animation: rise-in .3s var(--ease) both; }
  .trow { display: flex; align-items: center; gap: 15px; min-height: 60px; padding: 8px 0; border-radius: 8px; text-align: left; color: var(--text); }
  .trow + .trow { border-top: 1px solid rgba(255, 255, 255, .06); border-radius: 0; }
  button.trow:hover .ts { color: var(--text); }
  .sq { flex: none; width: 32px; height: 32px; border-radius: 8px; display: grid; place-items: center; }
  .tn { flex: 1; min-width: 0; display: flex; flex-direction: column; font-size: calc(15.5px * var(--k)); font-weight: 500; }
  .ts { max-width: 55%; font-size: var(--md); color: var(--dim); transition: color .12s; }
  .tab { flex: none; height: 36px; padding: 0 16px; border-radius: 9px; background: rgba(255, 255, 255, .08); font-size: var(--md); font-weight: 500; color: var(--text); white-space: nowrap; transition: background-color .15s ease-out, color .15s ease-out; }
  .tab:hover { background: rgba(255, 255, 255, .14); }
  .tab[aria-current] { background: var(--text); color: rgb(var(--ink-inv)); font-weight: 600; }
  .dbody { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 0 20px 20px; display: flex; flex-direction: column; gap: 16px; --card: rgba(255, 255, 255, .05); }
  .dbody:has(+ .bfoot) { padding-bottom: 0; }
  .dh { margin: 6px 0 0; font-size: var(--md); font-weight: 600; }
  .lines { padding: 2px 14px; border-radius: 12px; background: rgba(255, 255, 255, .045); }
  .lines > :global(* + *) { border-top: 1px solid rgba(255, 255, 255, .06); }
  .lines .kv { align-items: center; min-height: 40px; color: var(--text); }
  .dimmed { color: var(--dim); }
  .tiles :global(.tile) { padding: 11px 14px; gap: 3px; }
  .tiles :global(.v) { font-size: calc(23px * var(--k)); }
  .tiles :global(.ring) { width: 28px; height: 28px; }
  .prow:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .tabs { min-width: 0; display: flex; flex-wrap: wrap; gap: 8px; }
  :global(html.compact) .tabs { flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none; overscroll-behavior-x: contain; margin-inline: -16px; padding-inline: 16px; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chips :global(.chip:not(.on)), .lim :global(.chip:not(.on)) { background: #202024; }
  .cn { margin-left: 6px; opacity: .55; }
  :global(html.compact) .chips { flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none; margin-inline: calc(16px * -1); padding-inline: 16px; }
  .showmore { display: flex; justify-content: center; }
  .now { min-width: 0; display: flex; align-items: center; gap: 12px; font-size: var(--md); font-weight: 600; }
  .nrow { display: flex; align-items: center; gap: 11px; min-height: 40px; font-size: var(--sm); }
  .nt { flex: 1; min-width: 0; color: var(--text); overflow-wrap: anywhere; }
  .st { display: inline-flex; align-items: center; gap: 8px; color: var(--text); }
  .dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: rgba(255, 255, 255, .22); }
  .dot.ok { background: #3fbf7f; }
  .dot.warn { background: #e5a93b; }
  .dot.bad { background: var(--danger); }
  .opt { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; min-height: 38px; }
  .opt > .lt { flex: 1 1 170px; }
  .ctl { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .devacts { flex: none; display: inline-flex; }
  .cmd { width: 100%; display: flex; align-items: center; gap: 12px; min-height: 48px; padding: 6px 10px; border-radius: 8px; text-align: left; transition: background-color .12s ease-out; }
  .cmd:hover { background: rgba(var(--ink), .05); }
  .cmd:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .linfo.mono { overflow-wrap: anywhere; }
  .minrow { display: flex; align-items: center; gap: 8px; }
  .count { color: var(--dim); font-size: var(--xs); white-space: nowrap; }
  .head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; }
  .hr { max-width: 100%; display: flex; align-items: center; gap: 8px; margin-left: auto; }
  .tiles { display: flex; flex-wrap: wrap; gap: 10px; }
  .sk { flex: 1; min-width: 150px; }
  :global(html.compact) .tiles :global(.tile) { min-width: calc(50% - 5px); }
  .two { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(360px, 100%), 1fr)); gap: 16px 12px; }
  .two > *, .sec { min-width: 0; }
  .access :global(.row) { min-height: 32px; }
  .set { display: flex; align-items: center; justify-content: space-between; gap: 16px; min-height: 52px; padding: 7px 0; }
  .sl { flex: 1; min-width: 0; }
  .sn { display: flex; align-items: center; gap: 6px; font-size: var(--md); color: var(--text); overflow-wrap: anywhere; }
  .linfo.wrong { color: var(--danger); }
  .sv { flex: none; display: flex; align-items: center; gap: 8px; }
  .su { font-size: var(--sm); color: var(--dim); white-space: nowrap; }
  @container (max-width: 490px) {
    .prow .track { display: none; }
    .prow .sub { white-space: normal; }
  }
  :global(html.compact) .two { grid-template-columns: minmax(0, 1fr); }
  .card { background: var(--card); border-radius: 16px; }
  .cbox { padding: 12px 14px; display: flex; flex-direction: column; gap: 10px; animation: rise-in .3s var(--ease) both; }
  .sec { display: flex; flex-direction: column; gap: 8px; }
  .more-link { display: inline-flex; align-items: center; gap: 4px; height: 28px; padding: 0 6px 0 10px; border-radius: 8px; font-size: var(--sm); color: var(--dim); transition: background-color .12s ease-out, color .12s; }
  .more-link:hover { background: rgba(255, 255, 255, .06); color: var(--text); }
  .caps { display: flex; flex-wrap: wrap; gap: 6px 16px; font-size: var(--xs); color: var(--faint); }
  .na { font-size: var(--sm); color: var(--faint); }
  .na.pad { padding: 14px 10px; }
  .list { display: flex; flex-direction: column; gap: 1px; padding: 5px; }
  /* Rows line up with the page, their hover reaches a little past it. */
  .list.flat { padding: 0; margin-inline: -8px; }
  .identity { display: flex; align-items: center; gap: 18px; min-width: 0; }
  .covered { position: relative; isolation: isolate; overflow: hidden; border-radius: 12px; background: var(--bg); padding: 16px 18px; }
  .cover { position: absolute; inset: 0; z-index: -1; width: 100%; height: 100%; object-fit: cover; mask-image: linear-gradient(100deg, transparent, #0002 45%, #000); }
  .identity .av { width: 68px; height: 68px; font-size: var(--lg); }
  .name, .meta { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 12px; overflow-wrap: anywhere; }
  .profile-link { font: inherit; color: inherit; overflow-wrap: anywhere; text-align: start; }
  .profile-link:hover, .profile-link:focus-visible { text-decoration: underline; text-underline-offset: .15em; }
  .meta { margin-top: 4px; color: var(--dim); font-size: var(--sm); }
  .profile-tiles :global(.v) { overflow-wrap: anywhere; }
  .profile-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(310px, 100%), 1fr)); gap: 18px; }
  .profile-grid .sec { min-width: 0; }
  :global(html.compact) .identity { gap: 12px; }
  :global(html.compact) .covered { padding: 16px; }
  :global(html.compact) .cover { opacity: .46; }
  :global(html.compact) .identity .av { width: 48px; height: 48px; }
  :global(html.compact) .profile-tiles :global(.tile) { padding: 12px; }
  :global(html.compact) .profile-tiles :global(.v) { font-size: var(--lg); }
  :global(html.compact) .profile-tiles :global(.ring) { width: 24px; height: 24px; }
  .person-name, .statuses { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 7px; min-width: 0; }
  .person-name .hd { max-width: 100%; }
  .statuses .badge { max-width: 100%; height: auto; min-height: 20px; white-space: normal; overflow-wrap: anywhere; }
  .prow { width: 100%; display: flex; align-items: center; gap: 12px; min-height: 48px; padding: 5px 8px; border-radius: 8px; text-align: left; transition: background-color .12s ease-out; }
  .prow:hover { background: rgba(var(--ink), .05); }
  .av { flex: none; width: 32px; height: 32px; border-radius: 50%; background: rgba(255, 255, 255, .08); display: grid; place-items: center; font-size: var(--sm); font-weight: 600; color: var(--dim); overflow: hidden; }
  .av.adm { background: var(--accent); color: #000; }
  .av.pic { background: rgba(255, 255, 255, .06); }
  .av img { width: 100%; height: 100%; object-fit: cover; display: block; animation: fade-in .25s var(--ease) both; }
  .who { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .hd { font-size: var(--md); font-weight: 500; color: var(--text); }
  .sub { font-size: var(--xs); color: var(--faint); }
  .badge { flex: none; height: 20px; padding: 0 8px; border-radius: 10px; background: rgba(255, 255, 255, .08); font-size: calc(11px * var(--k)); font-weight: 600; color: var(--dim); display: inline-flex; align-items: center; white-space: nowrap; }
  .badge.sm { height: 18px; padding: 0 7px; font-size: calc(10.5px * var(--k)); }
  .badge.awarded { max-width: 100%; gap: 5px; background: color-mix(in srgb, var(--accent) 18%, transparent); color: color-mix(in srgb, var(--accent) 70%, white); }
  .awarded img { width: 14px; height: 14px; object-fit: contain; }
  .badge.bad { color: var(--danger); }
  .badge.warn { color: #e5a93b; }
  .blk { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: var(--sm); min-width: 0; }
  .track { flex: none; width: min(22%, 160px); height: 4px; border-radius: 2px; background: rgba(255, 255, 255, .07); overflow: hidden; }
  .fill { display: block; height: 100%; border-radius: 2px; background: var(--accent); transform-origin: left; animation: fillin .35s var(--ease) both; }
  .fill.full { background: var(--danger); }
  @keyframes fillin { from { transform: scaleX(0); } to { transform: scaleX(1); } }
  .chev { flex: none; display: grid; transition: transform .2s var(--ease); }
  .sz { flex: none; width: 64px; text-align: right; font-size: var(--sm); color: var(--dim); }
  .dev { display: flex; align-items: center; gap: 10px; font-size: var(--sm); min-width: 0; }
  .dn { color: var(--text); overflow-wrap: anywhere; }
  .dev .sub { overflow-wrap: anywhere; }
  .dev .badge { max-width: 35%; overflow: hidden; }
  .dm { margin-left: auto; font-size: var(--xs); color: var(--dim); overflow-wrap: anywhere; }
  .lim { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .badges-label { flex-basis: 100%; }
  .lim .ll { margin-right: auto; }
  :global(html.compact) .prow { gap: 6px; }
  :global(html.compact) .prow .sub { white-space: normal; }
  .ll { font-size: var(--sm); color: var(--dim); margin-right: 4px; }
  .lv { width: 24px; text-align: center; font-size: var(--sm); }
  .lt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .lname { font-size: var(--md); color: var(--text); }
  .linfo { font-size: var(--xs); color: var(--faint); }
  .kv { gap: 12px; display: flex; justify-content: space-between; font-size: var(--sm); color: var(--dim); }
  .kv .mono { color: var(--text); }
  .ban { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; font-size: var(--sm); }
  .ban .lt { flex-basis: 110px; overflow-wrap: anywhere; }
  .bl { min-width: 0; color: var(--text); }
  .bm { font-size: var(--xs); color: var(--faint); }
  .chans { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(290px, 100%), 1fr)); gap: 10px; }
  .chan { min-width: 0; padding: 11px 14px; display: flex; align-items: center; gap: 8px; animation: rise-in .3s var(--ease) both; }
  .ct { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .cl { display: flex; align-items: center; gap: 8px; font-size: var(--sm); font-weight: 500; color: var(--dim); }
  .cv { overflow-wrap: anywhere; font-size: calc(24px * var(--k)); font-weight: 700; color: var(--text); }
  .cs { font-size: var(--xs); color: var(--faint); }
  .rel.current { background: rgba(var(--ink), .05); }
  .rel { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; min-height: 44px; padding: 5px 9px; border-radius: 8px; }
  .rel:hover { background: rgba(255, 255, 255, .03); }
  .rinfo { flex: 1 1 105px; overflow-wrap: anywhere; min-width: 0; display: flex; align-items: center; flex-wrap: wrap; gap: 3px 12px; }
  .rv { min-width: 90px; }
  .rv { font-size: var(--md); font-weight: 600; color: var(--text); }
  .rmeta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .rd { font-size: var(--xs); color: var(--faint); }
  .pills { flex: none; display: flex; gap: 6px; }
  .pill { height: 28px; padding: 0 11px; border-radius: 14px; display: inline-flex; align-items: center; gap: 5px; background: rgba(255, 255, 255, .06); font-size: var(--xs); font-weight: 600; color: var(--dim); white-space: nowrap; transition: background-color .12s ease-out, transform .15s var(--ease); }
  .pill:hover { background: rgba(255, 255, 255, .1); }
  .pill.on { background: var(--text); color: rgb(var(--ink-inv)); }
  .pill.on:active { transform: scale(.94); }
  .pill:disabled { opacity: .5; }
  .note { font-size: var(--xs); color: var(--faint); }
  .brow { display: flex; align-items: center; gap: 10px; min-height: 56px; padding: 8px; }
  .brow + .brow { border-top: 1px solid rgba(255,255,255,.06); }
  .bpic { flex: none; width: 36px; height: 36px; border-radius: 10px; display: grid; place-items: center; color: color-mix(in srgb, var(--badge) 80%, white); background: color-mix(in srgb, var(--badge) 15%, transparent); }
  .bpic:hover { background: color-mix(in srgb, var(--badge) 28%, transparent); }
  .bpic.frame { border-radius: 50%; }
  .bpic img { width: 26px; height: 26px; object-fit: contain; }
  .bpic.frame img { width: 36px; height: 36px; }
  .binfo { flex: 1; min-width: 0; display: flex; flex-direction: column; text-align: start; color: var(--text); gap: 2px; }
  .binfo:hover .bn { text-decoration: underline; }
  .swatch { width: 32px; height: 30px; background: transparent; border: 0; cursor: pointer; }
  .bmodal { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 0 20px 4px; display: flex; flex-direction: column; gap: 10px; }
  .bfoot { flex: none; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 16px 20px 20px; }
  .bfoot .sp { flex: 1; min-width: 0; }
  :global(html.compact) .bmodal .ll { flex-basis: 100%; }
  :global(html.compact) .bmodal .lim :global(.box) { flex: 1 1 0; width: auto !important; }
  :global(html.compact) .bfoot :global(.primary), :global(html.compact) .bfoot :global(.text) { flex: 1; height: 40px; }
  :global(html.compact) .bfoot :global(.danger) { order: 1; flex-basis: 100%; height: 40px; }
  :global(html.compact) .bfoot .sp { display: none; }
  .bpic.still { cursor: default; }
  .bpic.still:hover { background: color-mix(in srgb, var(--badge) 15%, transparent); }
  .bn { font-size: var(--md); font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bid { font-size: var(--xs); color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>

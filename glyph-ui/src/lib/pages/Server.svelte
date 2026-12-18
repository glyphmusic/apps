<script lang="ts">
  // Server dashboard. The overview focuses on activity and storage.
  // People, limits and release channels have their own routes.
  // Everything goes through the server's admin API with the app sign-in.
  import { tick } from "svelte";
  import { slide } from "svelte/transition";
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { getLang, t, tf } from "../i18n.svelte";
  import BadgeFrame from "./profile/BadgeFrame.svelte";
  import DetailDialog from "./lists/DetailDialog.svelte";
  import { tip } from "../ui.svelte";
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
    type ActiveBlock, type AdminAccount, type AdminBadge, type AdminAccountRow, type AdminDevice, type AdminJam, type AppRelease, type Ban, type BlockReason, type CloudflarePlan, type DayStats, type Limits, type ServerStats, type Slice,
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
      adminCall<Limits>("GET", "limits").then((l) => { limits = l; draft = l ? { ...l } : null; }, () => { limits = null; draft = null; }),
      adminCall<{ bans: Ban[] }>("GET", "bans").then((b) => { bans = b.bans ?? []; }, () => { bans = []; }),
      adminCall<{ blocks: ActiveBlock[] }>("GET", "blocks").then((bl) => { blocks = bl.blocks ?? []; }, () => { blocks = []; }),
      adminCall<{ jams: AdminJam[]; total: number }>("GET", "jams").then((jm) => { jams = jm.jams ?? []; }, () => { jams = []; }),
      adminCall<{ releases: AppRelease[] }>("GET", "app-releases").then((r) => { releases = r.releases ?? []; }, () => { releases = []; }),
      // Older servers have no badge list: the four built-in badges then.
      adminCall<AdminBadge[]>("GET", "badges").then((b) => { badgeList = Array.isArray(b) ? b : null; }, () => { badgeList = null; }),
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
  const sections: AdminSub[] = ["", "people", "settings", "versions"];
  const sectionOptions = $derived(sections.map(value => ({
    value, label: t(value ? SUB_TITLE[value] : "sp.sub.overview"),
  })));
  function go(s: AdminSub) {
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
  type PeopleFilter = "all" | "today" | "inactive" | "trial" | "admins" | "banned" | "blocked";
  let peopleFilter = $state<PeopleFilter>("all");
  const PEOPLE_FILTERS = $derived(
    ([["all", "users"], ["today", "clock"], ["inactive", "timer"], ["trial", "clock"], ["admins", "badge-check"], ["banned", "ban"], ["blocked", "circle-alert"]] as [PeopleFilter, string][])
      .map(([value, icon]) => ({ value, icon, label: t(`admin.filter.${value}`) })),
  );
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
    return people.filter((p) => matches(p, peopleFilter) && (!q || p.handle.toLowerCase().includes(q)));
  });
  const neighbors = $derived(sub === "people" ? shown : recent);
  const position = $derived(neighbors.findIndex(p => p.id === selectedId));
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
    document.querySelector<HTMLButtonElement>(".profile-back button")?.focus({ preventScroll: true });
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

  type Flag = "require_account" | "youtube_require_account" | "companion_enabled" | "mcp_relay";
  type Numeric = { [K in keyof Limits]-?: Limits[K] extends number ? K : never }[keyof Limits];
  const groups: {
    icon: string; title: string; flags: [Flag, string][]; numbers: [Numeric, string][];
  }[] = [
    {
      icon: "server", title: "sp.sub.general",
      flags: [["require_account", "require_account"]],
      numbers: [["max_accounts", "max_accounts"], ["rate_limit_per_min", "rate"]],
    },
    {
      icon: "radio", title: "sp.integrations",
      flags: [["companion_enabled", "companion"], ["youtube_require_account", "youtube_account"], ["mcp_relay", "mcp"]],
      numbers: [["youtube_per_day", "youtube_day"], ["youtube_daily_budget_units", "youtube_budget"]],
    },
    {
      icon: "list-music", title: "nav.library", flags: [],
      numbers: [["account_max_mb", "account_mb"], ["playlist_max_tracks", "playlist"], ["import_max_pages", "import"]],
    },
    {
      icon: "hard-drive", title: "account.storage", flags: [],
      numbers: [["audio_cache_max_gb", "cache_gb"], ["audio_cache_days", "cache_days"], ["d1_max_mb", "db_mb"]],
    },
  ];
  const dirty = $derived(!!draft && !!limits && JSON.stringify(draft) !== JSON.stringify(limits));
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
  function num(key: Numeric, v: string) {
    if (!draft) return;
    const n = Number.parseInt(v.replace(/\D/g, ""), 10);
    draft[key] = Number.isFinite(n) ? n : 0;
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
    if (l) {
      // Keep unsaved limits when switching update channels on another tab.
      if (draft && dirty) draft[ch] = l[ch];
      else draft = { ...l };
      limits = l;
    }
  }
  const newestStable = $derived(releases.find((r) => !r.prerelease)?.version ?? null);
  const newest = $derived(releases[0]?.version ?? null);
  const CHANS: [Channel, string, string][] = [
    ["stable_app_version", "admin.versions.stable", "admin.versions.auto_stable"],
    ["latest_app_version", "admin.versions.latest", "admin.versions.auto_latest"],
  ];
  const day = (iso?: string | null) => (iso ? new Date(iso).toLocaleDateString(getLang(), { dateStyle: "medium" }) : "");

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
  const nowTick = $derived.by(() => { void app.secondClock; return Date.now(); });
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
    <div class="profile-back"><Button kind="back" icon="arrow-left" onclick={returnToList}>{t(SUB_TITLE[sub])}</Button></div>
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
      </div>
    </div>
  </div>
  {#if !detail}
    <Skeleton w="100%" h={92} radius={8} id="admin-d" />
  {:else}
    {@const may = !detail.admin || !!admin.me?.owner || p.handle === admin.me?.handle}
    {@const pBlocks = personBlocks(p)}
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
            <span class="dm">{#if blk.scope}{blk.scope} · {/if}{blk.hits}× · {fmtLeft(blk.expires_at)}</span>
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
              {#if may}<IconButton name="log-out" size={15} box={32} label={t("admin.signout.ok")} disabled={busy} onclick={() => signOutDevice(p, d)} />{/if}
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
            <div class="lim">
              <span class="ll">{t("admin.people.limit")}</span>
              <IconButton name="minus" label={t("admin.people.fewer")} disabled={busy || detail.device_limit <= 1} onclick={() => setDevices(p, detail!.device_limit - 1)} />
              <span class="lv mono">{detail.device_limit}</span>
              <IconButton name="plus" label={t("admin.people.more")} disabled={busy || detail.device_limit >= 100} onclick={() => setDevices(p, detail!.device_limit + 1)} />
              {#if detail.device_limit_set != null}<Button kind="text" onclick={() => setDevices(p, null)} disabled={busy}>{t("admin.people.default")}</Button>{/if}
            </div>
            <div class="lim">
              <span class="ll badges-label">{t("admin.people.badges")}</span>
              {#each givenBadges as b (b)}
                <Chip on={(detail.badges ?? []).includes(b)} onclick={() => { if (!busy) void toggleBadge(p, b); }}>{badgeLabel(b)}</Chip>
              {/each}
            </div>
            <div class="lim">
              <span class="ll">{t("admin.people.companion")}</span>
              <Tog on={!detail.companion_blocked} onchange={(v) => { if (!busy) void setCompanion(p, v); }} label={t("admin.people.companion")} />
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
        <div class="card acts">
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
      </section>
    {/if}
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
  </div>
{/snippet}

{#snippet badgesCard(list: AdminBadge[])}
  <section class="sec">
    <SectionTitle icon="badge-check" title={tf("admin.badges", { n: list.length })}>
      <IconButton name="plus" label={t("admin.badges.add")} disabled={busy} onclick={() => editBadge(null)} />
    </SectionTitle>
    <div class="card list">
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

{#snippet jamsCard()}
  <section class="sec">
    <div class="ch row">
      <SectionTitle icon="radio" title={tf("admin.jams", { n: jams.length })} />
      {#if jams.length}<FilterButton value={jamFilter} options={JAM_FILTERS} onpick={(v) => (jamFilter = v)} />{/if}
    </div>
    <div class="card cbox rooms">
      {#each shownJams as j (j.n)}
        <div class="kv"><span>{tf("admin.jams.room", { n: j.n })}</span><span class="mono">{fmtJamDur(j.created_at, nowTick)}</span></div>
      {:else}
        <div class="na">{jams.length ? t("admin.filter.none") : t("admin.jams.none")}</div>
      {/each}
    </div>
  </section>
{/snippet}

{#snippet blocksCard(max: number)}
  <section class="sec">
    <SectionTitle icon="circle-alert" title={tf("admin.blocks", { n: blocks.length })} />
    <div class="card cbox">
      {#each blocks.slice(0, max) as b (b.id)}
        <div class="ban">
          <span class="lt">
            <span class="bl">{b.label}</span>
            <span class="bm">{#if b.scope}{b.scope} · {/if}{b.hits}× · {fmtLeft(b.expires_at)}</span>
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

{#snippet bansCard(max: number)}
  <section class="sec">
    <SectionTitle icon="ban" title={tf("admin.bans", { n: banRows.length })} />
    <div class="card cbox">
      {#each banRows.slice(0, max) as row (row.key)}
        {@const b = row.ban}
        <div class="ban">
          <span class="lt">
            <span class="bl">{(b.kind === "account" ? b.label : b.label?.split(" / ")[0]) ?? `${b.kind} ${b.value.slice(0, 12)}`}</span>
            <span class="bm">{#if row.extra > 0}{tf("admin.bans.devices", { n: row.extra })} · {/if}{b.expires_at ? tf("admin.bans.until", { d: new Date(b.expires_at).toLocaleDateString() }) : t("admin.bans.forever")}</span>
          </span>
          <Button kind="text" onclick={() => unban(row.target)} disabled={busy}>{t("admin.unban")}</Button>
        </div>
      {:else}
        <div class="na">{t("admin.bans.none")}</div>
      {/each}
    </div>
  </section>
{/snippet}

{#snippet cacheCard()}
  <section class="sec">
    <SectionTitle icon="database" title={t("admin.cache")}>
      <Button kind="danger" icon="trash-2" onclick={clearCache} disabled={busy}>{t("admin.cache.clear")}</Button>
    </SectionTitle>
    <div class="tiles">
      {#if stats?.cache}
        <Tile label={t("admin.cache.entries")} value={stats.cache.entries.toLocaleString(getLang())} />
        {#if hitRate != null}
          <Tile label={t("admin.cache.hits")} value={Math.round(hitRate * 100) + "%"} ring={hitRate} delay={40} />
        {/if}
      {/if}
      {#if st?.audio_files != null}
        <Tile label={t("admin.cache.songs")} value={st.audio_files.toLocaleString(getLang())} sub={fmtBytes(st.audio_bytes)} delay={80} />
      {/if}
    </div>
  </section>
{/snippet}

{#snippet settingsRows()}
  {#if draft}
    <div class="two settings">
      {#each groups as group (group.title)}
        <section class="sec">
          <SectionTitle icon={group.icon} title={t(group.title)} />
          <div class="card list">
            {#each group.flags as [key, suffix] (key)}
              {@const label = `admin.limit.${suffix}`}
              <div class="lrow">
                <span class="lt"><span class="lname">{t(label)}</span><span class="linfo">{t(`${label}.info`)}</span></span>
                <Tog on={draft[key]} onchange={(v) => (draft![key] = v)} label={t(label)} />
              </div>
            {/each}
            {#each group.numbers as [key, suffix] (key)}
              {@const label = `admin.limit.${suffix}`}
              <div class="lrow">
                <span class="lt"><span class="lname">{t(label)}</span><span class="linfo">{t(`${label}.info`)}</span></span>
                <Field value={String(draft[key] ?? "")} width={84} oninput={(v) => num(key, v)} label={t(label)} />
              </div>
            {/each}
            {#if group.title === "account.storage" && draft.cloudflare}
              <div class="lrow">
                <span class="lt"><span class="lname">{t("admin.limit.cf_plan")}</span><span class="linfo">{cfInfo}</span></span>
                <Segmented value={draft.cloudflare_plan ?? "auto"} options={cfOptions} onpick={(v) => (draft!.cloudflare_plan = v)} />
              </div>
            {/if}
            {#if group.title === "sp.sub.general"}
              <div class="lrow">
                <span class="lt"><span class="lname">{t("admin.limit.min_version")}</span><span class="linfo">{t("admin.limit.min_version.info")}</span></span>
                <Field value={draft.min_app_version ?? ""} width={84} oninput={(v) => (draft!.min_app_version = v.trim() || null)} label={t("admin.limit.min_version")} />
              </div>
            {/if}
          </div>
        </section>
      {/each}
    </div>
    {#if dirty}
      <div class="lfoot" transition:slide={{ duration: 150 }}>
        <Button kind="text" disabled={busy} onclick={() => (draft = limits ? { ...limits } : null)}>{t("admin.reset")}</Button>
        <Button kind="primary" disabled={busy} onclick={saveLimits}>{t("admin.save")}</Button>
      </div>
    {/if}
  {/if}
{/snippet}

<div class="pg">
  {#if !selected}
    {#if !sub}<BackPill />{/if}
    <div class="head">
      {#if !app.compact}
        <div class="name">
          <SectionTitle heading title={t("admin.title")} />
          {#if admin.me}<span class="badge">{admin.me.owner ? t("admin.role.owner") : tf("admin.role.admin", { handle: admin.me.handle ?? "" })}</span>{/if}
        </div>
      {/if}
      <div class="hr">
        {#if admin.on}<Segmented value={sub} options={sectionOptions} onpick={go} stretch={app.compact} />{/if}
        {#if !app.compact}
          <IconButton name="refresh-cw" label={t("admin.refresh")} onclick={() => { if (!admin.on && app.account?.handle) admin.refresh(app.account.handle); else admin.reload++; }} disabled={loading} />
        {/if}
      </div>
    </div>
  {/if}

  {#if !admin.on && (admin.pending || app.backendState.kind === "connecting")}
    <div class="tiles">{#each [0, 1, 2, 3] as i (i)}<div class="sk"><Skeleton w="100%" h={92} radius={8} id="admin-{i}" /></div>{/each}</div>
  {:else if !admin.on}
    <EmptyState icon="server" title={t("admin.err.not_admin")} sub={t("admin.err.not_admin.sub")} />
  {:else if error && !stats}
    <ErrorCard title={t("admin.err.title")} body={words(error)} detail={error} onretry={() => load()} />
  {:else if loading && !stats}
    <div class="tiles">{#each [0, 1, 2, 3] as i (i)}<div class="sk"><Skeleton w="100%" h={92} radius={8} id="admin-{i}" /></div>{/each}</div>
    <div class="two">{#each [0, 1] as i (i)}<div class="sk"><Skeleton w="100%" h={200} radius={8} id="admin-r{i}" /></div>{/each}</div>
  {:else if stats && selected}
    {@render profile(selected)}
  {:else if stats && sub === "people"}
    <!-- ---- all people -->
    <section class="sec">
      <SectionTitle icon="users" title={tf("admin.people", { n: shown.length })}>
        <FilterButton value={peopleFilter} options={PEOPLE_FILTERS} onpick={(v) => (peopleFilter = v)} />
      </SectionTitle>
      <Field bind:value={query} placeholder={t("admin.people.search")} icon="search" width="100%" mono={false} />
      <div class="card list">
        {#each shown as p (p.id)}
          {@render person(p)}
        {:else}
          <div class="na pad">{query ? t("admin.people.no_match") : peopleFilter !== "all" ? t("admin.filter.none") : t("admin.people.none")}</div>
        {/each}
      </div>
    </section>
    <div class="two">
      {@render blocksCard(100)}
      {@render bansCard(100)}
    </div>
    {#if badgeList}{@render badgesCard(badgeList)}{/if}
  {:else if stats && sub === "settings"}
    <!-- ---- all settings -->
    {@render settingsRows()}
    {@render cacheCard()}
  {:else if stats && sub === "versions"}
    <!-- ---- version manager -->
    <section class="sec">
      <SectionTitle icon="github" title={t("admin.versions")} />
      {@render chans()}
      <div class="note">{t("admin.versions.note")}</div>
    </section>
    <section class="sec">
      <SectionTitle icon="list-music" title={t("sp.link.releases")}>
        <FilterButton value={relFilter} options={REL_FILTERS} onpick={(v) => (relFilter = v)} />
      </SectionTitle>
      <div class="card list">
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
    <div class="tiles">
      <Tile label={t("admin.tile.accounts")} value={String(acc?.accounts ?? total)} ring={stats.max_accounts ? (acc?.accounts ?? total) / stats.max_accounts : null} sub={stats.max_accounts ? tf("admin.tile.of", { n: stats.max_accounts }) : t("admin.tile.no_cap")} />
      <Tile label={t("admin.tile.active")} value={String(acc?.active_1d ?? 0)} ring={acc?.accounts ? acc.active_1d / acc.accounts : null} sub={tf("admin.tile.active_sub", { w: acc?.active_7d ?? 0, m: acc?.active_30d ?? 0 })} delay={40} />
      {#if stats.guests_1d != null}
        <Tile label={t("admin.tile.guests")} value={`≈ ${stats.guests_1d.toLocaleString(getLang())}`} sub={t("admin.tile.guests_sub")} delay={60} />
      {/if}
      <Tile label={t("admin.tile.devices")} value={String(acc?.devices ?? 0)} sub={tf("admin.bans", { n: stats.bans })} delay={80} />
      <Tile label={t("admin.tile.space")} value={st ? fmtBytes(used) : "–"} sub={uptime ?? (st?.audio_files != null ? tf("admin.tile.files", { n: st.audio_files }) : null)} delay={120} />
    </div>

    <div class="dashboard">
      <div class="stack">
        <div class="card cbox">
          <div class="ch row">
            <SectionTitle icon="chart-column" title={t("admin.history")} />
            <Segmented value={metric} options={metricOptions} onpick={(v) => (metric = v)} fill={app.compact} />
          </div>
          {#if series.values.length > 1}
            <Trend height={128} days={series.days} values={series.values} fmt={fmtMetric} />
          {:else}
            <div class="na">{t("admin.history.soon")}</div>
          {/if}
        </div>
        <section class="sec">
          <SectionTitle icon="users" title={tf("admin.people", { n: total })}>
            {@render more(t("admin.all"), "people")}
          </SectionTitle>
          <div class="card list">
            {#each recent as p (p.id)}
              {@render person(p)}
            {:else}
              <div class="na pad">{t("admin.people.none")}</div>
            {/each}
          </div>
        </section>
        {@render jamsCard()}
      </div>
      <div class="stack">
        <div class="card cbox">
          <div class="ch"><SectionTitle icon="hard-drive" title={t("admin.space.title")} /></div>
          {#if st}
            <Donut size={116} slices={space} total={fmtBytes(used)} />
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
            <Donut size={116} slices={perPerson} total={fmtBytes(personTotal)} />
          {:else}
            <div class="na">{t("admin.people_space.none")}</div>
          {/if}
        </div>
        {@render blocksCard(3)}
        {@render bansCard(3)}
      </div>
    </div>

    <div class="note">{admin.me?.owner ? t("admin.note.owner") : t("admin.note.admin")}</div>
  {/if}
</div>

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

{#if frameDraft}
  {@const draft = frameDraft}
  <BadgeFrame image={draft.image} {busy} cancel={() => (frameDraft = null)} save={(png) => void setBadgeImage(draft.badge, true, png)} />
{/if}

<style>
  .pg { display: flex; flex-direction: column; gap: 16px; container-type: inline-size; }
  .dashboard { display: grid; grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr); gap: 12px; }
  @container (max-width: 800px) {
    .dashboard { grid-template-columns: minmax(0, 1fr); }
  }
  .tiles :global(.tile) { padding: 11px 14px; gap: 3px; }
  .tiles :global(.v) { font-size: calc(23px * var(--k)); }
  .tiles :global(.ring) { width: 28px; height: 28px; }
  .prow:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  :global(html.compact) .head > .hr:has(:global(.seg)) { width: 100%; }
  .count { color: var(--dim); font-size: var(--xs); white-space: nowrap; }
  .head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; }
  .hr { max-width: 100%; display: flex; align-items: center; gap: 8px; margin-left: auto; }
  .tiles { display: flex; flex-wrap: wrap; gap: 10px; }
  .sk { flex: 1; min-width: 150px; }
  :global(html.compact) .tiles :global(.tile) { min-width: calc(50% - 5px); }
  .two { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(360px, 100%), 1fr)); gap: 16px 12px; }
  .two > *, .sec { min-width: 0; }
  .stack .rooms { max-height: 230px; overflow-y: auto; }
  .stack { display: flex; flex-direction: column; gap: 14px; min-width: 0; }
  .settings .lt { overflow-wrap: anywhere; }
  .stack .list { container-type: inline-size; }
  @container (max-width: 490px) {
    .prow .track { display: none; }
    .prow .sub { white-space: normal; }
  }
  :global(html.compact) .two { grid-template-columns: minmax(0, 1fr); }
  .card { background: var(--card); border-radius: var(--corner-md); }
  .cbox { padding: 12px 14px; display: flex; flex-direction: column; gap: 10px; animation: rise-in .3s var(--ease) both; }
  .ch :global(.sec) { font-size: var(--md); }
  .stack .sec, .stack .sec .ch { min-width: 0; }
  .stack .sec :global(h2) { font-size: var(--md); }
  .ch.row { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  :global(html.compact) .cbox .ch.row :global(.seg) { width: 100%; }
  .sec { display: flex; flex-direction: column; gap: 8px; }
  .more-link { display: inline-flex; align-items: center; gap: 4px; height: 28px; padding: 0 6px 0 10px; border-radius: var(--corner-control); font-size: var(--sm); color: var(--dim); transition: background-color .12s ease-out, color .12s; }
  .more-link:hover { background: rgba(255, 255, 255, .06); color: var(--text); }
  .caps { display: flex; flex-wrap: wrap; gap: 6px 16px; font-size: var(--xs); color: var(--faint); }
  .na { font-size: var(--sm); color: var(--faint); }
  .na.pad { padding: 14px 10px; }
  .list { display: flex; flex-direction: column; gap: 1px; padding: 5px; }
  .identity { display: flex; align-items: center; gap: 18px; min-width: 0; }
  .covered { position: relative; isolation: isolate; overflow: hidden; border-radius: var(--corner-md); background: var(--bg); padding: 16px 18px; }
  .cover { position: absolute; inset: 0; z-index: -1; width: 100%; height: 100%; object-fit: cover; mask-image: linear-gradient(100deg, transparent, #0002 45%, #000); }
  .identity .av { width: 68px; height: 68px; font-size: var(--lg); }
  .name, .meta { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 12px; overflow-wrap: anywhere; }
  .profile-link { font: inherit; color: inherit; overflow-wrap: anywhere; text-align: start; }
  .profile-link:hover, .profile-link:focus-visible { text-decoration: underline; text-underline-offset: .15em; }
  .meta { margin-top: 4px; color: var(--dim); font-size: var(--sm); }
  .profile-tiles :global(.v) { overflow-wrap: anywhere; }
  .profile-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(310px, 100%), 1fr)); gap: 18px; }
  .profile-grid .sec { min-width: 0; }
  .acts { padding: 14px 16px; }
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
  .prow { width: 100%; display: flex; align-items: center; gap: 12px; min-height: 48px; padding: 5px 8px; border-radius: var(--corner-control); text-align: left; transition: background-color .12s ease-out; }
  .prow:hover { background: rgba(var(--ink), .05); }
  .av { flex: none; width: 32px; height: 32px; border-radius: 50%; background: rgba(255, 255, 255, .08); display: grid; place-items: center; font-size: var(--sm); font-weight: 600; color: var(--dim); overflow: hidden; }
  .av.adm { background: var(--accent); color: #000; }
  .av.pic { background: rgba(255, 255, 255, .06); }
  .av img { width: 100%; height: 100%; object-fit: cover; display: block; animation: fade-in .25s var(--ease) both; }
  .who { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .hd { font-size: var(--md); font-weight: 500; color: var(--text); }
  .sub { font-size: var(--xs); color: var(--faint); }
  .badge { flex: none; height: 20px; padding: 0 8px; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .08); font-size: calc(11px * var(--k)); font-weight: 600; color: var(--dim); display: inline-flex; align-items: center; white-space: nowrap; }
  .badge.sm { height: 18px; padding: 0 7px; font-size: calc(10.5px * var(--k)); }
  .badge.awarded { max-width: 100%; gap: 5px; background: color-mix(in srgb, var(--accent) 18%, transparent); color: color-mix(in srgb, var(--accent) 70%, white); }
  .awarded img { width: 14px; height: 14px; object-fit: contain; }
  .badge.bad { color: var(--danger); }
  .badge.warn { color: #e5a93b; }
  .blk { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: var(--sm); min-width: 0; }
  .track { flex: none; width: min(22%, 160px); height: 4px; border-radius: 999px; background: rgba(255, 255, 255, .07); overflow: hidden; }
  .fill { display: block; height: 100%; border-radius: 999px; background: var(--accent); transform-origin: left; animation: fillin .35s var(--ease) both; }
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
  .acts { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  .lrow { display: flex; align-items: center; gap: 16px; min-height: 50px; padding: 5px 9px; }
  .lt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .lname { font-size: var(--md); color: var(--text); }
  .linfo { font-size: var(--xs); color: var(--faint); }
  .lfoot { position: sticky; bottom: 8px; z-index: 1; background: var(--bg); border-radius: var(--corner-md); display: flex; justify-content: flex-end; gap: 8px; padding: 8px 10px; }
  .kv { gap: 12px; display: flex; justify-content: space-between; font-size: var(--sm); color: var(--dim); }
  .kv .mono { color: var(--text); }
  .ban { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; font-size: var(--sm); }
  .ban .lt { flex-basis: 110px; overflow-wrap: anywhere; }
  .bl { min-width: 0; color: var(--text); }
  .bm { flex: none; font-size: var(--xs); color: var(--faint); }
  .chans { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(290px, 100%), 1fr)); gap: 10px; }
  .chan { min-width: 0; padding: 11px 14px; display: flex; align-items: center; gap: 8px; animation: rise-in .3s var(--ease) both; }
  .ct { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .cl { display: flex; align-items: center; gap: 8px; font-size: var(--sm); font-weight: 500; color: var(--dim); }
  .cv { overflow-wrap: anywhere; font-size: calc(24px * var(--k)); font-weight: 700; color: var(--text); }
  .cs { font-size: var(--xs); color: var(--faint); }
  .rel.current { background: rgba(var(--ink), .05); }
  .rel { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; min-height: 44px; padding: 5px 9px; border-radius: var(--corner-md); }
  .rel:hover { background: rgba(255, 255, 255, .03); }
  .rinfo { flex: 1 1 105px; overflow-wrap: anywhere; min-width: 0; display: flex; align-items: center; flex-wrap: wrap; gap: 3px 12px; }
  .rv { min-width: 90px; }
  .rv { font-size: var(--md); font-weight: 600; color: var(--text); }
  .rmeta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .rd { font-size: var(--xs); color: var(--faint); }
  .pills { flex: none; display: flex; gap: 6px; }
  .pill { height: 28px; padding: 0 11px; border-radius: var(--corner-control); display: inline-flex; align-items: center; gap: 5px; background: rgba(255, 255, 255, .06); font-size: var(--xs); font-weight: 600; color: var(--dim); white-space: nowrap; transition: background-color .12s ease-out, transform .15s var(--ease); }
  .pill:hover { background: rgba(255, 255, 255, .1); }
  .pill.on { background: var(--text); color: rgb(var(--ink-inv)); }
  .pill.on:active { transform: scale(.94); }
  .pill:disabled { opacity: .5; }
  .note { font-size: var(--xs); color: var(--faint); }
  .brow { display: flex; align-items: center; gap: 10px; min-height: 56px; padding: 8px; }
  .brow + .brow { border-top: 1px solid rgba(255,255,255,.06); }
  .bpic { flex: none; width: 36px; height: 36px; border-radius: var(--corner-control); display: grid; place-items: center; color: color-mix(in srgb, var(--badge) 80%, white); background: color-mix(in srgb, var(--badge) 15%, transparent); }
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

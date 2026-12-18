// Notification center state: combines pending playlist invites, people
// waiting to join your Jam, AI assistants asking for access (with their code),
// activity (follows, friendships, playlist and Jam joins), followed artist
// releases and app updates. Read/dismissed state persists in localStorage.
import { SvelteSet } from "svelte/reactivity";
import { untrack } from "svelte";
import { app } from "./state.svelte";
import { backend } from "./api/backend";
import { collab, loadInfo, openAccept, refreshCollab } from "./collab.svelte";
import { t, tf } from "./i18n.svelte";
import { jam, admit } from "./jam.svelte";
import { answerMcp, mcpq } from "./settings/plugin-events.svelte";
import type { Person, Release } from "./api/types";
import { dueReminders, markNotified, remindersToNotify } from "./release-reminders.svelte";
import { inSideWindow } from "./window";

export type NotifKind = "follow" | "mutual" | "follow_request" | "invite" | "jam_knock" | "access" | "collab_joined" | "jam_joined" | "release" | "update";

/** Filter tab of the full Notifications page (the bell's release row opens "releases"). */
export const notifUi = $state({ filter: "all" as "all" | "invites" | "activity" | "releases" });

/** Which group (filter tab, setting) each kind belongs to. */
export const NOTIF_GROUP: Record<NotifKind, "invites" | "activity" | "releases" | "updates"> = {
  invite: "invites",
  jam_knock: "invites",
  access: "invites",
  follow_request: "invites",
  collab_joined: "activity",
  jam_joined: "activity",
  follow: "activity",
  mutual: "activity",
  release: "releases",
  update: "updates",
};

export interface NotifItem {
  id: string;
  kind: NotifKind;
  person?: Person | null;
  target: string;
  code?: string;
  wasHost?: boolean;
  playlistId?: string;
  release?: { artist: string; title: string; cover?: string | null; released?: string | null };
  /** Waiting for an answer (allow / decline right in the row). */
  ask?: { allow: () => void; deny: () => void; allowLabel: string; denyLabel: string };
  /** `at` is only "around now" (the source has no time). */
  live?: boolean;
  at: number;
  unread: boolean;
}

interface StoredActivity {
  id: string;
  kind: "collab_joined" | "jam_joined";
  person: Person;
  target: string;
  playlistId?: string;
  code?: string;
  wasHost?: boolean;
  at: number;
}

const READ_KEY = "glyph.notif.read";
const DISMISS_KEY = "glyph.notif.dismissed";
const EVENTS_KEY = "glyph.notif.events";
const MEMBERS_KEY = "glyph.notif.known_members";

function loadSet(key: string): SvelteSet<string> {
  try {
    const raw = localStorage.getItem(key);
    const arr = raw ? JSON.parse(raw) : [];
    return new SvelteSet(Array.isArray(arr) ? arr.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new SvelteSet();
  }
}

function saveSet(key: string, s: SvelteSet<string>) {
  try { localStorage.setItem(key, JSON.stringify([...s].slice(-300))); } catch {}
}

function loadEvents(): StoredActivity[] {
  try {
    const raw = localStorage.getItem(EVENTS_KEY);
    const arr = raw ? JSON.parse(raw) : [];
    return Array.isArray(arr) ? arr : [];
  } catch {
    return [];
  }
}

function saveEvents(list: StoredActivity[]) {
  try { localStorage.setItem(EVENTS_KEY, JSON.stringify(list.slice(0, 40))); } catch {}
}

function loadKnownMembers(): Record<string, string[]> {
  try {
    const raw = localStorage.getItem(MEMBERS_KEY);
    const obj = raw ? JSON.parse(raw) : {};
    return obj && typeof obj === "object" ? obj : {};
  } catch {
    return {};
  }
}

function saveKnownMembers(map: Record<string, string[]>) {
  try { localStorage.setItem(MEMBERS_KEY, JSON.stringify(map)); } catch {}
}

const readIds = loadSet(READ_KEY);
const dismissedIds = loadSet(DISMISS_KEY);

// Seen and removed ids follow the account: the config carries them
// (`notifications.read` / `.dismissed`, synced as "notif_seen"), and ids
// from other devices are added here as they come in.
$effect.root(() => {
  $effect(() => {
    const n = app.config?.notifications;
    void n?.read;
    void n?.dismissed;
    let grew = false;
    untrack(() => {
      for (const id of n?.read ?? []) if (!readIds.has(id)) { readIds.add(id); grew = true; }
      for (const id of n?.dismissed ?? []) if (!dismissedIds.has(id)) { dismissedIds.add(id); grew = true; }
    });
    if (grew) {
      saveSet(READ_KEY, readIds);
      saveSet(DISMISS_KEY, dismissedIds);
    }
    // Ids only this device had (older versions kept them here only).
    if (n && untrack(() => (n.read?.length ?? 0) < Math.min(300, readIds.size) || (n.dismissed?.length ?? 0) < Math.min(300, dismissedIds.size))) pushSeen();
  });
});

let pushTimer = 0;
/** Writes the seen / removed ids into the synced config (batched). */
function pushSeen() {
  clearTimeout(pushTimer);
  pushTimer = window.setTimeout(() => {
    if (!app.config) return;
    const read = [...readIds].slice(-300);
    const dismissed = [...dismissedIds].slice(-300);
    const n = app.config.notifications;
    const same = (a: string[] | undefined, b: string[]) => !!a && a.length === b.length && a.every((x, i) => x === b[i]);
    if (n && same(n.read, read) && same(n.dismissed, dismissed)) return;
    void app.setConfig((c) => {
      if (!c.notifications) return;
      c.notifications.read = read;
      c.notifications.dismissed = dismissed;
    });
  }, 800);
}
let activities = $state<StoredActivity[]>(loadEvents());
let demoSeeded = false;
let refreshing = false;

/** Seed one realistic collab-joined notification in demo mode so the center isn't bare. */
function ensureDemoActivity() {
  if (demoSeeded || backend().kind !== "demo" || !app.account) return;
  demoSeeded = true;
  const id = "joined:pl-2:u-demo-ida_m";
  if (activities.some((a) => a.id === id) || dismissedIds.has(id)) return;
  const pl = app.playlist("pl-2");
  const info = collab.info["pl-2"];
  const ida = info?.members.find((m) => m.handle === "ida_m") ?? { id: "u-demo-ida_m", handle: "ida_m", avatar: null };
  activities = [
    { id: "jamjoin:demo:K7P2QX:sol_v", kind: "jam_joined" as const, person: { id: "u-demo-sol_v", handle: "sol_v", avatar: null }, target: "", code: "K7P2QX", at: Date.now() - 4 * 60_000 },
    { id, kind: "collab_joined" as const, person: ida, target: pl?.name ?? "Sunday Morning", playlistId: "pl-2", at: Date.now() - 18 * 60_000 },
    ...activities,
  ];
}

/** Detect new members who joined one of the user's owned collaborative playlists. */
function checkOwnedMembers() {
  if (!app.account) return;
  const known = loadKnownMembers();
  let knownChanged = false;
  let eventsChanged = false;
  const meHandle = app.account.handle.toLowerCase();

  for (const pl of app.library.playlists) {
    if (pl.collab?.role !== "owner") continue;
    const info = collab.info[pl.id];
    if (!info) continue;
    const currentIds = info.members.map((m) => m.id || m.handle);
    if (!(pl.id in known)) {
      known[pl.id] = currentIds;
      knownChanged = true;
      continue;
    }
    const prev = new Set(known[pl.id]);
    for (const m of info.members) {
      const mid = m.id || m.handle;
      if (prev.has(mid) || m.handle.toLowerCase() === meHandle) continue;
      const evId = `joined:${pl.id}:${mid}`;
      if (!activities.some((a) => a.id === evId)) {
        activities = [
          { id: evId, kind: "collab_joined" as const, person: m, target: pl.name, playlistId: pl.id, at: Date.now() },
          ...activities,
        ].slice(0, 40);
        eventsChanged = true;
      }
    }
    if (currentIds.length !== known[pl.id].length || currentIds.some((x) => !prev.has(x))) {
      known[pl.id] = currentIds;
      knownChanged = true;
    }
  }
  if (knownChanged) saveKnownMembers(known);
  if (eventsChanged) saveEvents(activities);
}

/** People who joined the Jam this device is in (kept after the Jam ends). */
function checkJam() {
  const j = jam.state;
  if (!j) return;
  const me = j.me.toLowerCase();
  let changed = false;
  for (const e of j.feed) {
    if (e.what !== "joined" || e.who.toLowerCase() === me) continue;
    const id = `jamjoin:${j.code}:${e.who}:${e.at_ms}`;
    const avatar = j.members.find((x) => x.handle === e.who)?.avatar;
    const existing = activities.find((a) => a.id === id);
    if (existing) {
      // Jam images arrive asynchronously, often after the join event.
      if (avatar && existing.person.avatar !== avatar) {
        existing.person.avatar = avatar;
        changed = true;
      }
      continue;
    }
    const at = Date.now() - Math.max(0, j.server_ms - e.at_ms);
    activities = [
      { id, kind: "jam_joined" as const, person: { id: e.who, handle: e.who, avatar: avatar ?? null }, target: "", code: j.code, wasHost: j.host, at },
      ...activities,
    ].slice(0, 40);
    changed = true;
  }
  if (changed) {
    activities = [...activities].sort((a, b) => b.at - a.at);
    saveEvents(activities);
  }
}

interface FollowFeed {
  owner: string;
  now: number;
  rows: (Person & { at: number; mutual_at: number | null })[];
}

const followHandle = $derived(app.account?.handle);
let follows = $state<NotifItem[]>([]);
/** People who asked to follow me (profile with follow requests on). */
let followAsks = $state<{ handle: string; avatar?: string | null; at: number }[]>([]);

/** Accepts or declines someone's request to follow me. */
export async function answerFollowRequest(handle: string, accept: boolean) {
  followAsks = followAsks.filter((r) => r.handle !== handle);
  try {
    await backend().call("follow_request_answer", { handle, accept });
    if (accept) app.discoveryRevision++;
  } catch (e) {
    app.toastProblem(e instanceof Error ? e.message : String(e));
  }
  void refreshFollowActivity();
}
let followRequest = 0;
const followWindows = new Map<string, { start: number; last: number }>();

export async function refreshFollowActivity() {
  const handle = app.account?.handle;
  if (!handle) return;
  const request = ++followRequest;
  try {
    const [feed, asks] = await Promise.all([
      backend().call<FollowFeed>("profile_activity"),
      backend().call<{ incoming: typeof followAsks }>("follow_requests").catch(() => null),
    ]);
    if (request !== followRequest || app.account?.handle !== handle) return;
    if (asks) followAsks = asks.incoming ?? [];
    // Use server time so existing contacts stay quiet even with a skewed device clock.
    const key = "glyph.notif.follows." + feed.owner;
    let times = followWindows.get(key);
    if (!times) {
      times = { start: feed.now, last: feed.now };
      try {
        const saved = JSON.parse(localStorage.getItem(key) ?? "null");
        if (saved?.start > 0 && saved.last >= saved.start) times = { start: saved.start, last: saved.last };
      } catch { /* Session only when storage is disabled. */ }
      followWindows.set(key, times);
    }
    const { start, last } = times;
    const items: NotifItem[] = [];
    for (const { at, mutual_at, ...person } of feed.rows) {
      const time = mutual_at ?? at;
      if (time <= start) continue;
      const kind = mutual_at == null ? "follow" : "mutual";
      const id = kind + ":" + feed.owner + ":" + person.id + ":" + time;
      // A restart or an unfollow can surface an older row again.
      if (time <= last) known?.add(id);
      items.push({ id, kind, person, target: "", at: time, unread: true });
    }
    times.last = feed.now;
    try { localStorage.setItem(key, JSON.stringify(times)); } catch {}
    follows = items;
  } catch { /* Offline or older server. Keep the last successful response. */ }
}

/** Pull fresh invites and owned playlist member lists from the server. */
export async function refreshNotifications(): Promise<void> {
  if (!app.account || refreshing) return;
  refreshing = true;
  try {
    await Promise.all([refreshCollab(), refreshFollowActivity()]);
    const owned = app.library.playlists.filter((p) => p.collab?.role === "owner");
    await Promise.all(owned.slice(0, 8).map((p) => loadInfo(p.id, true)));
    checkOwnedMembers();
    ensureDemoActivity();
  } finally {
    refreshing = false;
  }
}

/** All current notifications, newest / highest priority first. */
export function notificationItems(): NotifItem[] {
  return collect(false);
}

/** `all`: every kind, also those hidden from the center (for the pop-ups). */
function collect(all: boolean): NotifItem[] {
  const cfg = app.config?.notifications;
  const allowInvites = all || cfg?.center_invites !== false;
  const allowActivity = all || cfg?.center_activity !== false;
  const allowReleases = all || cfg?.center_releases !== false;
  const allowUpdates = all || cfg?.center_updates !== false;
  const out: NotifItem[] = [];

  if (app.account && allowInvites) {
    for (const inv of collab.invites) {
      const id = `invite:${inv.code}`;
      out.push({
        id,
        kind: "invite",
        person: inv.owner,
        target: inv.name,
        code: inv.code,
        live: true,
        at: Date.now(),
        unread: !readIds.has(id),
      });
    }
  }

  if (app.account && allowInvites) {
    for (const r of followAsks) {
      out.push({
        id: `follow_request:${r.handle}:${r.at}`,
        kind: "follow_request",
        person: { id: r.handle, handle: r.handle, avatar: r.avatar ?? null },
        target: "",
        ask: { allow: () => void answerFollowRequest(r.handle, true), deny: () => void answerFollowRequest(r.handle, false), allowLabel: t("profile.request.accept"), denyLabel: t("profile.request.decline") },
        at: r.at,
        unread: true,
      });
    }
  }

  if (allowInvites && jam.state?.host) {
    const code = jam.state.code;
    for (const k of jam.state.knocks) {
      const id = `knock:${code}:${k.handle}`;
      out.push({
        id,
        kind: "jam_knock",
        person: { id: k.handle, handle: k.handle, avatar: k.avatar ?? null },
        target: "",
        code,
        live: true,
        ask: { allow: () => void admit(k.handle, true), deny: () => void admit(k.handle, false), allowLabel: t("jam.allow"), denyLabel: t("jam.deny") },
        at: Date.now(),
        unread: true,
      });
    }
  }

  if (allowInvites) {
    for (const a of mcpq.approvals) {
      out.push({
        id: `access:${a.id}`,
        kind: "access",
        target: a.client,
        code: a.code,
        live: true,
        ask: { allow: () => answerMcp(a.id, true), deny: () => answerMcp(a.id, false), allowLabel: t("mcp.approve.allow"), denyLabel: t("mcp.approve.deny") },
        at: Date.now(),
        unread: true,
      });
    }
  }

  if (app.account && allowActivity) {
    for (const item of follows) {
      if (!dismissedIds.has(item.id)) out.push({ ...item, unread: !readIds.has(item.id) });
    }
    for (const ev of activities) {
      if (dismissedIds.has(ev.id)) continue;
      out.push({
        id: ev.id,
        kind: ev.kind,
        person: ev.person,
        target: ev.target,
        playlistId: ev.playlistId,
        code: ev.code,
        wasHost: ev.wasHost,
        at: ev.at,
        unread: !readIds.has(ev.id),
      });
    }
  }

  if (allowUpdates && app.update) {
    const ver = app.update.version.replace(/^v/, "");
    const id = `update:${ver}`;
    if (!dismissedIds.has(id)) {
      out.push({
        id,
        kind: "update",
        target: ver,
        at: Date.now() - 1000,
        unread: !readIds.has(id),
      });
    }
  }

  if (allowReleases) {
    // Explicit reminders also work for unfollowed artists and outside the
    // six Home slots. Their once-only pop-up is handled separately below.
    const seen = new Set<string>();
    for (const r of dueReminders()) {
      const id = releaseNotifId(r.artist, r.title);
      if (!all && !seen.has(id) && !dismissedIds.has(id)) out.push(releaseItem(r));
      seen.add(id);
    }
    for (const r of app.home.new_releases.slice(0, 6)) {
      const id = releaseNotifId(r.artist, r.title);
      if (!seen.has(id) && !dismissedIds.has(id)) out.push(releaseItem(r));
      seen.add(id);
    }
  }

  // New releases are the primary reason to open the notification center.
  // Keep them above activity, invites, and app updates in both the popover
  // and the full notifications page. The filter-specific views still use
  // the same stable order within each kind.
  const releases = out.filter((item) => item.kind === "release");
  if (!releases.length) return out;
  return [...releases, ...out.filter((item) => item.kind !== "release")];
}

export function unreadCount(): number {
  return notificationItems().reduce((n, item) => n + (item.unread ? 1 : 0), 0);
}

export function markRead(id: string) {
  if (readIds.has(id)) return;
  readIds.add(id);
  saveSet(READ_KEY, readIds);
  pushSeen();
}

export function markAllRead() {
  let changed = false;
  for (const item of notificationItems()) {
    if (!readIds.has(item.id)) {
      readIds.add(item.id);
      changed = true;
    }
  }
  if (changed) {
    saveSet(READ_KEY, readIds);
    pushSeen();
  }
}

/** Id of a new release, shared by its notification and its Home card. */
export function releaseNotifId(artist: string, title: string): string {
  return `release:${artist}:${title}`;
}

function releaseItem(r: Release): NotifItem {
  const id = releaseNotifId(r.artist, r.title);
  return {
    id, kind: "release", target: r.title,
    release: { artist: r.artist, title: r.title, cover: r.cover_url, released: r.date },
    at: r.date ? Date.parse(r.date + "T00:00:00") || 0 : 0,
    unread: !readIds.has(id),
  };
}

// Dismissing the whole Home row leaves the notification center untouched.
const homeReleaseKey = $derived("glyph.home.hiddenReleases:" + (app.account?.handle ?? ""));
const hiddenOnHome = $derived(loadSet(homeReleaseKey));

export function isReleaseHidden(release: Release): boolean {
  return hiddenOnHome.has(release.id) || dismissedIds.has(releaseNotifId(release.artist, release.title));
}

export function hasHiddenHomeReleases(): boolean {
  return app.home.new_releases.some((r) => hiddenOnHome.has(r.id) && !dismissedIds.has(releaseNotifId(r.artist, r.title)));
}

export function restoreHomeReleases() {
  hiddenOnHome.clear();
  saveSet(homeReleaseKey, hiddenOnHome);
}

export function hideHomeReleases(releases: Release[]) {
  const key = homeReleaseKey;
  const ids = releases.map((r) => r.id).filter((id) => !hiddenOnHome.has(id));
  if (!ids.length) return;
  for (const id of ids) hiddenOnHome.add(id);
  saveSet(key, hiddenOnHome);
  app.toast(t("home.releases_hidden"), "ok", {
    label: t("toast.undo"),
    run: () => {
      if (key !== homeReleaseKey) return;
      for (const id of ids) hiddenOnHome.delete(id);
      saveSet(key, hiddenOnHome);
    },
  });
}

export function dismissNotification(id: string) {
  dismissedIds.add(id);
  readIds.add(id);
  saveSet(DISMISS_KEY, dismissedIds);
  saveSet(READ_KEY, readIds);
  pushSeen();
}

export function openNotifPerson(item: NotifItem) {
  const handle = item.person?.handle?.trim();
  if (!handle) return;
  markRead(item.id);
  app.settingsOpen = false;
  app.openProfilePage(handle);
}

export function openNotifPlaylist(item: NotifItem) {
  markRead(item.id);
  app.settingsOpen = false;
  if (item.kind === "invite" && item.code) {
    openAccept(item.code);
  } else if (item.playlistId && app.playlist(item.playlistId)) {
    app.openListView({ kind: "playlist", id: item.playlistId });
  } else {
    app.navigate("library");
  }
}

export function openNotification(item: NotifItem) {
  markRead(item.id);
  app.settingsOpen = false;
  if (item.kind === "invite" && item.code) {
    openAccept(item.code);
  } else if (item.kind === "follow" || item.kind === "mutual" || item.kind === "follow_request") {
    openNotifPerson(item);
  } else if (item.kind === "jam_knock" || item.kind === "jam_joined") {
    app.showDevices = true;
    app.showQueue = false;
    app.jamOpen = true;
  } else if (item.kind === "collab_joined" && item.playlistId) {
    if (app.playlist(item.playlistId)) app.openListView({ kind: "playlist", id: item.playlistId });
    else app.navigate("library");
  } else if (item.kind === "release" && item.release) {
    app.openAlbum(item.release.title, item.release.artist);
  } else if (item.kind === "update") {
    app.openUpdatePrompt();
  }
}

// Pop-ups ("notify me" in Settings > Notifications). Only items that come in
// while Glyph is open pop up; what was there at the start stays quiet. On
// Android, only playlist and Jam activity still need an in-app pop-up.
const POP_KIND: Record<NotifKind, "invites" | "activity" | "new_releases" | "app_updates"> = {
  invite: "invites",
  jam_knock: "invites",
  access: "invites",
  follow_request: "invites",
  collab_joined: "activity",
  jam_joined: "activity",
  follow: "activity",
  mutual: "activity",
  release: "new_releases",
  update: "app_updates",
};

function popText(item: NotifItem): string {
  const who = item.person ? `@${item.person.handle}` : "";
  switch (item.kind) {
    case "follow": return tf("notif.follow_row", { who });
    case "mutual": return tf("notif.mutual_row", { who });
    case "follow_request": return tf("notif.follow_request_row", { who });
    case "invite": return tf("notif.invite_row", { who, name: item.target });
    case "collab_joined": return tf("notif.joined_row", { who, name: item.target });
    case "jam_joined": return tf(item.wasHost ? "notif.jam_joined_row" : "notif.jam_joined_neutral", { who, code: item.code ?? "" });
    case "jam_knock": return tf("notif.jam_knock_row", { who });
    case "access": return tf("notif.access_row", { client: item.target, code: item.code ?? "" });
    case "release": return tf("notif.release_row", { artist: item.release?.artist ?? "" });
    case "update": return tf("notif.update_row", { v: item.target });
  }
}

let known: Set<string> | null = null;

function announce(items: NotifItem[]) {
  if (!app.account) return;
  if (!known) {
    known = new Set(items.map((i) => i.id));
    return;
  }
  const cfg = app.config?.notifications;
  for (const item of items) {
    if (known.has(item.id)) continue;
    known.add(item.id);
    if (!item.unread || cfg?.[POP_KIND[item.kind]] === false) continue;
    // The AI access request opens its own dialog already.
    if (item.kind === "access") continue;
    if (app.platform === "android" && (item.kind === "invite" || item.kind === "release" || item.kind === "update" || item.kind === "follow" || item.kind === "mutual")) continue;
    app.toast(popText(item), "info", { label: t("ctx.open"), run: () => openNotification(item) });
  }
}

$effect.root(() => {
  $effect(() => {
    const handle = followHandle;
    followRequest++;
    follows = [];
    followAsks = [];
    if (handle) untrack(() => void refreshFollowActivity());
  });
  $effect(() => { if (app.config && app.account) announce(collect(true)); });
  $effect(() => {
    if (!app.ready || app.splash || app.onboarding || inSideWindow()) return;
    const due = remindersToNotify();
    if (!due.length) return;
    untrack(() => {
      markNotified();
      if (app.config.notifications?.new_releases === false) return;
      for (const r of due) {
        const item = releaseItem(r);
        if (!item.unread || dismissedIds.has(item.id)) continue;
        app.toast(`${tf("notify.release.title", { artist: r.artist })} · ${r.title}`, "info", {
          label: t("ctx.open"), run: () => openNotification(item),
        });
      }
    });
  });
  $effect(() => { if (jam.state) checkJam(); });
  // Look for new invites and people who joined now and then while Glyph is open.
  const every = setInterval(() => { void refreshNotifications(); }, 5 * 60_000);
  return () => clearInterval(every);
});

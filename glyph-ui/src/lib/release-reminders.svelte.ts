import { untrack } from "svelte";
import type { Release } from "./api/types";
import { uniqBy } from "./fmt";
import { getLang, t, tf } from "./i18n.svelte";
import { app } from "./state.svelte";

type DatedRelease = Release & { date: string };
type Reminder = DatedRelease & { notified?: number };

// Catalog days have no time zone. Compare them to the listener's calendar,
// including when the app sleeps through midnight or changes time zones.
function dayKey(d: Date) {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function dated(r: Release): r is DatedRelease {
  return typeof r.date === "string" && /^\d{4}-\d{2}-\d{2}$/.test(r.date)
    && dayKey(new Date(r.date + "T12:00:00")) === r.date;
}

let today = $state(dayKey(new Date()));
let visible = $state(false);
const storageKey = $derived("glyph.notif.reminders:" + (app.account
  ? JSON.stringify([app.config?.server_url ?? "", app.account.handle]) : "local"));

function load(key: string): Reminder[] {
  try {
    const list = JSON.parse(localStorage.getItem(key) ?? "[]");
    if (!Array.isArray(list)) return [];
    // Keep delivered reminders for the same eight weeks as the Home feed.
    return list.filter((r: Reminder) => r && typeof r.id === "string" && typeof r.title === "string"
      && typeof r.artist === "string" && dated(r) && (!r.notified || Date.now() - r.notified < 56 * 86400_000));
  } catch { return []; }
}

let saved = $derived(load(storageKey));
function save(next: Reminder[]) {
  try {
    localStorage.setItem(storageKey, JSON.stringify(next));
    saved = next;
    return true;
  } catch { return false; }
}

$effect.root(() => {
  if (typeof document === "undefined") return;
  let timer: ReturnType<typeof setTimeout>;
  function refreshDay() {
    clearTimeout(timer);
    visible = !document.hidden;
    const now = new Date();
    today = dayKey(now);
    const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
    timer = setTimeout(refreshDay, midnight.getTime() - now.getTime());
  }
  function sync(e: StorageEvent) {
    if (e.key === storageKey || e.key === null) saved = load(storageKey);
  }
  refreshDay();
  document.addEventListener("visibilitychange", refreshDay);
  window.addEventListener("storage", sync);
  return () => {
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", refreshDay);
    window.removeEventListener("storage", sync);
  };
});

export function artistReleases(list: Release[]) {
  const upcoming: DatedRelease[] = [];
  const released: Release[] = [];
  for (const r of uniqBy(list, (r) => r.id)) {
    if (dated(r) && r.date > today) upcoming.push(r);
    else released.push(r);
  }
  upcoming.sort((a, b) => a.date.localeCompare(b.date));
  return { upcoming, released };
}

export function releaseDate(day: string) {
  return new Date(day + "T12:00:00").toLocaleDateString(getLang(), { dateStyle: "long" });
}

export function pendingReminders() {
  return saved.filter((r) => r.date > today).sort((a, b) => a.date.localeCompare(b.date));
}

export function dueReminders() {
  return saved.filter((r) => r.date <= today).sort((a, b) => b.date.localeCompare(a.date));
}

export function remindersToNotify() {
  return visible ? dueReminders().filter((r) => !r.notified) : [];
}

export function markNotified() {
  const now = Date.now();
  const next = saved.map((r) => r.date <= today && !r.notified ? { ...r, notified: now } : r);
  if (!save(next)) saved = next;
}

export function hasReminder(id: string) {
  return saved.some((r) => r.id === id);
}

export function toggleReminder(r: DatedRelease) {
  const on = !hasReminder(r.id);
  const cfg = app.config.notifications;
  if (on && cfg?.new_releases === false && (cfg.center_releases === false || cfg.bell === false)) {
    app.toast(t("artist.reminder_disabled"), "info", {
      label: t("sp.notify"), run: () => app.openSettings("notifications"),
    });
    return;
  }
  if (!save(on ? [...saved, r] : saved.filter((item) => item.id !== r.id))) {
    app.toastProblem(t("error.cause.browser_write"));
    return;
  }
  app.toast(on ? tf("artist.reminder_set", { date: releaseDate(r.date) }) : t("artist.reminder_removed"));
}

// A revised release date on the artist page supersedes the saved date.
export function updateReminderDates(releases: Release[]) {
  untrack(() => {
    if (!saved.length) return;
    const updated = saved.map((r) => {
      const current = releases.find((item) => item.id === r.id);
      return current && dated(current) && current.date !== r.date && !r.notified ? current : r;
    });
    if (updated.some((r, i) => r !== saved[i])) save(updated);
  });
}

// How long people stay, from what the account list already knows: when an
// account was made and when it was last online. "Stayed N days" = online again
// N days or more after joining. Accounts younger than N days are left out:
// nobody can know that about them yet.
import type { AdminAccountRow } from "./api";

export const DAY_MS = 86_400_000;

export interface Stay { days: number; stayed: number; of: number }
export interface Cohort { month: number; joined: number; week: Stay }

/** Share as 0..1, or null when nobody has been here long enough. */
export const stayShare = (s: Stay): number | null => (s.of ? s.stayed / s.of : null);

type Person = Pick<AdminAccountRow, "created_at" | "last_seen">;

export function stayedFor(people: Person[], days: number, now: number): Stay {
  const old = people.filter((p) => p.created_at > 0 && p.created_at <= now - days * DAY_MS);
  return { days, of: old.length, stayed: old.filter((p) => (p.last_seen ?? 0) >= p.created_at + days * DAY_MS).length };
}

/** Middle value of the time between joining and being last online, in ms. */
export function typicalStay(people: Person[]): number | null {
  const spans = people.filter((p) => p.created_at > 0).map((p) => Math.max(0, (p.last_seen ?? 0) - p.created_at)).sort((a, b) => a - b);
  if (!spans.length) return null;
  const mid = spans.length >> 1;
  return spans.length % 2 ? spans[mid] : (spans[mid - 1] + spans[mid]) / 2;
}

/** Accounts by the month they joined, newest first. */
export function cohorts(people: Person[], now: number, max = 6): Cohort[] {
  const by = new Map<number, Person[]>();
  for (const p of people) {
    if (!(p.created_at > 0)) continue;
    const d = new Date(p.created_at);
    const month = new Date(d.getFullYear(), d.getMonth(), 1).getTime();
    by.set(month, [...(by.get(month) ?? []), p]);
  }
  return [...by].sort((a, b) => b[0] - a[0]).slice(0, max).map(([month, list]) => ({ month, joined: list.length, week: stayedFor(list, 7, now) }));
}

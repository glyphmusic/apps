import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { backend } from "../../api/backend";
import type { Finding } from "./doctor";

type Rating = { mine: number; rank: number };

async function digest(key: string) {
  const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(key));
  return Array.from(new Uint8Array(bytes), x => x.toString(16).padStart(2, "0")).join("");
}

export class CheckFeedback {
  readonly hidden = new SvelteSet<string>();
  readonly busy = new SvelteSet<string>();
  private local = new SvelteMap<string, number>();
  private shared = new SvelteMap<string, Rating>();
  private requested = new Set<string>();
  private unavailable = new SvelteSet<string>();
  private edited = new Set<string>();
  private initial = new Map<string, number>();

  constructor(private storageKey: string, private online: boolean, private signedIn: boolean) {
    try {
      const data = JSON.parse(localStorage.getItem(storageKey) ?? "{}");
      for (const id of data.hidden ?? []) if (typeof id === "string") this.hidden.add(id);
      for (const [key, vote] of Object.entries(data.votes ?? {})) {
        if (vote === 1 || vote === -1) {
          this.local.set(key, vote);
          this.initial.set(key, vote);
        }
      }
    } catch { /* Storage can be disabled. */ }
  }

  private save() {
    try {
      if (!this.hidden.size && !this.local.size) localStorage.removeItem(this.storageKey);
      else localStorage.setItem(this.storageKey, JSON.stringify({
        hidden: [...this.hidden], votes: Object.fromEntries(this.local),
      }));
    } catch { /* Still usable for this check. */ }
  }

  hide(item: Finding, hidden: boolean) {
    if (hidden) this.hidden.add(item.occurrence);
    else this.hidden.delete(item.occurrence);
    this.save();
  }

  shares(item: Finding) {
    return this.online && this.signedIn && item.shareable && !this.unavailable.has(item.key);
  }

  mine(item: Finding) {
    return (this.shares(item) ? this.shared.get(item.key)?.mine : this.local.get(item.key)) ?? 0;
  }

  // Keep the list still while rating. Apply personal changes on the next check.
  rank(item: Finding) {
    const row = this.shared.get(item.key);
    return (this.shares(item) ? row?.rank : this.initial.get(item.key) ?? row?.rank) ?? 0;
  }

  async load(items: Finding[], active: () => boolean) {
    if (!this.online) return;
    const fresh = [...new Set(items.filter(i => i.shareable && !this.requested.has(i.key)).map(i => i.key))];
    for (const key of fresh) this.requested.add(key);
    let i = 0;
    try {
      for (; i < fresh.length && active(); i += 100) {
        const batch = fresh.slice(i, i + 100);
        const keys = await Promise.all(batch.map(digest));
        if (!active()) return;
        const rows = await backend().call<Record<string, Rating>>("playlist_check_feedback", { keys });
        for (const [j, key] of batch.entries()) {
          const row = rows[keys[j]];
          if (row && !this.edited.has(key)) this.shared.set(key, { mine: row.mine, rank: row.mine || row.rank });
        }
      }
    } catch {
      // Older servers still support local ratings. Never upload them later.
      for (const key of fresh.slice(i)) {
        if (!this.edited.has(key) && !this.busy.has(key)) this.unavailable.add(key);
      }
    }
  }

  async rate(item: Finding, value: number) {
    const key = item.key;
    if (this.busy.has(key)) return;
    const vote = this.mine(item) === value ? 0 : value;
    if (!this.shares(item)) {
      if (vote) this.local.set(key, vote);
      else this.local.delete(key);
      this.save();
      return;
    }
    this.busy.add(key);
    try {
      await backend().call("playlist_check_feedback", { keys: [await digest(key)], vote });
      this.edited.add(key);
      this.shared.set(key, { mine: vote, rank: this.shared.get(key)?.rank ?? 0 });
    } finally { this.busy.delete(key); }
  }
}

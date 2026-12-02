// Local-only log of recent Glyph error codes (stored in localStorage on this
// device; never transmitted anywhere). Shown under Settings > About > Recent errors.
import { displayErrorCode, normalizeErrorCode } from "./errors";

export interface RecentErrorEntry {
  id: number;
  /** Canonical uppercase code (`GX-AREA-NNN`). */
  code: string;
  /** Short human message shown at the time of the error. */
  message: string;
  /** Unix timestamp in milliseconds. */
  at: number;
}

const STORAGE_KEY = "glyph.recent_errors.v1";
const MAX_ENTRIES = 50;
const DEDUPE_MS = 2000;

function load(): RecentErrorEntry[] {
  try {
    if (typeof localStorage === "undefined") return [];
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((x): x is RecentErrorEntry =>
        x && typeof x.code === "string" && typeof x.message === "string" && typeof x.at === "number"
      )
      .slice(0, MAX_ENTRIES);
  } catch {
    return [];
  }
}

function save(items: RecentErrorEntry[]) {
  try {
    if (typeof localStorage === "undefined") return;
    localStorage.setItem(STORAGE_KEY, JSON.stringify(items.slice(0, MAX_ENTRIES)));
  } catch { /* storage quota or private mode */ }
}

class RecentErrorsStore {
  items = $state<RecentErrorEntry[]>(load());
  private seq = this.items.reduce((m, x) => Math.max(m, x.id || 0), 0);

  /** Records an error code locally. Duplicate identical entries within 2 s are merged. */
  record(rawCode: string | null | undefined, message = ""): void {
    const code = normalizeErrorCode(rawCode);
    if (!code) return;
    const msg = message.trim();
    const now = Date.now();
    const top = this.items[0];
    if (top && top.code === code && top.message === msg && now - top.at < DEDUPE_MS) {
      top.at = now;
      save(this.items);
      return;
    }
    const entry: RecentErrorEntry = { id: ++this.seq, code, message: msg, at: now };
    this.items = [entry, ...this.items].slice(0, MAX_ENTRIES);
    save(this.items);
  }

  clear(): void {
    this.items = [];
    save([]);
  }

  formatAll(): string {
    return this.items
      .map((e) => {
        const ts = new Date(e.at).toISOString();
        const code = displayErrorCode(e.code);
        return e.message ? `[${ts}] ${code} — ${e.message}` : `[${ts}] ${code}`;
      })
      .join("\n");
  }
}

export const recentErrors = new RecentErrorsStore();

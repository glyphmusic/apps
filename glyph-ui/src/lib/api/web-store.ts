// Browser storage for settings, library, queue and player choices.
// IndexedDB serializes library edits. Other settings use localStorage.

const PREFIX = "glyph.web.";

export function load<T>(name: string): T | null {
  try {
    const raw = localStorage.getItem(PREFIX + name);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    return null;
  }
}

/** Mirror large caches in IndexedDB. The active library has its own
 *  read-modify-write transaction below. */
const big = (name: string) => name === "stats" || name === "guest_backup" || name.startsWith("account_lib.");

export function save(name: string, value: unknown) {
  let json: string;
  try {
    json = JSON.stringify(value);
  } catch {
    return;
  }
  try {
    localStorage.setItem(PREFIX + name, json);
  } catch {
    /* storage full or blocked: IndexedDB below keeps big entries */
    if (big(name)) {
      try { localStorage.removeItem(PREFIX + name); } catch { /* ignore */ }
    }
  }
  if (big(name)) void idbPut(name, json);
}

// ---- IndexedDB mirror ----
let dbp: Promise<IDBDatabase | null> | null = null;
function db(): Promise<IDBDatabase | null> {
  if (dbp) return dbp;
  dbp = new Promise((resolve) => {
    try {
      if (typeof indexedDB === "undefined") return resolve(null);
      const req = indexedDB.open("glyph-web", 1);
      req.onupgradeneeded = () => { req.result.createObjectStore("kv"); };
      req.onsuccess = () => {
        req.result.onversionchange = () => { req.result.close(); dbp = null; };
        resolve(req.result);
      };
      req.onerror = () => resolve(null);
      req.onblocked = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
  return dbp;
}
async function idbPut(name: string, json: string) {
  const d = await db();
  if (!d) return;
  try {
    d.transaction("kv", "readwrite").objectStore("kv").put(json, name);
  } catch { /* ignore */ }
}

const LIBRARY = PREFIX + "library";

function localLibrary(): string | null {
  try { return localStorage.getItem(LIBRARY); } catch { return null; }
}

function cacheLibrary(json: string, committed: boolean) {
  try { localStorage.setItem(LIBRARY, json); }
  catch {
    // Drop a smaller stale copy only once the larger one is safe in IndexedDB.
    if (committed) {
      try { localStorage.removeItem(LIBRARY); } catch { /* blocked */ }
    }
  }
}

/** IndexedDB serializes edits across tabs, even when localStorage is full.
 *  Read just the revision on the common path. Fetch the whole library on
 *  startup or when another tab committed a change. */
export class LibraryStorage {
  private revision?: number;

  async transact(edit: (updated: string | null) => string | undefined) {
    const d = await db();
    if (!d) {
      const run = () => {
        const next = edit(localLibrary());
        if (next !== undefined) cacheLibrary(next, false);
      };
      if (typeof navigator !== "undefined" && navigator.locks) await navigator.locks.request(LIBRARY, run);
      else run();
      return;
    }
    await new Promise<void>((resolve, reject) => {
      const tx = d.transaction("kv", "readwrite");
      const store = tx.objectStore("kv");
      const version = store.get("library.revision");
      let revision: number;
      let next: string | undefined;
      const apply = (json: string | null) => {
        try {
          next = edit(json);
          if (next === undefined) return;
          store.put(next, "library");
          store.put(++revision, "library.revision");
        } catch (error) {
          tx.abort();
          reject(error);
        }
      };
      version.onsuccess = () => {
        revision = version.result ?? 0;
        if (revision === this.revision) return apply(null);
        // Older versions saved synchronously in localStorage first. Their
        // mirror may be behind or the only copy when the quota was reached.
        const legacy = revision === 0 && localLibrary();
        if (legacy) return apply(legacy);
        const read = store.get("library");
        read.onsuccess = () => apply(read.result ?? null);
      };
      tx.onabort = () => {
        this.revision = undefined;
        reject(tx.error ?? new Error("Library transaction aborted"));
      };
      tx.oncomplete = () => {
        this.revision = revision;
        if (next !== undefined) cacheLibrary(next, true);
        resolve();
      };
    });
  }
}

/** Messages carry no library data. Always read the current committed copy,
 *  including when a suspended tab missed notifications. */
export function watchLibrary(refresh: () => void) {
  let channel: BroadcastChannel | undefined;
  try {
    channel = new BroadcastChannel(LIBRARY);
    channel.onmessage = refresh;
  } catch { /* storage events still work without BroadcastChannel */ }
  window.addEventListener("storage", (e) => {
    if (e.key === LIBRARY || e.key === PREFIX + "account" || e.key === null) refresh();
  });
  window.addEventListener("pageshow", (e) => { if (e.persisted) refresh(); });
  return () => channel?.postMessage(null);
}

/** A big entry from IndexedDB (used when localStorage had none). */
export async function loadBig<T>(name: string): Promise<T | null> {
  // Never hold up startup: a slow or stuck IndexedDB counts as "nothing saved".
  const timeout = new Promise<null>((r) => setTimeout(() => r(null), 1500));
  return Promise.race([readBig<T>(name), timeout]);
}
async function readBig<T>(name: string): Promise<T | null> {
  const d = await db();
  if (!d) return null;
  return new Promise((resolve) => {
    try {
      const req = d.transaction("kv", "readonly").objectStore("kv").get(name);
      req.onsuccess = () => {
        try { resolve(typeof req.result === "string" ? (JSON.parse(req.result) as T) : null); } catch { resolve(null); }
      };
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

export function remove(name: string) {
  try {
    localStorage.removeItem(PREFIX + name);
  } catch {
    /* ignore */
  }
  if (big(name)) {
    void db().then((d) => { try { d?.transaction("kv", "readwrite").objectStore("kv").delete(name); } catch { /* ignore */ } });
  }
}

const timers = new Map<string, number>();

/** Cancel any queued delayed save for `name`. */
export function cancelSoon(name: string) {
  clearTimeout(timers.get(name));
  timers.delete(name);
}

/** Save after a short pause, so many changes in a row write once. */
export function saveSoon(name: string, value: () => unknown, ms = 400) {
  clearTimeout(timers.get(name));
  timers.set(name, window.setTimeout(() => { timers.delete(name); save(name, value()); }, ms));
}

/** Random id of this browser for the server's rate limits (like the app's install id). */
export function installId(): string {
  let id = load<string>("install_id");
  if (!id || !/^[A-Za-z0-9_-]{8,64}$/.test(id)) {
    id = (crypto.randomUUID?.() ?? `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`).replace(/[^A-Za-z0-9_-]/g, "");
    save("install_id", id);
  }
  return id;
}

// Web player: Settings › Backup & share › Reset. Asking for it leaves a mark
// and reloads; the next start wipes everything this site keeps in the
// browser (localStorage, sessionStorage, IndexedDB, Cache Storage) before
// any part of Glyph reads it. Wiping on the next start means nothing the old
// page still saves on its way out (queue, likes) survives.
// Keep this file free of other imports: main.ts loads it before the app.

const MARK = "glyph.reset";
const KNOWN_DBS = ["glyph-web", "glyph-backgrounds"];

/** Marks the browser for a wipe; the caller reloads (restart.svelte.ts `restartApp`). */
export function markReset() {
  try { localStorage.setItem(MARK, "1"); } catch { /* blocked storage: nothing to wipe */ }
}

/** Wipes the browser's Glyph data when askReset left the mark. */
export async function wipeIfAsked() {
  try { if (localStorage.getItem(MARK) !== "1") return; } catch { return; }
  // Keep the "Glyph is restarting" mark (restart.svelte.ts): the screen stays up until the app is ready.
  let restarting: string | null = null;
  try { restarting = sessionStorage.getItem("glyph.restarting"); } catch { /* ignore */ }
  try { localStorage.clear(); } catch { /* ignore */ }
  try { sessionStorage.clear(); } catch { /* ignore */ }
  try { if (restarting) sessionStorage.setItem("glyph.restarting", restarting); } catch { /* ignore */ }
  const jobs: Promise<unknown>[] = [];
  try {
    let names = KNOWN_DBS;
    try {
      const found = (await indexedDB.databases?.()) ?? [];
      names = [...new Set([...KNOWN_DBS, ...found.map((d) => d.name).filter((n): n is string => !!n)])];
    } catch { /* older browsers: the known ones */ }
    for (const n of names) {
      jobs.push(new Promise<void>((done) => {
        const req = indexedDB.deleteDatabase(n);
        req.onsuccess = req.onerror = req.onblocked = () => done();
      }));
    }
  } catch { /* no IndexedDB */ }
  try {
    if (typeof caches !== "undefined") for (const k of await caches.keys()) jobs.push(caches.delete(k));
  } catch { /* no Cache Storage */ }
  // Another open tab can block a delete: never hold up the start for long.
  await Promise.race([Promise.all(jobs), new Promise((r) => setTimeout(r, 3000))]);
}

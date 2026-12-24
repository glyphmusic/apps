// Almost no free disk space: Windows and Glyph's own cache get slow then.
// The title bar shows a warning (Titlebar.svelte, TitlePopover.svelte).
import { backend } from "../api/backend";

interface DiskFree { free: number; total: number; drive: string }

/** Warn below this much free space. */
const LOW = 2 * 1024 ** 3;
const EVERY_MS = 10 * 60 * 1000;

export const disk = $state({ space: null as DiskFree | null, checking: false });

export const diskLow = () => !!disk.space && disk.space.free < LOW;

/** Asks for the free space now. */
export async function checkDisk() {
  if (disk.checking) return;
  disk.checking = true;
  try { disk.space = (await backend().call<DiskFree | null>("disk_free")) ?? null; }
  catch { /* Unknown is no reason to warn. */ }
  finally { disk.checking = false; }
}

/** Checks a moment after the start, then now and then. */
export function watchDisk() {
  const first = setTimeout(checkDisk, 4000);
  const timer = setInterval(checkDisk, EVERY_MS);
  return () => { clearTimeout(first); clearInterval(timer); };
}

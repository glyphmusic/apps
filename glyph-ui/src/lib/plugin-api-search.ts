// `plugin_api_search` for the web player's MCP (web-mcp.ts): everything a
// plugin can use or change, from reference.json of the plugins repo on
// GitHub (built by its scripts/build-reference.mjs). The same ranking as
// glyph_app::plugin_api::search and scripts/api.mjs.

export const REFERENCE_URL = "https://raw.githubusercontent.com/glyphmusic/plugins/main/reference.json";
const KEEP_MS = 6 * 3600e3;

export interface RefEntry { kind: string; name: string; text: string; perm?: string; url?: string }

let kept: { at: number; entries: RefEntry[] } | null = null;

async function reference(): Promise<RefEntry[]> {
  if (kept && Date.now() - kept.at < KEEP_MS) return kept.entries;
  try {
    const r = await fetch(REFERENCE_URL);
    if (!r.ok) throw new Error(`HTTP ${r.status}`);
    const j = (await r.json()) as { entries?: RefEntry[] };
    kept = { at: Date.now(), entries: j.entries ?? [] };
    return kept.entries;
  } catch (e) {
    // Offline: an older copy is better than nothing.
    if (kept) return kept.entries;
    throw new Error(`The plugin reference could not be loaded from GitHub (${(e as Error).message}).`);
  }
}

const WEIGHT: Record<string, number> = {
  function: 6, event: 6, field: 6, permission: 6,
  script: 5, "spacing part": 5, "corner part": 5, "home part": 5, "sidebar part": 5, "tab part": 5, "settings page": 5, "row type": 5, menu: 5, "css hook": 5, "css variable": 5,
  "sidebar position": 4, wasm: 3, doc: 2, icon: 2, text: 1,
};

/** Best first: (results, how many matched, how many words each has). */
export function searchEntries(entries: RefEntry[], query: string, kind = "", limit = 25): { hits: RefEntry[]; total: number; need: number } {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const k = kind.trim().toLowerCase();
  const pool = entries.filter((e) => !k || e.kind.startsWith(k) || e.kind.includes(k));
  const score = (e: RefEntry, need: number) => {
    const name = e.name.toLowerCase(), text = (e.text ?? "").toLowerCase();
    let s = 0, hits = 0;
    for (const w of words) {
      const inName = name.includes(w), inText = text.includes(w);
      if (!inName && !inText) continue;
      hits++;
      s += inName ? 20 + (name === w ? 60 : 0) + (name.split(/[.\-_ ›[\]]+/).includes(w) ? 15 : 0) : 3;
    }
    if (hits < need) return 0;
    // Texts plugins may not touch go last.
    return s + (WEIGHT[e.kind] ?? 1) * 4 - (e.kind === "text" && text.includes("(protected") ? 3 : 0);
  };
  let need = words.length;
  let found: [number, RefEntry][] = words.length ? [] : pool.map((e) => [1, e]);
  while (need > 0) {
    found = pool.map((e) => [score(e, need), e] as [number, RefEntry]).filter(([s]) => s > 0);
    if (found.length) break;
    need--;
  }
  found.sort((a, b) => b[0] - a[0] || a[1].kind.localeCompare(b[1].kind) || a[1].name.localeCompare(b[1].name));
  return { hits: found.slice(0, limit).map(([, e]) => e), total: found.length, need };
}

/** The tool's answer (like plugin_api.rs api_search). */
export async function pluginApiSearch(args: Record<string, unknown>) {
  const query = String(args.query ?? "").trim();
  const kind = String(args.kind ?? "");
  if (!query && !kind) throw new Error('query is missing (a few English words, like "spacing" or "toast").');
  const limit = typeof args.limit === "number" ? Math.max(1, Math.min(100, Math.floor(args.limit))) : 25;
  const { hits, total, need } = searchEntries(await reference(), query, kind, limit);
  const words = query.split(/\s+/).filter(Boolean).length;
  const out: Record<string, unknown> = {
    query,
    results: hits.map((e) => ({ kind: e.kind, name: e.name, text: e.text, ...(e.perm && e.perm !== "none" ? { perm: e.perm } : {}), ...(e.url ? { url: e.url } : {}) })),
    more: Math.max(0, total - hits.length),
  };
  if (kind) out.kind = kind;
  if (need < words) out.note = `Nothing has all the words; these have ${need} of ${words}.`;
  if (!hits.length) out.note = "Nothing found. Try fewer or other English words, or another kind.";
  return out;
}

import { app } from "../../state.svelte";
import { arrange, layout, type LayoutSpec } from "../../layout.svelte";

// Looks still address the original feeds. Expand them into the independently
// movable sections only after applying the look's order and visibility.
const feeds = ["greeting", "cards", "new_releases", "mixes", "recs", "recent", "community_played", "community_liked", "trending"];
const blocks = $derived(new Map((layout.shell.blocks ?? []).map((b) => ["block_" + b.id, b])));
const sources = $derived(arrange([...blocks.keys(), ...feeds], layout.areas.home));
const defaults = $derived.by(() => {
  const parts: string[] = [];
  for (const id of sources) {
    if (id === "trending") continue;
    if (id === "community_played" || id === "community_liked") {
      if (!parts.includes("charts")) parts.push("charts", "people");
    } else {
      if (id === "recs") parts.push("personalized");
      parts.push(id);
    }
  }
  return parts;
});

function read(key: string): LayoutSpec {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "{}");
    const ids = (v: unknown) => Array.isArray(v)
      ? v.filter((s): s is string => typeof s === "string" && /^[a-z0-9_-]{1,40}$/.test(s)).slice(0, 30) : [];
    return { order: ids(value.order), hide: ids(value.hide) };
  } catch { return {}; }
}

const key = $derived("glyph.home.layout:" + (app.account?.handle ?? ""));
let prefs = $derived(read(key));
const order = $derived(arrange(defaults, { order: prefs.order }));
const visible = $derived(order.filter((id) => !prefs.hide?.includes(id)));

function save(next: LayoutSpec) {
  prefs = next;
  try {
    if (next.order?.length || next.hide?.length) localStorage.setItem(key, JSON.stringify(next));
    else localStorage.removeItem(key);
  } catch { /* Keep the current layout in memory if storage is unavailable. */ }
}

export const homeSections = {
  get blocks() { return blocks; },
  get sources() { return sources; },
  get order() { return order; },
  get visible() { return visible; },
  get customized() { return !!(prefs.order?.length || prefs.hide?.length); },
  toggle(id: string, on: boolean) {
    const hide = new Set(prefs.hide);
    if (on) hide.delete(id); else hide.add(id);
    save({ ...prefs, hide: [...hide] });
  },
  move(id: string, target: string) {
    const next = [...order];
    const from = next.indexOf(id), to = next.indexOf(target);
    if (from < 0 || to < 0 || from === to) return;
    next.splice(from, 1);
    next.splice(to, 0, id);
    save({ ...prefs, order: next });
  },
  reset() { save({}); },
};

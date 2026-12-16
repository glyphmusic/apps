// Native layout choices from plugin looks (skin.ts, glyph_core::plugins).
// Settings always stays in the navigation so a look can be turned off.

export interface LayoutSpec { order?: string[]; hide?: string[] }
export type LayoutArea = "home" | "sidebar" | "tabs";

const sources = ["auto", "mix", "recs", "recent", "liked", "trending", "community_played", "community_liked"] as const;
export interface HomeBlock {
  id: string;
  source: typeof sources[number];
  style: "hero" | "rows" | "cards";
  title?: string | Record<string, string>;
  limit?: number;
}
export interface ShellSpec {
  navigation?: "rail" | "wide" | "top";
  player?: "bottom" | "inset" | "top";
  mobile?: "player-first" | "tabs-first";
  mix_art?: "glyph" | "track";
  transport?: LayoutSpec;
  tools?: LayoutSpec;
  blocks?: HomeBlock[];
}

// Web and preview manifests can reach the renderer without Rust validation.
// Ignore malformed sections before building keyed lists or rendering controls.
function validArea(area?: LayoutSpec) {
  return area && [area.order, area.hide].every((list) => list === undefined ||
    (Array.isArray(list) && list.length <= 30 && list.every((p) => typeof p === "string" && /^[a-z0-9_-]{1,40}$/.test(p))))
    ? area : undefined;
}

function readShell(s?: ShellSpec | null): ShellSpec {
  if (!s || typeof s !== "object") return {};
  const ids = new Set<string>();
  const blocks = Array.isArray(s.blocks) ? s.blocks.slice(0, 8).filter((b) => {
    if (!b || typeof b.id !== "string" || !/^[a-z0-9_-]{1,32}$/.test(b.id) || ids.has(b.id)
      || !sources.includes(b.source) || !["hero", "rows", "cards"].includes(b.style)
      || (b.limit !== undefined && (!Number.isInteger(b.limit) || b.limit < 1 || b.limit > 24))) return false;
    const title = b.title;
    const short = (v: unknown) => typeof v === "string" && [...v].length <= 80;
    if (title !== undefined && !short(title) && !(title && typeof title === "object" && !Array.isArray(title)
      && Object.entries(title).every(([k, v]) => /^[a-z]{2}$/.test(k) && short(v)))) return false;
    ids.add(b.id);
    return true;
  }) : [];
  const transport = validArea(s.transport);
  return {
    navigation: s.navigation === "rail" || s.navigation === "wide" || s.navigation === "top" ? s.navigation : undefined,
    player: s.player === "bottom" || s.player === "inset" || s.player === "top" ? s.player : undefined,
    mobile: s.mobile === "tabs-first" || s.mobile === "player-first" ? s.mobile : undefined,
    mix_art: s.mix_art === "track" ? "track" : "glyph",
    transport: transport && { order: transport.order, hide: transport.hide?.filter((p) => p !== "play") },
    tools: validArea(s.tools), blocks,
  };
}

export const layout = $state<{
  areas: Partial<Record<LayoutArea, LayoutSpec>>; sidebarRight: boolean; shell: ShellSpec;
  /** The user's own choice (Settings > Appearance); empty: the look decides. */
  pref: { side: "left" | "right" | ""; player: "bottom" | "top" | "" };
}>({
  areas: {}, sidebarRight: false, shell: {}, pref: { side: "", player: "" },
});

/** Sidebar (desktop) and profile button (mobile) on the right. */
export function sideRight(): boolean {
  return layout.pref.side ? layout.pref.side === "right" : layout.sidebarRight;
}

/** Where the desktop player sits: the user's choice wins over the look's. */
export function playerAt(): ShellSpec["player"] {
  const look = layout.shell.player;
  if (layout.pref.player === "top") return "top";
  if (layout.pref.player === "bottom") return look === "top" ? "bottom" : look;
  return look;
}

/**
 * Sets the layouts in use (first look per area wins) and where the sidebar
 * sits (right: the side panel opens on the left); empty brings Glyph's back.
 */
export function setLayouts(areas: Partial<Record<LayoutArea, LayoutSpec>>, sidebarRight = false, shell?: ShellSpec | null) {
  layout.areas = areas;
  layout.sidebarRight = sidebarRight;
  layout.shell = readShell(shell);
}

/**
 * `parts` (Glyph's order) as the look wants them: the parts it lists in
 * `order` first, the rest after in Glyph's order, without the hidden ones.
 * Names this version does not know are skipped. When a look would hide every
 * tab, Glyph's tabs stay.
 */
export function arrange<T extends string>(parts: readonly T[], spec: LayoutSpec | undefined, keepOne = false): T[] {
  if (!spec || !validArea(spec)) return [...parts];
  const known = new Set<string>(parts);
  const hide = new Set((spec.hide ?? []).filter((n) => known.has(n)));
  const first = (spec.order ?? []).filter((n, i, a): n is T => known.has(n) && a.indexOf(n) === i);
  const out = [...first, ...parts.filter((p) => !first.includes(p))].filter((p) => !hide.has(p));
  return keepOne && !out.length ? [...parts] : out;
}

// A look's spacing (LookSpec.spacing: 0.5 tight, 1 Glyph's, 2 very airy)
// for the whole interface, done like corners.ts: Glyph's components set
// their space in pixels in their own styles, so this scales every pixel
// padding, margin and gap in Glyph's style sheets (and in sheets loaded
// later). The looks' own style sheet is left alone. Scale 1 puts the
// original values back.
//
// A look can also set single parts (LookSpec.spacings): each rule is sorted
// into a part by what its selector styles (its last piece), see partOf.

const PROPS = [
  "padding-top", "padding-right", "padding-bottom", "padding-left",
  "margin-top", "margin-right", "margin-bottom", "margin-left",
  "row-gap", "column-gap",
];
/** Custom properties that hold space (`--gap`, `--page-x`, `--row-pad` …). */
const SPACE_VAR = /^--(?:gap|page-x|page-top|[a-z0-9-]*(?:gap|pad|space|spacing))$/;

/** Parts a look can space one by one (glyph_core::plugins::SPACING_PARTS). */
export type SpacingPart = "page" | "rows" | "grids" | "cards" | "sidebar" | "player" | "menus" | "dialogs" | "buttons" | "fields" | "settings";

/** What a selector's last piece names -> its part (first match wins). */
const PART_HINTS: [SpacingPart, RegExp][] = [
  ["player", /mini-?bar|mini-?player|player-?bar|now-?playing|\bnp\b|data-part="(?:player-bar|mini-player|mini-bar|now-playing)"/],
  ["dialogs", /sheet|modal|dialog|toast|popup|data-part="(?:dialog|toasts)"/],
  ["menus", /menu|ctx|tooltip|\btip\b|popover|dropdown|data-part="(?:menu|tooltip)"/],
  ["sidebar", /sidebar|\bside\b|\bnav\b|tab-?bar|data-part="(?:sidebar|tab-bar|side-panel)"/],
  ["settings", /setting|\bpref|data-part="settings"/],
  ["fields", /input|textarea|select|field|search/],
  ["rows", /\brow\b|\brows\b|\bli\b|item|entry|track|song/],
  ["grids", /grid|shelf|carousel|tiles?\b|\bwall\b/],
  ["buttons", /button|\bbtn|chip|pill|\btog|toggle|\bplay\b|action|\btab\b/],
  ["page", /:root|\bpage\b|\bmain\b|content|\bbody\b|data-part="page"|hero|header/],
];

/** The part a rule belongs to: what its selector's last piece styles. */
export function partOf(selector: string): SpacingPart {
  for (const sel of selector.toLowerCase().replace(/\.svelte-[a-z0-9]+/g, "").split(",")) {
    const last = sel.trim().split(/\s*[ >+~]\s*/).pop() ?? "";
    for (const [part, re] of PART_HINTS) if (re.test(last)) return part;
  }
  return "cards";
}

const originals = new WeakMap<CSSStyleDeclaration, [string, string, string][]>();
const partsOf = new WeakMap<CSSStyleDeclaration, SpacingPart>();
let scale = 1;
let parts: Partial<Record<SpacingPart, number>> = {};
let watching = false;

const scaleOf = (part: SpacingPart) => parts[part] ?? scale;

/** `value` with every pixel length times `k`. */
export function scaleSpace(value: string, k: number): string {
  return value.replace(/(-?\d*\.?\d+)px/g, (_, n: string) => `${Math.round(parseFloat(n) * k * 10) / 10}px`);
}

function fix(style: CSSStyleDeclaration, selector: string) {
  let orig = originals.get(style);
  if (!orig) {
    const vars = Array.from(style).filter((p) => p.startsWith("--") && SPACE_VAR.test(p));
    orig = [...PROPS, ...vars].map((p) => [p, style.getPropertyValue(p).trim(), style.getPropertyPriority(p)] as [string, string, string]).filter(([, v]) => v && v.includes("px"));
    if (!orig.length) return;
    originals.set(style, orig);
    partsOf.set(style, partOf(selector));
  }
  const k = scaleOf(partsOf.get(style) ?? "cards");
  for (const [p, v, prio] of orig) style.setProperty(p, k === 1 ? v : scaleSpace(v, k), prio);
}

function walk(rules: CSSRuleList) {
  for (const r of Array.from(rules)) {
    if ("style" in r && r.style instanceof CSSStyleDeclaration) fix(r.style, (r as CSSStyleRule).selectorText ?? "");
    const inner = (r as CSSGroupingRule).cssRules;
    if (inner) walk(inner);
  }
}

function fixSheet(sheet: CSSStyleSheet | null) {
  if (!sheet || (sheet.ownerNode as Element | null)?.id === "glyph-plugin-looks") return;
  try { walk(sheet.cssRules); } catch { /* another origin's sheet: not ours */ }
}

const fixAll = () => { for (const s of Array.from(document.styleSheets)) fixSheet(s); };
const clampK = (k: number) => Math.min(2, Math.max(0.5, Number.isFinite(k) ? k : 1));
const allOne = () => scale === 1 && Object.values(parts).every((v) => v === 1);

function watch() {
  if (watching || typeof MutationObserver === "undefined") return;
  watching = true;
  new MutationObserver((muts) => {
    if (allOne()) return;
    for (const m of muts) for (const n of Array.from(m.addedNodes)) {
      if (n instanceof HTMLStyleElement) fixSheet(n.sheet);
      else if (n instanceof HTMLLinkElement && n.rel === "stylesheet") {
        if (n.sheet) fixSheet(n.sheet);
        n.addEventListener("load", () => fixSheet(n.sheet), { once: true });
      }
    }
  }).observe(document.head, { childList: true });
}

/** Scales the space of the whole interface by `k` (0.5 to 2; 1 = Glyph's), and single parts by their own. */
export function setSpacingScale(k: number, each: Partial<Record<SpacingPart, number>> = {}) {
  if (typeof document === "undefined") return;
  k = clampK(k);
  const next: Partial<Record<SpacingPart, number>> = {};
  for (const [p, v] of Object.entries(each)) next[p as SpacingPart] = clampK(v as number);
  if (k === scale && JSON.stringify(next) === JSON.stringify(parts)) return;
  scale = k;
  parts = next;
  document.documentElement.style.setProperty("--space-k", String(k));
  fixAll();
  if (!allOne()) watch();
}

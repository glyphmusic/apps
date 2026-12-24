// Looks of enabled plugins (glyph_core::plugins::LookSpec): font, corner
// roundness, replaced icons and a style sheet for the whole interface
// (every window, menu, dialog, toast and the mini player). The backend has
// checked the style sheet (only the look's own files in url(), sent here
// inlined as data: addresses; no @import; balanced braces) and checks again
// here before it goes in.
//
// App.svelte pauses every look while Settings › Plugins or a plugin's
// install warning is open: there a look can always be turned off, and the
// plugin warnings always look like Glyph.
//
// Hooks for plugin makers that stay stable: `[data-skin]` (the main window),
// `html[data-playing="true" | "false"]` (live playback state),
// `html[data-song-action="play" | "pause" | "next" | "prev" | "like" | "unlike" | "seek"]`
// (brief pulse on user song actions so skins can react with CSS animations),
// `[data-part="song-deco-cover" | "song-deco-title" | "song-deco-row"]` (what
// plugins put on songs, plugin-songs.svelte.ts), the root's `--space-k`,
// `[data-part="titlebar" | "search-field" | "sidebar" | "page" | "side-panel" | "player-bar" |
// "settings" | "menu" | "dialog" | "toasts" | "tooltip" | "mini-player" |
// "tab-bar" | "mini-bar" | "now-playing" | "now-playing-cover"]`.
import { watchSkinScroll } from "./skin-scroll";
import { animateFrames, animationFps } from "./animation-frames";
import { activity } from "./window-activity.svelte";
import { animateUi } from "./ui.svelte";
import { setIconOverrides } from "./icon-overrides.svelte";
import { setCornerScale, type CornerPart } from "./corners";
import { setSpacingScale, type SpacingPart } from "./spacing";
import { setLayouts, type LayoutArea, type LayoutSpec, type ShellSpec } from "./layout.svelte";
import type { SplashSpec } from "./overlays/splash-art";

export interface PluginLook {
  plugin: string; font: string; radius: number | null; radii?: Record<string, number>; css: string;
  /** Space between and inside things: 0.5 tight, 1 Glyph's, 2 airy; and per part (spacing.ts). */
  spacing?: number | null; spacings?: Record<string, number>;
  /** The plugin's own text font as a data: address (font: ""). */
  font_data?: string | null;
  /** Monospaced font: Glyph's font name, or the plugin's own as mono_data. */
  mono?: string; mono_data?: string | null;
  /** Order and hidden parts of the home page, sidebar and phone tabs. */
  home?: LayoutSpec | null; sidebar?: LayoutSpec | null; tabs?: LayoutSpec | null;
  /** "left" (Glyph's) or "right", "" = not set. */
  sidebar_position?: string;
  shell?: ShellSpec | null;
  /** Own startup animation (splash-art.ts). */
  splash?: SplashSpec | null;
  /** Replaced icons: name -> SVG text. */
  icons?: Record<string, string>;
  /** Optional hover-state icons: name -> SVG text shown on parent button hover. */
  icons_hover?: Record<string, string>;
  /** Hover animation overrides per icon name ("none" disables built-in hover motion). */
  icon_hover?: Record<string, string>;
  /** A theme plugin's look: only while its theme is picked. */
  theme?: boolean;
}

/** The looks in use: extensions' always, a theme's only while it is the theme. */
export function activeLooks(looks: PluginLook[], theme: string, own: string[] = []): PluginLook[] {
  return looks.filter((l) => !l.theme || theme === `plugin:${l.plugin}`).map((l) => withoutOwn(l, own));
}

/** A look without the parts where the user keeps their own setting
 *  (config.plugins.own, "<plugin>/<part>"; plugins-state overrideParts). */
function withoutOwn(l: PluginLook, own: string[]): PluginLook {
  const has = (part: string) => own.includes(`${l.plugin}/${part}`);
  if (!own.some((k) => k.startsWith(`${l.plugin}/`))) return l;
  const c: PluginLook = { ...l };
  if (has("font")) { c.font = ""; c.font_data = null; }
  if (has("mono")) { c.mono = ""; c.mono_data = null; }
  if (has("corners")) { c.radius = null; c.radii = {}; }
  if (has("splash")) c.splash = null;
  if (has("sidebar_position")) c.sidebar_position = "";
  if (has("layout")) { c.home = null; c.sidebar = null; c.tabs = null; c.shell = null; }
  if (has("icons")) { c.icons = {}; c.icons_hover = {}; c.icon_hover = {}; }
  if (has("background")) c.css = "";
  return c;
}

/** System font stacks; a style sheet can bring its own with @font-face. */
const FONTS: Record<string, string> = {
  figtree: 'Figtree, Inter, system-ui, -apple-system, "Segoe UI", sans-serif',
  onest: 'Onest, Inter, system-ui, -apple-system, "Segoe UI", sans-serif',
  inter: 'Inter, system-ui, -apple-system, "Segoe UI", sans-serif',
  system: 'system-ui, -apple-system, "Segoe UI", Roboto, Ubuntu, Cantarell, sans-serif',
  rounded: 'ui-rounded, "SF Pro Rounded", "Nunito", "Varela Round", "Quicksand", system-ui, sans-serif',
  serif: 'ui-serif, "New York", Georgia, Cambria, "Times New Roman", serif',
  mono: '"JetBrains Mono", Consolas, "Cascadia Mono", Menlo, monospace',
};
const BASE_RADIUS = 10;

/** Limit paint-heavy decorations even on high-refresh desktop displays.
 * Only inspect the validated plugin sheet. Leave controls, finite effects,
 * transform animations and plugin-defined timing curves alone.
 * Returns the names of the animations it limited. */
function limitDecorations(rules: CSSRuleList, fps: number): Set<string> {
  const limited = new Set<string>();
  const tracks: CSSKeyframesRule[] = [];
  const durations = new Map<string, number>();
  function visit(list: CSSRuleList) {
    for (const rule of Array.from(list)) {
      if (rule instanceof CSSKeyframesRule) {
        tracks.push(rule);
      } else if (rule instanceof CSSStyleRule) {
        const s = rule.style;
        if (!s.animationName) continue;
        const duration = s.animationDuration;
        const seconds = parseFloat(duration) / (duration.endsWith("ms") ? 1000 : 1);
        const decoration = s.animationIterationCount === "infinite" && s.animationTimingFunction === "linear"
          && s.animationPlayState === "running" && !s.animationName.includes(",")
          && rule.selectorText.split(",").every((part) => /::(before|after)$/.test(part.trim()));
        // Keyframes can be shared. Only change them when all uses agree.
        for (const name of s.animationName.split(/,\s*/)) {
          const previous = durations.get(name);
          durations.set(name, decoration && (previous === undefined || previous === seconds) ? seconds : 0);
        }
      } else if ("cssRules" in rule) {
        visit((rule as CSSGroupingRule).cssRules);
      }
    }
  }
  visit(rules);
  for (const track of tracks) {
    const seconds = durations.get(track.name);
    if (!seconds || !Number.isFinite(seconds) || seconds < 1) continue;
    const frames = Array.from(track.cssRules) as CSSKeyframeRule[];
    if (!frames.length) continue;
    const props = Array.from(frames[0].style);
    if (!props.some((p) => /^(background|box-shadow|filter|mask)/.test(p))) continue;
    // Leave mixed property tracks, grouped offsets and custom easing alone.
    if (frames.some(f => f.keyText.includes(",") || f.style.animationTimingFunction
      || f.style.length !== props.length || props.some(p => !f.style.getPropertyValue(p)))) continue;
    // CSS restarts steps at every keyframe. Divide the total frame count
    // at the actual offsets so shorter segments do not run at a higher fps.
    frames.sort((a, b) => parseFloat(b.keyText) - parseFloat(a.keyText));
    limited.add(track.name);
    const total = Math.round(seconds * fps);
    let end = total;
    for (const f of frames) {
      const start = Math.round(parseFloat(f.keyText) / 100 * total);
      if (end > start) f.style.animationTimingFunction = `steps(${end - start})`;
      end = start;
    }
  }
  return limited;
}

// Phones: the browser works on a running decoration (falling snow) at the
// display's full rate, also between its steps, for as long as the app is
// open (#111). So they stand still there and one slow loop moves them on.
const PHONE_DECORATION_FPS = 12;
let slowNames = new Set<string>();
const slowed = new Set<CSSAnimation>();
let stopSlow: (() => void) | undefined;
let slowAt = 0;

function slowDecorations(names: Set<string>) {
  document.removeEventListener("animationstart", slowStarted);
  slowNames = names;
  for (const a of slowed) if (!names.has(a.animationName)) {
    slowed.delete(a);
    if (!stylesPause(a)) a.play();
  }
  if (!names.size) return;
  document.addEventListener("animationstart", slowStarted);
  for (const a of document.getAnimations()) slowDown(a);
}
function slowStarted(e: AnimationEvent) {
  if (!slowNames.has(e.animationName) || !(e.target instanceof Element)) return;
  for (const a of e.target.getAnimations({ subtree: true })) slowDown(a);
}
/** Styles can still ask for a pause (Compact.svelte: the page under the
 *  player), but that no longer reaches an animation a script has paused. */
function stylesPause(a: CSSAnimation) {
  const effect = a.effect as KeyframeEffect | null;
  return !effect?.target || getComputedStyle(effect.target, effect.pseudoElement).animationPlayState === "paused";
}
function slowDown(a: Animation) {
  if (!(a instanceof CSSAnimation) || !slowNames.has(a.animationName) || a.playState === "idle") return;
  // Also one that styles hold still for now (the prepared player): it would
  // start at full rate later, without another event.
  a.pause();
  slowed.add(a);
  if (stopSlow) return;
  slowAt = performance.now();
  stopSlow = animateFrames(moveSlowed, undefined, () => PHONE_DECORATION_FPS);
}
function moveSlowed(now: number) {
  const passed = Math.min(250, Math.max(0, now - slowAt));
  slowAt = now;
  for (const a of slowed) {
    if (a.playState === "idle" || !(a.effect as KeyframeEffect | null)?.target?.isConnected) slowed.delete(a);
    // watchWindowActivity lets animations run again after a break.
    else if (a.playState === "running") a.pause();
  }
  if (!activity.hidden && activity.focused && !activity.thermalLimited) {
    // Read all, then write: one style pass per step instead of one for each.
    const moving = [...slowed].filter((a) => !stylesPause(a));
    for (const a of moving) a.currentTime = Number(a.currentTime ?? 0) + passed;
  }
  if (slowed.size) return;
  stopSlow?.();
  stopSlow = undefined;
}

let stopScroll: (() => void) | undefined;
let styleEl: HTMLStyleElement | null = null;
let actionTimer = 0;
let prevOptAttrs = new Set<string>();
let prevOptVars = new Set<string>();

export type SkinSongAction = "play" | "pause" | "next" | "prev" | "like" | "unlike" | "seek";

/** Mirrors non-secret plugin setting values onto `<html>` as `data-opt-<plugin>-<item>`
 *  and (for numbers) `--opt-<plugin>-<item>`, so look CSS can react live to settings. */
export function applySkinOptions(sections: { plugin: string; items: { id: string; value?: unknown; secret?: boolean }[] }[]) {
  if (typeof document === "undefined") return;
  const el = document.documentElement;
  const nextAttrs = new Set<string>();
  const nextVars = new Set<string>();
  for (const s of sections) {
    for (const i of s.items) {
      if (i.secret) continue;
      if (typeof i.value !== "boolean" && typeof i.value !== "string" && typeof i.value !== "number") continue;
      const slug = `${s.plugin}-${i.id}`.toLowerCase().replace(/[^a-z0-9-]/g, "-");
      const attr = `data-opt-${slug}`;
      nextAttrs.add(attr);
      if (el.getAttribute(attr) !== String(i.value)) el.setAttribute(attr, String(i.value));
      if (typeof i.value === "number" && Number.isFinite(i.value)) {
        const cssVar = `--opt-${slug}`;
        nextVars.add(cssVar);
        if (el.style.getPropertyValue(cssVar) !== String(i.value)) el.style.setProperty(cssVar, String(i.value));
      }
    }
  }
  for (const a of prevOptAttrs) if (!nextAttrs.has(a)) el.removeAttribute(a);
  for (const v of prevOptVars) if (!nextVars.has(v)) el.style.removeProperty(v);
  prevOptAttrs = nextAttrs;
  prevOptVars = nextVars;
}

/** Mirrors playback state onto `<html>` so skins can react via `html[data-playing="true"]`. */
export function setSkinPlaying(playing: boolean) {
  if (typeof document === "undefined") return;
  const v = playing ? "true" : "false";
  if (document.documentElement.dataset.playing !== v) document.documentElement.dataset.playing = v;
}

/** Pulses `html[data-song-action="..."]` briefly so skins can animate on song actions,
 *  and shakes snow off any snow-capped player bar. */
export function pulseSkinAction(action: SkinSongAction) {
  if (typeof document === "undefined") return;
  const el = document.documentElement;
  if (el.dataset.songAction === action) {
    delete el.dataset.songAction;
    void el.offsetWidth;
  }
  el.dataset.songAction = action;
  clearTimeout(actionTimer);
  actionTimer = window.setTimeout(() => {
    if (el.dataset.songAction === action) delete el.dataset.songAction;
  }, 750);
  if (!jollySnow) return;
  // The mobile full player covers the mini bar while it is open, so its cover art
  // (which may carry a snowdrift) takes the shake instead of the hidden bar.
  const cover = document.querySelector<HTMLElement>(
    '[data-part="now-playing-cover"], [data-part="now-playing"] .car, [data-part="now-playing"] .bleed-hero',
  );
  const bar =
    (cover?.closest("[inert]") ? null : cover) ??
    document.querySelector<HTMLElement>('[data-part="player-bar"], [data-part="mini-player"], [data-part="mini-bar"]');
  // The phone keeps its folded mini player in the page, without a box.
  if (bar?.getClientRects().length) {
    const wind = action === "next" ? -28 : action === "prev" ? 28 : 0;
    const count = action === "next" || action === "prev" || action === "play" ? 9 : 6;
    pulseSkinType(bar, { wind, count, drop: action === "seek" ? 0.06 : 0.12 });
  }
}

let jollySnow = false;
const snowState = new Map<HTMLElement, { level: number; jolt: number; idle: number; stop?: () => void }>();

function clearSnow() {
  for (const [el, state] of snowState) {
    clearTimeout(state.jolt);
    clearTimeout(state.idle);
    state.stop?.();
    el.style.removeProperty("--snow-level");
    delete el.dataset.typing;
  }
  snowState.clear();
  document.querySelectorAll(".skin-snow-puff").forEach((p) => p.remove());
}

/** Shakes off tiny snow particles from a snow-capped element (search field or player bar),
 *  lowers `--snow-level`, and slowly refills it back to 1 after a pause. Only runs when
 *  the active skin actually draws a `::before` layer on `el`. */
export function pulseSkinType(
  el: HTMLElement | null | undefined,
  opts?: { wind?: number; count?: number; drop?: number },
) {
  if (!jollySnow || !el || typeof document === "undefined" || typeof window === "undefined") return;
  const root = document.documentElement;
  if (root.classList.contains("reduce-motion") || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;
  if (root.getAttribute("data-opt-jolly-snow") === "false" || root.getAttribute("data-opt-jolly-snow-caps") === "false" || root.getAttribute("data-opt-jolly-playback-motion") === "false") return;
  const before = getComputedStyle(el, "::before");
  if (!before || before.content === "none" || before.display === "none") return;

  let s = snowState.get(el);
  if (!s) {
    s = { level: 1, jolt: 0, idle: 0 };
    snowState.set(el, s);
  }
  s.stop?.();
  clearTimeout(s.idle);
  clearTimeout(s.jolt);

  const drop = opts?.drop ?? 0.11;
  s.level = Math.max(0.24, s.level - drop);
  el.style.setProperty("--snow-level", s.level.toFixed(3));
  el.dataset.typing = "true";
  s.jolt = window.setTimeout(() => { delete el.dataset.typing; }, 190);

  const rect = el.getBoundingClientRect();
  if (rect.width > 20 && document.body) {
    const baseCount = opts?.count ?? (4 + Math.floor(Math.random() * 3));
    const wind = opts?.wind ?? 0;
    for (let i = 0; i < baseCount; i++) {
      const p = document.createElement("span");
      p.className = "skin-snow-puff";
      const size = 2.0 + Math.random() * 2.9;
      const x = rect.left + 14 + Math.random() * Math.max(10, rect.width - 28);
      const y = rect.top - 2 - Math.random() * 6 * s.level;
      const dx = wind + (Math.random() - 0.5) * 42;
      const dy = 18 + Math.random() * 34;
      const lift = -4 - Math.random() * 8;
      const dur = 540 + Math.random() * 440;
      p.style.cssText =
        `left:${x.toFixed(1)}px;top:${y.toFixed(1)}px;width:${size.toFixed(1)}px;height:${size.toFixed(1)}px;` +
        `--sx:${dx.toFixed(1)}px;--sy:${dy.toFixed(1)}px;--sl:${lift.toFixed(1)}px;--sd:${dur.toFixed(0)}ms;`;
      document.body.appendChild(p);
      p.addEventListener("animationend", () => p.remove(), { once: true });
      window.setTimeout(() => p.remove(), dur + 120);
    }
  }

  // Wait a few seconds after typing stops, then slowly accumulate snow back up
  const st = s;
  st.idle = window.setTimeout(() => {
    let last = performance.now();
    st.stop = animateUi((now) => {
      const dt = Math.max(0, Math.min(100, now - last)) / 1000;
      last = now;
      st.level = Math.min(1, st.level + dt * 0.09);
      if (st.level < 1) el.style.setProperty("--snow-level", st.level.toFixed(3));
      else {
        st.stop?.();
        snowState.delete(el);
        el.style.removeProperty("--snow-level");
      }
    });
  }, 4500);
}

/** A plugin's own font file, in use everywhere: its @font-face and the stack. */
function ownFont(plugin: string, kind: "text" | "mono", data: string): { face: string; stack: string } | null {
  if (!data.startsWith("data:font/") || /["\\<\s()]/.test(data)) return null;
  const family = `glyph-look-${kind}-${plugin.replace(/[^a-z0-9-]/g, "")}`;
  const fallback = kind === "mono" ? FONTS.mono : FONTS.figtree;
  return {
    face: `@font-face { font-family: "${family}"; src: url("${data}"); font-weight: 100 900; font-style: normal; font-display: block; }`,
    stack: `"${family}", ${fallback}`,
  };
}

/** The first look's font of `kind`: (stack, @font-face or ""). */
function pickFont(looks: PluginLook[], kind: "text" | "mono"): { face: string; stack: string } | null {
  for (const l of looks) {
    const name = kind === "text" ? l.font : l.mono;
    const data = kind === "text" ? l.font_data : l.mono_data;
    if (data) {
      const own = ownFont(l.plugin, kind, data);
      if (own) return own;
    }
    if (name && FONTS[name]) return { face: "", stack: FONTS[name] };
  }
  return null;
}

/** Applies the looks (plugins sorted by name; the first font / radius / icon wins). */
export function applyLooks(looks: PluginLook[], performanceMode = false, phone = false) {
  if (typeof document === "undefined") return;
  const root = document.documentElement.style;
  const font = pickFont(looks, "text");
  if (font) root.setProperty("--font", font.stack);
  else root.removeProperty("--font");
  const mono = pickFont(looks, "mono");
  if (mono) root.setProperty("--mono", mono.stack);
  else root.removeProperty("--mono");
  const faces = [font?.face, mono?.face].filter((f): f is string => !!f);
  const radius = looks.find((l) => l.radius != null && Number.isFinite(l.radius))?.radius;
  if (radius != null) {
    const k = Math.min(2, Math.max(0, radius));
    root.setProperty("--radius", `${Math.round(BASE_RADIUS * k * 10) / 10}px`);
    root.setProperty("--radius-k", String(k));
  } else {
    root.removeProperty("--radius");
    root.removeProperty("--radius-k");
  }
  // Single parts (radii): for each part the first look that names it wins.
  const parts: Partial<Record<CornerPart, number>> = {};
  for (const l of [...looks].reverse()) {
    for (const [p, v] of Object.entries(l.radii ?? {})) if (Number.isFinite(v)) parts[p as CornerPart] = v;
  }
  setCornerScale(radius ?? 1, parts);
  // Space works like corners: the first look that sets it wins, parts one by one.
  const spacing = looks.find((l) => l.spacing != null && Number.isFinite(l.spacing))?.spacing;
  const spaceParts: Partial<Record<SpacingPart, number>> = {};
  for (const l of [...looks].reverse()) {
    for (const [p, v] of Object.entries(l.spacings ?? {})) if (Number.isFinite(v)) spaceParts[p as SpacingPart] = v;
  }
  setSpacingScale(spacing ?? 1, spaceParts);
  const icons: Record<string, string> = {};
  const iconsHover: Record<string, string> = {};
  const iconHovers: Record<string, string> = {};
  for (const l of [...looks].reverse()) {
    Object.assign(icons, l.icons ?? {});
    Object.assign(iconsHover, l.icons_hover ?? {});
    Object.assign(iconHovers, l.icon_hover ?? {});
  }
  setIconOverrides(icons, iconHovers, iconsHover);
  const areas: Partial<Record<LayoutArea, LayoutSpec>> = {};
  for (const a of ["home", "sidebar", "tabs"] as const) {
    const spec = looks.find((l) => l[a])?.[a];
    if (spec) areas[a] = spec;
  }
  const side = looks.find((l) => l.sidebar_position === "left" || l.sidebar_position === "right")?.sidebar_position;
  setLayouts(areas, side === "right", looks.find((l) => l.shell)?.shell);
  const sheets = looks.filter((l) => l.css.trim() && safe(l.css));
  // Other themes and the built-in player also use ::before for decoration.
  const active = sheets.some((l) => l.plugin === "jolly");
  if (jollySnow && !active) clearSnow();
  jollySnow = active;
  if (!sheets.length && !faces.length) {
    stopScroll?.();
    stopScroll = undefined;
    slowDecorations(new Set());
    styleEl?.remove();
    styleEl = null;
    return;
  }
  if (!styleEl) {
    styleEl = document.createElement("style");
    styleEl.id = "glyph-plugin-looks";
  }
  // Keep the parsed sheet and running animations when settings change.
  const css = [...faces, ...sheets.map((l) => `/* plugin: ${l.plugin} */\n${l.css}`)].join("\n\n");
  const thermalLimited = (window as Window & { __glyphThermalLimited?: boolean }).__glyphThermalLimited === true;
  const fps = animationFps(performanceMode || thermalLimited);
  const rate = phone ? "phone" : String(fps);
  if (styleEl.isConnected && styleEl.dataset.fps === rate && styleEl.textContent === css) return;
  styleEl.dataset.fps = rate;
  document.head.appendChild(styleEl);
  // Fonts first: a style sheet can still set --font itself.
  stopScroll?.();
  stopScroll = css.includes("--glyph-scroll-motion") ? watchSkinScroll() : undefined;
  styleEl.textContent = css;
  const limited = styleEl.sheet ? limitDecorations(styleEl.sheet.cssRules, fps) : new Set<string>();
  slowDecorations(phone ? limited : new Set());
}

/** Last check before the sheet goes in: url() only with inlined data, nothing else that loads, balanced braces. */
function safe(css: string): boolean {
  const low = css.toLowerCase();
  if (["@import", "image-set(", "image(", "src(", "element(", "expression(", "javascript:", "\\", "<"].some((b) => low.includes(b))) return false;
  for (let i = low.indexOf("url("); i >= 0; i = low.indexOf("url(", i + 4)) {
    if (!css.startsWith('url("data:', i)) return false;
  }
  let depth = 0;
  for (const ch of css.replace(/\/\*[\s\S]*?\*\//g, "").replace(/"[^"\n]*"|'[^'\n]*'/g, "")) {
    if (ch === "{") depth++;
    else if (ch === "}" && --depth < 0) return false;
  }
  return depth === 0;
}

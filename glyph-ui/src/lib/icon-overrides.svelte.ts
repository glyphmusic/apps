// Icons a plugin's look replaces (skin.ts): icon name -> CSS mask address,
// optional hover-state SVG masks (`look.icons_hover`), and per-icon hover
// animations (`look.icon_hover`).
// Icon.svelte reads these before Glyph's own set. Drawn as a mask in the text
// colour, like Glyph's icons; an SVG used as a mask never runs anything.

export type IconHover = "none" | "hop" | "wiggle" | "grow" | "spin" | "turn" | "swing" | "sparkle" | "shake" | "lid" | "glow" | "ring" | "scan" | "gears";

const VALID_HOVERS = new Set<string>(["none", "hop", "wiggle", "grow", "spin", "turn", "swing", "sparkle", "shake", "lid", "glow", "ring", "scan", "gears"]);

export const iconOv = $state<{
  masks: Record<string, string>;
  hoverMasks: Record<string, string>;
  hovers: Record<string, IconHover>;
  style: "filled" | "outline";
}>({
  masks: {},
  hoverMasks: {},
  hovers: {},
  style: "filled",
});

/** Sets the built-in icon style ("filled" or "outline"). */
export function setIconStyle(style: "filled" | "outline") {
  iconOv.style = style;
}

function toMasks(svgs: Record<string, string>): Record<string, string> {
  const masks: Record<string, string> = {};
  for (const [name, svg] of Object.entries(svgs)) {
    if (!/^[a-z0-9-]{1,40}$/.test(name) || !svg.includes("<svg")) continue;
    // Encoded into a data address and drawn as a mask: comments do no harm.
    const solid = svg.replace(/currentColor/g, "#fff").replace(/\s+/g, " ").trim();
    masks[name] = `url("data:image/svg+xml,${encodeURIComponent(solid)}")`;
  }
  return masks;
}

/** Sets the replaced icons (name -> SVG text), optional hover SVGs, and hover motions. */
export function setIconOverrides(
  svgs: Record<string, string>,
  hovers: Record<string, string> = {},
  hoverSvgs: Record<string, string> = {},
) {
  const nextHovers: Record<string, IconHover> = {};
  for (const [name, motion] of Object.entries(hovers)) {
    if (/^[a-z0-9-]{1,40}$/.test(name) && VALID_HOVERS.has(motion)) nextHovers[name] = motion as IconHover;
  }
  iconOv.masks = toMasks(svgs);
  iconOv.hoverMasks = toMasks(hoverSvgs);
  iconOv.hovers = nextHovers;
}

/** Hover motion for an icon: a plugin's `look.icon_hover` overrides Glyph's default ("none" turns it off). */
export function iconHover(name: string, fallback = ""): string {
  const ov = iconOv.hovers[name];
  if (ov === "none") return "";
  return ov ?? fallback;
}

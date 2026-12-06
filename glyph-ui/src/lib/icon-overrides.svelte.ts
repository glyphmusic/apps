// Icons a plugin's look replaces (skin.ts): icon name -> CSS mask address.
// Icon.svelte reads these before Glyph's own set. Drawn as a mask in the text
// colour, like Glyph's icons; an SVG used as a mask never runs anything.
export const iconOv = $state<{ masks: Record<string, string>; style: "filled" | "outline" }>({ masks: {}, style: "filled" });

/** Sets the built-in icon style ("filled" or "outline"). */
export function setIconStyle(style: "filled" | "outline") {
  iconOv.style = style;
}

/** Sets the replaced icons (name -> SVG text); empty brings Glyph's back. */
export function setIconOverrides(svgs: Record<string, string>) {
  const masks: Record<string, string> = {};
  for (const [name, svg] of Object.entries(svgs)) {
    if (!/^[a-z0-9-]{1,40}$/.test(name) || !svg.includes("<svg")) continue;
    // Encoded into a data address and drawn as a mask: comments do no harm.
    const solid = svg.replace(/currentColor/g, "#fff").replace(/\s+/g, " ").trim();
    masks[name] = `url("data:image/svg+xml,${encodeURIComponent(solid)}")`;
  }
  iconOv.masks = masks;
}

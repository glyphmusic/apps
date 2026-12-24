import { cubicOut } from "svelte/easing";
import { fade, fly, type FadeParams, type TransitionConfig } from "svelte/transition";
import { drop } from "../motion";
import { glassActive } from "./glass.svelte";

// A browser stops blurring the page behind an element while one of its
// parents is translucent. A panel that fades as a whole would open without
// its blur and snap to glass on the last frame. Fade the material and the
// content separately instead: glass.css reads both properties.
function split<P>(transition: (node: Element, params?: P) => TransitionConfig) {
  return (node: Element, params?: P): TransitionConfig => {
    const config = transition(node, params);
    const css = config.css;
    if (!css || !glassActive()) return config;
    return {
      ...config,
      css: (t, u) => css(t, u).replace(/opacity:\s*([^;]+)/, "--rg-enter:$1; --rg-fade:opacity($1)"),
    };
  };
}

/** For glass surfaces and for wrappers that hold one. */
export const glassFade = split(fade);
export const glassFly = split(fly);
export const glassDrop = split(drop);

/** The dimmed layer behind a sheet. The sheet inside slides, so only the
 *  color of the layer fades. */
export function scrim(node: Element, params: FadeParams = {}): TransitionConfig {
  const config = fade(node, params);
  if (!glassActive()) return config;
  const color = getComputedStyle(node).backgroundColor;
  return {
    ...config,
    easing: params.easing ?? cubicOut,
    css: t => `background-color:color-mix(in srgb, ${color} ${t * 100}%, transparent)`,
  };
}

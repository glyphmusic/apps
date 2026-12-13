import { fmtTime } from "../fmt";
import { t } from "../i18n.svelte";

export interface SliderProps {
  ariaLabel: string;
  valueText?: string;
  keyStep?: number;
  disabled?: boolean;
}

export function seekSlider(duration: number | null | undefined, fraction: number, seek: (seconds: number) => void) {
  const d = duration && Number.isFinite(duration) && duration > 0 ? duration : 0;
  // Normalize fractional arithmetic to milliseconds before formatting or seeking.
  const seconds = (f: number) => Math.min(d, Math.max(0, Math.round(f * d * 1000) / 1000));
  return {
    value: fraction,
    onpick: (f: number) => { if (d) seek(seconds(f)); },
    ariaLabel: t("player.position"),
    valueText: d ? `${fmtTime(seconds(fraction))} / ${fmtTime(d)}` : undefined,
    disabled: !d,
    keyStep: d ? 5 / d : 0,
  };
}

export function sliderKey(e: KeyboardEvent, value: number, step: number, pick: (f: number) => void) {
  if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || e.isComposing || e.defaultPrevented) return;
  let next: number;
  switch (e.key) {
    case "ArrowUp": case "ArrowRight": next = value + step; break;
    case "ArrowDown": case "ArrowLeft": next = value - step; break;
    case "PageUp": next = value + 5 * step; break;
    case "PageDown": next = value - 5 * step; break;
    case "Home": next = 0; break;
    case "End": next = 1; break;
    default: return;
  }
  e.preventDefault();
  e.stopPropagation();
  pick(Math.min(1, Math.max(0, next)));
}

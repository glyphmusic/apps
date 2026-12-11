import type { LyricLine, LyricWord } from "../../api/types";

/** Preserve the first future timestamp as a stop point, even when a
 * provider sends lines out of order. Desktop skips untimed lines and
 * the compact view treats them as starting at zero. */
export function lineLookup(lines: LyricLine[], untimed: number | null = null) {
  const starts: number[] = [];
  const indices: number[] = [];
  let latest = -Infinity;
  for (let i = 0; i < lines.length; i++) {
    const time = lines[i].time_ms ?? untimed;
    if (time == null) continue;
    latest = Math.max(latest, time);
    starts.push(latest);
    indices.push(i);
  }
  return (ms: number) => {
    let lo = 0, hi = starts.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (starts[mid] <= ms) lo = mid + 1;
      else hi = mid;
    }
    return lo ? indices[lo - 1] : -1;
  };
}

/** Cache timings for the active line. Only touch the DOM for changed fills,
 * including jumps backwards, overlapping words and replaced line elements. */
export function wordFill(words: LyricWord[]) {
  const spans = words.map(({ time_ms, end_ms }) => ({
    start: time_ms, end: end_ms, duration: Math.max(1, end_ms - time_ms), last: -1,
  }));
  let previous: HTMLElement | undefined;
  return (host: HTMLElement, ms: number) => {
    const children = host.children;
    const length = Math.min(children.length, spans.length);
    for (let i = 0; i < length; i++) {
      const w = spans[i];
      const fill = ms >= w.end ? 100 : ms <= w.start ? 0 : Math.round(((ms - w.start) / w.duration) * 200) / 2;
      if (host === previous && fill === w.last) continue;
      w.last = fill;
      const el = children[i] as HTMLElement;
      const value = String(fill);
      el.dataset.wp = value;
      el.style.setProperty("--wp", value);
    }
    previous = host;
  };
}

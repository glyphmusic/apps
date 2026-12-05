// Pages opened before in this session: coming back shows their items at
// once instead of playing the rise-in again (app.css `.revisit`).
const firstShown = new Map<string, number>();

/** True when this page was already shown before (not the first open). */
export function isRevisit(key: string): boolean {
  const now = performance.now();
  const at = firstShown.get(key);
  if (at == null) {
    firstShown.set(key, now);
    if (firstShown.size > 400) firstShown.delete(firstShown.keys().next().value!);
    return false;
  }
  // The same first open asking again right away is still the first open.
  return now - at > 1500;
}

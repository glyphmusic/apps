import { SvelteMap } from "svelte/reactivity";
import type { Finding } from "./doctor";

interface SheetPosition {
  limit: number;
  showHidden: boolean;
  top: number;
  occurrence?: string;
  offset: number;
}

// Session only. Reuse the feedback scope so two accounts never share a position.
const positions = new SvelteMap<string, SheetPosition>();

export function checkScope(server: string, handle: string | undefined, id: string) {
  return "glyph:playlist-check:" + JSON.stringify([server, handle, id]);
}

export function sheetPosition(scope: string) {
  return positions.get(scope);
}

export function rememberSheet(scope: string, list: HTMLElement, findings: Finding[], limit: number, showHidden: boolean, jumped?: number) {
  const top = list.getBoundingClientRect().top;
  const rows = list.querySelectorAll<HTMLElement>("[data-finding]");
  // Prefer the tapped song. For a normal dismissal anchor the first visible result.
  let anchor: HTMLElement | undefined;
  for (const row of rows) {
    if (jumped === undefined ? row.getBoundingClientRect().bottom > top : Number(row.dataset.finding) === jumped) {
      anchor = row;
      break;
    }
  }
  const occurrence = anchor && findings.find(item => item.index === Number(anchor.dataset.finding))?.occurrence;
  positions.delete(scope);
  positions.set(scope, {
    limit, showHidden, top: list.scrollTop, occurrence,
    offset: anchor ? anchor.getBoundingClientRect().top - top : 0,
  });
  if (positions.size > 24) positions.delete(positions.keys().next().value!);
}

export function restoreSheet(list: HTMLElement, saved: SheetPosition, findings: Finding[]) {
  const item = saved.occurrence && findings.find(item => item.occurrence === saved.occurrence);
  const anchor = item && list.querySelector<HTMLElement>(`[data-finding="${item.index}"]`);
  // If the song was removed, the next result now occupies its old position.
  list.scrollTop = anchor
    ? list.scrollTop + anchor.getBoundingClientRect().top - list.getBoundingClientRect().top - saved.offset
    : saved.top;
}

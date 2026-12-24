// How many cards of a Home shelf exist. A phone shows about two of up to 24
// cards per shelf, but building and laying out all of them held up every
// opening of Home. A shelf starts with the cards it has room for; the rest
// follows in small groups while the app is idle, shelf by shelf from top to
// bottom, or all at once as soon as somebody touches the row.
import { flushSync, getContext, onMount, setContext } from "svelte";
import { app } from "../../state.svelte";
import { scrolledLately } from "../../scroll-intent";

/** Width of a card with its gap (SongCard.svelte, HScroll.svelte). */
const CARD = 196;
/** Least height of a shelf with its title, to guess which ones are below the screen. */
const SHELF = 270;
/** Cards added in one go. */
const GROUP = 4;

interface Page { mounting: boolean; shelves: number }
const PAGE = Symbol("home-shelves");

/** Called by Home: shelves below the first screen open with a single card. */
export function provideShelves() {
  // Back at an earlier scroll position any shelf can be the visible one.
  const page: Page = { mounting: !app.restoresScroll, shelves: 0 };
  setContext(PAGE, page);
  onMount(() => { page.mounting = false; });
}

class Shelf {
  /** Cards to show. Only grows, so a new list object never shortens the row. */
  count = $state(0);
  el: HTMLElement | undefined;

  constructor(readonly first: number, start: number, private total: () => number) {
    this.count = start;
  }

  /** `use:shelf.watch` before `use:sideScroll`: the whole row, just before it is used. */
  watch = (el: HTMLElement) => {
    this.el = el;
    const all = () => { this.count = Infinity; };
    const enter = (e: PointerEvent) => { if (e.pointerType === "mouse") all(); };
    // sideScroll reads the width of the row in the same event: a short row
    // would look like its end and scroll the page instead.
    const wheel = () => { if (this.count < this.total()) flushSync(all); };
    const early = { capture: true, passive: true };
    const starts = ["pointerdown", "touchstart", "focusin", "keydown"];
    el.addEventListener("pointerenter", enter);
    el.addEventListener("wheel", wheel, early);
    for (const type of starts) el.addEventListener(type, all, early);
    return {
      destroy() {
        el.removeEventListener("pointerenter", enter);
        el.removeEventListener("wheel", wheel, early);
        for (const type of starts) el.removeEventListener(type, all, early);
      },
    };
  };
}

const waiting = new Set<Shelf>();
let queued = false;

function fill() {
  queued = false;
  const rows = [...waiting].sort((a, b) =>
    a.el!.compareDocumentPosition(b.el!) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1);
  if (!rows.length) return;
  // First every row gets the cards one can see, then the rest off to the side.
  const short = rows.find((s) => s.count < s.first);
  if (short) short.count = short.first;
  else if (app.splash || scrolledLately()) {
    // Neither the startup animation nor scrolling should stutter for cards nobody sees yet.
    queued = true;
    setTimeout(() => { queued = false; schedule(); }, 200);
    return;
  } else rows[0].count += GROUP;
  schedule();
}

function schedule() {
  if (queued || !waiting.size) return;
  queued = true;
  // One group per frame at most, and never before the first cards were drawn.
  requestAnimationFrame(() => {
    if (typeof requestIdleCallback === "function") requestIdleCallback(fill, { timeout: 1000 });
    else setTimeout(fill, 40); // WebKit
  });
}

// Reading the window size lays the page out, and Home asks once per shelf
// while it is being built.
let view: { w: number; h: number } | undefined;
function viewSize() {
  if (!view) {
    view = { w: window.innerWidth || 1280, h: window.innerHeight || 800 };
    window.addEventListener("resize", () => { view = undefined; }, { once: true });
  }
  return view;
}

/** One row of cards. `total` 0: the row does not ask for a count. */
export function useShelf(total: () => number): Shelf {
  const page = getContext<Page | undefined>(PAGE);
  const first = Math.ceil(viewSize().w / CARD) + 1;
  // One card keeps the row as high as it will be, so nothing below it moves.
  const below = !!page?.mounting && page.shelves++ * SHELF >= viewSize().h;
  const shelf = new Shelf(first, below ? 1 : first, total);
  $effect(() => {
    if (total() <= shelf.count) return;
    waiting.add(shelf);
    schedule();
    return () => { waiting.delete(shelf); };
  });
  return shelf;
}

import { tick } from "svelte";
import { returnFocus } from "../../dialog-focus";

const items = '[role^="menuitem"]:not(:disabled)';

/** Keyboard navigation for desktop menus and their flyouts. */
export function menuKeys(host: HTMLElement, collapse: () => void) {
  const restore = returnFocus(host);
  const main = host.matches('[role="menu"]') ? host : host.querySelector<HTMLElement>('[role="menu"]')!;
  const keyboard = document.activeElement?.matches(":focus-visible");
  const first = (menu: HTMLElement) => menu.querySelector<HTMLElement>(items) ?? menu;
  (keyboard ? first(main) : main).focus({ preventScroll: true });

  function key(e: KeyboardEvent) {
    if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
    const target = e.target as HTMLElement;
    if (target.closest("input, textarea, select, [contenteditable]")) return;
    const menu = target.closest<HTMLElement>('[role="menu"]') ?? main;
    const expanded = host.querySelectorAll<HTMLElement>('[aria-haspopup="menu"][aria-expanded="true"]');
    const parent = expanded[expanded.length - 1];
    if (e.key === "Escape" || e.key === "ArrowLeft") {
      if (parent) {
        collapse();
        parent.focus({ preventScroll: true });
      } else if (e.key === "Escape") return;
    } else if (target.matches('[aria-haspopup="menu"]') && ["ArrowRight", "Enter", " "].includes(e.key)) {
      target.click();
      tick().then(() => {
        const flyout = Array.from(host.querySelectorAll<HTMLElement>('[role="menu"]'))
          .filter(el => el !== menu && el !== main && !el.inert).at(-1);
        if (flyout) first(flyout).focus();
      });
    } else if (["ArrowDown", "ArrowUp", "Home", "End", "Tab"].includes(e.key)) {
      const rows = Array.from(menu.querySelectorAll<HTMLElement>(items))
        .filter(el => el.closest('[role="menu"]') === menu);
      if (!rows.length) return;
      const i = rows.indexOf(target);
      const up = e.key === "ArrowUp" || (e.key === "Tab" && e.shiftKey);
      const start = e.key === "Home" || (i < 0 && !up);
      const end = e.key === "End" || (i < 0 && up);
      rows[start ? 0 : end ? rows.length - 1 : (i + (up ? -1 : 1) + rows.length) % rows.length].focus();
    } else if (e.key !== "ArrowRight") return;
    e.preventDefault();
    e.stopPropagation();
  }
  host.addEventListener("keydown", key, true);
  return {
    destroy() {
      host.removeEventListener("keydown", key, true);
      restore();
    },
  };
}

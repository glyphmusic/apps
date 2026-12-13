const dialogs: HTMLElement[] = [];

/** Return to the trigger as soon as the closing animation starts. */
export function returnFocus(panel: HTMLElement) {
  const previous = document.activeElement;
  function restore() {
    if (previous instanceof HTMLElement && previous.isConnected &&
        (document.activeElement === document.body || panel.contains(document.activeElement))) {
      previous.focus({ preventScroll: true });
    }
  }
  panel.addEventListener("outrostart", restore);
  return () => {
    panel.removeEventListener("outrostart", restore);
    restore();
  };
}

/** Keep Tab in the top dialog, including when a focused control disappears. */
export function dialogFocus(panel: HTMLElement, initial?: string) {
  dialogs.push(panel);
  const restore = returnFocus(panel);
  const start = initial ? panel.querySelector<HTMLElement>(initial) ?? panel : panel;
  start.focus({ preventScroll: true });
  if (start instanceof HTMLInputElement && start.type === "text") start.select();

  function wrap(e: KeyboardEvent) {
    if (e.key !== "Tab" || e.defaultPrevented || dialogs.at(-1) !== panel || panel.inert) return;
    const lost = document.activeElement === document.body;
    if (!lost && !panel.contains(e.target as Node)) return;
    const controls = Array.from(panel.querySelectorAll<HTMLElement>(
      "button, input, textarea, select, a[href], [contenteditable], [tabindex]",
    )).filter(el => el.tabIndex >= 0 && !el.matches(":disabled") && !el.closest("[inert], [hidden]") &&
      el.getClientRects().length && getComputedStyle(el).visibility === "visible");
    const first = controls[0] ?? panel;
    const last = controls[controls.length - 1] ?? panel;
    if (lost || e.target === panel || e.target === (e.shiftKey ? first : last)) {
      e.preventDefault();
      (e.shiftKey ? last : first).focus();
    }
  }
  document.addEventListener("keydown", wrap);
  return {
    destroy() {
      document.removeEventListener("keydown", wrap);
      dialogs.splice(dialogs.indexOf(panel), 1);
      restore();
    },
  };
}

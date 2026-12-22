// The browser only asks for a font once text needs it. At the start that is
// after the whole page was laid out: the text then jumped and everything was
// laid out a second time. So the fonts load while the app is still starting.
const KEY = "glyph.start-font";
const FACES: Record<string, string[]> = {
  figtree: ["500 16px Figtree"],
  onest: ["500 16px Onest"],
  inter: ["500 16px Inter", "600 16px Inter", "700 16px Inter"],
};

/** Remembers the picked font: the settings arrive too late to start with. */
export function rememberStartFont(font: string) {
  try { if (localStorage.getItem(KEY) !== font) localStorage.setItem(KEY, font); } catch { /* private browsing */ }
}

export function loadStartFonts() {
  if (typeof document === "undefined" || !document.fonts) return;
  let font = "";
  try { font = localStorage.getItem(KEY) ?? ""; } catch { /* private browsing */ }
  for (const face of [...(FACES[font] ?? FACES.figtree), '500 12px "JetBrains Mono"']) document.fonts.load(face).catch(() => {});
}

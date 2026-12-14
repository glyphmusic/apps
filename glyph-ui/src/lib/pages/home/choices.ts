// Remember only the shelf type. Profile names and fan results stay in memory.
export function loadChoice(section: "picks" | "charts"): string {
  try { return localStorage.getItem("glyph.home." + section) ?? ""; } catch { return ""; }
}

export function saveChoice(section: "picks" | "charts", value: string) {
  try { localStorage.setItem("glyph.home." + section, value); } catch { /* Storage disabled. */ }
}

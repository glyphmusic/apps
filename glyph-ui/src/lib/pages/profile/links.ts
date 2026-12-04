// Links on a profile (Discord, website, GitHub, X, Instagram): icon, the
// address a click opens (Discord has none: the name is copied), and the text
// shown on the button. The server cleans the values (accounts/profile.rs).

export type LinkKind = "discord" | "website" | "github" | "x" | "instagram";

export const LINK_KINDS: { kind: LinkKind; icon: string; name: string }[] = [
  { kind: "discord", icon: "discord", name: "Discord" },
  { kind: "website", icon: "globe", name: "Website" },
  { kind: "github", icon: "github", name: "GitHub" },
  { kind: "x", icon: "x-logo", name: "X" },
  { kind: "instagram", icon: "instagram", name: "Instagram" },
];

export const linkIcon = (kind: string) => LINK_KINDS.find((l) => l.kind === kind)?.icon ?? "link-2";

/** Address to open, or null (Discord: copy the name instead). */
export function linkUrl(kind: string, value: string): string | null {
  const v = encodeURIComponent(value.replace(/^@/, ""));
  switch (kind) {
    case "website": return /^https?:\/\//i.test(value) ? value : null;
    case "github": return `https://github.com/${v}`;
    case "x": return `https://x.com/${v}`;
    case "instagram": return `https://instagram.com/${v}`;
    default: return null;
  }
}

/** Short text for the button: the host for a website, else the name. */
export function linkLabel(kind: string, value: string): string {
  if (kind === "website") {
    try { return new URL(value).host.replace(/^www\./, ""); } catch { return value; }
  }
  return value.replace(/^@/, "");
}

/** `#rrggbb` as a number for theme.ts (accentTile), or null. */
export function colorNum(c?: string | null): number | null {
  return c && /^#[0-9a-f]{6}$/i.test(c) ? parseInt(c.slice(1), 16) : null;
}

/** Colours the owner can pick (null = the app's accent). */
export const PROFILE_COLORS = ["#ff4fa3", "#ff6b4a", "#f0a030", "#e4d04a", "#3ccf7a", "#2bb3a3", "#3a9cff", "#7c5cff", "#c85cff"];


/** The site whose icon a link shows: the website's own host, else the service's domain. */
export function faviconHost(kind: string, value: string): string | null {
  switch (kind) {
    case "website":
      try { return new URL(value).hostname.toLowerCase(); } catch { return null; }
    case "discord": return "discord.com";
    case "github": return "github.com";
    case "x": return "x.com";
    case "instagram": return "instagram.com";
    default: return null;
  }
}

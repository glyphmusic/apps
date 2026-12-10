import { iconMask } from "./icons";
import { t } from "./i18n.svelte";
import { serviceDomain, svc } from "./service";

// Links shown at the bottom of Settings > About.
// Fetched from `<service_domain>/links.json` so links can be added, hidden or
// reordered from the service domain without a new app release.

export type AboutLink = {
  id: string;
  icon: string;
  label: string;
  label_key?: string;
  path?: string;
  url?: string;
};

const STORAGE_KEY = "glyph-about-links";
const STALE_MS = 5 * 60 * 1000;

const DEFAULT_LINKS: AboutLink[] = [
  { id: "github", icon: "github", label: "GitHub", path: "/source" },
  { id: "x", icon: "x-logo", label: "X", path: "/x" },
  { id: "tiktok", icon: "tiktok", label: "TikTok", path: "/tiktok" },
  { id: "releases", icon: "external-link", label: "Releases", label_key: "sp.link.releases", path: "/releases" },
  { id: "support", icon: "life-buoy", label: "Support", label_key: "sp.support", path: "/issues" },
];

function validPath(p: unknown): string | undefined {
  return typeof p === "string" && p.startsWith("/") && !p.startsWith("//") ? p : undefined;
}

function validUrl(u: unknown): string | undefined {
  return typeof u === "string" && /^https?:\/\//i.test(u) ? u : undefined;
}

function parseLinks(raw: unknown): AboutLink[] | null {
  const list = Array.isArray(raw)
    ? raw
    : raw && typeof raw === "object" && Array.isArray((raw as { about?: unknown }).about)
      ? (raw as { about: unknown[] }).about
      : null;
  if (!list) return null;

  const out: AboutLink[] = [];
  for (const entry of list) {
    if (!entry || typeof entry !== "object") continue;
    const e = entry as Record<string, unknown>;
    const label = typeof e.label === "string" ? e.label.trim() : "";
    const path = validPath(e.path);
    const url = validUrl(e.url);
    if (!label || (!path && !url)) continue;
    const icon = typeof e.icon === "string" && e.icon.trim() ? e.icon.trim() : "external-link";
    const label_key = typeof e.label_key === "string" && e.label_key.trim() ? e.label_key.trim() : undefined;
    const id = typeof e.id === "string" && e.id.trim() ? e.id.trim() : (path ?? url!);
    out.push({ id, icon, label, label_key, path, url });
  }
  return out;
}

function readCache(domain: string): { items: AboutLink[]; at: number } | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { domain?: unknown; at?: unknown; items?: unknown };
    if (parsed.domain !== domain || typeof parsed.at !== "number") return null;
    const items = parseLinks(parsed.items);
    return items ? { items, at: parsed.at } : null;
  } catch {
    return null;
  }
}

function writeCache(domain: string, items: AboutLink[], at: number): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ domain, at, items }));
  } catch {
    /* no storage */
  }
}

export const aboutLinks = $state({
  items: DEFAULT_LINKS as AboutLink[],
  domain: "",
  at: 0,
});

let inflight: Promise<void> | null = null;
let inflightDomain = "";

/** Loads About links from `<service_domain>/links.json` (cached per domain). */
export function loadAboutLinks(force = false): Promise<void> {
  const domain = serviceDomain();
  if (aboutLinks.domain !== domain) {
    const cached = readCache(domain);
    aboutLinks.domain = domain;
    aboutLinks.items = cached ? cached.items : DEFAULT_LINKS;
    aboutLinks.at = cached ? cached.at : 0;
  }
  if (!force && aboutLinks.at > 0 && Date.now() - aboutLinks.at < STALE_MS) {
    return Promise.resolve();
  }
  if (inflight && inflightDomain === domain) return inflight;

  inflightDomain = domain;
  const req = (async () => {
    try {
      const r = await fetch(svc("/links.json"), { cache: "no-cache" });
      if (!r.ok) return;
      const items = parseLinks(await r.json());
      if (!items || serviceDomain() !== domain) return;
      const now = Date.now();
      aboutLinks.items = items;
      aboutLinks.domain = domain;
      aboutLinks.at = now;
      writeCache(domain, items, now);
    } catch {
      /* offline or older service domain: keep cached or default links */
    }
  })().finally(() => {
    if (inflight === req) inflight = null;
  });
  inflight = req;
  return req;
}

export function resolveAboutLinkUrl(link: AboutLink): string {
  return link.url ?? svc(link.path ?? "/");
}

export function resolveAboutLinkLabel(link: AboutLink): string {
  if (link.label_key) {
    const localized = t(link.label_key);
    if (localized !== link.label_key) return localized;
  }
  return link.label;
}

export function resolveAboutLinkIcon(link: AboutLink): string {
  return iconMask(link.icon) ? link.icon : "external-link";
}

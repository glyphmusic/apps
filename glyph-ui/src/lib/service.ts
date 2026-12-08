// The service domain: glyph.my unless `service_domain` is set in config.toml
// (only there, on purpose; separate from the server address). Rust side:
// glyph_protocol::service. Every link the
// app shows goes there (`glyph.my/x`, `glyph.my/issues`, `glyph.my/docs/...`)
// and its server decides where it really leads, so nothing is hardcoded here.
//
// A test build (`VITE_GLYPH_DEBUG=1`, set by build-android.ps1 -Debug) points
// every official address at the test copy, debug.glyph.my (Rust: GLYPH_DEBUG).
export const GLYPH_DEBUG = import.meta.env.VITE_GLYPH_DEBUG === "1";
export const DEFAULT_SERVICE_DOMAIN = GLYPH_DEBUG ? "debug.glyph.my" : "glyph.my";

/** `https://<sub>.glyph.my<path>`, or `<sub>.debug.glyph.my` in a test build. */
export function glyphOrigin(sub: string, path = ""): string {
  return `https://${sub}.${DEFAULT_SERVICE_DOMAIN}${path}`;
}

/** `https://Example.org/` -> `example.org`; empty or invalid -> glyph.my. */
export function normalizeServiceDomain(raw: string | null | undefined): string {
  const s = (raw ?? "").trim().replace(/^https?:\/\//i, "").replace(/\/+$/, "").toLowerCase();
  return /^[a-z0-9][a-z0-9.:-]{0,252}$/.test(s) ? s : DEFAULT_SERVICE_DOMAIN;
}

let domain = DEFAULT_SERVICE_DOMAIN;

/** Set by the app state whenever the config loads. */
export function setServiceDomain(raw: string | null | undefined): void {
  domain = normalizeServiceDomain(raw);
}

/** The current service domain (`glyph.my`). */
export function serviceDomain(): string {
  return domain;
}

/** `https://<domain>` (`http://` for localhost while testing). */
export function serviceOrigin(): string {
  const d = serviceDomain();
  return `${/^(localhost|127\.0\.0\.1)/.test(d) ? "http" : "https"}://${d}`;
}

/** `https://<domain><path>`; `path` starts with `/`. */
export function svc(path: string): string {
  return `${serviceOrigin()}${path}`;
}

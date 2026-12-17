import { describe, expect, it, beforeEach } from "vitest";
import {
  ERROR_CATALOG,
  ERROR_CODES,
  ERROR_DOCS_BASE_URL,
  displayErrorCode,
  errorCodeFromApi,
  errorDocsUrl,
  extractErrorCode,
  inferErrorCodeFromKey,
  lookupError,
  normalizeErrorCode,
  stripErrorCode,
} from "../errors";
import { recentErrors } from "../recent-errors.svelte";

describe("glyph-errors TypeScript catalog", () => {
  it("contains valid GX-AREA-NNN codes with matching docs anchors", () => {
    const entries = Object.values(ERROR_CATALOG);
    expect(entries.length).toBeGreaterThanOrEqual(200);
    for (const spec of entries) {
      expect(spec.code).toMatch(/^GX-[A-Z]{2,4}-\d{3}$/);
      expect(spec.docsAnchor).toBe(spec.code.toLowerCase());
      expect(errorDocsUrl(spec.code)).toBe(`${ERROR_DOCS_BASE_URL}/${spec.code.toLowerCase()}`);
      expect(lookupError(spec.code)?.code).toBe(spec.code);
      expect(lookupError(spec.code.toLowerCase())?.code).toBe(spec.code);
    }
  });

  it("extracts, strips, displays, and normalizes codes cleanly", () => {
    expect(extractErrorCode("Song could not be loaded (GX-PLAY-012)")).toBe("GX-PLAY-012");
    expect(extractErrorCode("Failed · gx-sync-003")).toBe("GX-SYNC-003");
    expect(extractErrorCode({ error_code: "GX-SRV-021", code: "provider_unavailable" })).toBe("GX-SRV-021");
    expect(extractErrorCode("no code")).toBeNull();
    expect(stripErrorCode("Song could not be loaded (GX-PLAY-012)")).toBe("Song could not be loaded");
    expect(stripErrorCode("Failed · gx-sync-003")).toBe("Failed");
    expect(displayErrorCode("GX-PLAY-012")).toBe("gx-play-012");
    expect(normalizeErrorCode(" gx-play-012 ")).toBe("GX-PLAY-012");
    expect(normalizeErrorCode("INVALID")).toBeNull();
  });

  it("maps API errors and records/deduplicates local recent errors", () => {
    expect(errorCodeFromApi(503, "provider_unavailable", "GX-SRV-021")).toBe("GX-SRV-021");
    expect(errorCodeFromApi(426, "app_outdated")).toBe(ERROR_CODES.GX_UPD_002);
    expect(errorCodeFromApi(409, "device_limit")).toBe(ERROR_CODES.GX_AUTH_010);
    expect(errorCodeFromApi(409)).toBe(ERROR_CODES.GX_SRV_025);
    expect(errorCodeFromApi(507, "account_full")).toBe(ERROR_CODES.GX_SYNC_002);
    expect(errorCodeFromApi(507)).toBe(ERROR_CODES.GX_SRV_024);
    expect(errorCodeFromApi(504)).toBe(ERROR_CODES.GX_SRV_023);
    expect(inferErrorCodeFromKey("toast.no_source")).toBe(ERROR_CODES.GX_SRC_001);

    recentErrors.clear();
    expect(recentErrors.items).toHaveLength(0);
    recentErrors.record("GX-PLAY-012", "Song could not be loaded");
    recentErrors.record("GX-PLAY-012", "Song could not be loaded");
    expect(recentErrors.items).toHaveLength(1);
    recentErrors.record("GX-SYNC-002", "Account storage full");
    expect(recentErrors.items).toHaveLength(2);
    expect(recentErrors.items[0].code).toBe("GX-SYNC-002");
    expect(recentErrors.formatAll()).toContain("gx-sync-002");
    recentErrors.clear();
    expect(recentErrors.items).toHaveLength(0);
  });
});

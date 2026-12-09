import { describe, expect, it, vi } from "vitest";
import { feedbackIssuesUrl, buildFeedbackIssueUrl, createShakeDetector } from "../feedback";

describe("feedback issue URL builder", () => {
  it("builds base URL on empty input, prefills metadata, and truncates long titles", () => {
    expect(buildFeedbackIssueUrl("")).toBe(feedbackIssuesUrl());
    expect(buildFeedbackIssueUrl("   \n\t  ")).toBe(feedbackIssuesUrl());

    const url = new URL(
      buildFeedbackIssueUrl("Queue sheet drags while reordering\nHappens on Android", {
        version: "0.13.1",
        platform: "android",
      }),
    );
    expect(url.origin + url.pathname).toBe(feedbackIssuesUrl());
    expect(url.searchParams.get("title")).toBe("Queue sheet drags while reordering");
    expect(url.searchParams.get("body")).toBe(
      "Queue sheet drags while reordering\nHappens on Android\n\n---\nGlyph v0.13.1 · android",
    );

    const longMsg = "A".repeat(120);
    const longUrl = new URL(buildFeedbackIssueUrl(longMsg));
    expect(longUrl.searchParams.get("title")?.length).toBe(72);
    expect(longUrl.searchParams.get("title")?.endsWith("…")).toBe(true);
    expect(longUrl.searchParams.get("body")).toBe(longMsg);
  });
});

describe("shake detector", () => {
  it("ignores resting gravity, single bumps, and expired peaks outside the window", () => {
    const onShake = vi.fn();
    const d = createShakeDetector(onShake);

    // Resting 1g and single bump (~3g)
    expect(d.sample(0, 0, 9.81, 1000)).toBe(false);
    expect(d.sample(0, 9.81, 0, 1200)).toBe(false);
    expect(d.sample(28, 0, 0, 1400)).toBe(false);
    expect(d.sample(0, 0, 9.81, 1600)).toBe(false);

    // Two peaks followed by an expired third peak (> 900ms)
    expect(d.sample(26, 0, 0, 3000)).toBe(false);
    expect(d.sample(-26, 0, 0, 3200)).toBe(false);
    expect(d.sample(26, 0, 0, 4700)).toBe(false);
    expect(onShake).not.toHaveBeenCalled();
  });

  it("triggers after 3 sharp peaks, respects cooldown, and handles linear acceleration", () => {
    const onShake = vi.fn();
    const d = createShakeDetector(onShake);

    expect(d.sample(26, 0, 0, 1000)).toBe(false);
    // Too close to previous peak (< 110ms) -> ignored
    expect(d.sample(-26, 0, 0, 1050)).toBe(false);
    expect(d.sample(-26, 0, 0, 1180)).toBe(false);
    expect(d.sample(27, 0, 0, 1340)).toBe(true);
    expect(onShake).toHaveBeenCalledTimes(1);

    // Additional peaks inside cooldown should not retrigger
    expect(d.sample(28, 0, 0, 1600)).toBe(false);
    expect(d.sample(-28, 0, 0, 1800)).toBe(false);
    expect(d.sample(28, 0, 0, 2000)).toBe(false);
    expect(onShake).toHaveBeenCalledTimes(1);

    // After cooldown (> 2500ms after 1340 = 3840ms) a fresh shake triggers again (gravity-excluded)
    expect(d.sample(15, 0, 0, 4000, false)).toBe(false);
    expect(d.sample(-15, 0, 0, 4150, false)).toBe(false);
    expect(d.sample(15, 0, 0, 4300, false)).toBe(true);
    expect(onShake).toHaveBeenCalledTimes(2);
  });
});

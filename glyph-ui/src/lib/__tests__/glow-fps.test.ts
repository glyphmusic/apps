import { describe, expect, it } from "vitest";
import { glowFps } from "../glow";

const base = { phone: false, gpu: true, perf: false, playing: true, unfocused: false };

describe("glowFps", () => {
  it("keeps the desktop graphics card rate", () => {
    expect(glowFps(base)).toBe(24);
    expect(glowFps({ ...base, playing: false })).toBe(12);
  });

  it("draws less with the processor, in performance mode and on phones", () => {
    expect(glowFps({ ...base, gpu: false })).toBeLessThan(glowFps(base));
    expect(glowFps({ ...base, perf: true })).toBeLessThan(glowFps(base));
    expect(glowFps({ ...base, phone: true })).toBeLessThan(glowFps(base));
    expect(glowFps({ ...base, phone: true, gpu: false, perf: true })).toBe(6);
  });

  it("halves an unfocused window but never goes below 3", () => {
    expect(glowFps({ ...base, unfocused: true })).toBe(12);
    expect(glowFps({ ...base, phone: true, gpu: false, perf: true, playing: false, unfocused: true })).toBe(3);
  });
});

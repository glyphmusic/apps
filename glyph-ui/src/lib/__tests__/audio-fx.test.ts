import { afterEach, expect, it, vi } from "vitest";

const call = vi.fn(async () => {});
vi.mock("../api/backend", () => ({ backend: () => ({ call }) }));
let sideWindow = false;
vi.mock("../window", () => ({ inSideWindow: () => sideWindow }));

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.resetModules();
  vi.clearAllMocks();
});

it("mirrors playback in the mini player without restoring or saving stale effects", async () => {
  sideWindow = true;
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  const setItem = vi.fn();
  vi.stubGlobal("localStorage", { getItem: () => '{"enabled":true,"speed":1.25}', setItem });
  const { audioFx } = await import("../audio-fx.svelte");
  audioFx.hydrate();
  audioFx.syncFromBackend(null);
  expect(audioFx.effectiveSpeed).toBe(1);
  audioFx.onTrackKey("first");
  audioFx.onTrackKey("next", { next: { speed: 1.25, pitch: 0, link: false, reverb: 0 } });
  audioFx.syncFromBackend({ speed: 0.8, pitch_st: 0, link_speed_pitch: false, reverb_enabled: false, reverb_mix: 0 });
  expect(audioFx.effectiveSpeed).toBe(0.8);
  vi.runAllTimers();
  expect(call).not.toHaveBeenCalled();
  expect(setItem).not.toHaveBeenCalled();
});

it("keeps active speed across songs and respects the master switch even for saved effects", async () => {
  sideWindow = false;
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  const { audioFx } = await import("../audio-fx.svelte");
  audioFx.onTrackKey("first");
  audioFx.applyPreset("sped_up");
  vi.advanceTimersByTime(500);
  audioFx.syncFromBackend({ speed: 1.25, pitch_st: 3.9, link_speed_pitch: true, reverb_enabled: false, reverb_mix: 0 });
  audioFx.onTrackKey("second");
  expect(audioFx.effectiveSpeed).toBe(1.25);
  expect(call).toHaveBeenLastCalledWith("set_audio_fx", expect.objectContaining({ speed: 1.25 }));
  audioFx.setEnabled(false);
  vi.advanceTimersByTime(500);
  audioFx.syncFromBackend(null);
  audioFx.onTrackKey("next", { next: { speed: 1.25, pitch: 0, link: false, reverb: 0 } });
  expect(audioFx.enabled).toBe(false);
  expect(call).toHaveBeenLastCalledWith("set_audio_fx", expect.objectContaining({ speed: 1 }));
});

it("keeps Slowed off after disabling or resetting it between player updates", async () => {
  sideWindow = false;
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  const { audioFx } = await import("../audio-fx.svelte");
  audioFx.applyPreset("slowed");
  vi.advanceTimersByTime(500);
  audioFx.syncFromBackend(undefined);
  expect(audioFx.activePreset).toBe("slowed");
  audioFx.setEnabled(false);
  vi.advanceTimersByTime(500);
  audioFx.syncFromBackend(undefined);
  expect(audioFx.enabled).toBe(false);
  expect(audioFx.activePreset).toBe("normal");
  audioFx.setEnabled(true);
  expect(audioFx.activePreset).toBe("slowed");
  audioFx.resetEffects();
  vi.advanceTimersByTime(500);
  audioFx.syncFromBackend(undefined);
  expect(audioFx.hasChanges).toBe(false);
  expect(audioFx.activePreset).toBe("normal");
  audioFx.applyPreset("slowed");
  vi.advanceTimersByTime(500);
  audioFx.syncFromBackend(null);
  expect(audioFx.hasChanges).toBe(false);
});

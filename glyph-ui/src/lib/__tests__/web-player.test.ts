import { afterEach, expect, it, vi } from "vitest";
import { WebEngine } from "../api/web-player";

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("distinguishes a truncated body from a real ending and cancels recovery on pause", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("location", new URL("https://glyph.test/web/"));
  const elements: AudioStub[] = [];
  class AudioStub extends EventTarget {
    src = "";
    currentTime = 0;
    duration = 180;
    ended = false;
    constructor() { super(); elements.push(this); }
    setAttribute() {}
    async play() { this.dispatchEvent(new Event("playing")); }
    pause() { this.dispatchEvent(new Event("pause")); }
  }
  vi.stubGlobal("Audio", AudioStub);
  const hooks = { time: vi.fn(), playing: vi.fn(), waiting: vi.fn(), error: vi.fn(), ended: vi.fn() };
  const engine = new WebEngine(hooks);
  await engine.load({ kind: "stream", provider: "archive", url: "https://audio.test/song" }, true);
  const audio = elements[0];
  audio.currentTime = 47;
  audio.dispatchEvent(new Event("timeupdate"));
  audio.duration = 47;
  audio.dispatchEvent(new Event("durationchange"));
  audio.ended = true;
  audio.dispatchEvent(new Event("ended"));
  expect(hooks.ended).not.toHaveBeenCalled();
  expect(hooks.error).toHaveBeenCalledWith("early_end");
  audio.ended = false;
  audio.dispatchEvent(new Event("waiting"));
  engine.pause();
  vi.advanceTimersByTime(60_000);
  expect(hooks.error).toHaveBeenCalledTimes(1);
  engine.play();
  audio.currentTime = audio.duration = 180;
  audio.ended = true;
  audio.dispatchEvent(new Event("ended"));
  expect(hooks.ended).toHaveBeenCalledOnce();
});

it("never falls back to server audio when a guest's YouTube iframe is blocked", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("Audio", class extends EventTarget { setAttribute() {} });
  const backupAudio = vi.fn();
  const hooks = { time: vi.fn(), playing: vi.fn(), waiting: vi.fn(), error: vi.fn(), ended: vi.fn(), backupAudio };
  const engine = new WebEngine(hooks);
  Object.assign(engine, { ytReady: Promise.reject(new Error("blocked")) });
  await engine.load({ kind: "embed", provider: "youtube", embed_id: "abcdefghijk" }, true);
  vi.advanceTimersByTime(60_000);
  expect(hooks.error).toHaveBeenCalledExactlyOnceWith("embed_unsupported");
  expect(backupAudio).not.toHaveBeenCalled();
  await expect(engine.load({ kind: "stream", provider: "youtube", url: "https://audio.test/song" }, true))
    .rejects.toThrow("server_audio");
});

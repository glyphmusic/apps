import { expect, it, vi } from "vitest";
import { app } from "../state.svelte";
import { installKeys } from "../keys";

it("keeps F5 inside the active page and shares its cooldown across navigation", () => {
  const events = new EventTarget();
  vi.stubGlobal("addEventListener", events.addEventListener.bind(events));
  vi.stubGlobal("removeEventListener", events.removeEventListener.bind(events));
  const now = vi.spyOn(performance, "now").mockReturnValue(100);
  const off = installKeys(() => {});
  const press = (repeat = false) => {
    const event = Object.assign(new Event("keydown", { cancelable: true }), { key: "F5", repeat });
    events.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  };
  try {
    app.ready = true;
    app.view = "profile";
    app.openProfile = "listener";
    const player = app.player;
    const history = app.history.length;
    const start = app.pageRefresh;
    press();
    expect(app.pageRefresh).toBe(start + 1);
    expect(app.openProfile).toBe("listener");
    expect(app.player).toBe(player);
    expect(app.history.length).toBe(history);
    app.view = "stats";
    now.mockReturnValue(5099);
    press();
    now.mockReturnValue(5100);
    press(true);
    expect(app.pageRefresh).toBe(start + 1);
    press();
    expect(app.pageRefresh).toBe(start + 2);
  } finally {
    off();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  }
});

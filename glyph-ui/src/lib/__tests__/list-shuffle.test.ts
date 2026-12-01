import { describe, expect, it } from "vitest";
import { listShuffleAction } from "../pages/lists/shuffle-action";

describe("list shuffle button action", () => {
  it("turns shuffle off whenever shuffle is already on", () => {
    expect(listShuffleAction(true, true)).toBe("turn_off");
    expect(listShuffleAction(false, true)).toBe("turn_off");
  });

  it("turns shuffle on without restarting when already playing this list", () => {
    expect(listShuffleAction(true, false)).toBe("turn_on");
  });

  it("starts shuffled playback when shuffle is off and this list is not playing", () => {
    expect(listShuffleAction(false, false)).toBe("play_shuffled");
  });
});

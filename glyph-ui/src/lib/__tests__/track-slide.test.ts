import { describe, expect, it } from "vitest";
import { trackKey, type QueueState, type Track } from "../api/types";
import { carouselSlides, inferTrackSlideDir, makeSlideSnapshot, nextTrack, prevTrack } from "../compact/track-slide";

function tr(id: string): Track {
  return { id, title: `Song ${id}`, artist: "Artist", album: "Album", source: "youtube" };
}

describe("mobile track slide direction & neighbors", () => {
  it("resolves prev and next neighbors including repeat-all wrapping", () => {
    const [a, b, c] = [tr("a"), tr("b"), tr("c")];
    const qStart: QueueState = { items: [a, b, c], index: 0, user: 0 };
    const qEnd: QueueState = { items: [a, b, c], index: 2, user: 0 };

    expect(prevTrack(qStart, "off")).toBeNull();
    expect(prevTrack(qStart, "all")?.id).toBe("c");
    expect(nextTrack([], qEnd, "off")).toBeNull();
    expect(nextTrack([], qEnd, "all")?.id).toBe("a");

    // Manual-only queue with a single context track must not wrap prev to manual items.
    const qManualOnly: QueueState = { items: [a, b], index: 0, user: 1 };
    expect(prevTrack(qManualOnly, "all")).toBeNull();
  });

  it("infers forward (-1) and backward (+1) slide directions even when player arrives before queue", () => {
    const [a, b, c] = [tr("a"), tr("b"), tr("c")];
    const q: QueueState = { items: [a, b, c], index: 1, user: 0 };
    const before = makeSlideSnapshot(b, q, a, c);

    // Player updated to C while queue index is still misaligned (null)
    expect(inferTrackSlideDir(before, { curKey: trackKey(c), idx: null, len: 3 })).toBe(-1);
    // Player updated to A while queue index is still misaligned (null)
    expect(inferTrackSlideDir(before, { curKey: trackKey(a), idx: null, len: 3 })).toBe(1);
    // Same track (e.g. previous restarted > 3s) produces no animation
    expect(inferTrackSlideDir(before, { curKey: trackKey(b), idx: 1, len: 3 }, 1)).toBe(0);
    // Unrelated track pick with no skip hint produces no animation
    expect(inferTrackSlideDir(before, { curKey: trackKey(tr("z")), idx: 0, len: 1 })).toBe(0);
  });

  it("uses explicit skip hint for ambiguous 2-track repeat-all wraps and shuffle jumps", () => {
    const [a, b, x] = [tr("a"), tr("b"), tr("x")];
    const q: QueueState = { items: [a, b], index: 0, user: 0 };
    // On repeat-all with 2 tracks, both prev and next are `b`.
    const before = makeSlideSnapshot(a, q, b, b);

    expect(inferTrackSlideDir(before, { curKey: trackKey(b), idx: 1, len: 2 }, -1)).toBe(-1);
    expect(inferTrackSlideDir(before, { curKey: trackKey(b), idx: 1, len: 2 }, 1)).toBe(1);
    // Shuffle next jumped to track `x` (neither prev nor next): hint still slides forward.
    expect(inferTrackSlideDir(before, { curKey: trackKey(x), idx: 4, len: 10 }, -1)).toBe(-1);
  });

  it("prioritizes unambiguous neighbor match over stale hint", () => {
    const [a, b, c] = [tr("a"), tr("b"), tr("c")];
    const q: QueueState = { items: [a, b, c], index: 1, user: 0 };
    const before = makeSlideSnapshot(b, q, a, c);

    // Even if a stale backward hint was left from a restart, advancing to `c` slides forward.
    expect(inferTrackSlideDir(before, { curKey: trackKey(c), idx: 2, len: 3 }, 1)).toBe(-1);
  });

  it("keys carousel slides by track identity so the incoming cover keeps its DOM node on handoff", () => {
    const [a, b, c] = [tr("a"), tr("b"), tr("c")];

    // Normal 3-track queue: all keys are plain trackKeys.
    const normal = carouselSlides(a, b, c, -120);
    expect(normal.map((s) => [s.pos, s.id])).toEqual([
      [-1, trackKey(a)],
      [0, trackKey(b)],
      [1, trackKey(c)],
    ]);

    // 2-track repeat-all loop: incoming side keeps plain key matching next `cur`.
    const loopLeft = carouselSlides(b, a, b, -120);
    expect(loopLeft.map((s) => [s.pos, s.id])).toEqual([
      [-1, `${trackKey(b)}:prev`],
      [0, trackKey(a)],
      [1, trackKey(b)],
    ]);

    const loopRight = carouselSlides(b, a, b, 120);
    expect(loopRight.map((s) => [s.pos, s.id])).toEqual([
      [-1, trackKey(b)],
      [0, trackKey(a)],
      [1, `${trackKey(b)}:next`],
    ]);

    // 1-track repeat: all 3 keys stay unique.
    const single = carouselSlides(a, a, a, -100);
    expect(new Set(single.map((s) => s.id)).size).toBe(3);
  });
});

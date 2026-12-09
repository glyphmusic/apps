import { describe, expect, it } from "vitest";
import { REVEAL_BAR_H, REVEAL_NO_ART_H, REVEAL_TOP_BAR, revealHeight, revealOpacity, revealSettleScroll, revealSnapTarget } from "../compact/list-reveal";
import { clampDragSlot, dragShift } from "../pages/lists/list-drag";

describe("mobile list pull-to-reveal threshold", () => {
  it("computes resting heights and opacity falloff across scroll offsets", () => {
    expect(revealHeight(false, false)).toBe(0);
    expect(revealHeight(true, false)).toBe(REVEAL_TOP_BAR + REVEAL_BAR_H);
    expect(revealHeight(true, true)).toBe(REVEAL_NO_ART_H);

    expect(revealOpacity(0, 98)).toBe(1);
    expect(revealOpacity(98, 98)).toBe(0);
    expect(revealOpacity(50, 50)).toBe(0);
    expect(revealOpacity(20, 98)).toBeGreaterThan(0.5);
  });

  it("snaps at midpoint, stops on deep fling, and keeps open during search", () => {
    const h = 98;
    expect(revealSnapTarget({ scrollTop: 30, revealH: h, keepOpen: false, startedDeep: false })).toBe(0);
    expect(revealSnapTarget({ scrollTop: 70, revealH: h, keepOpen: false, startedDeep: false })).toBe(h);
    expect(revealSnapTarget({ scrollTop: 0, revealH: h, keepOpen: false, startedDeep: false })).toBeNull();
    expect(revealSnapTarget({ scrollTop: h, revealH: h, keepOpen: false, startedDeep: false })).toBeNull();

    expect(revealSnapTarget({ scrollTop: 0, revealH: h, keepOpen: false, startedDeep: true })).toBe(h);
    expect(revealSnapTarget({ scrollTop: 20, revealH: h, keepOpen: false, startedDeep: true })).toBe(h);

    expect(revealSnapTarget({ scrollTop: 65, revealH: h, keepOpen: true, startedDeep: true })).toBe(0);
    expect(revealSnapTarget({ scrollTop: 0, revealH: h, keepOpen: true, startedDeep: false })).toBeNull();
  });

  it("settles scroll on list open, async load, pick mode, and back/forward restore", () => {
    expect(revealSettleScroll({ isNewList: true, prevRevealH: 0, nextRevealH: 98, currentScrollTop: 420 })).toBe(98);
    expect(revealSettleScroll({ isNewList: true, prevRevealH: 0, nextRevealH: 50, currentScrollTop: 0 })).toBe(50);
    expect(revealSettleScroll({ isNewList: true, prevRevealH: 98, nextRevealH: 0, currentScrollTop: 300 })).toBe(0);
    expect(revealSettleScroll({ isNewList: false, prevRevealH: 0, nextRevealH: 98, currentScrollTop: 0 })).toBe(98);
    expect(revealSettleScroll({ isNewList: false, prevRevealH: 0, nextRevealH: 98, currentScrollTop: 140 })).toBe(238);
    expect(revealSettleScroll({ isNewList: false, prevRevealH: 98, nextRevealH: 0, currentScrollTop: 98 })).toBe(0);
    expect(revealSettleScroll({ isNewList: false, prevRevealH: 98, nextRevealH: 98, currentScrollTop: 0 })).toBeNull();

    // Restoring saved scroll position: deep offsets stay intact, reveal-band offsets settle at threshold.
    expect(revealSettleScroll({ isNewList: true, prevRevealH: 0, nextRevealH: 108, currentScrollTop: 0, restoredScrollTop: 840 })).toBe(840);
    expect(revealSettleScroll({ isNewList: true, prevRevealH: 0, nextRevealH: 108, currentScrollTop: 0, restoredScrollTop: 40 })).toBe(108);
    expect(revealSettleScroll({ isNewList: true, prevRevealH: 0, nextRevealH: 108, currentScrollTop: 0, restoredScrollTop: null })).toBe(108);
  });
});

describe("playlist drag-reorder math", () => {
  it("shifts rows between source and target slots and clamps bounds", () => {
    expect(dragShift(1, { from: 1, slot: 3 }, 56)).toBe(0);
    expect(dragShift(2, { from: 1, slot: 3 }, 56)).toBe(-56);
    expect(dragShift(3, { from: 1, slot: 3 }, 56)).toBe(-56);
    expect(dragShift(4, { from: 1, slot: 3 }, 56)).toBe(0);
    expect(dragShift(1, { from: 3, slot: 1 }, 56)).toBe(56);
    expect(dragShift(2, { from: 3, slot: 1 }, 56)).toBe(56);
    expect(dragShift(0, { from: 3, slot: 1 }, 56)).toBe(0);

    expect(clampDragSlot(10, 100, 5, 56)).toBe(0);
    expect(clampDragSlot(100 + 56 * 2 + 10, 100, 5, 56)).toBe(2);
    expect(clampDragSlot(9999, 100, 5, 56)).toBe(4);
    expect(clampDragSlot(50, 0, 0, 56)).toBe(0);
  });
});

import { describe, expect, it } from "vitest";
import { scrollFor, visibleCount, windowOf } from "./VirtualList";

describe("visibleCount", () => {
  it("covers the viewport plus overscan", () => {
    expect(visibleCount(400, 40)).toBeGreaterThan(10);
    expect(visibleCount(1, 40)).toBeGreaterThanOrEqual(1);
  });
});

describe("the rows that are mounted", () => {
  it("start a little above the viewport and end a little below", () => {
    const { start, end } = windowOf(4000, 400, 40, 1000);
    expect(start).toBeLessThan(100);
    expect(start).toBeGreaterThan(80);
    expect(end).toBeGreaterThanOrEqual(110);
    expect(end - start).toBeLessThan(40);
  });

  it("never leave the list", () => {
    expect(windowOf(0, 400, 40, 3)).toEqual({ start: 0, end: 3 });
    expect(windowOf(99_999, 400, 40, 3)).toEqual({ start: 3, end: 3 });
    expect(windowOf(0, 400, 40, 0)).toEqual({ start: 0, end: 0 });
  });
});

describe("keeping a row in view", () => {
  it("scrolls up to a row above and down to a row below", () => {
    expect(scrollFor(2, 400, 200, 40)).toBe(80);
    expect(scrollFor(20, 400, 200, 40)).toBe(640);
  });

  it("leaves the list alone when the row is shown", () => {
    expect(scrollFor(11, 400, 200, 40)).toBeNull();
  });
});

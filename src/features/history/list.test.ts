import { describe, expect, it } from "vitest";
import type { Entry } from "../../types";
import { above, appendPage, applyChange, EVERYTHING, passes, sinceDays, type Filter, type Listed } from "./list";

function entry(id: number, patch: Partial<Entry> = {}): Entry {
  return {
    id,
    kind: "text",
    text: "",
    preview: `entry ${id}`,
    hash: String(id),
    sourceApp: "",
    language: "",
    pinned: false,
    secret: "none",
    masked: false,
    uses: 1,
    sizeBytes: 10,
    createdAt: id * 1000,
    usedAt: id * 1000,
    imagePath: null,
    rich: false,
    tags: [],
    ...patch,
  };
}

const ids = (list: Listed) => list.entries.map((item) => item.id);
const cursor = { pinned: false, key: 0, id: 0 };

describe("the order of a list", () => {
  it("puts pinned entries first, then the larger key, then the newer entry", () => {
    expect(above(entry(1, { pinned: true }), entry(9), "recent")).toBe(true);
    expect(above(entry(9), entry(1, { pinned: true }), "recent")).toBe(false);
    expect(above(entry(5), entry(4), "recent")).toBe(true);
    expect(above(entry(4, { uses: 7 }), entry(5, { uses: 2 }), "frequent")).toBe(true);
    expect(above(entry(4, { sizeBytes: 5 }), entry(5, { sizeBytes: 50 }), "largest")).toBe(false);
    expect(above(entry(5, { usedAt: 1 }), entry(4, { usedAt: 1 }), "recent")).toBe(true);
  });
});

describe("the filters of a list", () => {
  it("let through what they name", () => {
    const filter: Filter = { ...EVERYTHING, kinds: ["link"], tag: "work", pinnedOnly: true, since: 2000, until: 9000 };
    const fits = entry(3, { kind: "link", tags: ["work"], pinned: true });
    expect(passes(fits, filter)).toBe(true);
    expect(passes({ ...fits, kind: "text" }, filter)).toBe(false);
    expect(passes({ ...fits, tags: [] }, filter)).toBe(false);
    expect(passes({ ...fits, pinned: false }, filter)).toBe(false);
    expect(passes({ ...fits, usedAt: 1999 }, filter)).toBe(false);
    expect(passes({ ...fits, usedAt: 9000 }, filter)).toBe(false);
    expect(passes(entry(1), EVERYTHING)).toBe(true);
  });

  it("start a period at midnight", () => {
    const now = new Date(2026, 11, 3, 15, 30).getTime();
    expect(sinceDays(now, 1)).toBe(new Date(2026, 11, 3).getTime());
    expect(sinceDays(now, 7)).toBe(new Date(2026, 11, 3).getTime() - 6 * 86_400_000);
  });
});

describe("a change of the history", () => {
  const list: Listed = { entries: [entry(5), entry(3), entry(1)], next: null };

  it("puts a new entry where the order has it", () => {
    expect(ids(applyChange(list, { kind: "upsert", entry: entry(7) }, EVERYTHING))).toEqual([7, 5, 3, 1]);
    expect(ids(applyChange(list, { kind: "upsert", entry: entry(4) }, EVERYTHING))).toEqual([5, 4, 3, 1]);
    expect(ids(applyChange(list, { kind: "upsert", entry: entry(0) }, EVERYTHING))).toEqual([5, 3, 1, 0]);
  });

  it("moves an entry that was used again", () => {
    const used = entry(1, { usedAt: 9000 });
    const applied = applyChange(list, { kind: "upsert", entry: used }, EVERYTHING);
    expect(ids(applied)).toEqual([1, 5, 3]);
    expect(applied.reload).toBe(false);
  });

  it("lifts a pinned entry to the top", () => {
    expect(ids(applyChange(list, { kind: "upsert", entry: entry(1, { pinned: true }) }, EVERYTHING))).toEqual([1, 5, 3]);
  });

  it("leaves out what belongs to a page that is not loaded", () => {
    const paged: Listed = { ...list, next: cursor };
    expect(ids(applyChange(paged, { kind: "upsert", entry: entry(0) }, EVERYTHING))).toEqual([5, 3, 1]);
  });

  it("drops an entry the filters no longer let through", () => {
    const filter: Filter = { ...EVERYTHING, pinnedOnly: true };
    const pinned: Listed = { entries: [entry(5, { pinned: true }), entry(3, { pinned: true })], next: null };
    expect(ids(applyChange(pinned, { kind: "upsert", entry: entry(3) }, filter))).toEqual([5]);
    expect(ids(applyChange(pinned, { kind: "upsert", entry: entry(9) }, filter))).toEqual([5, 3]);
  });

  it("removes one row", () => {
    expect(ids(applyChange(list, { kind: "removed", id: 3 }, EVERYTHING))).toEqual([5, 1]);
    expect(applyChange(list, { kind: "removed", id: 42 }, EVERYTHING).entries).toBe(list.entries);
  });

  it("keeps the order of a search and asks again about an entry it does not show", () => {
    const filter: Filter = { ...EVERYTHING, text: "entry" };
    const changed = applyChange(list, { kind: "upsert", entry: entry(1, { usedAt: 9000, uses: 4 }) }, filter);
    expect(ids(changed)).toEqual([5, 3, 1]);
    expect(changed.entries[2].uses).toBe(4);
    expect(changed.reload).toBe(false);
    expect(applyChange(list, { kind: "upsert", entry: entry(7) }, filter).reload).toBe(true);
  });

  it("asks for everything again after a reset", () => {
    expect(applyChange(list, { kind: "reset" }, EVERYTHING).reload).toBe(true);
  });
});

describe("the next page", () => {
  it("does not show an entry twice", () => {
    const list: Listed = { entries: [entry(5), entry(3)], next: cursor };
    const next = appendPage(list, [entry(3), entry(1)], null);
    expect(ids(next)).toEqual([5, 3, 1]);
    expect(next.next).toBeNull();
  });
});

import { describe, expect, it } from "vitest";
import { Lru } from "./lru";

describe("a store of a few recent things", () => {
  it("forgets what was used longest ago", () => {
    const store = new Lru<string, number>(2);
    store.set("a", 1);
    store.set("b", 2);
    store.set("c", 3);
    expect(store.get("a")).toBeUndefined();
    expect(store.get("b")).toBe(2);
    expect(store.get("c")).toBe(3);
    expect(store.size).toBe(2);
  });

  it("keeps what was read a moment ago", () => {
    const store = new Lru<string, number>(2);
    store.set("a", 1);
    store.set("b", 2);
    expect(store.get("a")).toBe(1);
    store.set("c", 3);
    expect(store.get("a")).toBe(1);
    expect(store.get("b")).toBeUndefined();
  });

  it("replaces a value without growing", () => {
    const store = new Lru<string, number>(2);
    store.set("a", 1);
    store.set("a", 5);
    expect(store.size).toBe(1);
    expect(store.get("a")).toBe(5);
    store.clear();
    expect(store.size).toBe(0);
  });
});

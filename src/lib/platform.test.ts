import { afterEach, describe, expect, it } from "vitest";
import { hasMod, isMac, keyLabel, setPlatform } from "./platform";

afterEach(() => setPlatform("windows"));

describe("shortcuts on Windows", () => {
  it("are written with words and plus signs", () => {
    expect(keyLabel("Mod+Shift+V")).toBe("Ctrl+Shift+V");
    expect(keyLabel("Alt+F4")).toBe("Alt+F4");
  });

  it("start with Ctrl", () => {
    expect(isMac()).toBe(false);
    expect(hasMod({ ctrlKey: true, metaKey: false })).toBe(true);
    expect(hasMod({ ctrlKey: false, metaKey: true })).toBe(false);
  });
});

describe("shortcuts on a Mac", () => {
  it("are written with signs, in the order a Mac writes them", () => {
    setPlatform("macos");
    expect(keyLabel("Mod+Shift+V")).toBe("⇧⌘V");
    expect(keyLabel("Shift+Alt+Ctrl+K")).toBe("⌃⌥⇧K");
    expect(keyLabel("Super+Mod+C")).toBe("⌘C");
  });

  it("start with Command", () => {
    setPlatform("macos");
    expect(isMac()).toBe(true);
    expect(hasMod({ ctrlKey: false, metaKey: true })).toBe(true);
    expect(hasMod({ ctrlKey: true, metaKey: false })).toBe(false);
  });
});

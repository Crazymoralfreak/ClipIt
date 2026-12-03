import { describe, expect, it } from "vitest";
import { pastesPlain, suggestions } from "./suggest";

describe("the shortcuts offered at the first start", () => {
  it("begin with the usual one of the system", () => {
    expect(suggestions(false)[0]).toBe("Ctrl+Shift+KeyV");
    expect(suggestions(true)[0]).toBe("Shift+Win+KeyV");
  });

  it("are all different and all have a modifier", () => {
    for (const mac of [false, true]) {
      const offered = suggestions(mac);
      expect(new Set(offered).size).toBe(offered.length);
      for (const keys of offered) {
        expect(keys).toMatch(/^(Ctrl|Alt|Shift|Win)\+/);
      }
    }
  });
});

describe("the shortcut programs paste without formatting with", () => {
  it("is told from the others", () => {
    expect(pastesPlain("Ctrl+Shift+KeyV", false)).toBe(true);
    expect(pastesPlain("Shift+Win+KeyV", true)).toBe(true);
    expect(pastesPlain("Ctrl+Shift+KeyV", true)).toBe(false);
    expect(pastesPlain("Alt+KeyV", false)).toBe(false);
  });
});

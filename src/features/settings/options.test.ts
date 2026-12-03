import { describe, expect, it } from "vitest";
import { languageName, QUICK_MODIFIERS, separatorName, SEPARATORS } from "./options";

describe("the separators of gathered copies", () => {
  it("all have a name", () => {
    for (const separator of SEPARATORS) {
      expect(separatorName(separator)).not.toBe("custom");
    }
    expect(new Set(SEPARATORS.map(separatorName)).size).toBe(SEPARATORS.length);
  });

  it("are called custom when they come from the settings file", () => {
    expect(separatorName(" | ")).toBe("custom");
  });
});

describe("the modifiers of quick paste", () => {
  it("are never a single Shift or nothing", () => {
    for (const modifiers of QUICK_MODIFIERS) {
      expect(modifiers).toMatch(/Ctrl|Alt|Win/);
    }
  });
});

describe("the name of a language", () => {
  it("is written in the language of the interface", () => {
    expect(languageName("de", "en")).toBe("German");
    expect(languageName("en-US", "en")).toContain("English");
  });

  it("stays a code when the code means nothing", () => {
    expect(languageName("not a code", "en")).toBe("not a code");
  });
});

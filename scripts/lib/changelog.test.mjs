import { describe, expect, it } from "vitest";
import { sectionOf } from "./changelog.mjs";

const TEXT = [
  "# Changelog",
  "",
  "## [0.2.0] - 2026-12-20",
  "",
  "### Added",
  "",
  "- Search.",
  "",
  "## [0.1.0]",
  "",
  "- The first version.",
  "",
  "## 0.0.9",
  "",
].join("\r\n");

describe("the section of a version", () => {
  it("is the text between its heading and the next one", () => {
    expect(sectionOf(TEXT, "0.2.0")).toBe("### Added\n\n- Search.");
    expect(sectionOf(TEXT, "0.1.0")).toBe("- The first version.");
  });

  it("is empty for a version without a section or without text", () => {
    expect(sectionOf(TEXT, "0.3.0")).toBe("");
    expect(sectionOf(TEXT, "0.0.9")).toBe("");
    expect(sectionOf("", "0.1.0")).toBe("");
  });

  it("does not take a version that only starts the same way", () => {
    expect(sectionOf(TEXT, "0.1")).toBe("");
    expect(sectionOf(TEXT, "0.2.0-beta.1")).toBe("");
  });
});

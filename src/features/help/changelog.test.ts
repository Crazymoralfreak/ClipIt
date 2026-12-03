import { describe, expect, it } from "vitest";
import { noteLines, parseChangelog } from "./changelog";

const TEXT = [
  "# Changelog",
  "",
  "Everything notable is written here.",
  "",
  "## [0.2.0] - 2026-12-20",
  "",
  "### Added",
  "",
  "- Search in the history.",
  "- Tags.",
  "",
  "Plain words.",
  "",
  "## 0.1.0",
  "",
  "- The first version.",
].join("\r\n");

describe("the change log", () => {
  it("is split into releases by its headings", () => {
    const releases = parseChangelog(TEXT);
    expect(releases.map((release) => release.version)).toEqual(["0.2.0", "0.1.0"]);
    expect(releases.map((release) => release.date)).toEqual(["2026-12-20", ""]);
  });

  it("leaves out what stands before the first release", () => {
    const [first] = parseChangelog(TEXT);
    expect(first.lines.join("\n")).not.toContain("Everything notable");
  });

  it("has no releases when there are no headings", () => {
    expect(parseChangelog("")).toEqual([]);
    expect(parseChangelog("# Changelog\n\nNothing yet.")).toEqual([]);
  });

  it("accepts a long dash between the version and the date", () => {
    expect(parseChangelog("## [1.0.0] – 2027-01-01")[0]).toMatchObject({ version: "1.0.0", date: "2027-01-01" });
  });

  it("tells headings, items and plain text apart and drops empty lines", () => {
    const [first, second] = parseChangelog(TEXT);
    expect(noteLines(first)).toEqual([
      { kind: "heading", text: "Added" },
      { kind: "item", text: "Search in the history." },
      { kind: "item", text: "Tags." },
      { kind: "text", text: "Plain words." },
    ]);
    expect(noteLines(second)).toEqual([{ kind: "item", text: "The first version." }]);
  });
});

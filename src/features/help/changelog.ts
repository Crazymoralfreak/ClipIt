// The change log of the application, as CHANGELOG.md and CHANGELOG.ru.md keep it.

export interface Release {
  version: string;
  date: string;
  lines: string[];
}

/** Splits the file into releases by its `## [1.0.0] - 2026-01-01` headings. */
export function parseChangelog(text: string): Release[] {
  const releases: Release[] = [];
  for (const line of text.split(/\r?\n/)) {
    const heading = /^##\s+\[?([^\]\s]+)\]?(?:\s*[-–]\s*(.+))?$/.exec(line);
    if (heading) {
      releases.push({ version: heading[1], date: heading[2]?.trim() ?? "", lines: [] });
    } else if (releases.length > 0) {
      releases[releases.length - 1].lines.push(line);
    }
  }
  return releases;
}

export type NoteLine = { kind: "heading" | "item" | "text"; text: string };

/** The lines of a release worth showing: headings, list items and plain text. */
export function noteLines(release: Release): NoteLine[] {
  const lines: NoteLine[] = [];
  for (const line of release.lines) {
    const text = line.trim();
    if (text === "") {
      continue;
    }
    if (text.startsWith("### ")) {
      lines.push({ kind: "heading", text: text.slice(4) });
    } else if (text.startsWith("- ")) {
      lines.push({ kind: "item", text: text.slice(2) });
    } else {
      lines.push({ kind: "text", text });
    }
  }
  return lines;
}

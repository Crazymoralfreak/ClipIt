// How an entry of the history is shown in a list: the same in the main
// window and in the overlay.

import type { Entry } from "../../types";

const MASK = "••••••••";

/** The line that tells the entry from the others. A secret is never shown in a list. */
export function entryTitle(entry: Pick<Entry, "masked" | "preview" | "text">): string {
  if (entry.masked) {
    return MASK;
  }
  return entry.preview || entry.text;
}

/** Whether the entry has a picture the `clipit` protocol can serve. */
export function hasPicture(entry: Pick<Entry, "kind" | "imagePath" | "id">): boolean {
  return entry.kind === "image" && entry.imagePath !== null && entry.id > 0;
}

const COLOR = /^(#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})|(rgb|hsl)a?\([\d\s.,%/a-z-]+\))$/i;

/** The colour an entry names, as CSS takes it; null when it names none. */
export function colorOf(entry: Pick<Entry, "kind" | "text" | "masked">): string | null {
  if (entry.kind !== "color" || entry.masked) {
    return null;
  }
  const text = entry.text.trim();
  return COLOR.test(text) ? text : null;
}

/** A link cut into the site and the rest, so that the site can be told at a glance. */
export function linkParts(text: string): { site: string; rest: string } | null {
  let url: URL;
  try {
    url = new URL(text.trim());
  } catch {
    return null;
  }
  if (url.host === "") {
    return null;
  }
  const rest = `${url.pathname}${url.search}${url.hash}`;
  return { site: url.host, rest: rest === "/" ? "" : rest };
}

/** The day and the time of a moment as the language of the interface writes them. */
export function dateTime(moment: number, language: string): string {
  return new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(moment);
}

const UNITS: ReadonlyArray<{ unit: Intl.RelativeTimeFormatUnit; seconds: number }> = [
  { unit: "year", seconds: 31_536_000 },
  { unit: "month", seconds: 2_592_000 },
  { unit: "day", seconds: 86_400 },
  { unit: "hour", seconds: 3_600 },
  { unit: "minute", seconds: 60 },
];

/** "5 minutes ago" in the language of the interface; times are in milliseconds. */
export function relativeTime(now: number, then: number, language: string): string {
  const format = new Intl.RelativeTimeFormat(language, { numeric: "auto", style: "short" });
  const seconds = Math.max(0, Math.round((now - then) / 1000));
  for (const { unit, seconds: size } of UNITS) {
    if (seconds >= size) {
      return format.format(-Math.floor(seconds / size), unit);
    }
  }
  // Less than a minute: "now".
  return format.format(0, "second");
}

const SIZE_UNITS = ["B", "KB", "MB", "GB"] as const;

/** A size in bytes as a short number with a unit: `1.4 MB`. */
export function sizeLabel(bytes: number): string {
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1024 && unit < SIZE_UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${SIZE_UNITS[unit]}`;
}

/** The index a move of `step` rows leads to in a list of `count` rows. */
export function moveActive(current: number, step: number, count: number): number {
  if (count <= 0) {
    return 0;
  }
  return Math.min(count - 1, Math.max(0, current + step));
}

/** The row the digit key with this code chooses: `Digit1` is the first row; null for any other key. */
export function quickIndex(code: string): number | null {
  const digit = /^Digit([1-9])$/.exec(code);
  return digit ? Number(digit[1]) - 1 : null;
}

// A list of the history kept in step with the core without being read
// again: a change of one entry moves one row.

import type { ContentKind, Entry, HistoryChange, PageCursor, PageQuery, SearchMode, Sort } from "../../types";

/** What a list shows. */
export interface Filter {
  text: string;
  mode: SearchMode;
  sort: Sort;
  /** Kinds to show; empty for all of them. */
  kinds: ContentKind[];
  tag: string | null;
  pinnedOnly: boolean;
  /** Entries used at this moment or later. */
  since: number | null;
  until: number | null;
}

export const EVERYTHING: Filter = {
  text: "",
  mode: "words",
  sort: "recent",
  kinds: [],
  tag: null,
  pinnedOnly: false,
  since: null,
  until: null,
};

export interface Listed {
  entries: Entry[];
  /** Where the next page starts; null when everything is loaded. */
  next: PageCursor | null;
}

export function queryOf(filter: Filter, limit: number, after: PageCursor | null): PageQuery {
  return { ...filter, limit, after };
}

/** The number a list is ordered by. */
export function sortKey(entry: Pick<Entry, "usedAt" | "uses" | "sizeBytes">, sort: Sort): number {
  switch (sort) {
    case "recent":
      return entry.usedAt;
    case "frequent":
      return entry.uses;
    case "largest":
      return entry.sizeBytes;
    default: {
      const unreachable: never = sort;
      return unreachable;
    }
  }
}

type Ordered = Pick<Entry, "id" | "pinned" | "usedAt" | "uses" | "sizeBytes">;

/** Whether `one` stands above `other`: pinned first, then the larger key, then the newer entry. */
export function above(one: Ordered, other: Ordered, sort: Sort): boolean {
  if (one.pinned !== other.pinned) {
    return one.pinned;
  }
  const [mine, theirs] = [sortKey(one, sort), sortKey(other, sort)];
  return mine !== theirs ? mine > theirs : one.id > other.id;
}

/** Whether the filters let an entry through. The text of a search is not looked at: only the core can. */
export function passes(entry: Entry, filter: Filter): boolean {
  if (filter.kinds.length > 0 && !filter.kinds.includes(entry.kind)) {
    return false;
  }
  if (filter.pinnedOnly && !entry.pinned) {
    return false;
  }
  if (filter.tag !== null && !entry.tags.includes(filter.tag)) {
    return false;
  }
  if (filter.since !== null && entry.usedAt < filter.since) {
    return false;
  }
  return filter.until === null || entry.usedAt < filter.until;
}

export interface Applied extends Listed {
  /** The list cannot tell what the change means for it and has to be read again. */
  reload: boolean;
}

/** A list after one change of the history. */
export function applyChange(list: Listed, change: HistoryChange, filter: Filter): Applied {
  switch (change.kind) {
    case "reset":
      return { ...list, reload: true };
    case "removed": {
      const entries = list.entries.filter((entry) => entry.id !== change.id);
      return { entries: entries.length === list.entries.length ? list.entries : entries, next: list.next, reload: false };
    }
    case "upsert": {
      const { entry } = change;
      const at = list.entries.findIndex((item) => item.id === entry.id);
      const searching = filter.text.trim() !== "";
      if (searching) {
        // The order of a search is the core's; a row that is shown keeps its place.
        if (at < 0) {
          return { ...list, reload: true };
        }
        const entries = [...list.entries];
        if (passes(entry, filter)) {
          entries[at] = entry;
        } else {
          entries.splice(at, 1);
        }
        return { entries, next: list.next, reload: false };
      }
      const rest = at < 0 ? list.entries : list.entries.filter((item) => item.id !== entry.id);
      if (!passes(entry, filter)) {
        return { entries: rest, next: list.next, reload: false };
      }
      const place = rest.findIndex((item) => above(entry, item, filter.sort));
      if (place < 0) {
        // Below everything shown: it belongs to a page that is not loaded yet, unless there is none.
        return { entries: list.next === null ? [...rest, entry] : rest, next: list.next, reload: false };
      }
      return { entries: [...rest.slice(0, place), entry, ...rest.slice(place)], next: list.next, reload: false };
    }
    default: {
      const unreachable: never = change;
      return unreachable;
    }
  }
}

/** A page added to a list; an entry that moved between two requests is not shown twice. */
export function appendPage(list: Listed, entries: Entry[], next: PageCursor | null): Listed {
  const known = new Set(list.entries.map((entry) => entry.id));
  return { entries: [...list.entries, ...entries.filter((entry) => !known.has(entry.id))], next };
}

/** The moment a period of the filter starts at: so many days before `now`, from midnight. */
export function sinceDays(now: number, days: number): number {
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  return start.getTime() - (days - 1) * 86_400_000;
}

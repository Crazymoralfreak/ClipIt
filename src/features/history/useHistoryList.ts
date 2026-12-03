// The entries a window shows: read page by page and kept in step with the
// core by the changes it announces.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import { useAppEvent } from "../../api/events";
import type { AppError, Entry } from "../../types";
import { appendPage, applyChange, queryOf, type Filter, type Listed } from "./list";

/** Typing does not ask the core for every letter. */
const TYPING_PAUSE = 90;
/** Changes that need the list read again are gathered for this long. */
const RELOAD_PAUSE = 400;

export interface HistoryList {
  entries: Entry[];
  /** There are entries below the ones loaded. */
  hasMore: boolean;
  /** The first page of the current filter has not arrived yet. */
  loading: boolean;
  /** Why the list could not be read: a bad regular expression, a database error. */
  error: AppError | null;
  loadMore: () => void;
  reload: () => void;
}

const EMPTY: Listed = { entries: [], next: null };

export function useHistoryList(filter: Filter, pageSize: number): HistoryList {
  const [list, setList] = useState<Listed>(EMPTY);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<AppError | null>(null);

  /** Answers may arrive out of order: only the last request counts. */
  const ticket = useRef(0);
  const more = useRef(false);
  const pending = useRef<number | undefined>(undefined);
  const current = useRef(list);
  current.current = list;
  const filterKey = JSON.stringify(filter);
  // The same filter built again on every render is still the same filter.
  const stable = useMemo(() => filter, [filterKey]);
  const shown = useRef(stable);
  shown.current = stable;

  const load = useCallback(async () => {
    const mine = ++ticket.current;
    more.current = false;
    try {
      const page = await api.historyPage(queryOf(shown.current, pageSize, null));
      if (mine !== ticket.current) {
        return;
      }
      setList({ entries: page.entries, next: page.next });
      setError(null);
      setLoading(false);
    } catch (failure) {
      const appError = toAppError(failure);
      // A search that a newer one replaced ends as cancelled.
      if (mine === ticket.current && appError.code !== "cancelled") {
        setList(EMPTY);
        setError(appError);
        setLoading(false);
      }
    }
  }, [pageSize]);

  useEffect(() => {
    setLoading(true);
    const handle = window.setTimeout(() => void load(), stable.text === "" ? 0 : TYPING_PAUSE);
    return () => window.clearTimeout(handle);
  }, [stable, load]);

  useEffect(() => () => window.clearTimeout(pending.current), []);

  const loadMore = useCallback(() => {
    const after = current.current.next;
    if (after === null || more.current) {
      return;
    }
    more.current = true;
    const mine = ticket.current;
    api
      .historyPage(queryOf(shown.current, pageSize, after))
      .then((page) => {
        if (mine === ticket.current) {
          setList((known) => appendPage(known, page.entries, page.next));
        }
      })
      .catch((failure: unknown) => {
        const appError = toAppError(failure);
        if (mine === ticket.current && appError.code !== "cancelled") {
          setError(appError);
        }
      })
      .finally(() => {
        if (mine === ticket.current) {
          more.current = false;
        }
      });
  }, [pageSize]);

  useAppEvent("history:changed", (change) => {
    const applied = applyChange(current.current, change, shown.current);
    if (applied.entries !== current.current.entries) {
      const next = { entries: applied.entries, next: applied.next };
      current.current = next;
      setList(next);
    }
    if (applied.reload) {
      window.clearTimeout(pending.current);
      pending.current = window.setTimeout(() => void load(), change.kind === "reset" ? 0 : RELOAD_PAUSE);
    }
  });

  return {
    entries: list.entries,
    hasMore: list.next !== null,
    loading,
    error,
    loadMore,
    reload: useCallback(() => void load(), [load]),
  };
}

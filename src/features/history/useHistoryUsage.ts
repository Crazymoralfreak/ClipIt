// How much the history holds, followed as the core changes it.

import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../api";
import { useAppEvent } from "../../api/events";
import type { HistoryUsage } from "../../types";

/** The count and the size of the history and whether it is full; `null` until the core answers. */
export function useHistoryUsage(onError: (error: unknown) => void): HistoryUsage | null {
  const [usage, setUsage] = useState<HistoryUsage | null>(null);
  const asked = useRef(0);
  const failed = useRef(onError);
  failed.current = onError;

  const load = useCallback(() => {
    asked.current += 1;
    const turn = asked.current;
    api
      .historyUsage()
      .then((answer) => {
        // An answer that was overtaken by a newer question says what is no longer true.
        if (turn === asked.current) {
          setUsage(answer);
        }
      })
      .catch((error: unknown) => failed.current(error));
  }, []);

  useEffect(load, [load]);
  useAppEvent("history:changed", load);
  useAppEvent("history:full", load);
  // The limits are part of the settings.
  useAppEvent("settings:changed", load);

  return usage;
}

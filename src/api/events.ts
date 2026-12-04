// Events emitted by the Rust core.

import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import type { BatchState, BindingStatus, HistoryChange, LibraryPart, Settings, UpdateStatus } from "../types";

export interface AppEvents {
  /** Settings changed in the core. */
  "settings:changed": Settings;
  /** Every step of a check for updates and of the installation of one. */
  "update:status": UpdateStatus;
  /** One change of the history: an entry is new or changed, is gone, or the lists are to be read again. */
  "history:changed": HistoryChange;
  /** A copy found no room in the history. */
  "history:full": null;
  /** The gathering of several copies into one entry started, grew or ended. */
  "batch:changed": BatchState;
  /** The shortcuts were asked from the system again. */
  "hotkeys:changed": BindingStatus[];
  /** Snippets, scripts, actions or tags changed. */
  "library:changed": LibraryPart;
  /** The overlay was brought up: it starts from a clean search. */
  "overlay:shown": null;
  /** The main window is asked to show an entry; `entry_pending` hands its number over. */
  "entry:open": null;
}

export type AppEventName = keyof AppEvents;

/** Subscribes for the lifetime of the component; the handler may change between renders. */
export function useAppEvent<K extends AppEventName>(name: K, handler: (payload: AppEvents[K]) => void): void {
  const latest = useRef(handler);
  latest.current = handler;

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void listen<AppEvents[K]>(name, (event) => latest.current(event.payload)).then((stop) => {
      if (cancelled) {
        stop();
      } else {
        unlisten = stop;
      }
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [name]);
}

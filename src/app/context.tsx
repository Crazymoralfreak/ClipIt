// What every screen can reach: application facts, settings, the state of
// updates and the dialogs of the shell.

import { createContext, useContext } from "react";
import type { AppInfo, Settings, UpdateStatus } from "../types";
import type { Page } from "./pages";

export interface ConfirmOptions {
  title: string;
  text: string;
  confirmLabel?: string;
  danger?: boolean;
}

export interface AppContextValue {
  info: AppInfo;
  settings: Settings;
  /** Saves and applies settings; shows the error and resolves to `false` when the core refuses. */
  saveSettings: (next: Settings) => Promise<boolean>;
  update: UpdateStatus;

  page: Page;
  navigate: (page: Page) => void;

  confirm: (options: ConfirmOptions) => Promise<boolean>;
  notify: (text: string) => void;
  /** Shows an error of a command; a cancelled operation stays silent. */
  showError: (error: unknown) => void;
}

export const AppContext = createContext<AppContextValue | null>(null);

export function useApp(): AppContextValue {
  const value = useContext(AppContext);
  if (!value) {
    throw new Error("useApp is used outside of the application shell");
  }
  return value;
}

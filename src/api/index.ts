// Commands of the Rust core, mirrored from `src-tauri/src/commands/mod.rs`.

import { invoke } from "@tauri-apps/api/core";
import type { AppError, AppInfo, Settings, UpdateStatus } from "../types";

function isAppError(value: unknown): value is AppError {
  return typeof value === "object" && value !== null && typeof (value as { code?: unknown }).code === "string";
}

/** Turns anything thrown by `invoke` into an `AppError`. */
export function toAppError(value: unknown): AppError {
  if (isAppError(value)) {
    return value;
  }
  return { code: "unknown", params: { message: String(value) } };
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  appQuit: () => invoke<void>("app_quit"),
  settingsGet: () => invoke<Settings>("settings_get"),
  /** Saves and applies settings; returns what was stored. */
  settingsSet: (settings: Settings) => invoke<Settings>("settings_set", { settings }),
  /** The release notes in the language of the interface. */
  changelog: () => invoke<string>("changelog"),

  updateStatus: () => invoke<UpdateStatus>("update_status"),
  /** Starts a check for updates; the progress arrives as `update:status` events. */
  updateCheck: () => invoke<void>("update_check"),
  /** Downloads and installs the version found, after the user agreed to it. */
  updateInstall: () => invoke<void>("update_install"),

  /** Opens the data folder of ClipIt in the file manager. */
  revealData: () => invoke<void>("reveal_data"),
  /** Opens the folder with the log files. */
  revealLogs: () => invoke<void>("reveal_logs"),
};

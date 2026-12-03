// What the state of updates means for the interface.

import type { Settings, UpdateState, UpdateStatus } from "../../types";

/** A check or an installation is running: another one cannot be started. */
export function updateBusy(state: UpdateState): boolean {
  switch (state) {
    case "checking":
    case "downloading":
    case "installing":
      return true;
    case "idle":
    case "upToDate":
    case "available":
    case "failed":
      return false;
    default: {
      const unreachable: never = state;
      return unreachable;
    }
  }
}

/** A newer version is waiting for the user or is on its way. */
export function updatePending(state: UpdateState): boolean {
  switch (state) {
    case "available":
    case "downloading":
    case "installing":
      return true;
    case "idle":
    case "checking":
    case "upToDate":
    case "failed":
      return false;
    default: {
      const unreachable: never = state;
      return unreachable;
    }
  }
}

/** A download or an installer that failed leaves the version known, so it can be asked for again. */
export function installFailed(update: UpdateStatus): boolean {
  return update.state === "failed" && update.version !== null;
}

/** Whether this copy can install the version found. A portable copy only tells about it. */
export function canInstall(update: UpdateStatus): boolean {
  return !update.portable && (update.state === "available" || installFailed(update));
}

/**
 * The version to ask the user about, or `null` when there is nothing to ask:
 * no version was found, the copy is portable, or the user has already put
 * this version off or chose to skip it.
 */
export function versionToAsk(update: UpdateStatus, settings: Settings, postponed: string | null): string | null {
  if (update.state !== "available" || update.portable || update.version === null) {
    return null;
  }
  return update.version === postponed || update.version === settings.skippedVersion ? null : update.version;
}

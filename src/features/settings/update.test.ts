import { describe, expect, it } from "vitest";
import type { Settings, UpdateState, UpdateStatus } from "../../types";
import { canInstall, installFailed, updateBusy, updatePending, versionToAsk } from "./update";

const STATES: UpdateState[] = ["idle", "checking", "upToDate", "available", "downloading", "installing", "failed"];

function status(patch: Partial<UpdateStatus>): UpdateStatus {
  return { state: "idle", version: null, notes: null, downloaded: 0, total: 0, portable: false, ...patch };
}

function settings(skippedVersion = ""): Settings {
  return {
    language: "",
    theme: "system",
    accent: "emerald",
    closeToTray: true,
    startMinimized: false,
    autostart: false,
    checkUpdates: true,
    updateChannel: "stable",
    seenVersion: "",
    skippedVersion,
    windowRemembered: false,
    windowWidth: 0,
    windowHeight: 0,
    windowX: 0,
    windowY: 0,
    windowMaximized: false,
    historyMaxAgeDays: 30,
    historyMaxEntries: 10_000,
    historyMaxMb: 100,
    historyOverflow: "deleteOldest",
    secretPolicy: "memory",
    secretTtlSecs: 30,
    incognito: false,
    blockedProcesses: [],
    clearWindowsHistory: false,
    welcomeDone: false,
    hotkeyOverlay: "",
    hotkeyClearClipboard: "",
    hotkeyIncognito: "",
    hotkeyPastePlain: "",
    hotkeyBatch: "",
    hotkeyOpenMain: "",
    quickPasteModifiers: "Ctrl+Shift",
    batchSeparator: "\n",
    storeWeakSecrets: false,
    detectPassport: false,
    screenProtection: true,
    journal: false,
    osSearch: false,
    maxTextKb: 1024,
    maxImageMb: 32,
    ocrLanguage: "",
  };
}

describe("the state of updates", () => {
  it("is busy while a check or an installation runs", () => {
    expect(STATES.filter(updateBusy)).toEqual(["checking", "downloading", "installing"]);
  });

  it("is pending from the moment a version is found until it is installed", () => {
    expect(STATES.filter(updatePending)).toEqual(["available", "downloading", "installing"]);
  });

  it("tells a failed installation from a failed check by the version", () => {
    expect(installFailed(status({ state: "failed", version: "1.2.0" }))).toBe(true);
    expect(installFailed(status({ state: "failed" }))).toBe(false);
    expect(installFailed(status({ state: "available", version: "1.2.0" }))).toBe(false);
  });

  it("lets an installed copy install and a portable one only know", () => {
    expect(canInstall(status({ state: "available", version: "1.2.0" }))).toBe(true);
    expect(canInstall(status({ state: "failed", version: "1.2.0" }))).toBe(true);
    expect(canInstall(status({ state: "available", version: "1.2.0", portable: true }))).toBe(false);
    expect(canInstall(status({ state: "upToDate" }))).toBe(false);
    expect(canInstall(status({ state: "failed" }))).toBe(false);
  });
});

describe("the question about a new version", () => {
  const found = status({ state: "available", version: "1.2.0" });

  it("is asked when a version was found", () => {
    expect(versionToAsk(found, settings(), null)).toBe("1.2.0");
  });

  it("is not asked again about a version put off or skipped", () => {
    expect(versionToAsk(found, settings(), "1.2.0")).toBeNull();
    expect(versionToAsk(found, settings("1.2.0"), null)).toBeNull();
  });

  it("is asked about a version newer than the one put off or skipped", () => {
    expect(versionToAsk(found, settings("1.1.0"), "1.1.0")).toBe("1.2.0");
  });

  it("is not asked by a portable copy or without a version", () => {
    expect(versionToAsk({ ...found, portable: true }, settings(), null)).toBeNull();
    expect(versionToAsk(status({ state: "upToDate" }), settings(), null)).toBeNull();
    expect(versionToAsk(status({ state: "downloading", version: "1.2.0" }), settings(), null)).toBeNull();
  });
});

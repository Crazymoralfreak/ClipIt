// What differs between the systems ClipIt runs on: the key that starts a
// shortcut and the way shortcuts are written.

import type { Platform } from "../types";

let platform: Platform = "windows";

/** Called once, before the first screen is shown: the core tells which system this is. */
export function setPlatform(next: Platform): void {
  platform = next;
}

export function isMac(): boolean {
  return platform === "macos";
}

interface Modifiers {
  ctrlKey: boolean;
  metaKey: boolean;
}

/** Whether the key that starts a shortcut is held: Command on a Mac, Ctrl elsewhere. */
export function hasMod(event: Modifiers): boolean {
  return isMac() ? event.metaKey : event.ctrlKey;
}

/** Modifiers as a Mac writes them, in the order a Mac writes them. */
const MAC_MODIFIERS: readonly (readonly [string, string])[] = [
  ["Ctrl", "⌃"],
  ["Alt", "⌥"],
  ["Shift", "⇧"],
  ["Mod", "⌘"],
  ["Super", "⌘"],
];

/**
 * A shortcut as this system writes it. `Mod` is the key that starts
 * shortcuts: `Mod+Shift+V` reads `Ctrl+Shift+V`, and `⇧⌘V` on a Mac.
 */
export function keyLabel(shortcut: string): string {
  const parts = shortcut.split("+");
  if (!isMac()) {
    return parts.map((part) => (part === "Mod" ? "Ctrl" : part)).join("+");
  }
  const names = MAC_MODIFIERS.map(([name]) => name);
  const modifiers = MAC_MODIFIERS.filter(([name]) => parts.includes(name)).map(([, sign]) => sign);
  const keys = parts.filter((part) => !names.includes(part));
  return [...new Set(modifiers), ...keys].join("");
}

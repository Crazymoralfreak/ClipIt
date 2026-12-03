// The shortcuts the first start offers for the overlay.

/** Shortcuts offered at the first start, the usual one first. */
export function suggestions(mac: boolean): string[] {
  return mac
    ? ["Shift+Win+KeyV", "Alt+KeyV", "Ctrl+Alt+KeyV", "Ctrl+Shift+KeyV"]
    : ["Ctrl+Shift+KeyV", "Alt+KeyV", "Ctrl+Alt+KeyV", "Alt+Win+KeyV"];
}

/** The shortcut many programs paste without formatting with: taking it takes it from them. */
export function pastesPlain(keys: string, mac: boolean): boolean {
  return keys === (mac ? "Shift+Win+KeyV" : "Ctrl+Shift+KeyV");
}

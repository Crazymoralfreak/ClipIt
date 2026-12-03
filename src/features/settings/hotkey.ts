// A shortcut is stored the way the core registers it: the modifiers and the
// code of the physical key, `Ctrl+Shift+KeyV`. The code does not depend on the
// keyboard layout, which is why it is stored. People read `Ctrl+Shift+V`.

import { isMac, keyLabel } from "../../lib/platform";

const MODIFIER_CODES: ReadonlySet<string> = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight",
]);

/** The parts of a keyboard event a shortcut is built from. */
export interface KeyPress {
  code: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

/** Builds `Ctrl+Shift+KeyV` from a key event; null for a modifier alone. */
export function hotkeyFromEvent(event: KeyPress): string | null {
  const code = event.code;
  if (code === "" || code === "Unidentified" || MODIFIER_CODES.has(code)) {
    return null;
  }
  const parts: string[] = [];
  if (event.ctrlKey) {
    parts.push("Ctrl");
  }
  if (event.altKey) {
    parts.push("Alt");
  }
  if (event.shiftKey) {
    parts.push("Shift");
  }
  if (event.metaKey) {
    parts.push("Win");
  }
  parts.push(code);
  return parts.join("+");
}

/** Keys whose code is not what is printed on them. */
const KEY_NAMES: Readonly<Record<string, string>> = {
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  IntlBackslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Escape: "Esc",
  Delete: "Del",
  Insert: "Ins",
  PageUp: "PgUp",
  PageDown: "PgDn",
  PrintScreen: "PrtSc",
  NumpadAdd: "Num +",
  NumpadSubtract: "Num -",
  NumpadMultiply: "Num *",
  NumpadDivide: "Num /",
  NumpadDecimal: "Num .",
  NumpadEnter: "Num Enter",
};

/** What is printed on the key with this code: `KeyV` is `V`, `Digit1` is `1`. */
export function keyName(code: string): string {
  const letter = /^Key([A-Z])$/.exec(code);
  if (letter) {
    return letter[1];
  }
  const digit = /^Digit(\d)$/.exec(code);
  if (digit) {
    return digit[1];
  }
  const numpad = /^Numpad(\d)$/.exec(code);
  if (numpad) {
    return `Num ${numpad[1]}`;
  }
  return KEY_NAMES[code] ?? code;
}

/** Names of the modifiers as the shortcut labels of `lib/platform` know them. */
const MODIFIER_NAMES: Readonly<Record<string, string>> = {
  Ctrl: "Ctrl",
  Control: "Ctrl",
  Alt: "Alt",
  Shift: "Shift",
  Win: "Win",
  Meta: "Win",
  Cmd: "Win",
  Super: "Win",
};

/**
 * A stored shortcut as this system writes it: `Ctrl+Shift+KeyV` reads
 * `Ctrl+Shift+V`, and `⌃⇧V` on a Mac. An empty shortcut stays empty.
 */
export function hotkeyLabel(hotkey: string): string {
  if (hotkey === "") {
    return "";
  }
  const parts = hotkey.split("+");
  const modifiers: string[] = [];
  let key = "";
  for (const part of parts) {
    const modifier = MODIFIER_NAMES[part];
    if (modifier !== undefined) {
      modifiers.push(modifier);
    } else {
      key = keyName(part);
    }
  }
  if (isMac()) {
    // The key that Windows calls Win is Command on a Mac.
    const signs = keyLabel(modifiers.map((name) => (name === "Win" ? "Super" : name)).join("+"));
    return `${signs}${key}`;
  }
  return [...modifiers, key].filter((part) => part !== "").join("+");
}

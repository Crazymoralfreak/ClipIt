import { afterEach, describe, expect, it } from "vitest";
import { setPlatform } from "../../lib/platform";
import { hotkeyFromEvent, hotkeyLabel, keyName, type KeyPress } from "./hotkey";

afterEach(() => setPlatform("windows"));

function press(code: string, modifiers: Partial<KeyPress> = {}): KeyPress {
  return { code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...modifiers };
}

describe("a shortcut taken from the keyboard", () => {
  it("is stored with the code of the key, whatever the layout", () => {
    expect(hotkeyFromEvent(press("KeyV", { ctrlKey: true, shiftKey: true }))).toBe("Ctrl+Shift+KeyV");
    expect(hotkeyFromEvent(press("Digit1", { altKey: true, metaKey: true }))).toBe("Alt+Win+Digit1");
    expect(hotkeyFromEvent(press("F9"))).toBe("F9");
  });

  it("is not made of a modifier alone", () => {
    expect(hotkeyFromEvent(press("ShiftLeft", { shiftKey: true }))).toBeNull();
    expect(hotkeyFromEvent(press("ControlRight", { ctrlKey: true }))).toBeNull();
    expect(hotkeyFromEvent(press("Unidentified"))).toBeNull();
    expect(hotkeyFromEvent(press(""))).toBeNull();
  });
});

describe("a shortcut shown to the user", () => {
  it("names the key as it is printed, not by its code", () => {
    expect(hotkeyLabel("Ctrl+Shift+KeyV")).toBe("Ctrl+Shift+V");
    expect(hotkeyLabel("Ctrl+Shift+Digit1")).toBe("Ctrl+Shift+1");
    expect(hotkeyLabel("Alt+Win+KeyC")).toBe("Alt+Win+C");
    expect(hotkeyLabel("F9")).toBe("F9");
  });

  it("never shows the code of a letter or of a digit", () => {
    for (const letter of "ABCDEFGHIJKLMNOPQRSTUVWXYZ") {
      expect(hotkeyLabel(`Ctrl+Key${letter}`)).toBe(`Ctrl+${letter}`);
    }
    for (const digit of "0123456789") {
      expect(hotkeyLabel(`Ctrl+Digit${digit}`)).toBe(`Ctrl+${digit}`);
    }
  });

  it("names the keys that have no letter", () => {
    expect(keyName("ArrowUp")).toBe("↑");
    expect(keyName("Backquote")).toBe("`");
    expect(keyName("Numpad5")).toBe("Num 5");
    expect(keyName("Escape")).toBe("Esc");
    expect(keyName("Space")).toBe("Space");
    expect(hotkeyLabel("Ctrl+NumpadAdd")).toBe("Ctrl+Num +");
    expect(hotkeyLabel("Ctrl+Alt+Delete")).toBe("Ctrl+Alt+Del");
  });

  it("stays empty when no shortcut is set", () => {
    expect(hotkeyLabel("")).toBe("");
  });

  it("uses the signs of a Mac on a Mac", () => {
    setPlatform("macos");
    expect(hotkeyLabel("Ctrl+Shift+KeyV")).toBe("⌃⇧V");
    expect(hotkeyLabel("Shift+Win+KeyV")).toBe("⇧⌘V");
    expect(hotkeyLabel("Win+NumpadAdd")).toBe("⌘Num +");
  });
});

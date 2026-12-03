import { useState } from "react";
import { useT } from "../../i18n";
import { cx } from "../../ui";
import { hotkeyFromEvent, hotkeyLabel } from "./hotkey";

interface HotkeyInputProps {
  /** The shortcut as it is stored: `Ctrl+Shift+KeyV`. */
  value: string;
  onChange: (hotkey: string) => void;
  label: string;
  disabled?: boolean;
}

/** Field that takes the next key press as the new combination while focused. */
export function HotkeyInput({ value, onChange, label, disabled }: HotkeyInputProps) {
  const { t } = useT();
  const [listening, setListening] = useState(false);

  return (
    <input
      type="text"
      readOnly
      className={cx("input", "settings-hotkey", listening && "settings-hotkey-listening")}
      value={listening ? t("hotkeys.press") : value === "" ? t("hotkeys.none") : hotkeyLabel(value)}
      disabled={disabled}
      aria-label={label}
      onFocus={() => setListening(true)}
      onBlur={() => setListening(false)}
      onKeyDown={(event) => {
        if (event.code === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey) {
          return;
        }
        event.preventDefault();
        event.stopPropagation();
        if (event.code === "Escape") {
          event.currentTarget.blur();
          return;
        }
        if (event.code === "Backspace" || event.code === "Delete") {
          event.currentTarget.blur();
          if (value !== "") {
            onChange("");
          }
          return;
        }
        const hotkey = hotkeyFromEvent(event);
        if (hotkey === null) {
          return;
        }
        event.currentTarget.blur();
        if (hotkey !== value) {
          onChange(hotkey);
        }
      }}
    />
  );
}

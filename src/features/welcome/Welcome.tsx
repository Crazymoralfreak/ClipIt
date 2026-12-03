// The first start: the shortcut that brings the overlay up is chosen before
// anything else, with a word about which ones are free.

import { useEffect, useState } from "react";
import { api, toAppError } from "../../api";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import { isMac } from "../../lib/platform";
import type { AppError, HotkeyChecked } from "../../types";
import { Button, cx, Field, Modal, Tag } from "../../ui";
import { hotkeyLabel } from "../settings/hotkey";
import { HotkeyInput } from "../settings/HotkeyInput";
import { pastesPlain, suggestions } from "./suggest";
import "./welcome.css";

export function WelcomeDialog() {
  const { t, td, error: errorText } = useT();
  const { settings, saveSettings } = useApp();
  const mac = isMac();
  const [keys, setKeys] = useState(() => settings.hotkeyOverlay || suggestions(mac)[0]);
  const [checked, setChecked] = useState<HotkeyChecked | null>(null);
  const [refused, setRefused] = useState<AppError | null>(null);

  useEffect(() => {
    setChecked(null);
    setRefused(null);
    if (keys === "") {
      return;
    }
    let cancelled = false;
    api
      .hotkeyCheck(keys)
      .then((answer) => {
        if (!cancelled) {
          setChecked(answer);
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setRefused(toAppError(error));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [keys]);

  // A shortcut ClipIt already holds for the overlay is as good as a free one.
  const mine = checked?.state === "own" && checked.setting === "hotkeyOverlay";
  const free = checked !== null && (checked.state === "free" || mine);
  const finish = (hotkeyOverlay: string) => void saveSettings({ ...settings, welcomeDone: true, hotkeyOverlay });

  let state = null;
  if (refused !== null) {
    state = <div className="field-error">{errorText(refused)}</div>;
  } else if (checked !== null) {
    const name = td(`hotkeys.name.${checked.setting ?? ""}`);
    state = free ? (
      <Tag tone="ok">{t("hotkeys.state.free")}</Tag>
    ) : checked.state === "own" ? (
      <Tag tone="warning">{t("hotkeys.usedBy", { name })}</Tag>
    ) : (
      <Tag tone="danger">{t("hotkeys.state.taken")}</Tag>
    );
  }

  return (
    <Modal
      title={t("welcome.title")}
      onClose={() => undefined}
      footer={
        <>
          <Button variant="ghost" onClick={() => finish("")}>
            {t("welcome.noHotkey")}
          </Button>
          <Button variant="primary" disabled={!free} onClick={() => finish(keys)}>
            {t("welcome.continue")}
          </Button>
        </>
      }
    >
      <div className="modal-text">{t("welcome.text")}</div>
      <div className="chips">
        {suggestions(mac).map((offered) => (
          <button
            key={offered}
            type="button"
            aria-pressed={offered === keys}
            className={cx("chip", "welcome-keys", offered === keys && "chip-active")}
            onClick={() => setKeys(offered)}
          >
            {hotkeyLabel(offered)}
          </button>
        ))}
      </div>
      <Field label={t("welcome.own")} hint={t("welcome.ownHint")}>
        <HotkeyInput value={keys} onChange={setKeys} label={t("welcome.own")} />
        {state}
      </Field>
      {pastesPlain(keys, mac) ? <div className="welcome-warning">{t("welcome.pastePlainWarning")}</div> : null}
    </Modal>
  );
}

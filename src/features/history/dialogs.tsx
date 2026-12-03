// Dialogs of an entry: its tags, the windows to paste it into, a text made
// from it, its QR code.

import { useEffect, useState } from "react";
import { api, type Giving } from "../../api";
import { qrUrl } from "../../api/urls";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import type { Entry, Tag, WindowInfo } from "../../types";
import { Button, Checkbox, EmptyState, Modal, TextArea, TextInput } from "../../ui";
import { parseTags } from "../snippets/variables";

/** A text made from an entry — read from a picture, transformed — that can be put on the clipboard. */
export function TextDialog({ title, text, onClose }: { title: string; text: string; onClose: () => void }) {
  const { t } = useT();
  const { notify, showError } = useApp();
  return (
    <Modal
      title={title}
      wide
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t("common.close")}</Button>
          <Button
            variant="primary"
            autoFocus
            onClick={() =>
              void api
                .textCopy(text)
                .then(() => {
                  notify(t("history.copied"));
                  onClose();
                })
                .catch(showError)
            }
          >
            {t("common.copy")}
          </Button>
        </>
      }
    >
      <TextArea value={text} onChange={() => undefined} rows={12} readOnly mono label={title} />
    </Modal>
  );
}

/** The text of an entry as a QR code, to be read by a phone. */
export function QrDialog({ entry, onClose }: { entry: Entry; onClose: () => void }) {
  const { t, error: errorText } = useT();
  const [failed, setFailed] = useState(false);
  return (
    <Modal
      title={t("history.qr")}
      onClose={onClose}
      footer={
        <Button variant="primary" autoFocus onClick={onClose}>
          {t("common.close")}
        </Button>
      }
    >
      {failed ? (
        <div className="modal-text">{errorText({ code: "qrFailed" })}</div>
      ) : (
        <img className="qr-picture" src={qrUrl(entry, 8)} alt={t("history.qr")} onError={() => setFailed(true)} />
      )}
    </Modal>
  );
}

/** The tags of an entry: any of the known ones, or new ones typed in. */
export function TagsDialog({ entry, known, onClose }: { entry: Entry; known: Tag[]; onClose: () => void }) {
  const { t } = useT();
  const { showError } = useApp();
  const [tags, setTags] = useState(entry.tags);
  const [typed, setTyped] = useState("");

  const add = (text: string) => {
    const names = parseTags(text).filter((name) => !tags.includes(name));
    if (names.length > 0) {
      setTags([...tags, ...names]);
    }
    setTyped("");
  };
  const offered = known.filter((tag) => !tags.includes(tag.name));

  return (
    <Modal
      title={t("tags.ofEntry")}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t("common.cancel")}</Button>
          <Button
            variant="primary"
            onClick={() => {
              const all = [...tags, ...parseTags(typed).filter((name) => !tags.includes(name))];
              void api.entrySetTags(entry.id, all).then(onClose).catch(showError);
            }}
          >
            {t("common.save")}
          </Button>
        </>
      }
    >
      <div className="chips">
        {tags.map((name) => (
          <button
            key={name}
            type="button"
            className="chip chip-active"
            title={t("common.remove")}
            onClick={() => setTags(tags.filter((tag) => tag !== name))}
          >
            #{name} ×
          </button>
        ))}
      </div>
      <TextInput
        wide
        autoFocus
        value={typed}
        onChange={setTyped}
        placeholder={t("tags.add")}
        aria-label={t("tags.add")}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === ",") {
            event.preventDefault();
            add(typed);
          }
        }}
      />
      {offered.length > 0 ? (
        <div className="chips">
          {offered.map((tag) => (
            <button key={tag.id} type="button" className="chip" onClick={() => add(tag.name)}>
              #{tag.name}
            </button>
          ))}
        </div>
      ) : null}
    </Modal>
  );
}

/** The windows of other programs: the entry is pasted into each one chosen, one after another. */
export function WindowsDialog({ entry, giving, onClose }: { entry: Entry; giving: Giving; onClose: () => void }) {
  const { t } = useT();
  const { notify, showError } = useApp();
  const [windows, setWindows] = useState<WindowInfo[] | null>(null);
  const [chosen, setChosen] = useState<number[]>([]);

  useEffect(() => {
    api
      .windowsList()
      .then(setWindows)
      .catch((error: unknown) => {
        setWindows([]);
        showError(error);
      });
  }, [showError]);

  const paste = () =>
    void api
      .entryPaste(entry.id, giving, chosen)
      .then((done) => {
        notify(done.copyOnly ? t("overlay.copyOnly") : t("history.pastedInto", { count: done.windows }));
        onClose();
      })
      .catch(showError);

  return (
    <Modal
      title={t("history.pasteInto")}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t("common.cancel")}</Button>
          <Button variant="primary" disabled={chosen.length === 0} onClick={paste}>
            {t("overlay.paste")}
          </Button>
        </>
      }
    >
      {windows === null ? null : windows.length === 0 ? (
        <EmptyState title={t("history.noWindows")} />
      ) : (
        <div className="stack">
          {windows.map((window) => (
            <Checkbox
              key={window.target}
              checked={chosen.includes(window.target)}
              onChange={(checked) =>
                setChosen(checked ? [...chosen, window.target] : chosen.filter((target) => target !== window.target))
              }
              label={window.app === "" ? window.title : `${window.title} — ${window.app}`}
            />
          ))}
        </div>
      )}
    </Modal>
  );
}

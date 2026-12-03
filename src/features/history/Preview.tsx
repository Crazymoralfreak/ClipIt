// The chosen entry in full: what it is, where it came from and everything
// that can be done with it.

import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api, type Giving } from "../../api";
import { useAppEvent } from "../../api/events";
import { imageUrl } from "../../api/urls";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import { SIMPLE_TRANSFORMS, type Action, type Entry, type PasteAs, type Step, type Tag } from "../../types";
import { Button, IconButton, Menu, type MenuItem } from "../../ui";
import { CopyIcon, EyeIcon, LockIcon, PinIcon, TrashIcon } from "../../ui/icons";
import { CodeView } from "./CodeView";
import { QrDialog, TagsDialog, TextDialog, WindowsDialog } from "./dialogs";
import { colorOf, dateTime, hasPicture, linkParts, sizeLabel } from "./entryView";

type Dialog =
  | { kind: "text"; title: string; text: string }
  | { kind: "qr" }
  | { kind: "tags" }
  | { kind: "windows"; giving: Giving };

export function Preview({
  id,
  row,
  tags,
  actions,
}: {
  id: number;
  /** The entry as the list has it, shown until the whole entry has arrived. */
  row: Entry | undefined;
  tags: Tag[];
  actions: Action[];
}) {
  const { t, td, language } = useT();
  const { info, notify, showError, confirm } = useApp();
  const [entry, setEntry] = useState<Entry | null>(row ?? null);
  /** The text of a secret, while the user looks at it. */
  const [revealed, setRevealed] = useState<string | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [gone, setGone] = useState(false);

  const load = useCallback(() => {
    api
      .entryGet(id, false)
      .then((full) => {
        setEntry(full);
        setGone(full === null);
      })
      .catch(showError);
  }, [id, showError]);

  useEffect(() => {
    setRevealed(null);
    setDialog(null);
    setGone(false);
    setEntry(row ?? null);
    // Another entry was chosen; the row is only what is shown until it arrives.
  }, [id]);

  // A row the list replaced is an entry that changed.
  useEffect(load, [load, row]);

  // The list may not show the entry at all: it was opened from outside.
  useAppEvent("history:changed", (change) => {
    if (row !== undefined) {
      return;
    }
    if (change.kind === "removed" ? change.id === id : change.kind === "reset" || change.entry.id === id) {
      load();
    }
  });

  if (gone || entry === null) {
    return <div className="preview preview-empty">{gone ? t("history.gone") : null}</div>;
  }

  const stored = entry.id > 0;
  const textual = entry.kind !== "image";
  const open = !entry.masked;

  const copy = (giving: Giving = {}) =>
    void api
      .entryCopy(entry.id, giving)
      .then(() => notify(t("history.copied")))
      .catch(showError);

  const show = (title: string, text: Promise<string>) =>
    void text.then((result) => setDialog({ kind: "text", title, text: result })).catch(showError);

  const transform = (title: string, steps: Step[]) => show(title, api.entryTransformed(entry.id, steps));

  const remove = async () => {
    if (entry.pinned && !(await confirm({ title: t("history.delete"), text: t("history.deletePinned"), danger: true }))) {
      return;
    }
    api.entryDelete(entry.id).catch(showError);
  };

  const forms: MenuItem[] = (["plain", "markdown", "html"] as const satisfies readonly PasteAs[])
    .filter((form) => form === "plain" || entry.rich)
    .map((form) => ({ key: form, label: td(`paste.${form}`), onSelect: () => copy({ form }) }));

  const transforms: MenuItem[] = [
    ...actions.map((action) => ({
      key: `action:${action.id}`,
      label: action.name,
      onSelect: () => transform(action.name, action.steps),
    })),
    ...SIMPLE_TRANSFORMS.map((kind, index) => ({
      key: kind,
      label: td(`transform.${kind}`),
      group: index === 0 && actions.length > 0,
      onSelect: () => transform(td(`transform.${kind}`), [{ kind }]),
    })),
  ];

  const more: MenuItem[] = [
    { key: "windows", label: t("history.pasteInto"), onSelect: () => setDialog({ kind: "windows", giving: {} }) },
  ];
  if (textual && open) {
    more.push({
      key: "windowsPlain",
      label: t("history.pasteIntoPlain"),
      onSelect: () => setDialog({ kind: "windows", giving: { form: "plain" } }),
    });
    more.push({ key: "qr", label: t("history.qr"), group: true, onSelect: () => setDialog({ kind: "qr" }) });
  }
  if (hasPicture(entry)) {
    if (info.ocrLanguages.length > 0) {
      more.push({
        key: "ocr",
        label: t("history.ocr"),
        group: true,
        onSelect: () => show(t("history.ocr"), api.entryOcr(entry.id)),
      });
    }
    more.push({
      key: "qrRead",
      label: t("history.qrRead"),
      group: info.ocrLanguages.length === 0,
      onSelect: () =>
        show(
          t("history.qrRead"),
          api.entryQrTexts(entry.id).then((texts) => texts.join("\n")),
        ),
    });
  }
  if (stored) {
    more.push({ key: "tags", label: t("tags.ofEntry"), group: true, onSelect: () => setDialog({ kind: "tags" }) });
  }

  const facts = [
    entry.masked ? td(`secret.${entry.secret}`) : td(`history.kind.${entry.kind}`),
    entry.language,
    entry.sourceApp,
    sizeLabel(entry.sizeBytes),
    t("history.usedTimes", { count: entry.uses }),
  ].filter((part) => part !== "");

  let content: ReactNode;
  if (entry.masked && revealed === null) {
    content = (
      <div className="preview-secret">
        <LockIcon />
        <div>{t("history.secretHidden")}</div>
        <Button
          small
          className="btn-with-icon"
          onClick={() =>
            void api
              .entryGet(entry.id, true)
              .then((full) => setRevealed(full?.text ?? ""))
              .catch(showError)
          }
        >
          <EyeIcon />
          {t("history.reveal")}
        </Button>
      </div>
    );
  } else if (revealed !== null) {
    content = <pre className="preview-text">{revealed}</pre>;
  } else if (hasPicture(entry)) {
    content = (
      <div className="preview-picture">
        <img src={imageUrl(entry)} alt="" draggable={false} />
      </div>
    );
  } else {
    const color = colorOf(entry);
    const link = entry.kind === "link" ? linkParts(entry.text) : null;
    content = (
      <>
        {color !== null ? <div className="preview-color" style={{ background: color }} /> : null}
        {link !== null ? (
          <div className="preview-link">
            <span className="preview-link-site">{link.site}</span>
            <span className="preview-link-rest">{link.rest}</span>
          </div>
        ) : null}
        <CodeView entry={entry} numbered={entry.kind === "code"} wrap={entry.kind !== "code"} onError={showError} />
      </>
    );
  }

  return (
    <div className="preview">
      <div className="preview-actions">
        <Button variant="primary" small className="btn-with-icon" onClick={() => copy()}>
          <CopyIcon />
          {t("common.copy")}
        </Button>
        {textual && open ? (
          <>
            <Menu small label={t("history.copyAs")} items={forms} />
            <Menu small label={t("history.transform")} items={transforms} />
          </>
        ) : null}
        <Menu small label={t("overlay.more")} items={more} align="right" />
        <span className="preview-spacer" />
        {revealed !== null ? (
          <Button small onClick={() => setRevealed(null)}>
            {t("history.hide")}
          </Button>
        ) : null}
        {stored ? (
          <IconButton
            label={entry.pinned ? t("history.unpin") : t("history.pin")}
            onClick={() => void api.entryPin(entry.id, !entry.pinned).catch(showError)}
          >
            <PinIcon filled={entry.pinned} />
          </IconButton>
        ) : null}
        <IconButton label={t("history.delete")} variant="danger" onClick={() => void remove()}>
          <TrashIcon />
        </IconButton>
      </div>

      <div className="preview-facts">
        <span>{facts.join(" · ")}</span>
        <span>
          {t("history.copiedAt", { when: dateTime(entry.createdAt, language) })}
          {entry.usedAt !== entry.createdAt ? ` · ${t("history.usedAt", { when: dateTime(entry.usedAt, language) })}` : ""}
        </span>
        {entry.tags.length > 0 ? (
          <span className="chips">
            {entry.tags.map((tag) => (
              <span key={tag} className="chip chip-static">
                #{tag}
              </span>
            ))}
          </span>
        ) : null}
      </div>

      <div className="preview-content">{content}</div>

      {dialog?.kind === "text" ? (
        <TextDialog title={dialog.title} text={dialog.text} onClose={() => setDialog(null)} />
      ) : null}
      {dialog?.kind === "qr" ? <QrDialog entry={entry} onClose={() => setDialog(null)} /> : null}
      {dialog?.kind === "tags" ? <TagsDialog entry={entry} known={tags} onClose={() => setDialog(null)} /> : null}
      {dialog?.kind === "windows" ? (
        <WindowsDialog entry={entry} giving={dialog.giving} onClose={() => setDialog(null)} />
      ) : null}
    </div>
  );
}

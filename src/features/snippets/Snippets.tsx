// Snippets: texts kept to be pasted again, with variables filled in on the way.

import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "../../api";
import { useAppEvent } from "../../api/events";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import type { Snippet, Variable } from "../../types";
import { Button, cx, EmptyState, Field, Modal, PageFrame, TextArea, TextInput } from "../../ui";
import { PlusIcon } from "../../ui/icons";
import { initialValues, parseTags, snippetMatches } from "./variables";
import "./snippets.css";

interface Draft {
  /** Missing for a snippet that is not kept yet. */
  id?: number;
  name: string;
  body: string;
  tags: string;
}

const BLANK: Draft = { name: "", body: "", tags: "" };
/** Typing a text does not ask the core about every letter. */
const PREVIEW_PAUSE = 250;

function draftOf(snippet: Snippet): Draft {
  return { id: snippet.id, name: snippet.name, body: snippet.body, tags: snippet.tags.join(", ") };
}

/** Asks for the values of a snippet before it is put on the clipboard. */
function VariablesDialog({
  snippet,
  variables,
  onSubmit,
  onClose,
}: {
  snippet: Snippet;
  variables: Variable[];
  onSubmit: (values: Record<string, string>) => void;
  onClose: () => void;
}) {
  const { t } = useT();
  const [values, setValues] = useState(() => initialValues(variables));
  return (
    <Modal
      title={snippet.name}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t("common.cancel")}</Button>
          <Button variant="primary" onClick={() => onSubmit(values)}>
            {t("common.copy")}
          </Button>
        </>
      }
    >
      {variables.map((variable, index) => (
        <Field key={variable.name} label={variable.name}>
          <TextInput
            wide
            autoFocus={index === 0}
            value={values[variable.name] ?? ""}
            onChange={(value) => setValues({ ...values, [variable.name]: value })}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                onSubmit(values);
              }
            }}
          />
        </Field>
      ))}
    </Modal>
  );
}

export default function SnippetsPage() {
  const { t } = useT();
  const { notify, showError, confirm } = useApp();
  const [snippets, setSnippets] = useState<Snippet[]>([]);
  const [search, setSearch] = useState("");
  const [draft, setDraft] = useState<Draft>(BLANK);
  const [variables, setVariables] = useState<Variable[]>([]);
  const [preview, setPreview] = useState("");
  const [asking, setAsking] = useState<{ snippet: Snippet; variables: Variable[] } | null>(null);

  const load = useCallback(() => void api.snippetsList().then(setSnippets).catch(showError), [showError]);
  useEffect(load, [load]);
  useAppEvent("library:changed", (part) => {
    if (part === "snippets") {
      load();
    }
  });

  const found = useMemo(() => snippets.filter((snippet) => snippetMatches(snippet, search)), [snippets, search]);
  const kept = snippets.find((snippet) => snippet.id === draft.id);
  const changed =
    kept === undefined
      ? draft.name !== "" || draft.body !== ""
      : kept.name !== draft.name || kept.body !== draft.body || kept.tags.join(", ") !== parseTags(draft.tags).join(", ");

  // What the text asks for and what it becomes, shown while it is being written.
  useEffect(() => {
    let cancelled = false;
    const handle = window.setTimeout(() => {
      void api
        .snippetVariables(draft.body)
        .then((asked) =>
          api.snippetRender(draft.body, initialValues(asked)).then((rendered) => {
            if (!cancelled) {
              setVariables(asked);
              setPreview(rendered.text);
            }
          }),
        )
        .catch(() => undefined);
    }, PREVIEW_PAUSE);
    return () => {
      cancelled = true;
      window.clearTimeout(handle);
    };
  }, [draft.body]);

  const save = () =>
    void api
      .snippetSave({ id: draft.id, name: draft.name, body: draft.body, tags: parseTags(draft.tags) })
      .then((saved) => {
        setDraft(draftOf(saved));
        notify(t("common.saved"));
      })
      .catch(showError);

  const remove = async (snippet: Snippet) => {
    const agreed = await confirm({
      title: t("snippets.delete"),
      text: t("snippets.deleteText", { name: snippet.name }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (agreed) {
      api
        .snippetDelete(snippet.id)
        .then(() => setDraft(BLANK))
        .catch(showError);
    }
  };

  const copy = (snippet: Snippet, values: Record<string, string>) =>
    void api
      .snippetCopy(snippet.id, values)
      .then(() => notify(t("history.copied")))
      .catch(showError);

  const copyAsking = (snippet: Snippet) =>
    void api
      .snippetVariables(snippet.body)
      .then((asked) => {
        if (asked.length === 0) {
          copy(snippet, {});
        } else {
          setAsking({ snippet, variables: asked });
        }
      })
      .catch(showError);

  const transfer = (work: Promise<{ added: number; skipped: number } | number | null>) =>
    void work
      .then((done) => {
        if (done === null) {
          return;
        }
        notify(
          typeof done === "number"
            ? t("transfer.exported", { count: done })
            : t("transfer.imported", { added: done.added, skipped: done.skipped }),
        );
      })
      .catch(showError);

  return (
    <PageFrame
      title={t("nav.snippets")}
      actions={
        <>
          <Button small onClick={() => transfer(api.snippetsImport())}>
            {t("transfer.import")}
          </Button>
          <Button small disabled={snippets.length === 0} onClick={() => transfer(api.snippetsExport())}>
            {t("transfer.export")}
          </Button>
          <Button small variant="primary" className="btn-with-icon" onClick={() => setDraft(BLANK)}>
            <PlusIcon />
            {t("snippets.new")}
          </Button>
        </>
      }
    >
      <div className="split">
        <div className="split-list">
          <TextInput
            wide
            value={search}
            onChange={setSearch}
            placeholder={t("snippets.search")}
            aria-label={t("snippets.search")}
          />
          <div className="split-items">
            {found.map((snippet) => (
              <button
                key={snippet.id}
                type="button"
                className={cx("split-item", snippet.id === draft.id && "split-item-active")}
                onClick={() => setDraft(draftOf(snippet))}
              >
                <span className="split-item-title">{snippet.name}</span>
                <span className="split-item-meta">
                  {[snippet.body.replace(/\s+/g, " ").trim(), ...snippet.tags.map((tag) => `#${tag}`)].join(" · ")}
                </span>
              </button>
            ))}
            {found.length === 0 ? (
              <EmptyState
                title={snippets.length === 0 ? t("snippets.empty") : t("overlay.nothingFound")}
                text={snippets.length === 0 ? t("snippets.emptyHint") : undefined}
              />
            ) : null}
          </div>
        </div>

        <div className="split-editor section">
          <Field label={t("common.name")}>
            <TextInput wide value={draft.name} onChange={(name) => setDraft({ ...draft, name })} />
          </Field>
          <Field label={t("snippets.body")} hint={t("snippets.syntax")}>
            <TextArea value={draft.body} onChange={(body) => setDraft({ ...draft, body })} rows={9} mono />
          </Field>
          <Field label={t("nav.tags")} hint={t("tags.typeHint")}>
            <TextInput wide value={draft.tags} onChange={(tags) => setDraft({ ...draft, tags })} />
          </Field>
          {variables.length > 0 ? (
            <Field label={t("snippets.asks")}>
              <span className="chips">
                {variables.map((variable) => (
                  <span key={variable.name} className="chip chip-static">
                    {variable.default === "" ? variable.name : `${variable.name} = ${variable.default}`}
                  </span>
                ))}
              </span>
            </Field>
          ) : null}
          {draft.body !== "" ? (
            <Field label={t("snippets.preview")}>
              <pre className="snippet-preview">{preview}</pre>
            </Field>
          ) : null}
          <div className="split-foot">
            {kept ? (
              <>
                <Button variant="danger" onClick={() => void remove(kept)}>
                  {t("common.delete")}
                </Button>
                <Button disabled={changed} onClick={() => copyAsking(kept)}>
                  {t("common.copy")}
                </Button>
              </>
            ) : null}
            <Button variant="primary" disabled={!changed || draft.name.trim() === ""} onClick={save}>
              {t("common.save")}
            </Button>
          </div>
        </div>
      </div>

      {asking ? (
        <VariablesDialog
          snippet={asking.snippet}
          variables={asking.variables}
          onClose={() => setAsking(null)}
          onSubmit={(values) => {
            copy(asking.snippet, values);
            setAsking(null);
          }}
        />
      ) : null}
    </PageFrame>
  );
}

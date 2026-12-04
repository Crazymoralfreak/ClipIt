// The overlay: the history and the snippets at hand. A shortcut brings it up
// over any program; what is chosen here is pasted where the user was typing.

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, toAppError, type Giving } from "../../api";
import { useAppEvent } from "../../api/events";
import { useT } from "../../i18n";
import { hasMod, keyLabel } from "../../lib/platform";
import type { Action, AppInfo, BatchState, Entry, SearchMode, Settings, Snippet, Variable } from "../../types";
import { SEARCH_MODES } from "../../types";
import { cx } from "../../ui";
import {
  ClearIcon,
  CopyIcon,
  IncognitoIcon,
  MoreIcon,
  PasteIcon,
  PinIcon,
  SearchIcon,
  SnippetIcon,
  StackIcon,
  TextIcon,
  TrashIcon,
  WindowIcon,
} from "../../ui/icons";
import { VirtualList } from "../../ui/VirtualList";
import { EntryLead } from "../history/EntryLead";
import { entryTitle, moveActive, quickIndex, relativeTime, sizeLabel } from "../history/entryView";
import { EVERYTHING } from "../history/list";
import { useHistoryList } from "../history/useHistoryList";
import { useHistoryUsage } from "../history/useHistoryUsage";
import { initialValues, snippetMatches } from "../snippets/variables";
import "./overlay.css";

/** Entries asked from the core at once; scrolling down asks for more. */
const PAGE_SIZE = 50;
/** Rows a Page key moves by. */
const PAGE = 6;
const ROW = 56;
/** How long a note such as "clipboard cleared" stays. */
const NOTE_MS = 2500;

type Tab = "history" | "snippets";

interface Status {
  text: string;
  error: boolean;
}

/** One thing to do with the chosen entry. */
interface Choice {
  key: string;
  label: string;
  hint?: string;
  run: () => void;
}

/** A snippet that asks for values before it is pasted. */
interface Filling {
  snippet: Snippet;
  variables: Variable[];
  values: Record<string, string>;
  /** Put on the clipboard instead of pasting. */
  copy: boolean;
}

/** A button of the overlay. It never takes the keyboard from the search field. */
function Tool({
  label,
  onClick,
  active,
  danger,
  className,
  children,
}: {
  label: string;
  onClick: () => void;
  active?: boolean;
  danger?: boolean;
  className: string;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className={cx(className, active && `${className}-active`, danger && `${className}-danger`)}
      title={label}
      aria-label={label}
      aria-pressed={active}
      tabIndex={-1}
      onMouseDown={(event) => event.preventDefault()}
      onClick={(event) => {
        event.stopPropagation();
        onClick();
      }}
    >
      {children}
    </button>
  );
}

function Hint({ keys, text }: { keys: string; text: string }) {
  return (
    <span className="overlay-hint">
      <kbd>{keys}</kbd>
      {text}
    </span>
  );
}

const MODE_SIGNS: Record<SearchMode, string> = { words: "Aa", fuzzy: "a~z", regex: ".*" };

export default function Overlay({
  settings,
  info,
  onInfo,
}: {
  settings: Settings;
  info: AppInfo;
  onInfo: (info: AppInfo) => void;
}) {
  const { t, td, language, error: errorText } = useT();
  const [tab, setTab] = useState<Tab>("history");
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<SearchMode>("words");
  const [active, setActive] = useState(0);
  const [status, setStatus] = useState<Status | null>(null);
  const [batch, setBatch] = useState<BatchState>({ active: false, count: 0 });
  const [snippets, setSnippets] = useState<Snippet[]>([]);
  const [actions, setActions] = useState<Action[]>([]);
  /** The entry whose list of things to do is open. */
  const [choosing, setChoosing] = useState<Entry | null>(null);
  const [filling, setFilling] = useState<Filling | null>(null);
  /** The user is asked whether the history is to be cleared. */
  const [clearing, setClearing] = useState(false);
  const [now, setNow] = useState(() => Date.now());

  const input = useRef<HTMLInputElement>(null);

  const filter = useMemo(() => ({ ...EVERYTHING, text: tab === "history" ? query : "", mode }), [tab, query, mode]);
  const history = useHistoryList(filter, PAGE_SIZE);
  const entries = history.entries;
  const foundSnippets = useMemo(() => snippets.filter((snippet) => snippetMatches(snippet, query)), [snippets, query]);

  const fail = useCallback(
    (error: unknown) => {
      const appError = toAppError(error);
      if (appError.code !== "cancelled") {
        setStatus({ text: errorText(appError), error: true });
      }
    },
    [errorText],
  );
  const note = useCallback((text: string) => setStatus({ text, error: false }), []);
  const usage = useHistoryUsage(fail);

  const loadSnippets = useCallback(() => void api.snippetsList().then(setSnippets).catch(fail), [fail]);
  const loadActions = useCallback(() => void api.actionsList().then(setActions).catch(fail), [fail]);

  useEffect(() => {
    loadSnippets();
    loadActions();
    void api.batchState().then(setBatch).catch(fail);
  }, [loadSnippets, loadActions, fail]);

  useAppEvent("batch:changed", setBatch);
  useAppEvent("library:changed", (part) => {
    if (part === "snippets") {
      loadSnippets();
    } else if (part === "actions" || part === "scripts") {
      loadActions();
    }
  });

  // The window is kept between uses: every time it comes up it starts clean.
  useAppEvent("overlay:shown", () => {
    setTab("history");
    setQuery("");
    setActive(0);
    setStatus(null);
    setChoosing(null);
    setFilling(null);
    setClearing(false);
    setNow(Date.now());
    input.current?.focus();
  });

  useEffect(() => {
    const focus = () => input.current?.focus();
    window.addEventListener("focus", focus);
    return () => window.removeEventListener("focus", focus);
  }, []);

  useEffect(() => {
    if (status === null || status.error) {
      return;
    }
    const handle = window.setTimeout(() => setStatus(null), NOTE_MS);
    return () => window.clearTimeout(handle);
  }, [status]);

  const hide = useCallback(() => void api.overlayHide().catch(fail), [fail]);

  /** Tells about a paste the system did not let ClipIt make. */
  const pasted = useCallback(
    (result: { copyOnly: boolean }) => {
      if (result.copyOnly) {
        note(t("overlay.copyOnly"));
      }
    },
    [note, t],
  );

  const paste = useCallback(
    (entry: Entry, giving: Giving = {}) => {
      setChoosing(null);
      void api.entryPaste(entry.id, giving).then(pasted).catch(fail);
    },
    [fail, pasted],
  );
  const copy = useCallback(
    (entry: Entry, giving: Giving = {}) => {
      setChoosing(null);
      void api
        .entryCopy(entry.id, giving)
        .then(() => api.overlayHide())
        .catch(fail);
    },
    [fail],
  );
  // A pin and a delete come back as changes of the history, which move the row.
  const pin = useCallback((entry: Entry) => void api.entryPin(entry.id, !entry.pinned).catch(fail), [fail]);
  const remove = useCallback((entry: Entry) => void api.entryDelete(entry.id).catch(fail), [fail]);

  /** Removes everything that is not pinned, after the user agreed. */
  const clearHistory = useCallback(() => {
    setClearing(false);
    void api
      .historyClear()
      .then((removed) => note(t("history.cleared", { count: removed })))
      .catch(fail);
  }, [fail, note, t]);

  const applySnippet = useCallback(
    (snippet: Snippet, copyOnly: boolean) => {
      void api
        .snippetVariables(snippet.body)
        .then((variables) => {
          if (variables.length > 0) {
            setFilling({ snippet, variables, values: initialValues(variables), copy: copyOnly });
          } else if (copyOnly) {
            return api.snippetCopy(snippet.id, {}).then(() => api.overlayHide());
          } else {
            return api.snippetPaste(snippet.id, {}).then(pasted);
          }
          return undefined;
        })
        .catch(fail);
    },
    [fail, pasted],
  );

  const submitFilling = useCallback(() => {
    if (filling === null) {
      return;
    }
    const { snippet, values, copy: copyOnly } = filling;
    setFilling(null);
    const done = copyOnly
      ? api.snippetCopy(snippet.id, values).then(() => api.overlayHide())
      : api.snippetPaste(snippet.id, values).then(pasted);
    void done.catch(fail);
  }, [filling, fail, pasted]);

  const choices = useMemo<Choice[]>(() => {
    const entry = choosing;
    if (entry === null) {
      return [];
    }
    const textual = entry.kind !== "image";
    const list: Choice[] = [{ key: "paste", label: t("overlay.paste"), hint: "Enter", run: () => paste(entry) }];
    if (textual) {
      list.push({
        key: "plain",
        label: t("paste.plain"),
        hint: "Shift+Enter",
        run: () => paste(entry, { form: "plain" }),
      });
    }
    if (entry.rich) {
      list.push(
        { key: "markdown", label: t("paste.markdown"), run: () => paste(entry, { form: "markdown" }) },
        { key: "html", label: t("paste.html"), run: () => paste(entry, { form: "html" }) },
      );
    }
    list.push({ key: "copy", label: t("overlay.copy"), hint: keyLabel("Mod+Enter"), run: () => copy(entry) });
    if (textual) {
      for (const action of actions) {
        list.push({
          key: `action:${action.id}`,
          label: t("overlay.pasteWith", { name: action.name }),
          run: () => paste(entry, { steps: action.steps }),
        });
      }
    }
    if (entry.id > 0) {
      list.push({
        key: "open",
        label: t("overlay.showInMain"),
        run: () => void api.mainShow(entry.id).catch(fail),
      });
    }
    return list;
  }, [choosing, actions, t, paste, copy, fail]);

  const count = choosing !== null ? choices.length : tab === "history" ? entries.length : foundSnippets.length;

  useEffect(() => {
    setActive((current) => moveActive(current, 0, count));
  }, [count]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.isComposing) {
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        if (clearing) {
          setClearing(false);
        } else if (filling !== null) {
          setFilling(null);
          input.current?.focus();
        } else if (choosing !== null) {
          setChoosing(null);
          setActive(0);
        } else {
          hide();
        }
        return;
      }
      // The question about the history takes one key: the answer.
      if (clearing) {
        if (event.key === "Enter") {
          event.preventDefault();
          clearHistory();
        }
        return;
      }
      // The form of a snippet takes the keys itself.
      if (filling !== null) {
        return;
      }
      const mod = hasMod(event);
      switch (event.key) {
        case "ArrowDown":
        case "ArrowUp":
        case "PageDown":
        case "PageUp": {
          event.preventDefault();
          const size = event.key.startsWith("Page") ? PAGE : 1;
          const step = event.key.endsWith("Down") ? size : -size;
          setActive((current) => moveActive(current, step, count));
          return;
        }
        case "Tab":
          event.preventDefault();
          if (choosing === null) {
            setTab((current) => (current === "history" ? "snippets" : "history"));
            setActive(0);
          }
          return;
        default:
          break;
      }
      if (choosing !== null) {
        if (event.key === "Enter") {
          event.preventDefault();
          choices[active]?.run();
        }
        return;
      }
      if (tab === "snippets") {
        const snippet = foundSnippets[active];
        if (event.key === "Enter" && snippet) {
          event.preventDefault();
          applySnippet(snippet, mod);
        }
        return;
      }
      const quick = mod ? quickIndex(event.code) : null;
      if (quick !== null) {
        event.preventDefault();
        const chosen = entries[quick];
        if (chosen) {
          paste(chosen, event.shiftKey ? { form: "plain" } : {});
        }
        return;
      }
      const entry = entries[active];
      if (!entry) {
        return;
      }
      if (event.key === "Enter") {
        event.preventDefault();
        if (mod) {
          copy(entry);
        } else {
          paste(entry, event.shiftKey ? { form: "plain" } : {});
        }
      } else if (mod && event.code === "KeyK") {
        event.preventDefault();
        setChoosing(entry);
        setActive(0);
      } else if (mod && event.code === "KeyP" && entry.id > 0) {
        event.preventDefault();
        pin(entry);
      } else if (mod && event.key === "Delete") {
        event.preventDefault();
        remove(entry);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    entries,
    foundSnippets,
    choices,
    active,
    count,
    tab,
    choosing,
    filling,
    clearing,
    hide,
    paste,
    copy,
    pin,
    remove,
    applySnippet,
    clearHistory,
  ]);

  const meta = (entry: Entry): string => {
    const parts = [
      entry.masked ? t("overlay.secret") : td(`history.kind.${entry.kind}`),
      entry.sourceApp,
      relativeTime(now, entry.usedAt, language),
    ];
    if (entry.kind === "image") {
      parts.push(sizeLabel(entry.sizeBytes));
    }
    parts.push(...entry.tags.map((tag) => `#${tag}`));
    return parts.filter((part) => part !== "").join(" · ");
  };

  const entryRow = (entry: Entry, index: number) => (
    <div
      role="option"
      aria-selected={index === active}
      className={cx(
        "overlay-row",
        index === active && "overlay-row-active",
        entry.kind === "code" && !entry.masked && "overlay-row-code",
      )}
      onMouseMove={() => setActive(index)}
      onClick={() => paste(entry)}
    >
      <EntryLead entry={entry} />
      <span className="overlay-row-body">
        <span className="overlay-row-title">{entryTitle(entry)}</span>
        <span className="overlay-row-meta">{meta(entry)}</span>
      </span>
      <span className="overlay-row-side">
        {entry.pinned ? (
          <span className="overlay-row-pinned">
            <PinIcon filled />
          </span>
        ) : null}
        {index < 9 ? <kbd className="overlay-row-digit">{index + 1}</kbd> : null}
        <span className="overlay-row-actions">
          <Tool className="overlay-action" label={`${t("overlay.paste")} (Enter)`} onClick={() => paste(entry)}>
            <PasteIcon />
          </Tool>
          {entry.kind !== "image" ? (
            <Tool
              className="overlay-action"
              label={`${t("paste.plain")} (Shift+Enter)`}
              onClick={() => paste(entry, { form: "plain" })}
            >
              <TextIcon />
            </Tool>
          ) : null}
          <Tool
            className="overlay-action"
            label={`${t("overlay.copy")} (${keyLabel("Mod+Enter")})`}
            onClick={() => copy(entry)}
          >
            <CopyIcon />
          </Tool>
          {entry.id > 0 ? (
            <Tool
              className="overlay-action"
              label={`${entry.pinned ? t("history.unpin") : t("history.pin")} (${keyLabel("Mod+P")})`}
              active={entry.pinned}
              onClick={() => pin(entry)}
            >
              <PinIcon filled={entry.pinned} />
            </Tool>
          ) : null}
          <Tool
            className="overlay-action"
            label={`${t("history.delete")} (${keyLabel("Mod+Del")})`}
            danger
            onClick={() => remove(entry)}
          >
            <TrashIcon />
          </Tool>
          <Tool
            className="overlay-action"
            label={`${t("overlay.more")} (${keyLabel("Mod+K")})`}
            onClick={() => {
              setChoosing(entry);
              setActive(0);
            }}
          >
            <MoreIcon />
          </Tool>
        </span>
      </span>
    </div>
  );

  const snippetRow = (snippet: Snippet, index: number) => (
    <div
      role="option"
      aria-selected={index === active}
      className={cx("overlay-row", index === active && "overlay-row-active")}
      onMouseMove={() => setActive(index)}
      onClick={() => applySnippet(snippet, false)}
    >
      <span className="entry-icon">
        <SnippetIcon />
      </span>
      <span className="overlay-row-body">
        <span className="overlay-row-title">{snippet.name}</span>
        <span className="overlay-row-meta">
          {[snippet.body.replace(/\s+/g, " ").trim(), ...snippet.tags.map((tag) => `#${tag}`)].join(" · ")}
        </span>
      </span>
    </div>
  );

  const empty = (title: string, text?: string) => (
    <div className="overlay-empty">
      <div className="overlay-empty-title">{title}</div>
      {text ? <div className="overlay-empty-text">{text}</div> : null}
    </div>
  );

  let body: ReactNode;
  if (clearing) {
    body = (
      <div className="overlay-form" role="alertdialog" aria-label={t("history.clearHistory")}>
        <div className="overlay-form-title">{t("history.clearHistory")}</div>
        <div className="overlay-form-text">{t("history.clearHistoryText")}</div>
        <div className="overlay-form-foot">
          <button
            type="button"
            className="btn"
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => setClearing(false)}
          >
            {t("common.cancel")}
          </button>
          <button
            type="button"
            className="btn btn-danger"
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()}
            onClick={clearHistory}
          >
            {t("history.clearHistory")}
          </button>
        </div>
      </div>
    );
  } else if (filling !== null) {
    body = (
      <form
        className="overlay-form"
        onSubmit={(event) => {
          event.preventDefault();
          submitFilling();
        }}
      >
        <div className="overlay-form-title">{filling.snippet.name}</div>
        {filling.variables.map((variable, index) => (
          <label key={variable.name} className="overlay-form-row">
            <span className="overlay-form-name">{variable.name}</span>
            <input
              type="text"
              className="input input-wide"
              autoFocus={index === 0}
              value={filling.values[variable.name] ?? ""}
              onChange={(event) =>
                setFilling({ ...filling, values: { ...filling.values, [variable.name]: event.target.value } })
              }
            />
          </label>
        ))}
        <div className="overlay-form-foot">
          <button type="button" className="btn" onClick={() => setFilling(null)}>
            {t("common.cancel")}
          </button>
          <button type="submit" className="btn btn-primary">
            {filling.copy ? t("overlay.copy") : t("overlay.paste")}
          </button>
        </div>
      </form>
    );
  } else if (choosing !== null) {
    body = (
      <div className="overlay-list" role="listbox" aria-label={t("overlay.more")}>
        <div className="overlay-choosing">{entryTitle(choosing)}</div>
        {choices.map((choice, index) => (
          <div
            key={choice.key}
            role="option"
            aria-selected={index === active}
            className={cx("overlay-choice", index === active && "overlay-row-active")}
            onMouseMove={() => setActive(index)}
            onClick={choice.run}
          >
            <span className="overlay-row-title">{choice.label}</span>
            {choice.hint ? <kbd className="overlay-row-digit">{choice.hint}</kbd> : null}
          </div>
        ))}
      </div>
    );
  } else if (tab === "snippets") {
    body =
      foundSnippets.length === 0 ? (
        empty(snippets.length === 0 ? t("snippets.empty") : t("overlay.nothingFound"), t("overlay.snippetsHint"))
      ) : (
        <VirtualList
          className="overlay-list"
          items={foundSnippets}
          rowHeight={ROW}
          keyOf={(snippet) => snippet.id}
          renderRow={snippetRow}
          active={active}
          label={t("nav.snippets")}
        />
      );
  } else if (history.error !== null) {
    body = empty(errorText(history.error));
  } else if (entries.length === 0) {
    body = history.loading
      ? empty("")
      : query.trim() === ""
        ? empty(t("overlay.empty"), t("overlay.emptyHint"))
        : empty(t("overlay.nothingFound"));
  } else {
    body = (
      <VirtualList
        className="overlay-list"
        items={entries}
        rowHeight={ROW}
        keyOf={(entry) => entry.id}
        renderRow={entryRow}
        active={active}
        onEnd={history.hasMore ? history.loadMore : undefined}
        label={t("nav.history")}
      />
    );
  }

  const nextMode = () => {
    setMode((current) => SEARCH_MODES[(SEARCH_MODES.indexOf(current) + 1) % SEARCH_MODES.length]);
    setActive(0);
  };

  return (
    <div className="overlay">
      <header className="overlay-head">
        <label className="overlay-search">
          <SearchIcon />
          <input
            ref={input}
            type="text"
            className="overlay-search-input"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActive(0);
            }}
            placeholder={tab === "history" ? t("overlay.search") : t("overlay.searchSnippets")}
            aria-label={t("overlay.search")}
            spellCheck={false}
            autoComplete="off"
            autoFocus
          />
          {tab === "history" ? (
            <Tool className="overlay-mode" label={td(`search.mode.${mode}`)} onClick={nextMode}>
              {MODE_SIGNS[mode]}
            </Tool>
          ) : null}
        </label>
        <div className="overlay-tools">
          <Tool
            className="overlay-tool"
            label={t("privacy.incognito")}
            active={settings.incognito}
            onClick={() => void api.incognitoSet(!settings.incognito).catch(fail)}
          >
            <IncognitoIcon />
          </Tool>
          <Tool
            className="overlay-tool"
            label={batch.active ? t("batch.finish") : t("batch.start")}
            active={batch.active}
            onClick={() =>
              void api
                .batchToggle()
                .then((done) => {
                  if (done.outcome === "joined") {
                    note(t("batch.joined", { count: done.count }));
                  } else if (done.outcome === "empty") {
                    note(t("batch.empty"));
                  }
                })
                .catch(fail)
            }
          >
            <StackIcon />
          </Tool>
          <Tool
            className="overlay-tool"
            label={t("history.clearClipboard")}
            onClick={() =>
              void api
                .clipboardClear()
                .then(() => note(t("history.clipboardCleared")))
                .catch(fail)
            }
          >
            <ClearIcon />
          </Tool>
          <Tool
            className="overlay-tool"
            label={t("history.clearHistory")}
            active={clearing}
            danger
            onClick={() => {
              setChoosing(null);
              setFilling(null);
              setClearing((asked) => !asked);
            }}
          >
            <TrashIcon />
          </Tool>
          <Tool className="overlay-tool" label={t("overlay.openMain")} onClick={() => void api.mainShow().catch(fail)}>
            <WindowIcon />
          </Tool>
        </div>
      </header>

      <div className="overlay-tabs" role="tablist">
        {(["history", "snippets"] as const).map((item) => (
          <button
            key={item}
            type="button"
            role="tab"
            aria-selected={item === tab}
            tabIndex={-1}
            className={cx("overlay-tab", item === tab && "overlay-tab-active")}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => {
              setTab(item);
              setChoosing(null);
              setFilling(null);
              setClearing(false);
              setActive(0);
            }}
          >
            {td(`nav.${item}`)}
          </button>
        ))}
      </div>

      {settings.incognito ? <div className="overlay-banner">{t("overlay.incognitoOn")}</div> : null}
      {batch.active ? <div className="overlay-banner">{t("batch.active", { count: batch.count })}</div> : null}
      {usage?.full ? <div className="overlay-banner">{t("history.full")}</div> : null}
      {info.canPaste ? null : (
        <div className="overlay-banner overlay-banner-action">
          <span>{t("overlay.noPastePermission")}</span>
          <button
            type="button"
            className="btn btn-small"
            tabIndex={-1}
            onClick={() =>
              void api
                .pastePermissionRequest()
                .then((canPaste) => onInfo({ ...info, canPaste }))
                .catch(fail)
            }
          >
            {t("overlay.allowPaste")}
          </button>
        </div>
      )}
      {status !== null ? (
        <div className={cx("overlay-status", status.error && "overlay-status-error")} role="status">
          {status.text}
        </div>
      ) : null}

      {body}

      <footer className="overlay-foot">
        {clearing ? (
          <Hint keys="Enter" text={t("history.clearHistory")} />
        ) : (
          <>
            <Hint keys="↑ ↓" text={t("overlay.hintMove")} />
            <Hint keys="Enter" text={t("overlay.hintPaste")} />
            {tab === "history" && choosing === null ? (
              <>
                <Hint keys={keyLabel("Mod+1…9")} text={t("overlay.hintQuick")} />
                <Hint keys={keyLabel("Mod+K")} text={t("overlay.hintMore")} />
              </>
            ) : null}
            <Hint keys="Tab" text={t("overlay.hintTab")} />
          </>
        )}
        <Hint
          keys="Esc"
          text={clearing || choosing !== null || filling !== null ? t("overlay.hintBack") : t("overlay.hintClose")}
        />
      </footer>
    </div>
  );
}

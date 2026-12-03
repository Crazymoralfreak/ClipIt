// The history: search, filters, the list and the chosen entry in full.

import { useCallback, useEffect, useMemo, useState, type KeyboardEvent } from "react";
import { api } from "../../api";
import { useAppEvent } from "../../api/events";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import {
  CONTENT_KINDS,
  SEARCH_MODES,
  SORTS,
  type Action,
  type ContentKind,
  type Entry,
  type SearchMode,
  type Sort,
  type Tag,
} from "../../types";
import { Button, Checkbox, cx, EmptyState, PageFrame, Segmented, Select, TextInput } from "../../ui";
import { PinIcon } from "../../ui/icons";
import { VirtualList } from "../../ui/VirtualList";
import { EntryLead } from "./EntryLead";
import { entryTitle, moveActive, relativeTime, sizeLabel } from "./entryView";
import { sinceDays, type Filter } from "./list";
import { Preview } from "./Preview";
import { useHistoryList } from "./useHistoryList";
import "./history.css";

const ROW = 56;
const PAGE_SIZE = 80;

/** The periods of the filter, in days; nothing for the whole history. */
const PERIODS = { any: null, today: 1, week: 7, month: 30 } as const;
type Period = keyof typeof PERIODS;
const PERIOD_NAMES = Object.keys(PERIODS) as Period[];

export default function HistoryPage() {
  const { t, td, language, error: errorText } = useT();
  const { showError, notify, confirm, wanted } = useApp();
  const [text, setText] = useState("");
  const [mode, setMode] = useState<SearchMode>("words");
  const [sort, setSort] = useState<Sort>("recent");
  const [kinds, setKinds] = useState<ContentKind[]>([]);
  const [period, setPeriod] = useState<Period>("any");
  const [pinnedOnly, setPinnedOnly] = useState(false);
  const [tag, setTag] = useState<string | null>(null);
  const [chosen, setChosen] = useState<number | null>(null);
  const [tags, setTags] = useState<Tag[]>([]);
  const [actions, setActions] = useState<Action[]>([]);
  const [total, setTotal] = useState<number | null>(null);
  const [now, setNow] = useState(() => Date.now());
  /** The row the keyboard moved to: the list scrolls to keep it in view. */
  const [reveal, setReveal] = useState<number | undefined>(undefined);

  const filter = useMemo<Filter>(() => {
    const days = PERIODS[period];
    return {
      text,
      mode,
      sort,
      kinds,
      tag,
      pinnedOnly,
      since: days === null ? null : sinceDays(Date.now(), days),
      until: null,
    };
  }, [text, mode, sort, kinds, tag, pinnedOnly, period]);

  const history = useHistoryList(filter, PAGE_SIZE);
  const entries = history.entries;
  const at = chosen === null ? -1 : entries.findIndex((entry) => entry.id === chosen);

  const loadTags = useCallback(() => void api.tagsList().then(setTags).catch(showError), [showError]);
  const loadActions = useCallback(() => void api.actionsList().then(setActions).catch(showError), [showError]);
  const loadTotal = useCallback(() => void api.historyCount().then(setTotal).catch(showError), [showError]);

  useEffect(() => {
    loadTags();
    loadActions();
    loadTotal();
  }, [loadTags, loadActions, loadTotal]);

  useAppEvent("library:changed", (part) => {
    if (part === "tags") {
      loadTags();
    } else if (part === "actions" || part === "scripts") {
      loadActions();
    }
  });
  useAppEvent("history:changed", (change) => {
    setNow(Date.now());
    // The number changes when an entry comes or goes, not when one is used again.
    if (change.kind !== "upsert" || !entries.some((entry) => entry.id === change.entry.id)) {
      loadTotal();
    }
    // The entry below takes the place of the chosen one that was removed.
    if (change.kind === "removed" && change.id === chosen && at >= 0) {
      const next = entries[at + 1] ?? entries[at - 1];
      setChosen(next ? next.id : null);
    }
  });

  // A tag that was removed or renamed no longer filters anything.
  useEffect(() => {
    if (tag !== null && !tags.some((item) => item.name === tag)) {
      setTag(null);
    }
  }, [tag, tags]);

  // Something is always chosen while there is anything to choose. An entry
  // the list does not show stays chosen only when it was asked for from outside.
  useEffect(() => {
    if (history.loading) {
      return;
    }
    const lost = chosen !== null && at < 0 && wanted?.id !== chosen;
    if ((chosen === null || lost) && (entries.length > 0 || lost)) {
      setChosen(entries[0]?.id ?? null);
    }
  }, [history.loading, chosen, at, entries, wanted]);

  // An entry asked for from outside is shown even when the filters hide it.
  useEffect(() => {
    if (wanted !== null) {
      setChosen(wanted.id);
    }
  }, [wanted]);

  const clearHistory = async () => {
    const agreed = await confirm({
      title: t("history.clearHistory"),
      text: t("history.clearHistoryText"),
      confirmLabel: t("history.clearHistory"),
      danger: true,
    });
    if (agreed) {
      api
        .historyClear()
        .then((removed) => notify(t("history.cleared", { count: removed })))
        .catch(showError);
    }
  };

  const onKeys = (event: KeyboardEvent<HTMLDivElement>) => {
    const entry = entries[at];
    switch (event.key) {
      case "ArrowDown":
      case "ArrowUp": {
        event.preventDefault();
        const index = moveActive(Math.max(0, at), event.key === "ArrowDown" ? 1 : -1, entries.length);
        const next = entries[index];
        if (next) {
          setChosen(next.id);
          setReveal(index);
        }
        break;
      }
      case "Enter":
        if (entry) {
          event.preventDefault();
          api
            .entryCopy(entry.id)
            .then(() => notify(t("history.copied")))
            .catch(showError);
        }
        break;
      case "Delete":
        if (entry && !entry.pinned) {
          event.preventDefault();
          api.entryDelete(entry.id).catch(showError);
          const next = entries[at + 1] ?? entries[at - 1];
          setChosen(next ? next.id : null);
        }
        break;
      default:
        break;
    }
  };

  const meta = (entry: Entry): string =>
    [
      entry.masked ? t("overlay.secret") : td(`history.kind.${entry.kind}`),
      entry.sourceApp,
      relativeTime(now, entry.usedAt, language),
      entry.kind === "image" ? sizeLabel(entry.sizeBytes) : "",
      ...entry.tags.map((name) => `#${name}`),
    ]
      .filter((part) => part !== "")
      .join(" · ");

  const row = (entry: Entry) => (
    <div
      role="option"
      aria-selected={entry.id === chosen}
      className={cx("history-row", entry.id === chosen && "history-row-active")}
      draggable={!entry.masked}
      onDragStart={(event) => {
        // The system takes the drag over: the entry is dropped into another program as a file or a text.
        event.preventDefault();
        api.entryDrag(entry.id).catch(showError);
      }}
      onMouseDown={() => setChosen(entry.id)}
      onDoubleClick={() =>
        void api
          .entryCopy(entry.id)
          .then(() => notify(t("history.copied")))
          .catch(showError)
      }
    >
      <EntryLead entry={entry} />
      <span className="history-row-text">
        <span className={cx("history-row-title", entry.kind === "code" && !entry.masked && "history-row-code")}>
          {entryTitle(entry)}
        </span>
        <span className="history-row-meta">{meta(entry)}</span>
      </span>
      {entry.pinned ? (
        <span className="history-row-pinned">
          <PinIcon filled />
        </span>
      ) : null}
    </div>
  );

  const filtered = text.trim() !== "" || kinds.length > 0 || period !== "any" || pinnedOnly || tag !== null;

  return (
    <PageFrame
      title={total === null ? t("nav.history") : t("history.title", { count: total })}
      actions={
        <>
          <Button
            small
            onClick={() =>
              void api
                .clipboardClear()
                .then(() => notify(t("history.clipboardCleared")))
                .catch(showError)
            }
          >
            {t("history.clearClipboard")}
          </Button>
          <Button small variant="danger" onClick={() => void clearHistory()}>
            {t("history.clearHistory")}
          </Button>
        </>
      }
    >
      <div className="history-toolbar">
        <div className="row">
          <TextInput
            wide
            value={text}
            onChange={setText}
            invalid={history.error !== null}
            placeholder={t("history.search")}
            aria-label={t("history.search")}
            spellCheck={false}
          />
          <Segmented
            value={mode}
            options={SEARCH_MODES.map((value) => ({ value, label: td(`search.mode.${value}`) }))}
            onChange={setMode}
          />
          <Select
            value={sort}
            title={t("history.sort")}
            options={SORTS.map((value) => ({ value, label: td(`history.sortBy.${value}`) }))}
            onChange={setSort}
          />
        </div>
        <div className="chips">
          {CONTENT_KINDS.map((kind) => (
            <button
              key={kind}
              type="button"
              aria-pressed={kinds.includes(kind)}
              className={cx("chip", kinds.includes(kind) && "chip-active")}
              onClick={() => setKinds(kinds.includes(kind) ? kinds.filter((item) => item !== kind) : [...kinds, kind])}
            >
              {td(`history.kind.${kind}`)}
            </button>
          ))}
          <span className="chips-gap" />
          <Select
            value={period}
            title={t("history.period")}
            options={PERIOD_NAMES.map((value) => ({ value, label: td(`history.periods.${value}`) }))}
            onChange={setPeriod}
          />
          <Checkbox checked={pinnedOnly} onChange={setPinnedOnly} label={t("history.pinnedOnly")} />
        </div>
        {tags.length > 0 ? (
          <div className="chips">
            {tags.map((item) => (
              <button
                key={item.id}
                type="button"
                aria-pressed={item.name === tag}
                className={cx("chip", item.name === tag && "chip-active")}
                onClick={() => setTag(item.name === tag ? null : item.name)}
              >
                #{item.name} <span className="chip-count">{item.count}</span>
              </button>
            ))}
          </div>
        ) : null}
        {history.error !== null ? <div className="field-error">{errorText(history.error)}</div> : null}
      </div>

      <div className="history-body">
        <div className="history-list" tabIndex={0} onKeyDown={onKeys}>
          {entries.length === 0 ? (
            history.loading || history.error !== null ? null : (
              <EmptyState
                title={filtered ? t("overlay.nothingFound") : t("history.empty")}
                text={filtered ? undefined : t("overlay.emptyHint")}
              />
            )
          ) : (
            <VirtualList
              items={entries}
              rowHeight={ROW}
              keyOf={(entry) => entry.id}
              renderRow={row}
              active={reveal}
              onEnd={history.hasMore ? history.loadMore : undefined}
              label={t("nav.history")}
            />
          )}
        </div>
        {chosen === null ? (
          <div className="preview preview-empty" />
        ) : (
          <Preview id={chosen} row={at >= 0 ? entries[at] : undefined} tags={tags} actions={actions} />
        )}
      </div>
    </PageFrame>
  );
}

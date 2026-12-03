// The journal of actions: what was copied, pasted and removed, and when.
// The text of a secret never gets into it.

import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../api";
import { useAppEvent } from "../../api/events";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import type { AuditEvent } from "../../types";
import { Button, Checkbox, EmptyState, PageFrame } from "../../ui";
import { dateTime, sizeLabel } from "../history/entryView";
import "./journal.css";

const PAGE_SIZE = 200;
/** Changes of the history arrive in bursts; the journal is read again once they settle. */
const RELOAD_PAUSE = 800;

export default function JournalPage() {
  const { t, td, language } = useT();
  const { settings, saveSettings, page, showError, confirm, notify } = useApp();
  const [events, setEvents] = useState<AuditEvent[]>([]);
  const [more, setMore] = useState(false);
  const pending = useRef<number | undefined>(undefined);
  const shown = page === "journal";

  const load = useCallback(() => {
    api
      .journalList(PAGE_SIZE)
      .then((lines) => {
        setEvents(lines);
        setMore(lines.length === PAGE_SIZE);
      })
      .catch(showError);
  }, [showError]);

  // The page is read when it is opened, and again while it is looked at.
  useEffect(() => {
    if (shown) {
      load();
    }
  }, [shown, load, settings.journal]);

  useAppEvent("history:changed", () => {
    if (shown && settings.journal) {
      window.clearTimeout(pending.current);
      pending.current = window.setTimeout(load, RELOAD_PAUSE);
    }
  });
  useEffect(() => () => window.clearTimeout(pending.current), []);

  const loadMore = () => {
    const last = events[events.length - 1];
    if (!last) {
      return;
    }
    api
      .journalList(PAGE_SIZE, last.id)
      .then((lines) => {
        setEvents((known) => [...known, ...lines]);
        setMore(lines.length === PAGE_SIZE);
      })
      .catch(showError);
  };

  const clear = async () => {
    const agreed = await confirm({
      title: t("journal.clear"),
      text: t("journal.clearText"),
      confirmLabel: t("journal.clear"),
      danger: true,
    });
    if (agreed) {
      api
        .journalClear()
        .then((removed) => {
          setEvents([]);
          setMore(false);
          notify(t("journal.cleared", { count: removed }));
        })
        .catch(showError);
    }
  };

  const about = (event: AuditEvent): string => {
    if (event.secret) {
      return t("overlay.secret");
    }
    if (event.content === null) {
      return event.count > 1 ? t("journal.entries", { count: event.count }) : "";
    }
    return event.preview === "" ? td(`history.kind.${event.content}`) : event.preview;
  };

  return (
    <PageFrame
      title={t("nav.journal")}
      actions={
        <>
          <Checkbox
            checked={settings.journal}
            onChange={(journal) => void saveSettings({ ...settings, journal })}
            label={t("journal.keep")}
          />
          <Button small variant="danger" disabled={events.length === 0} onClick={() => void clear()}>
            {t("journal.clear")}
          </Button>
        </>
      }
    >
      {events.length === 0 ? (
        <EmptyState
          title={settings.journal ? t("journal.empty") : t("journal.off")}
          text={settings.journal ? t("journal.hint") : t("journal.offHint")}
        />
      ) : (
        <div className="section journal">
          <table className="table">
            <thead>
              <tr>
                <th>{t("journal.when")}</th>
                <th>{t("journal.what")}</th>
                <th>{t("journal.about")}</th>
                <th>{t("journal.app")}</th>
                <th>{t("journal.size")}</th>
              </tr>
            </thead>
            <tbody>
              {events.map((event) => (
                <tr key={event.id}>
                  <td className="journal-when">{dateTime(event.at, language)}</td>
                  <td>{td(`journal.kind.${event.kind}`)}</td>
                  <td className="journal-about">{about(event)}</td>
                  <td>{event.app}</td>
                  <td className="journal-when">{event.sizeBytes > 0 ? sizeLabel(event.sizeBytes) : ""}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {more ? (
            <div className="journal-more">
              <Button onClick={loadMore}>{t("journal.more")}</Button>
            </div>
          ) : null}
        </div>
      )}
    </PageFrame>
  );
}

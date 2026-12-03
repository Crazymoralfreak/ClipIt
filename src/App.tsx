// The shell of the main window: boot, navigation, shared state, dialogs and toasts.

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, toAppError } from "./api";
import { useAppEvent } from "./api/events";
import { AppContext, type AppContextValue, type ConfirmOptions } from "./app/context";
import { hashOf, pageOf, PAGES, type Page } from "./app/pages";
import AboutPage from "./features/help/About";
import { parseChangelog, type Release } from "./features/help/changelog";
import { ReleaseNotes } from "./features/help/ReleaseNotes";
import SettingsPage from "./features/settings/Settings";
import { updatePending, versionToAsk } from "./features/settings/update";
import { I18nProvider, useT } from "./i18n";
import { setPlatform } from "./lib/platform";
import type { AppInfo, Settings, UpdateStatus } from "./types";
import { Button, cx, Modal } from "./ui";
import { BrandMark } from "./ui/icons";

interface Toast {
  id: number;
  text: string;
  error: boolean;
}

interface Boot {
  info: AppInfo;
  settings: Settings;
  update: UpdateStatus;
}

const TOAST_MS = 6000;

function ConfirmDialog({ options, onDone }: { options: ConfirmOptions; onDone: (confirmed: boolean) => void }) {
  const { t } = useT();
  return (
    <Modal
      title={options.title}
      onClose={() => onDone(false)}
      footer={
        <>
          <Button onClick={() => onDone(false)}>{t("common.cancel")}</Button>
          <Button variant={options.danger ? "danger" : "primary"} autoFocus onClick={() => onDone(true)}>
            {options.confirmLabel ?? t("common.ok")}
          </Button>
        </>
      }
    >
      <div className="modal-text">{options.text}</div>
    </Modal>
  );
}

type UpdateAnswer = "install" | "later" | "skip";

/** A newer version was found: the user decides whether it is installed. */
function UpdateDialog({
  version,
  current,
  onDone,
}: {
  version: string;
  current: string;
  onDone: (answer: UpdateAnswer) => void;
}) {
  const { t } = useT();
  return (
    <Modal
      title={t("update.askTitle", { version })}
      onClose={() => onDone("later")}
      footer={
        <>
          <Button variant="ghost" onClick={() => onDone("skip")}>
            {t("update.skip")}
          </Button>
          <Button onClick={() => onDone("later")}>{t("update.later")}</Button>
          <Button variant="primary" autoFocus onClick={() => onDone("install")}>
            {t("update.install")}
          </Button>
        </>
      }
    >
      <div className="modal-text">{t("update.askText", { version, current })}</div>
    </Modal>
  );
}

function PageView({ page }: { page: Page }) {
  switch (page) {
    case "settings":
      return <SettingsPage />;
    case "about":
      return <AboutPage />;
    default: {
      const unreachable: never = page;
      return unreachable;
    }
  }
}

function Shell({ boot, onInfo }: { boot: Boot; onInfo: (info: AppInfo) => void }) {
  const { t, td, error: errorText } = useT();
  const [settings, setSettings] = useState(boot.settings);
  const [update, setUpdate] = useState(boot.update);
  const [page, setPage] = useState<Page>(() => pageOf(window.location.hash));
  const [visited, setVisited] = useState<Page[]>(() => [pageOf(window.location.hash)]);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [confirming, setConfirming] = useState<{ options: ConfirmOptions; done: (ok: boolean) => void } | null>(
    null,
  );
  const [news, setNews] = useState<Release | null>(null);
  /** The version the user put off until the next start. */
  const [postponed, setPostponed] = useState<string | null>(null);

  const nextToast = useRef(1);

  const navigate = useCallback((next: Page) => {
    window.location.hash = hashOf(next);
  }, []);

  useEffect(() => {
    const onHash = () => {
      const next = pageOf(window.location.hash);
      setPage(next);
      setVisited((current) => (current.includes(next) ? current : [...current, next]));
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    if (settings.theme === "system") {
      delete root.dataset.theme;
    } else {
      root.dataset.theme = settings.theme;
    }
    root.dataset.accent = settings.accent;
  }, [settings.theme, settings.accent]);

  const pushToast = useCallback((text: string, error: boolean) => {
    const id = nextToast.current++;
    setToasts((current) => [...current.slice(-3), { id, text, error }]);
    window.setTimeout(() => setToasts((current) => current.filter((toast) => toast.id !== id)), TOAST_MS);
  }, []);

  const notify = useCallback((text: string) => pushToast(text, false), [pushToast]);

  const showError = useCallback(
    (error: unknown) => {
      const appError = toAppError(error);
      if (appError.code !== "cancelled") {
        pushToast(errorText(appError), true);
      }
    },
    [errorText, pushToast],
  );

  const confirm = useCallback(
    (options: ConfirmOptions) =>
      new Promise<boolean>((resolve) => {
        setConfirming({
          options,
          done: (ok) => {
            setConfirming(null);
            resolve(ok);
          },
        });
      }),
    [],
  );

  const saveSettings = useCallback(
    async (next: Settings) => {
      try {
        const saved = await api.settingsSet(next);
        setSettings(saved);
        if (saved.language !== settings.language) {
          onInfo(await api.appInfo());
        }
        return true;
      } catch (error) {
        showError(error);
        return false;
      }
    },
    [onInfo, settings.language, showError],
  );

  useAppEvent("settings:changed", setSettings);
  useAppEvent("update:status", setUpdate);

  // The news of a new version, shown once after an update.
  useEffect(() => {
    if (boot.settings.seenVersion === boot.info.version) {
      return;
    }
    const fresh = boot.settings.seenVersion === "";
    void api
      .changelog()
      .then((text) => {
        const release = parseChangelog(text).find((entry) => entry.version === boot.info.version);
        if (release && !fresh) {
          setNews(release);
        }
        return api.settingsSet({ ...boot.settings, seenVersion: boot.info.version });
      })
      .then(setSettings)
      .catch(() => undefined);
    // Runs once, with the state the application started in.
  }, []);

  const context = useMemo<AppContextValue>(
    () => ({ info: boot.info, settings, saveSettings, update, page, navigate, confirm, notify, showError }),
    [boot.info, settings, saveSettings, update, page, navigate, confirm, notify, showError],
  );

  // An installed copy can update itself, so it asks; a portable one only tells.
  const offered = versionToAsk(update, settings, null);
  const asking = news === null ? versionToAsk(update, settings, postponed) : null;

  const answerUpdate = (answer: UpdateAnswer) => {
    switch (answer) {
      case "install":
        // The question is answered; the progress shows in the sidebar from here on.
        setPostponed(offered);
        api.updateInstall().catch(showError);
        break;
      case "later":
        setPostponed(offered);
        break;
      case "skip":
        setPostponed(offered);
        if (offered !== null) {
          void saveSettings({ ...settings, skippedVersion: offered });
        }
        break;
      default: {
        const unreachable: never = answer;
        throw new Error(`Unknown answer: ${String(unreachable)}`);
      }
    }
  };

  const updateNote: ReactNode = updatePending(update.state) ? (
    <button
      type="button"
      className="sidebar-note"
      onClick={() => {
        // The question that was put off is asked again; a skipped version waits in the settings.
        if (offered !== null) {
          setPostponed(null);
        } else {
          navigate("settings");
        }
      }}
    >
      {td(`update.state.${update.state}`, { version: update.version ?? "" })}
    </button>
  ) : null;

  return (
    <AppContext.Provider value={context}>
      <div className="app">
        <nav className="sidebar">
          <div className="sidebar-brand">
            <BrandMark />
            ClipIt
          </div>
          {PAGES.map((item) => (
            <button
              key={item}
              type="button"
              className={cx("sidebar-item", item === page && "sidebar-item-active")}
              onClick={() => navigate(item)}
            >
              {td(`nav.${item}`)}
            </button>
          ))}
          <div className="sidebar-spacer" />
          {updateNote}
        </nav>
        <main className="app-main">
          {visited.map((item) => (
            <div key={item} className="app-page" hidden={item !== page}>
              <PageView page={item} />
            </div>
          ))}
        </main>
      </div>

      {news ? (
        <Modal
          title={t("about.whatsNewIn", { version: news.version })}
          onClose={() => setNews(null)}
          wide
          footer={
            <Button variant="primary" onClick={() => setNews(null)}>
              {t("common.close")}
            </Button>
          }
        >
          <ReleaseNotes release={news} />
        </Modal>
      ) : null}
      {asking !== null ? <UpdateDialog version={asking} current={boot.info.version} onDone={answerUpdate} /> : null}
      {confirming ? <ConfirmDialog options={confirming.options} onDone={confirming.done} /> : null}

      <div className="toasts">
        {toasts.map((toast) => (
          <div key={toast.id} className={cx("toast", toast.error && "toast-error")}>
            {toast.text}
          </div>
        ))}
      </div>
    </AppContext.Provider>
  );
}

export default function App() {
  const [boot, setBoot] = useState<Boot | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    Promise.all([api.appInfo(), api.settingsGet(), api.updateStatus()])
      .then(([info, settings, update]) => {
        setPlatform(info.platform);
        setBoot({ info, settings, update });
      })
      .catch((error: unknown) => setFailure(toAppError(error).params?.message ?? toAppError(error).code));
  }, []);

  if (failure) {
    return <div className="boot-error">{failure}</div>;
  }
  if (!boot) {
    return null;
  }
  return (
    <I18nProvider language={boot.info.language}>
      <Shell boot={boot} onInfo={(info) => setBoot((current) => (current ? { ...current, info } : current))} />
    </I18nProvider>
  );
}

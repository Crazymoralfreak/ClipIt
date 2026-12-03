// The overlay window. It is a page of its own, without the screens of the
// main window, so that it is ready the moment the shortcut is pressed.

import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { api, toAppError } from "./api";
import { useAppEvent } from "./api/events";
import { boot, tameContextMenu, type Boot } from "./app/boot";
import { applyTheme } from "./app/theme";
import Overlay from "./features/overlay/Overlay";
import { I18nProvider } from "./i18n";
import "./styles.css";

/** The same theme, accent and language as the main window, kept up to date while the overlay waits hidden. */
function OverlayRoot({ started }: { started: Boot }) {
  const [settings, setSettings] = useState(started.settings);
  const [info, setInfo] = useState(started.info);

  useAppEvent("settings:changed", setSettings);

  useEffect(() => {
    applyTheme({ theme: settings.theme, accent: settings.accent });
  }, [settings.theme, settings.accent]);

  // The core knows which language "as in the system" means.
  useEffect(() => {
    let cancelled = false;
    void api
      .appInfo()
      .then((next) => {
        if (!cancelled) {
          setInfo(next);
        }
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [settings.language]);

  return (
    <I18nProvider language={info.language}>
      <Overlay settings={settings} info={info} onInfo={setInfo} />
    </I18nProvider>
  );
}

tameContextMenu();
document.documentElement.dataset.view = "overlay";

const root = document.getElementById("root");
if (root) {
  const view = createRoot(root);
  boot()
    .then((started) => {
      view.render(
        <StrictMode>
          <OverlayRoot started={started} />
        </StrictMode>,
      );
    })
    .catch((error: unknown) => {
      const failure = toAppError(error);
      view.render(<div className="boot-error">{failure.params?.message ?? failure.code}</div>);
    });
}

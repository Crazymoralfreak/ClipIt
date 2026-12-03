// What a window needs before it draws anything: the facts of the
// application, the settings and the texts of the language in use.

import { api } from "../api";
import { loadDictionary } from "../i18n/translate";
import { setPlatform } from "../lib/platform";
import type { AppInfo, Settings } from "../types";

export interface Boot {
  info: AppInfo;
  settings: Settings;
}

export async function boot(): Promise<Boot> {
  const [info, settings] = await Promise.all([api.appInfo(), api.settingsGet()]);
  setPlatform(info.platform);
  await loadDictionary(info.language);
  return { info, settings };
}

/**
 * The context menu of the web view offers "Reload" and "Inspect", which make
 * no sense in an application. Text fields keep theirs for copy and paste.
 */
export function tameContextMenu(): void {
  window.addEventListener("contextmenu", (event) => {
    const target = event.target;
    const editable =
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      (target instanceof HTMLElement && target.isContentEditable);
    if (!editable) {
      event.preventDefault();
    }
  });
}

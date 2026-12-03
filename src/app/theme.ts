// The theme and the accent colour of a window, taken from the settings.

import type { Settings } from "../types";

/** Puts the theme and the accent on the root element, where `styles.css` reads them. */
export function applyTheme(settings: Pick<Settings, "theme" | "accent">): void {
  const root = document.documentElement;
  if (settings.theme === "system") {
    delete root.dataset.theme;
  } else {
    root.dataset.theme = settings.theme;
  }
  root.dataset.accent = settings.accent;
}

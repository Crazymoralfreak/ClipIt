// Pages of the main window and their addresses: `#/history`, `#/settings`.

export type Page = "history" | "snippets" | "actions" | "tags" | "journal" | "privacy" | "settings" | "about";

/** The pages in the order of the sidebar. */
export const PAGES: readonly Page[] = [
  "history",
  "snippets",
  "actions",
  "tags",
  "journal",
  "privacy",
  "settings",
  "about",
];

/** The page opened when the address names none. */
export const HOME: Page = "history";

/** The page a location hash names; the home page for anything else. */
export function pageOf(hash: string): Page {
  const name = hash.replace(/^#\/?/, "");
  return PAGES.find((page) => page === name) ?? HOME;
}

export function hashOf(page: Page): string {
  return `/${page}`;
}

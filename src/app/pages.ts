// Pages of the main window and their addresses: `#/settings`, `#/about`.

export type Page = "settings" | "about";

export const PAGES: readonly Page[] = ["settings", "about"];

/** The page opened when the address names none. */
export const HOME: Page = "settings";

/** The page a location hash names; the home page for anything else. */
export function pageOf(hash: string): Page {
  const name = hash.replace(/^#\/?/, "");
  return PAGES.find((page) => page === name) ?? HOME;
}

export function hashOf(page: Page): string {
  return `/${page}`;
}

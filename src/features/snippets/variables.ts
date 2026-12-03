// The values a snippet asks for before it is pasted.

import type { Snippet, Variable } from "../../types";

/** The values a form starts with: every variable with what the snippet offers for it. */
export function initialValues(variables: readonly Variable[]): Record<string, string> {
  return Object.fromEntries(variables.map((variable) => [variable.name, variable.default]));
}

/** Whether a snippet has what was typed into a search: in its name, its text or one of its tags. */
export function snippetMatches(snippet: Pick<Snippet, "name" | "body" | "tags">, needle: string): boolean {
  const wanted = needle.trim().toLowerCase();
  if (wanted === "") {
    return true;
  }
  return (
    snippet.name.toLowerCase().includes(wanted) ||
    snippet.body.toLowerCase().includes(wanted) ||
    snippet.tags.some((tag) => tag.toLowerCase().includes(wanted.replace(/^#/, "")))
  );
}

/** Tags typed into one field: `work, mail` or `#work #mail`. */
export function parseTags(text: string): string[] {
  const names = text
    .split(/[,\n]|\s+(?=#)/)
    .map((name) => name.trim().replace(/^#+/, "").trim())
    .filter((name) => name !== "");
  return [...new Set(names)];
}

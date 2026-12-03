// The choices some settings offer.

/** The modifiers the nine quick paste shortcuts can be given. */
export const QUICK_MODIFIERS: readonly string[] = ["Ctrl+Shift", "Ctrl+Alt", "Alt+Shift", "Ctrl+Alt+Shift", "Alt+Win"];

/** What stands between the texts gathered into one entry. */
export const SEPARATORS: readonly string[] = ["\n", "\n\n", " ", ", ", "\t", ""];

const SEPARATOR_NAMES: Readonly<Record<string, string>> = {
  "\n": "line",
  "\n\n": "blankLine",
  " ": "space",
  ", ": "comma",
  "\t": "tab",
  "": "nothing",
};

/** The word the dictionaries name a separator by; `custom` for one typed into the settings file. */
export function separatorName(separator: string): string {
  return SEPARATOR_NAMES[separator] ?? "custom";
}

/** The name of a language the system reads text in, in the language of the interface. */
export function languageName(code: string, language: string): string {
  try {
    return new Intl.DisplayNames([language], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

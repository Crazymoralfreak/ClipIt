// Dictionaries and the lookup of texts in them. `ru.json` defines the key
// set; every other dictionary must have exactly the same shape (checked by
// the compiler below and by `npm run i18n:check`).
//
// A window loads the one language it shows: the other ten stay on disk.

import type { AppError, Language } from "../types";
import type ru from "./ru.json";

type Dictionary = typeof ru;

type LeafKeys<T, Prefix extends string = ""> = T extends string
  ? Prefix
  : { [K in keyof T & string]: LeafKeys<T[K], Prefix extends "" ? K : `${Prefix}.${K}`> }[keyof T & string];

/** Every dotted path to a string in the dictionaries, e.g. `"common.cancel"`. */
export type TKey = LeafKeys<Dictionary>;
export type TParams = Record<string, string | number>;

const loaders: Record<Language, () => Promise<{ default: Dictionary }>> = {
  ru: () => import("./ru.json"),
  en: () => import("./en.json"),
  de: () => import("./de.json"),
  es: () => import("./es.json"),
  fr: () => import("./fr.json"),
  pt: () => import("./pt.json"),
  pl: () => import("./pl.json"),
  tr: () => import("./tr.json"),
  zh: () => import("./zh.json"),
  ja: () => import("./ja.json"),
  ko: () => import("./ko.json"),
};

const loaded = new Map<Language, Dictionary>();

/** Reads the dictionary of a language; texts of it can be looked up once this resolves. */
export async function loadDictionary(language: Language): Promise<void> {
  if (!loaded.has(language)) {
    loaded.set(language, (await loaders[language]()).default);
  }
}

function lookup(language: Language, key: string): string | undefined {
  let node: unknown = loaded.get(language);
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null) {
      return undefined;
    }
    node = (node as Record<string, unknown>)[part];
  }
  return typeof node === "string" ? node : undefined;
}

/** Puts values into the `{name}` places of a text; a place without a value stays as it is. */
export function fill(template: string, params?: TParams): string {
  if (!params) {
    return template;
  }
  return template.replace(/\{(\w+)\}/g, (match, name: string) => (name in params ? String(params[name]) : match));
}

/** Looks a key up without type checking; returns `fallback` (or the key) when it is missing. */
export function translate(language: Language, key: string, params?: TParams, fallback?: string): string {
  const template = lookup(language, key);
  return template === undefined ? (fallback ?? key) : fill(template, params);
}

/** Details an error may carry that are worth showing even when its text has no place for them. */
const ERROR_DETAILS = ["path", "detail"];

/** Text of an error returned by a command. */
export function errorText(language: Language, error: AppError): string {
  const template = lookup(language, `errors.${error.code}`);
  if (template === undefined) {
    return translate(language, "errors.unknown", { message: error.code });
  }
  const params = error.params ?? {};
  const details = ERROR_DETAILS.filter((name) => name in params && !template.includes(`{${name}}`)).map(
    (name) => params[name],
  );
  const text = fill(template, params);
  return details.length > 0 ? `${text} (${details.join(", ")})` : text;
}

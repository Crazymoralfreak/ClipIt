// The translation hook of the interface.

import { createContext, useContext, useMemo, type ReactNode } from "react";
import type { AppError, Language } from "../types";
import { errorText, translate, type TKey, type TParams } from "./translate";

export interface Translator {
  language: Language;
  /** Static, compile-time checked key. */
  t: (key: TKey, params?: TParams) => string;
  /** Key built at run time, e.g. from a state. */
  td: (key: string, params?: TParams, fallback?: string) => string;
  /** Text of an error returned by a command. */
  error: (error: AppError) => string;
}

function createTranslator(language: Language): Translator {
  return {
    language,
    t: (key, params) => translate(language, key, params),
    td: (key, params, fallback) => translate(language, key, params, fallback),
    error: (error) => errorText(language, error),
  };
}

const I18nContext = createContext<Translator>(createTranslator("en"));

export function I18nProvider({ language, children }: { language: Language; children: ReactNode }) {
  const translator = useMemo(() => createTranslator(language), [language]);
  return <I18nContext.Provider value={translator}>{children}</I18nContext.Provider>;
}

export function useT(): Translator {
  return useContext(I18nContext);
}

// Shapes shared with the Rust core. Field names follow the JSON the core sends.

export type Language = "ru" | "en" | "de" | "es" | "fr" | "pt" | "pl" | "tr" | "zh" | "ja" | "ko";

/** Languages of the interface under their own names, as the settings list them. */
export const LANGUAGES: ReadonlyArray<{ code: Language; name: string }> = [
  { code: "ru", name: "Русский" },
  { code: "en", name: "English" },
  { code: "de", name: "Deutsch" },
  { code: "es", name: "Español" },
  { code: "fr", name: "Français" },
  { code: "pt", name: "Português" },
  { code: "pl", name: "Polski" },
  { code: "tr", name: "Türkçe" },
  { code: "zh", name: "中文" },
  { code: "ja", name: "日本語" },
  { code: "ko", name: "한국어" },
];

export type Platform = "windows" | "macos" | "linux";

export type Theme = "system" | "light" | "dark";

export type Accent = "emerald" | "blue" | "violet" | "amber" | "rose" | "graphite";

export const ACCENTS: readonly Accent[] = ["emerald", "blue", "violet", "amber", "rose", "graphite"];

export type UpdateChannel = "stable" | "beta";

export interface AppInfo {
  version: string;
  dataDir: string;
  portable: boolean;
  /** The copy was put in place by the installer and can update itself. */
  installed: boolean;
  platform: Platform;
  systemLanguage: Language;
  /** Language of the interface: the setting, or the language of the system. */
  language: Language;
}

export interface Settings {
  /** A language code, or an empty string for the language of the system. */
  language: string;
  theme: Theme;
  accent: Accent;
  closeToTray: boolean;
  startMinimized: boolean;
  autostart: boolean;
  checkUpdates: boolean;
  updateChannel: UpdateChannel;
  /** The version whose news the user has seen. */
  seenVersion: string;
  /** The version the user chose not to be asked about. */
  skippedVersion: string;
  windowRemembered: boolean;
  windowWidth: number;
  windowHeight: number;
  windowX: number;
  windowY: number;
  windowMaximized: boolean;
}

export type UpdateState = "idle" | "checking" | "upToDate" | "available" | "downloading" | "installing" | "failed";

export interface UpdateStatus {
  state: UpdateState;
  version: string | null;
  /** Release notes of the version found. */
  notes: string | null;
  /** Downloaded and total bytes of the installer. */
  downloaded: number;
  total: number;
  portable: boolean;
}

/** An error of a command: a code the dictionaries translate, and values for its text. */
export interface AppError {
  code: string;
  params?: Record<string, string>;
}

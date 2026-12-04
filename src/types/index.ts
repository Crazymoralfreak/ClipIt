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

export type SecretPolicy = "never" | "memory" | "keep";

export type ContentKind =
  | "text"
  | "html"
  | "rtf"
  | "image"
  | "files"
  | "color"
  | "link"
  | "code"
  | "email"
  | "path";

/** Every kind, in the order the filters list them. */
export const CONTENT_KINDS: readonly ContentKind[] = [
  "text",
  "link",
  "code",
  "image",
  "files",
  "html",
  "rtf",
  "color",
  "email",
  "path",
];

export type SecretKind = "none" | "password" | "token" | "creditCard" | "inn" | "snils" | "passport";

/** How the text of a search is understood. */
export type SearchMode = "words" | "fuzzy" | "regex";

export const SEARCH_MODES: readonly SearchMode[] = ["words", "fuzzy", "regex"];

/** The order of a list. Pinned entries come first in every order. */
export type Sort = "recent" | "frequent" | "largest";

export const SORTS: readonly Sort[] = ["recent", "frequent", "largest"];

/** The form an entry is pasted in. */
export type PasteAs = "original" | "plain" | "markdown" | "html";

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
  /** The languages the system reads text on pictures in; empty when it cannot. */
  ocrLanguages: string[];
  /** The search of the system can be offered the entries. */
  osSearch: boolean;
  /** ClipIt may paste into other programs; false on a Mac until the user allows it. */
  canPaste: boolean;
}

/** What is done when the history reaches a limit: the oldest entries go, or nothing new is kept. */
export type Overflow = "deleteOldest" | "stop";

export const OVERFLOWS: readonly Overflow[] = ["deleteOldest", "stop"];

/** How much the history holds. */
export interface HistoryUsage {
  entries: number;
  /** Pictures as their files, texts as their characters. */
  bytes: number;
  /** A new copy is not kept: the limits leave no room for it. */
  full: boolean;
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
  historyMaxAgeDays: number | null;
  historyMaxEntries: number | null;
  /** The most the history holds, texts and pictures together; `null` for no limit. */
  historyMaxMb: number | null;
  historyOverflow: Overflow;
  secretPolicy: SecretPolicy;
  secretTtlSecs: number;
  incognito: boolean;
  blockedProcesses: string[];
  clearWindowsHistory: boolean;
  welcomeDone: boolean;
  hotkeyOverlay: string;
  hotkeyClearClipboard: string;
  hotkeyIncognito: string;
  hotkeyPastePlain: string;
  hotkeyBatch: string;
  hotkeyOpenMain: string;
  /** The modifiers of the nine quick paste shortcuts; empty turns the row off. */
  quickPasteModifiers: string;
  batchSeparator: string;
  storeWeakSecrets: boolean;
  detectPassport: boolean;
  screenProtection: boolean;
  journal: boolean;
  osSearch: boolean;
  maxTextKb: number;
  maxImageMb: number;
  ocrLanguage: string;
}

/** The settings a shortcut of one action is kept in. */
export type HotkeySetting =
  | "hotkeyOverlay"
  | "hotkeyClearClipboard"
  | "hotkeyIncognito"
  | "hotkeyPastePlain"
  | "hotkeyBatch"
  | "hotkeyOpenMain";

export const HOTKEY_SETTINGS: readonly HotkeySetting[] = [
  "hotkeyOverlay",
  "hotkeyOpenMain",
  "hotkeyPastePlain",
  "hotkeyClearClipboard",
  "hotkeyIncognito",
  "hotkeyBatch",
];

/** What the core tells about one shortcut of the settings. */
export interface BindingStatus {
  setting: HotkeySetting | "quickPasteModifiers";
  /** The digit of a quick paste shortcut. */
  slot: number | null;
  keys: string;
  /** The system gave the shortcut to ClipIt; false when another program has it. */
  registered: boolean;
}

export type Availability = "free" | "taken" | "own";

/** The answer about a shortcut the user is choosing. */
export interface HotkeyChecked {
  /** The shortcut in the one way ClipIt writes it. */
  keys: string;
  state: Availability;
  /** The setting of the action that has it, when it is one of ClipIt. */
  setting: BindingStatus["setting"] | null;
}

export interface Entry {
  id: number;
  kind: ContentKind;
  /** Empty in a list; the entry asked for by its number carries it. */
  text: string;
  preview: string;
  hash: string;
  sourceApp: string;
  language: string;
  pinned: boolean;
  secret: SecretKind;
  masked: boolean;
  uses: number;
  sizeBytes: number;
  createdAt: number;
  usedAt: number;
  imagePath: string | null;
  /** The entry was copied with formatting and can be pasted with it. */
  rich: boolean;
  tags: string[];
}

/** The place of a row in the order of a list: where the next page starts. */
export interface PageCursor {
  pinned: boolean;
  key: number;
  id: number;
}

/** What a list asks the core for. */
export interface PageQuery {
  text?: string;
  mode?: SearchMode;
  sort?: Sort;
  kinds?: ContentKind[];
  tag?: string | null;
  pinnedOnly?: boolean;
  since?: number | null;
  until?: number | null;
  limit?: number;
  after?: PageCursor | null;
}

export interface Page {
  entries: Entry[];
  next: PageCursor | null;
}

/** One change of the history, so a list moves one row instead of being read again. */
export type HistoryChange =
  | { kind: "upsert"; entry: Entry }
  | { kind: "removed"; id: number }
  | { kind: "reset" };

/** A run of characters of one colour inside a line of code. */
export interface Span {
  class: string;
  text: string;
}

export interface Highlighted {
  /** How many lines the text has. */
  total: number;
  /** The number of the first line returned, from zero. */
  from: number;
  lines: Span[][];
}

export interface Tag {
  id: number;
  name: string;
  /** How many entries carry the tag. */
  count: number;
}

export interface Snippet {
  id: number;
  name: string;
  body: string;
  tags: string[];
  uses: number;
  createdAt: number;
  updatedAt: number;
}

/** A value the user is asked for before a snippet is pasted. */
export interface Variable {
  name: string;
  default: string;
}

export interface Rendered {
  text: string;
  /** How many characters from the end the cursor belongs, when the snippet says so. */
  cursorBack: number | null;
}

export interface Script {
  id: number;
  name: string;
  source: string;
  updatedAt: number;
}

/** The transformations that need no parameters, in the order of the menu. */
export const SIMPLE_TRANSFORMS = [
  "upper",
  "lower",
  "title",
  "sentence",
  "camel",
  "snake",
  "kebab",
  "trim",
  "trimLines",
  "collapseSpace",
  "base64Encode",
  "base64Decode",
  "urlEncode",
  "urlDecode",
  "jsonPretty",
  "jsonCompact",
] as const;

export type SimpleTransform = (typeof SIMPLE_TRANSFORMS)[number];

/** One step of an action: a built-in transformation or a script of the user. */
export type Step =
  | { kind: SimpleTransform }
  | { kind: "regexReplace"; pattern: string; replacement: string }
  | { script: number };

export interface Action {
  id: number;
  name: string;
  steps: Step[];
  updatedAt: number;
}

export type AuditKind =
  | "copied"
  | "pasted"
  | "deleted"
  | "historyCleared"
  | "clipboardCleared"
  | "exported"
  | "imported"
  | "incognitoOn"
  | "incognitoOff";

/** One line of the journal of actions. A secret leaves no text in it. */
export interface AuditEvent {
  id: number;
  at: number;
  kind: AuditKind;
  content: ContentKind | null;
  preview: string;
  app: string;
  sizeBytes: number;
  secret: boolean;
  count: number;
}

/** A window of another program an entry can be pasted into. */
export interface WindowInfo {
  target: number;
  title: string;
  app: string;
}

export interface Pasted {
  /** How many windows got the entry. */
  windows: number;
  /** ClipIt may not paste yet: the entry is on the clipboard for a paste by hand. */
  copyOnly: boolean;
}

export interface BatchState {
  active: boolean;
  /** How many texts are gathered so far. */
  count: number;
}

/** What switching the gathering of copies did. */
export type Batch = { outcome: "started" } | { outcome: "joined"; count: number } | { outcome: "empty" };

export type ExportFormat = "json" | "csv" | "txt";

export interface Imported {
  added: number;
  skipped: number;
}

/** What changed among the things kept beside the history. */
export type LibraryPart = "snippets" | "scripts" | "actions" | "tags";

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

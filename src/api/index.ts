// Commands of the Rust core, mirrored from `src-tauri/src/commands`.

import { invoke } from "@tauri-apps/api/core";
import type {
  Action,
  AppError,
  AppInfo,
  AuditEvent,
  Batch,
  BatchState,
  BindingStatus,
  Entry,
  ExportFormat,
  Highlighted,
  HistoryUsage,
  HotkeyChecked,
  Imported,
  Page,
  PageQuery,
  PasteAs,
  Pasted,
  Rendered,
  Script,
  Settings,
  Snippet,
  Step,
  Tag,
  UpdateStatus,
  Variable,
  WindowInfo,
} from "../types";

function isAppError(value: unknown): value is AppError {
  return typeof value === "object" && value !== null && typeof (value as { code?: unknown }).code === "string";
}

/** Turns anything thrown by `invoke` into an `AppError`. */
export function toAppError(value: unknown): AppError {
  if (isAppError(value)) {
    return value;
  }
  return { code: "unknown", params: { message: String(value) } };
}

/** How an entry is given back: its form and the steps of an action applied on the way. */
export interface Giving {
  form?: PasteAs;
  steps?: Step[];
}

type Values = Record<string, string>;

export const api = {
  // The application

  appInfo: () => invoke<AppInfo>("app_info"),
  appQuit: () => invoke<void>("app_quit"),
  settingsGet: () => invoke<Settings>("settings_get"),
  /**
   * Saves and applies settings; returns what was stored. `confirmed` says the
   * user agreed to lose the kept secrets the new settings do not allow.
   */
  settingsSet: (settings: Settings, confirmed = false) => invoke<Settings>("settings_set", { settings, confirmed }),
  /** Every shortcut of the settings and whether the system gave it to ClipIt. */
  hotkeysStatus: () => invoke<BindingStatus[]>("hotkeys_status"),
  /** Tells whether a shortcut is free, belongs to another program or to an action of ClipIt. */
  hotkeyCheck: (keys: string) => invoke<HotkeyChecked>("hotkey_check", { keys }),
  /** Whether ClipIt may paste into other programs. */
  pastePermission: () => invoke<boolean>("paste_permission"),
  /** Asks the system for that permission; returns whether it is there now. */
  pastePermissionRequest: () => invoke<boolean>("paste_permission_request"),
  /** The release notes in the language of the interface. */
  changelog: () => invoke<string>("changelog"),

  updateStatus: () => invoke<UpdateStatus>("update_status"),
  /** Starts a check for updates; the progress arrives as `update:status` events. */
  updateCheck: () => invoke<void>("update_check"),
  /** Downloads and installs the version found, after the user agreed to it. */
  updateInstall: () => invoke<void>("update_install"),

  /** Opens the data folder of ClipIt in the file manager. */
  revealData: () => invoke<void>("reveal_data"),
  /** Opens the folder with the log files. */
  revealLogs: () => invoke<void>("reveal_logs"),

  overlayHide: () => invoke<void>("overlay_hide"),
  /** Brings the main window to the front, with this entry shown in it when one is named. */
  mainShow: (entry?: number) => invoke<void>("main_show", { entry: entry ?? null }),
  /** The entry the main window was asked to show, handed over once. */
  entryPending: () => invoke<number | null>("entry_pending"),

  // The history

  /** One page of the history, or of a search in it when the query has a text. */
  historyPage: (query: PageQuery) => invoke<Page>("history_page", { query }),
  /** How much the history holds and whether a new copy has room in it. */
  historyUsage: () => invoke<HistoryUsage>("history_usage"),
  /** Removes everything that is not pinned; returns how many entries went. */
  historyClear: () => invoke<number>("history_clear"),
  /** Empties the system clipboard and wipes the secrets kept in memory. */
  clipboardClear: () => invoke<void>("clipboard_clear"),

  /** The entry with its text; the text of a secret comes only with `reveal`. */
  entryGet: (id: number, reveal = false) => invoke<Entry | null>("entry_get", { id, reveal }),
  /** Lines of the text of an entry cut into coloured pieces. */
  entryHighlight: (id: number, from: number, count: number) =>
    invoke<Highlighted>("entry_highlight", { id, from, count }),
  entryDelete: (id: number) => invoke<boolean>("entry_delete", { id }),
  entryPin: (id: number, pinned: boolean) => invoke<Entry | null>("entry_pin", { id, pinned }),
  /** Gives an entry exactly these tags. */
  entrySetTags: (id: number, tags: string[]) => invoke<Entry | null>("entry_set_tags", { id, tags }),
  /** Puts an entry on the clipboard without pasting it. */
  entryCopy: (id: number, giving: Giving = {}) =>
    invoke<void>("entry_copy", { id, form: giving.form ?? null, steps: giving.steps ?? null }),
  /**
   * Pastes an entry: into the window the user was typing in when the overlay
   * opened, or into each of `targets` in turn.
   */
  entryPaste: (id: number, giving: Giving = {}, targets?: number[]) =>
    invoke<Pasted>("entry_paste", {
      id,
      form: giving.form ?? null,
      steps: giving.steps ?? null,
      targets: targets ?? null,
    }),
  /** The text of an entry after the steps of an action. */
  entryTransformed: (id: number, steps: Step[]) => invoke<string>("entry_transformed", { id, steps }),
  /** The text on the picture of an entry, read by the system. */
  entryOcr: (id: number) => invoke<string>("entry_ocr", { id }),
  /** The texts of the QR codes on the picture of an entry. */
  entryQrTexts: (id: number) => invoke<string[]>("entry_qr_texts", { id }),
  /** Starts dragging an entry out of the window; called while the mouse button is held. */
  entryDrag: (id: number) => invoke<void>("entry_drag", { id }),
  /** A text after the steps of an action, to try them out. */
  stepsTry: (text: string, steps: Step[]) => invoke<string>("steps_try", { text, steps }),
  /** Puts a text ClipIt made on the clipboard and keeps it in the history. */
  textCopy: (text: string) => invoke<void>("text_copy", { text }),
  /** The windows of other programs an entry can be pasted into. */
  windowsList: () => invoke<WindowInfo[]>("windows_list"),

  tagsList: () => invoke<Tag[]>("tags_list"),
  tagRename: (id: number, name: string) => invoke<void>("tag_rename", { id, name }),
  tagDelete: (id: number) => invoke<boolean>("tag_delete", { id }),

  /** Turns the recording of the clipboard off or on; returns the settings stored. */
  incognitoSet: (enabled: boolean) => invoke<Settings>("incognito_set", { enabled }),
  /** Starts the gathering of several copies into one entry, or ends it. */
  batchToggle: () => invoke<Batch>("batch_toggle"),
  batchState: () => invoke<BatchState>("batch_state"),

  /** Lines of the journal, the newest first; `before` is the last line of the previous page. */
  journalList: (limit: number, before?: number) =>
    invoke<AuditEvent[]>("journal_list", { limit, before: before ?? null }),
  journalClear: () => invoke<number>("journal_clear"),

  // Snippets, scripts and actions

  snippetsList: () => invoke<Snippet[]>("snippets_list"),
  /** Keeps a new snippet, or changes the one with this number. */
  snippetSave: (snippet: { id?: number; name: string; body: string; tags: string[] }) =>
    invoke<Snippet>("snippet_save", { id: snippet.id ?? null, name: snippet.name, body: snippet.body, tags: snippet.tags }),
  snippetDelete: (id: number) => invoke<boolean>("snippet_delete", { id }),
  /** The values the user is asked for before this text is pasted. */
  snippetVariables: (body: string) => invoke<Variable[]>("snippet_variables", { body }),
  /** A text with every variable filled in. */
  snippetRender: (body: string, values: Values) => invoke<Rendered>("snippet_render", { body, values }),
  /** Fills a snippet in and puts it on the clipboard. */
  snippetCopy: (id: number, values: Values) => invoke<void>("snippet_copy", { id, values }),
  /** Fills a snippet in and pastes it where the user was typing when the overlay opened. */
  snippetPaste: (id: number, values: Values) => invoke<Pasted>("snippet_paste", { id, values }),

  scriptsList: () => invoke<Script[]>("scripts_list"),
  scriptSave: (script: { id?: number; name: string; source: string }) =>
    invoke<Script>("script_save", { id: script.id ?? null, name: script.name, source: script.source }),
  scriptDelete: (id: number) => invoke<boolean>("script_delete", { id }),
  /** Runs a script that is being written on a sample text. */
  scriptTry: (source: string, input: string) => invoke<string>("script_try", { source, input }),

  actionsList: () => invoke<Action[]>("actions_list"),
  actionSave: (action: { id?: number; name: string; steps: Step[] }) =>
    invoke<Action>("action_save", { id: action.id ?? null, name: action.name, steps: action.steps }),
  actionDelete: (id: number) => invoke<boolean>("action_delete", { id }),

  // Files. The user picks the file in a dialog of the system; `null` means the dialog was closed.

  /** Writes the history into a file; returns how many entries were written. */
  historyExport: (format: ExportFormat) => invoke<number | null>("history_export", { format }),
  historyImport: () => invoke<Imported | null>("history_import"),
  /** Writes every snippet into a file; returns how many there are. */
  snippetsExport: () => invoke<number | null>("snippets_export"),
  snippetsImport: () => invoke<Imported | null>("snippets_import"),
};

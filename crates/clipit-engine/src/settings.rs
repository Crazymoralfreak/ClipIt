//! Application settings shared by the window and the command line.

use clipit_core::{hotkey, Result};
use serde::{Deserialize, Serialize};

use crate::paths::Paths;
use crate::store;

/// Version of `settings.json`.
pub const SETTINGS_VERSION: u32 = 1;

/// The smallest size of the main window, in logical pixels. A remembered
/// size cannot slip under it.
pub const MIN_WINDOW_WIDTH: u32 = 820;
pub const MIN_WINDOW_HEIGHT: u32 = 520;
const MAX_WINDOW_SIDE: u32 = 16_000;

/// The largest size the history can be limited to, in mebibytes: 100 GB.
pub const MAX_HISTORY_MB: u32 = 102_400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    /// Follow the theme of the operating system.
    #[default]
    System,
    Light,
    Dark,
}

/// The colour of selected and primary things in the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accent {
    /// The colour of ClipIt.
    #[default]
    Emerald,
    Blue,
    Violet,
    Amber,
    Rose,
    Graphite,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

/// What a global shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "action", content = "slot")]
pub enum HotkeyAction {
    /// Shows the list of entries at the cursor.
    Overlay,
    /// Pastes one of the nine latest entries, counted from one.
    QuickPaste(u8),
    ClearClipboard,
    /// Pastes the latest entry as text without formatting.
    PastePlain,
    Incognito,
    /// Starts and ends the gathering of several copies into one entry.
    Batch,
    OpenMain,
}

impl HotkeyAction {
    /// The name of the setting the shortcut of the action is kept in.
    pub fn setting(self) -> &'static str {
        match self {
            Self::Overlay => "hotkeyOverlay",
            Self::QuickPaste(_) => "quickPasteModifiers",
            Self::ClearClipboard => "hotkeyClearClipboard",
            Self::PastePlain => "hotkeyPastePlain",
            Self::Incognito => "hotkeyIncognito",
            Self::Batch => "hotkeyBatch",
            Self::OpenMain => "hotkeyOpenMain",
        }
    }
}

/// What to do with a reliably detected secret (token, card, INN, SNILS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretPolicy {
    /// Do not keep the secret at all.
    Never,
    /// Keep it in memory for [`Settings::secret_ttl_secs`], never on disk.
    #[default]
    Memory,
    /// Store it in the history under a mask. Warns the user in the interface.
    Keep,
}

/// What becomes of a new copy when the history has as many entries, or
/// takes as much room, as the limits of the settings allow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Overflow {
    /// The oldest entries that are not pinned are removed to make room.
    #[default]
    DeleteOldest,
    /// Nothing is removed: the copy is not kept, and the user is told that
    /// the history is full.
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Interface language code; empty follows the operating system.
    pub language: String,
    pub theme: Theme,
    pub accent: Accent,
    /// Closing the main window leaves ClipIt running in the tray.
    pub close_to_tray: bool,
    /// Start without showing the main window.
    pub start_minimized: bool,
    pub autostart: bool,
    pub check_updates: bool,
    pub update_channel: UpdateChannel,
    /// Version whose "What's new" page the user has seen.
    pub seen_version: String,
    /// Newer version the user chose to skip; it is not offered again.
    pub skipped_version: String,
    /// The main window has a size the user chose.
    pub window_remembered: bool,
    /// Client width and height, in logical pixels.
    pub window_width: u32,
    pub window_height: u32,
    /// Top-left of the window, in logical pixels.
    pub window_x: i32,
    pub window_y: i32,
    pub window_maximized: bool,
    /// Maximum age of unpinned history entries, in days. `None` means no age limit.
    pub history_max_age_days: Option<u32>,
    /// Maximum number of history entries. `None` means no count limit.
    pub history_max_entries: Option<u64>,
    /// Maximum size of the whole history, texts and pictures together, in
    /// mebibytes. `None` means no size limit.
    pub history_max_mb: Option<u32>,
    /// What is done when the history reaches its count or its size.
    pub history_overflow: Overflow,
    pub secret_policy: SecretPolicy,
    /// How long a memory-only secret stays available, in seconds.
    pub secret_ttl_secs: u32,
    /// Pause capturing into the history.
    pub incognito: bool,
    /// Process names whose clipboard ClipIt must ignore.
    pub blocked_processes: Vec<String>,
    /// Clear the Windows clipboard history (Win+V) together with the buffer.
    pub clear_windows_history: bool,
    /// The user has finished the first-run welcome (chose an overlay hotkey).
    pub welcome_done: bool,
    /// Global shortcut that opens the overlay. Empty means none.
    pub hotkey_overlay: String,
    pub hotkey_clear_clipboard: String,
    pub hotkey_incognito: String,
    pub hotkey_paste_plain: String,
    /// Starts and ends the gathering of several copies into one entry.
    pub hotkey_batch: String,
    pub hotkey_open_main: String,
    /// The modifiers that paste one of the nine latest entries together
    /// with a digit: `Ctrl+Shift` gives `Ctrl+Shift+1`..`Ctrl+Shift+9`.
    /// Empty turns the row of shortcuts off.
    pub quick_paste_modifiers: String,
    /// What is put between the copies gathered into one entry.
    pub batch_separator: String,
    /// Keep what only looks like a password, under a mask. Off: such a
    /// copy is not kept at all.
    pub store_weak_secrets: bool,
    /// Take ten digits written as a Russian passport for a secret.
    pub detect_passport: bool,
    /// Keep the windows of ClipIt out of screenshots and screen recordings.
    pub screen_protection: bool,
    /// Keep the journal of what was copied, pasted and removed.
    pub journal: bool,
    /// Offer the entries to the search of the operating system. The user
    /// has to turn this on: it puts their texts where other programs look.
    pub os_search: bool,
    /// A text larger than this is not kept, in kibibytes.
    pub max_text_kb: u32,
    /// A picture larger than this is not kept, in mebibytes.
    pub max_image_mb: u32,
    /// The language text is recognised in on pictures; empty follows the
    /// languages of the user in the system.
    pub ocr_language: String,
}

/// The modifiers of the quick paste shortcuts until the user chooses others.
pub const DEFAULT_QUICK_PASTE_MODIFIERS: &str = "Ctrl+Shift";

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: String::new(),
            theme: Theme::System,
            accent: Accent::Emerald,
            // A clipboard manager that quits with its window keeps no history.
            close_to_tray: true,
            start_minimized: false,
            autostart: false,
            check_updates: true,
            update_channel: UpdateChannel::Stable,
            seen_version: String::new(),
            skipped_version: String::new(),
            window_remembered: false,
            window_width: 0,
            window_height: 0,
            window_x: 0,
            window_y: 0,
            window_maximized: false,
            history_max_age_days: Some(30),
            history_max_entries: Some(10_000),
            history_max_mb: Some(100),
            history_overflow: Overflow::DeleteOldest,
            secret_policy: SecretPolicy::Memory,
            secret_ttl_secs: 30,
            incognito: false,
            blocked_processes: Vec::new(),
            clear_windows_history: false,
            welcome_done: false,
            hotkey_overlay: String::new(),
            hotkey_clear_clipboard: String::new(),
            hotkey_incognito: String::new(),
            hotkey_paste_plain: String::new(),
            hotkey_batch: String::new(),
            hotkey_open_main: String::new(),
            quick_paste_modifiers: String::from(DEFAULT_QUICK_PASTE_MODIFIERS),
            batch_separator: String::from("\n"),
            store_weak_secrets: true,
            detect_passport: false,
            screen_protection: false,
            journal: true,
            os_search: false,
            max_text_kb: 2048,
            max_image_mb: 32,
            ocr_language: String::new(),
        }
    }
}

impl Settings {
    pub fn load(paths: &Paths) -> Self {
        let mut settings: Self =
            store::load_or_default(&paths.settings(), SETTINGS_VERSION, store::no_migration);
        settings.normalize();
        settings
    }

    /// Reads the file as it is. Unlike [`Settings::load`], a file that
    /// cannot be read is an error and is left where it is.
    pub fn read(paths: &Paths) -> Result<Self> {
        let mut settings: Self =
            store::load_json(&paths.settings(), SETTINGS_VERSION, store::no_migration)?;
        settings.normalize();
        Ok(settings)
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        store::save_json(&paths.settings(), SETTINGS_VERSION, self)
    }

    /// Brings values typed by hand into their valid ranges.
    pub fn normalize(&mut self) {
        self.language = self.language.trim().to_owned();
        if self.window_remembered {
            self.window_width = self.window_width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_SIDE);
            self.window_height = self.window_height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_SIDE);
        }
        self.secret_ttl_secs = self.secret_ttl_secs.clamp(1, 86_400);
        if let Some(megabytes) = self.history_max_mb {
            self.history_max_mb = Some(megabytes.clamp(1, MAX_HISTORY_MB));
        }
        if let Some(days) = self.history_max_age_days {
            self.history_max_age_days = Some(days.clamp(1, 3650));
        }
        if let Some(entries) = self.history_max_entries {
            self.history_max_entries = Some(entries.clamp(10, 1_000_000));
        }
        self.blocked_processes = self
            .blocked_processes
            .iter()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        self.max_text_kb = self.max_text_kb.clamp(1, 65_536);
        self.max_image_mb = self.max_image_mb.clamp(1, 512);
        self.ocr_language = self.ocr_language.trim().to_owned();
        if self.batch_separator.chars().count() > 16 {
            self.batch_separator = self.batch_separator.chars().take(16).collect();
        }
        // A shortcut typed by hand in the file is kept only when it is one.
        for hotkey in self.hotkeys_mut() {
            *hotkey = hotkey::normalize(hotkey).unwrap_or_default();
        }
        self.quick_paste_modifiers =
            hotkey::normalize_modifiers(&self.quick_paste_modifiers).unwrap_or_default();
    }

    fn hotkeys_mut(&mut self) -> [&mut String; 6] {
        [
            &mut self.hotkey_overlay,
            &mut self.hotkey_clear_clipboard,
            &mut self.hotkey_incognito,
            &mut self.hotkey_paste_plain,
            &mut self.hotkey_batch,
            &mut self.hotkey_open_main,
        ]
    }

    /// Every shortcut that is set, with the name of what it does: the six
    /// actions and the nine quick paste shortcuts.
    pub fn bindings(&self) -> Vec<(HotkeyAction, String)> {
        let mut bindings: Vec<(HotkeyAction, String)> = [
            (HotkeyAction::Overlay, &self.hotkey_overlay),
            (HotkeyAction::ClearClipboard, &self.hotkey_clear_clipboard),
            (HotkeyAction::Incognito, &self.hotkey_incognito),
            (HotkeyAction::PastePlain, &self.hotkey_paste_plain),
            (HotkeyAction::Batch, &self.hotkey_batch),
            (HotkeyAction::OpenMain, &self.hotkey_open_main),
        ]
        .into_iter()
        .filter(|(_, keys)| !keys.is_empty())
        .map(|(action, keys)| (action, keys.clone()))
        .collect();
        for slot in 1..=hotkey::QUICK_SLOTS {
            if let Some(keys) = hotkey::quick_slot(&self.quick_paste_modifiers, slot) {
                bindings.push((HotkeyAction::QuickPaste(slot), keys));
            }
        }
        bindings
    }

    /// Two actions that ask for the same shortcut, when there are such.
    pub fn duplicate_binding(&self) -> Option<(HotkeyAction, HotkeyAction)> {
        let bindings = self.bindings();
        bindings
            .iter()
            .enumerate()
            .find_map(|(index, (action, keys))| {
                bindings[..index]
                    .iter()
                    .find(|(_, earlier)| earlier == keys)
                    .map(|(earlier, _)| (*earlier, *action))
            })
    }

    /// The size limit of the history in bytes.
    pub fn history_max_bytes(&self) -> Option<u64> {
        self.history_max_mb
            .map(|megabytes| u64::from(megabytes) * 1024 * 1024)
    }

    /// Whether a capture from `process` should be stored.
    pub fn source_allowed(&self, process: &str) -> bool {
        if process.is_empty() {
            return true;
        }
        let needle = process.to_ascii_lowercase();
        !self
            .blocked_processes
            .iter()
            .any(|blocked| blocked.to_ascii_lowercase() == needle)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::at(folder.path());
        assert_eq!(Settings::load(&paths), Settings::default());
        let settings = Settings {
            language: "ru".into(),
            theme: Theme::Dark,
            accent: Accent::Violet,
            update_channel: UpdateChannel::Beta,
            ..Settings::default()
        };
        settings.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths), settings);
    }

    #[test]
    fn the_file_uses_the_names_of_the_interface() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::at(folder.path());
        Settings::default().save(&paths).unwrap();
        let text = fs::read_to_string(paths.settings()).unwrap();
        assert!(text.contains(r#""closeToTray": true"#), "{text}");
        assert!(text.contains(r#""accent": "emerald""#), "{text}");
        assert!(text.contains(r#""updateChannel": "stable""#), "{text}");
    }

    #[test]
    fn a_file_from_an_older_build_gets_defaults_for_what_it_lacks() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::at(folder.path());
        fs::write(
            paths.settings(),
            r#"{"version":1,"data":{"language":" de ","unknownField":true}}"#,
        )
        .unwrap();
        let settings = Settings::load(&paths);
        assert_eq!(settings.language, "de");
        assert!(settings.close_to_tray && settings.check_updates);
    }

    #[test]
    fn shortcuts_are_cleaned_and_listed_with_what_they_do() {
        let mut settings = Settings {
            hotkey_overlay: String::from("Shift+Control+KeyV"),
            hotkey_batch: String::from("not a shortcut"),
            hotkey_open_main: String::from("Alt+KeyC"),
            quick_paste_modifiers: String::from("Alt+Ctrl"),
            ..Settings::default()
        };
        settings.normalize();
        assert_eq!(settings.hotkey_overlay, "Ctrl+Shift+KeyV");
        assert_eq!(settings.hotkey_batch, "");
        assert_eq!(settings.quick_paste_modifiers, "Ctrl+Alt");
        let bindings = settings.bindings();
        assert_eq!(bindings.len(), 2 + 9);
        assert_eq!(
            bindings[0],
            (HotkeyAction::Overlay, String::from("Ctrl+Shift+KeyV"))
        );
        assert_eq!(
            bindings[2],
            (HotkeyAction::QuickPaste(1), String::from("Ctrl+Alt+Digit1"))
        );
        assert_eq!(settings.duplicate_binding(), None);

        settings.hotkey_incognito = String::from("Ctrl+Alt+Digit3");
        assert_eq!(
            settings.duplicate_binding(),
            Some((HotkeyAction::Incognito, HotkeyAction::QuickPaste(3)))
        );
        // Without modifiers there is no row of quick paste shortcuts.
        settings.quick_paste_modifiers = String::new();
        settings.normalize();
        assert_eq!(settings.bindings().len(), 3);
        assert_eq!(settings.duplicate_binding(), None);
    }

    #[test]
    fn normalize_keeps_a_remembered_window_usable() {
        let mut settings = Settings {
            window_remembered: true,
            window_width: 10,
            window_height: 1_000_000,
            ..Settings::default()
        };
        settings.normalize();
        assert_eq!(settings.window_width, MIN_WINDOW_WIDTH);
        assert_eq!(settings.window_height, MAX_WINDOW_SIDE);

        // Without a remembered size the zeros mean "the default size".
        let mut fresh = Settings::default();
        fresh.normalize();
        assert_eq!(fresh.window_width, 0);
    }
}

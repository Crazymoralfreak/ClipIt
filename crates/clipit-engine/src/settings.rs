//! Application settings shared by the window and the command line.

use clipit_core::Result;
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
}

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

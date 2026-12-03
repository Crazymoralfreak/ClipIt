//! ClipIt engine: everything between the models of `clipit-core` and the
//! interfaces (the window and the command line).
//!
//! Both interfaces open the same data folder through this crate, so a command
//! typed in a terminal sees what the window sees.

#![forbid(unsafe_code)]

pub mod logging;
pub mod paths;
pub mod settings;
pub mod store;

use std::sync::{PoisonError, RwLock};

use clipit_core::Result;

pub use crate::paths::Paths;
pub use crate::settings::Settings;

/// The shared state of a running ClipIt process.
pub struct Engine {
    pub paths: Paths,
    settings: RwLock<Settings>,
}

impl Engine {
    /// Opens the data folder and loads the settings.
    pub fn open(paths: Paths) -> Result<Self> {
        paths.ensure()?;
        let settings = Settings::load(&paths);
        Ok(Self {
            paths,
            settings: RwLock::new(settings),
        })
    }

    /// A copy of the current settings.
    pub fn settings(&self) -> Settings {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replaces the settings and saves them.
    pub fn set_settings(&self, mut settings: Settings) -> Result<Settings> {
        settings.normalize();
        settings.save(&self.paths)?;
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = settings.clone();
        Ok(settings)
    }

    /// Changes the settings in place and saves them.
    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut settings = self.settings();
        change(&mut settings);
        self.set_settings(settings)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn engine_keeps_settings() {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::open(Paths::at(folder.path())).unwrap();
        assert_eq!(engine.settings(), Settings::default());
        let saved = engine
            .update_settings(|settings| {
                settings.language = "de".into();
                settings.window_remembered = true;
                settings.window_width = 1;
            })
            .unwrap();
        assert_eq!(saved.window_width, settings::MIN_WINDOW_WIDTH);
        let again = Engine::open(Paths::at(folder.path())).unwrap();
        assert_eq!(again.settings().language, "de");
    }

    #[test]
    fn a_data_folder_that_cannot_be_made_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(Engine::open(Paths::at(file.join("data"))).is_err());
    }

    #[test]
    fn settings_that_cannot_be_saved_are_not_applied() {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::open(Paths::at(folder.path())).unwrap();
        // A folder where the file should be makes every save fail.
        fs::create_dir_all(engine.paths.settings()).unwrap();
        let result = engine.update_settings(|settings| settings.language = "fr".into());
        assert!(result.is_err());
        assert_eq!(engine.settings().language, "");
    }
}

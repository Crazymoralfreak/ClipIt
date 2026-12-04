//! ClipIt engine: everything between the models of `clipit-core` and the
//! interfaces (the window and the command line).
//!
//! Both interfaces open the same data folder through this crate, so a command
//! typed in a terminal sees what the window sees.

#![forbid(unsafe_code)]

pub mod actions;
pub mod highlight;
pub mod history;
pub mod logging;
pub mod ocr;
pub mod os_search;
pub mod paths;
pub mod pictures;
pub mod qr;
pub mod scripts;
pub mod settings;
pub mod snippets;
pub mod store;
pub mod transfer;

use std::fs;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::SystemTime;

use clipit_core::{AuditKind, Entry, Error, NewAuditEvent, Result};

pub use crate::history::{Asker, History, HistoryUsage, Payload, Taken, MASK};
pub use crate::os_search::OsSearch;
pub use crate::paths::Paths;
pub use crate::settings::{
    Accent, HotkeyAction, Overflow, SecretPolicy, Settings, Theme, UpdateChannel,
};
pub use clipit_capture::{RawClip, RawKind};
pub use clipit_storage::{Cursor, Page, Query};

/// The shared state of a running ClipIt process.
pub struct Engine {
    pub paths: Paths,
    settings: RwLock<Settings>,
    /// When the file of the settings was written, as far as this process
    /// knows: another process saving them shows as a newer time.
    settings_written: Mutex<Option<SystemTime>>,
    pub history: Arc<History>,
    pub os_search: OsSearch,
}

/// When the file of the settings was last written; `None` when there is none.
fn written(paths: &Paths) -> Option<SystemTime> {
    fs::metadata(paths.settings())
        .and_then(|file| file.modified())
        .ok()
}

fn secrets_differ(old: &Settings, new: &Settings) -> bool {
    new.secret_policy != old.secret_policy
        || new.secret_ttl_secs != old.secret_ttl_secs
        || new.store_weak_secrets != old.store_weak_secrets
}

impl Engine {
    /// Opens the data folder, loads the settings and opens the history database.
    pub fn open(paths: Paths) -> Result<Self> {
        Self::open_with(paths, OsSearch::system())
    }

    /// Opens the data folder with a search of the caller's choice.
    pub fn open_with(paths: Paths, os_search: OsSearch) -> Result<Self> {
        paths.ensure()?;
        let settings = Settings::load(&paths);
        let history = History::open(&paths)?;
        Ok(Self {
            settings_written: Mutex::new(written(&paths)),
            paths,
            settings: RwLock::new(settings),
            history: Arc::new(history),
            os_search,
        })
    }

    /// Takes in the settings another process saved: the command line pauses
    /// the capture or changes a limit while the window is running. Says
    /// whether anything changed. Costs one look at the file, so it can be
    /// asked before every capture.
    pub fn refresh_settings(&self) -> bool {
        // A file that is gone is not a change to take in: the settings in
        // memory stay, and the next save writes the file again.
        let Some(on_disk) = written(&self.paths) else {
            return false;
        };
        let loaded = {
            let mut known = self
                .settings_written
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if *known == Some(on_disk) {
                return false;
            }
            // A file that cannot be read this moment (another program holds
            // it) is looked at again the next time; the settings in memory
            // are never replaced by defaults because of it.
            match Settings::read(&self.paths) {
                Ok(loaded) => {
                    *known = Some(on_disk);
                    loaded
                }
                Err(error) => {
                    tracing::debug!("the changed settings could not be read: {error}");
                    return false;
                }
            }
        };
        let old = self.settings();
        if loaded == old {
            return false;
        }
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = loaded.clone();
        // The process that saved them removed what they forbid from the
        // disk; the secrets in the memory of this one are its own to drop.
        if secrets_differ(&old, &loaded) {
            if let Err(error) = self.history.enforce(&loaded) {
                tracing::warn!("the new settings could not be enforced: {error}");
            }
        }
        true
    }

    /// A copy of the current settings.
    pub fn settings(&self) -> Settings {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replaces the settings, saves them and makes what is kept agree with
    /// them at once.
    ///
    /// Settings that are stricter about secrets remove the secrets that are
    /// kept against them. That is not done behind the back of the user:
    /// unless `confirmed`, such a change is refused with
    /// `secretsWillBeRemoved` and the number of entries it would remove.
    pub fn set_settings(&self, mut settings: Settings, confirmed: bool) -> Result<Settings> {
        settings.normalize();
        if let Some((first, second)) = settings.duplicate_binding() {
            return Err(Error::new("hotkeyDuplicate")
                .with("first", first.setting())
                .with("second", second.setting()));
        }
        self.refresh_settings();
        let old = self.settings();
        let secrets_changed = secrets_differ(&old, &settings);
        if secrets_changed && !confirmed {
            let count = self.history.unwanted_count(&settings)?;
            if count > 0 {
                return Err(Error::new("secretsWillBeRemoved").with("count", count));
            }
        }
        settings.save(&self.paths)?;
        *self
            .settings_written
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = written(&self.paths);
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = settings.clone();

        if secrets_changed {
            self.history.enforce(&settings)?;
        }
        if settings.incognito != old.incognito {
            let kind = if settings.incognito {
                AuditKind::IncognitoOn
            } else {
                AuditKind::IncognitoOff
            };
            self.history.record(&settings, NewAuditEvent::of(kind, 0));
        }
        if !settings.journal && old.journal {
            self.history.clear_journal()?;
        }
        if settings.os_search != old.os_search {
            self.os_search.sync(&self.history, settings.os_search)?;
        }
        Ok(settings)
    }

    /// Changes the settings in place and saves them. For changes ClipIt
    /// makes itself; a change that would remove kept secrets is refused.
    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        self.refresh_settings();
        let mut settings = self.settings();
        change(&mut settings);
        self.set_settings(settings, false)
    }

    /// Takes what was copied in another program into the history.
    pub fn ingest(&self, raw: RawClip) -> Result<Option<Entry>> {
        self.refresh_settings();
        self.history.ingest(raw, &self.settings())
    }

    /// Brings the search of the system up to date with the history. Cheap
    /// when nothing changed; the interface calls it after the history did.
    pub fn sync_os_search(&self) -> Result<()> {
        let settings = self.settings();
        if settings.os_search || self.os_search.available() {
            self.os_search.sync(&self.history, settings.os_search)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "ghp_0123456789abcdefghijklmnopqrstuvwxyzAB";

    fn engine(folder: &tempfile::TempDir) -> Engine {
        Engine::open_with(
            Paths::at(folder.path().join("data")),
            OsSearch::folder(folder.path().join("search")),
        )
        .unwrap()
    }

    #[test]
    fn engine_keeps_settings_and_history() {
        let folder = tempfile::tempdir().unwrap();
        let first = engine(&folder);
        assert_eq!(first.settings().secret_policy, SecretPolicy::Memory);
        let saved = first
            .update_settings(|settings| {
                settings.language = "de".into();
                settings.window_remembered = true;
                settings.window_width = 1;
            })
            .unwrap();
        assert_eq!(saved.window_width, settings::MIN_WINDOW_WIDTH);
        let again = engine(&folder);
        assert_eq!(again.settings().language, "de");
        assert_eq!(again.history.count().unwrap(), 0);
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
        let engine = engine(&folder);
        fs::create_dir_all(engine.paths.settings()).unwrap();
        let result = engine.update_settings(|settings| settings.language = "fr".into());
        assert!(result.is_err());
        assert_eq!(engine.settings().language, "");
    }

    #[test]
    fn a_settings_file_that_cannot_be_read_or_is_gone_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let engine = engine(&folder);
        engine
            .update_settings(|settings| settings.language = "de".into())
            .unwrap();
        let file = engine.paths.settings();

        // Damaged by something else while ClipIt runs: left where it is.
        fs::write(&file, "{ not json").unwrap();
        assert!(!engine.refresh_settings());
        assert_eq!(engine.settings().language, "de");
        assert_eq!(fs::read_to_string(&file).unwrap(), "{ not json");

        fs::remove_file(&file).unwrap();
        assert!(!engine.refresh_settings());
        assert_eq!(engine.settings().language, "de");

        // The next change writes the file anew with what was in memory.
        engine
            .update_settings(|settings| settings.incognito = true)
            .unwrap();
        let again = self::engine(&folder);
        assert_eq!(again.settings().language, "de");
        assert!(again.settings().incognito);
    }

    #[test]
    fn settings_saved_by_another_process_are_taken_in() {
        let folder = tempfile::tempdir().unwrap();
        let window = engine(&folder);
        window
            .update_settings(|settings| settings.secret_policy = SecretPolicy::Memory)
            .unwrap();
        let secret = window.ingest(RawClip::text(TOKEN)).unwrap().unwrap();
        assert!(!window.refresh_settings());

        // The command line pauses the capture and forbids secrets.
        let terminal = engine(&folder);
        terminal
            .update_settings(|settings| {
                settings.incognito = true;
                settings.secret_policy = SecretPolicy::Never;
            })
            .unwrap();

        // The window notices before the next capture, and drops the secret
        // it kept in memory.
        assert_eq!(window.ingest(RawClip::text("while paused")).unwrap(), None);
        assert!(window.settings().incognito);
        assert_eq!(window.history.get(secret.id).unwrap(), None);
        assert!(!window.refresh_settings());

        // A change of its own is not taken for one of another process.
        window
            .update_settings(|settings| settings.incognito = false)
            .unwrap();
        assert!(!window.refresh_settings());
        assert!(terminal.refresh_settings());
        assert!(!terminal.settings().incognito);
    }

    #[test]
    fn two_actions_cannot_share_a_shortcut() {
        let folder = tempfile::tempdir().unwrap();
        let engine = engine(&folder);
        let error = engine
            .update_settings(|settings| {
                settings.hotkey_overlay = "Ctrl+Shift+KeyV".into();
                settings.hotkey_batch = "Shift+Ctrl+KeyV".into();
            })
            .unwrap_err();
        assert_eq!(error.code, "hotkeyDuplicate");
        assert_eq!(error.params["first"], "hotkeyOverlay");
        assert_eq!(error.params["second"], "hotkeyBatch");
        assert_eq!(engine.settings().hotkey_batch, "");
    }

    #[test]
    fn a_stricter_way_with_secrets_asks_before_it_removes_them() {
        let folder = tempfile::tempdir().unwrap();
        let engine = engine(&folder);
        engine
            .update_settings(|settings| settings.secret_policy = SecretPolicy::Keep)
            .unwrap();
        engine.ingest(RawClip::text(TOKEN)).unwrap().unwrap();
        engine.ingest(RawClip::text("a note")).unwrap().unwrap();
        assert_eq!(engine.history.count().unwrap(), 2);

        let stricter = Settings {
            secret_policy: SecretPolicy::Never,
            ..engine.settings()
        };
        let refused = engine.set_settings(stricter.clone(), false).unwrap_err();
        assert_eq!(refused.code, "secretsWillBeRemoved");
        assert_eq!(refused.params["count"], "1");
        assert_eq!(engine.settings().secret_policy, SecretPolicy::Keep);
        assert_eq!(engine.history.count().unwrap(), 2);

        engine.set_settings(stricter, true).unwrap();
        assert_eq!(engine.settings().secret_policy, SecretPolicy::Never);
        assert_eq!(engine.history.count().unwrap(), 1);
        // No file of the data folder has the secret in it any more: not
        // the database, not its log, not the journal of actions.
        for file in fs::read_dir(&engine.paths.root).unwrap().flatten() {
            if file.path().is_file() {
                let bytes = fs::read(file.path()).unwrap();
                assert!(
                    !bytes
                        .windows(TOKEN.len())
                        .any(|window| window == TOKEN.as_bytes()),
                    "{}",
                    file.path().display()
                );
            }
        }
    }

    #[test]
    fn the_journal_notes_incognito_and_goes_away_when_it_is_turned_off() {
        let folder = tempfile::tempdir().unwrap();
        let engine = engine(&folder);
        engine
            .update_settings(|settings| settings.incognito = true)
            .unwrap();
        assert_eq!(engine.ingest(RawClip::text("unseen")).unwrap(), None);
        engine
            .update_settings(|settings| settings.incognito = false)
            .unwrap();
        let kinds: Vec<AuditKind> = engine
            .history
            .journal(10, None)
            .unwrap()
            .into_iter()
            .map(|event| event.kind)
            .collect();
        assert_eq!(kinds, [AuditKind::IncognitoOff, AuditKind::IncognitoOn]);

        engine
            .update_settings(|settings| settings.journal = false)
            .unwrap();
        assert_eq!(engine.history.journal(10, None).unwrap(), []);
        engine.ingest(RawClip::text("quiet")).unwrap().unwrap();
        assert_eq!(engine.history.journal(10, None).unwrap(), []);
    }

    #[test]
    fn the_search_of_the_system_follows_the_consent() {
        let folder = tempfile::tempdir().unwrap();
        let engine = engine(&folder);
        let search = folder.path().join("search");
        engine.ingest(RawClip::text("find me")).unwrap().unwrap();
        engine.sync_os_search().unwrap();
        assert!(!search.exists());

        engine
            .update_settings(|settings| settings.os_search = true)
            .unwrap();
        assert_eq!(fs::read_dir(&search).unwrap().count(), 1);
        engine.ingest(RawClip::text("and me")).unwrap().unwrap();
        engine.sync_os_search().unwrap();
        assert_eq!(fs::read_dir(&search).unwrap().count(), 2);

        engine
            .update_settings(|settings| settings.os_search = false)
            .unwrap();
        assert!(!search.exists());
    }
}

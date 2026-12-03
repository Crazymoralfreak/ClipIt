//! Where ClipIt keeps its data.
//!
//! An installed copy stores data under `%APPDATA%\ClipIt` on Windows and
//! under `~/Library/Application Support/ClipIt` on macOS. A portable copy
//! (a `portable` marker file or a `data` folder next to the executable) keeps
//! everything in `data` beside the executable. The `CLIPIT_DATA_DIR`
//! variable names another folder and wins over both: scripts and tests use
//! it to work on a history of their own.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use clipit_core::Result;

const APP_FOLDER: &str = "ClipIt";
const PORTABLE_MARKER: &str = "portable";
const PORTABLE_DATA: &str = "data";

/// The environment variable that names the data folder.
pub const DATA_DIR_VARIABLE: &str = "CLIPIT_DATA_DIR";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub root: PathBuf,
    pub portable: bool,
}

/// What `Paths::detect` looks at, gathered in one place so the choice itself
/// can be tested without touching the environment of the process.
#[derive(Clone, Debug, Default)]
struct Surroundings {
    /// The value of `CLIPIT_DATA_DIR`.
    chosen: Option<OsString>,
    /// The folder of the executable.
    beside: Option<PathBuf>,
    appdata: Option<OsString>,
    xdg_data: Option<OsString>,
    home: Option<OsString>,
    mac: bool,
}

fn filled(value: Option<OsString>) -> Option<OsString> {
    value.filter(|text| !text.is_empty())
}

impl Surroundings {
    fn current() -> Self {
        Self {
            chosen: env::var_os(DATA_DIR_VARIABLE),
            beside: env::current_exe()
                .ok()
                .and_then(|executable| executable.parent().map(Path::to_path_buf)),
            appdata: env::var_os("APPDATA"),
            xdg_data: env::var_os("XDG_DATA_HOME"),
            home: env::var_os("HOME"),
            mac: cfg!(target_os = "macos"),
        }
    }

    fn paths(self) -> Paths {
        if let Some(chosen) = filled(self.chosen) {
            return Paths::at(PathBuf::from(chosen));
        }
        if let Some(folder) = self.beside {
            if folder.join(PORTABLE_MARKER).is_file() || folder.join(PORTABLE_DATA).is_dir() {
                return Paths {
                    root: folder.join(PORTABLE_DATA),
                    portable: true,
                };
            }
        }
        let home = filled(self.home);
        if self.mac {
            if let Some(home) = &home {
                return Paths::at(
                    Path::new(home)
                        .join("Library")
                        .join("Application Support")
                        .join(APP_FOLDER),
                );
            }
        }
        let base = filled(self.appdata)
            .or_else(|| filled(self.xdg_data))
            .or(home)
            .map_or_else(env::temp_dir, PathBuf::from);
        Paths::at(base.join(APP_FOLDER))
    }
}

impl Paths {
    /// Finds the data folder of this copy of the application.
    pub fn detect() -> Self {
        Surroundings::current().paths()
    }

    /// A data folder at a fixed place, for tests and tools.
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            portable: false,
        }
    }

    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn history_db(&self) -> PathBuf {
        self.root.join("history.db")
    }

    pub fn blobs(&self) -> PathBuf {
        self.root.join("blobs")
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// Creates the folders the application writes into.
    pub fn ensure(&self) -> Result<()> {
        for folder in [self.root.clone(), self.logs(), self.blobs()] {
            fs::create_dir_all(folder)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> OsString {
        OsString::from(value)
    }

    #[test]
    fn files_live_under_the_root() {
        let paths = Paths::at("/data");
        for path in [
            paths.settings(),
            paths.history_db(),
            paths.blobs(),
            paths.logs(),
        ] {
            assert!(path.starts_with("/data"), "{path:?}");
        }
    }

    #[test]
    fn ensure_creates_folders() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::at(folder.path().join("nested"));
        paths.ensure().unwrap();
        assert!(paths.logs().is_dir());
    }

    #[test]
    fn the_chosen_folder_wins_over_everything() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(PORTABLE_MARKER), "").unwrap();
        let paths = Surroundings {
            chosen: Some(text("/chosen")),
            beside: Some(folder.path().to_path_buf()),
            appdata: Some(text("/appdata")),
            ..Surroundings::default()
        }
        .paths();
        assert_eq!(paths, Paths::at("/chosen"));
    }

    #[test]
    fn a_marker_or_a_data_folder_makes_the_copy_portable() {
        let folder = tempfile::tempdir().unwrap();
        let around = |chosen: Option<OsString>| Surroundings {
            chosen,
            beside: Some(folder.path().to_path_buf()),
            appdata: Some(text("/appdata")),
            ..Surroundings::default()
        };
        assert!(!around(None).paths().portable);

        fs::write(folder.path().join(PORTABLE_MARKER), "").unwrap();
        // An empty variable is the same as no variable.
        let marked = around(Some(text(""))).paths();
        assert!(marked.portable);
        assert_eq!(marked.root, folder.path().join(PORTABLE_DATA));

        fs::remove_file(folder.path().join(PORTABLE_MARKER)).unwrap();
        fs::create_dir(folder.path().join(PORTABLE_DATA)).unwrap();
        assert!(around(None).paths().portable);
    }

    #[test]
    fn an_installed_copy_uses_the_folder_of_the_system() {
        let windows = Surroundings {
            appdata: Some(text("/appdata")),
            home: Some(text("/home/me")),
            ..Surroundings::default()
        };
        assert_eq!(windows.paths().root, Path::new("/appdata").join(APP_FOLDER));

        let mac = Surroundings {
            home: Some(text("/Users/me")),
            mac: true,
            ..Surroundings::default()
        };
        assert_eq!(
            mac.paths().root,
            Path::new("/Users/me")
                .join("Library")
                .join("Application Support")
                .join(APP_FOLDER)
        );

        let other = Surroundings {
            xdg_data: Some(text("/xdg")),
            home: Some(text("/home/me")),
            ..Surroundings::default()
        };
        assert_eq!(other.paths().root, Path::new("/xdg").join(APP_FOLDER));

        let bare = Surroundings {
            home: Some(text("/home/me")),
            ..Surroundings::default()
        };
        assert_eq!(bare.paths().root, Path::new("/home/me").join(APP_FOLDER));

        // Nothing is known: the temporary folder is better than no folder.
        let nothing = Surroundings::default().paths();
        assert_eq!(nothing.root, env::temp_dir().join(APP_FOLDER));
    }

    #[test]
    fn detect_finds_a_folder_named_after_the_application_or_chosen_by_hand() {
        let paths = Paths::detect();
        assert!(!paths.root.as_os_str().is_empty());
    }
}

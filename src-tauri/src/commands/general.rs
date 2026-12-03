//! The application itself: what it is, its settings and shortcuts, updates,
//! its folders and its windows.

#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use clipit_capture::focus;
use clipit_core::{Error, Result};
use clipit_engine::Settings;

use super::CoreState;
use crate::app::AppInfo;
use crate::shell::hotkeys::{BindingStatus, Checked};
use crate::shell::window;
use crate::update::{self, UpdateStatus};

/// The release notes shipped with this version, in English and in Russian.
const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
const CHANGELOG_RU: &str = include_str!("../../../CHANGELOG.ru.md");

// Application and settings

#[tauri::command(async)]
pub fn app_info(core: CoreState<'_>) -> AppInfo {
    core.info()
}

#[tauri::command(async)]
pub fn app_quit(core: CoreState<'_>) {
    core.inner().quit();
}

#[tauri::command(async)]
pub fn settings_get(core: CoreState<'_>) -> Settings {
    core.engine.settings()
}

/// Stores new settings. `confirmed` says the user agreed to lose the kept
/// secrets the new settings do not allow; without it such a change comes
/// back as `secretsWillBeRemoved` with their number.
#[tauri::command(async)]
pub fn settings_set(
    core: CoreState<'_>,
    mut settings: Settings,
    confirmed: bool,
) -> Result<Settings> {
    // The window writes its own size. A settings form must not put the default back.
    let current = core.engine.settings();
    settings.window_remembered = current.window_remembered;
    settings.window_width = current.window_width;
    settings.window_height = current.window_height;
    settings.window_x = current.window_x;
    settings.window_y = current.window_y;
    settings.window_maximized = current.window_maximized;
    core.set_settings(settings, confirmed)
}

/// Every shortcut of the settings and whether the system gave it to ClipIt.
#[tauri::command(async)]
pub fn hotkeys_status(core: CoreState<'_>) -> Vec<BindingStatus> {
    core.hotkeys.status()
}

/// Tells whether a shortcut the user is choosing is free, belongs to
/// another program, or to another action of ClipIt.
#[tauri::command(async)]
pub fn hotkey_check(core: CoreState<'_>, keys: String) -> Result<Checked> {
    core.hotkeys.check(core.app(), &keys)
}

/// Whether ClipIt may press the paste shortcut in other programs.
#[tauri::command(async)]
pub fn paste_permission() -> bool {
    focus::can_paste()
}

/// Asks the system for the permission to paste into other programs: macOS
/// shows its own question once and opens the settings after that.
#[tauri::command(async)]
pub fn paste_permission_request() -> bool {
    focus::request_paste_permission();
    focus::can_paste()
}

/// The release notes in the language of the interface; every language
/// except Russian reads the English text.
#[tauri::command(async)]
pub fn changelog(core: CoreState<'_>) -> &'static str {
    if core.lang() == "ru" {
        CHANGELOG_RU
    } else {
        CHANGELOG
    }
}

// Updates

#[tauri::command(async)]
pub fn update_status(core: CoreState<'_>) -> UpdateStatus {
    core.updates.status()
}

/// Starts a check in the background; the progress arrives as `update:status` events.
#[tauri::command(async)]
pub fn update_check(core: CoreState<'_>) {
    update::check_now(core.inner());
}

/// The user agreed to the version found: it is downloaded and installed in
/// the background, with the progress in `update:status` events.
#[tauri::command(async)]
pub fn update_install(core: CoreState<'_>) -> Result<()> {
    update::install_now(core.inner())
}

// Folders of ClipIt in the file manager

/// The program that opens a folder: Explorer, Finder or the desktop opener.
fn open_command(folder: &Path) -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new("explorer.exe");
        // Explorer reads this argument by its own rules, so it is passed as written.
        command.raw_arg(format!("\"{}\"", explorer_path(folder)));
        command
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("open");
        command.arg(folder);
        command
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let mut command = Command::new("xdg-open");
        command.arg(folder);
        command
    }
}

/// The path as Explorer takes it. With a forward slash in it, Explorer does
/// not find the folder and opens the user's documents instead.
#[cfg(windows)]
fn explorer_path(folder: &Path) -> String {
    folder.display().to_string().trim().replace('/', "\\")
}

fn open_folder(folder: &Path) -> Result<()> {
    if !folder.is_dir() {
        return Err(Error::new("notFound").with("path", folder.display()));
    }
    open_command(folder)
        .spawn()
        .map(|_| ())
        .map_err(|error| Error::from(error).with("path", folder.display()))
}

/// Opens the folder with the data of ClipIt.
#[tauri::command(async)]
pub fn reveal_data(core: CoreState<'_>) -> Result<()> {
    open_folder(&core.paths().root)
}

/// Opens the folder with the log files.
#[tauri::command(async)]
pub fn reveal_logs(core: CoreState<'_>) -> Result<()> {
    open_folder(&core.paths().logs())
}

// Windows

#[tauri::command(async)]
pub fn overlay_hide(core: CoreState<'_>) {
    window::hide_overlay(core.app());
}

/// Brings the main window to the front, with this entry shown in it when
/// one is named; the overlay gives way to it.
#[tauri::command(async)]
pub fn main_show(core: CoreState<'_>, entry: Option<i64>) {
    if let Some(entry) = entry {
        core.open_entry(entry);
    } else {
        window::hide_overlay(core.app());
        window::show_main(core.app());
    }
}

/// The entry the main window was asked to show, handed over once.
#[tauri::command(async)]
pub fn entry_pending(core: CoreState<'_>) -> Option<i64> {
    core.take_pending_entry()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn explorer_gets_a_path_with_backslashes_only() {
        assert_eq!(
            explorer_path(Path::new(r"D:\Programs\ClipIt/data")),
            r"D:\Programs\ClipIt\data"
        );
    }

    #[test]
    fn a_folder_that_is_not_there_is_not_opened() {
        let error = open_folder(Path::new(r"Z:\no\such\folder")).unwrap_err();
        assert_eq!(error.code, "notFound");
    }
}

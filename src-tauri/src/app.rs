//! The application core of the window mode: owns the engine and everything
//! that lives outside the web view.
//!
//! Locks of this module are never held across a call that waits for the main
//! thread (windows, tray): the main thread may be waiting for the same lock
//! in a tray handler.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Window, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
#[cfg(windows)]
use windows::Win32::Globalization::GetUserDefaultUILanguage;

use clipit_core::{Error, Result};
use clipit_engine::{Engine, Paths, Settings};

use crate::shell::text::known_language;
use crate::shell::{menu, tray, window};
use crate::update::{self, Tracker};

/// Passed by the autostart entry: start in the tray, without the window.
pub const AUTOSTART_FLAG: &str = "--autostart";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub portable: bool,
    /// The copy was put in place by the installer and can update itself.
    pub installed: bool,
    /// The operating system: `windows`, `macos` or `linux`.
    pub platform: &'static str,
    pub system_language: String,
    /// Language of the interface: the setting, or the system language.
    pub language: String,
}

pub struct Core {
    app: AppHandle,
    pub engine: Arc<Engine>,
    pub updates: Tracker,
    quitting: AtomicBool,
}

pub fn with_core(app: &AppHandle, action: impl FnOnce(&Arc<Core>)) {
    if let Some(core) = app.try_state::<Arc<Core>>() {
        action(core.inner());
    }
}

/// A dictionary code, English when ClipIt has no dictionary for this one.
fn dictionary(code: &str) -> &'static str {
    match code {
        "zh" => "zh",
        "de" => "de",
        "es" => "es",
        "fr" => "fr",
        "ja" => "ja",
        "ko" => "ko",
        "pl" => "pl",
        "pt" => "pt",
        "ru" => "ru",
        "tr" => "tr",
        _ => "en",
    }
}

/// Language of the system interface when ClipIt has a dictionary for it,
/// English for any other.
#[cfg(windows)]
pub fn system_language() -> &'static str {
    const PRIMARY_LANGUAGE_MASK: u16 = 0x3FF;
    // SAFETY: no preconditions.
    let language = unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE_MASK;
    // Primary language ids from WinNls.h.
    let code = match language {
        0x04 => "zh",
        0x07 => "de",
        0x0A => "es",
        0x0C => "fr",
        0x11 => "ja",
        0x12 => "ko",
        0x15 => "pl",
        0x16 => "pt",
        0x19 => "ru",
        0x1F => "tr",
        _ => "en",
    };
    dictionary(code)
}

/// Language of the system interface when ClipIt has a dictionary for it,
/// English for any other. `LANG` looks like `ru_RU.UTF-8`.
#[cfg(not(windows))]
pub fn system_language() -> &'static str {
    let raw = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let code = raw.split(['_', '.', '@']).next().unwrap_or("en");
    dictionary(code)
}

impl Core {
    /// Builds the core and puts it into the app state. Called once, from `setup`.
    pub fn create(app: &AppHandle, engine: Arc<Engine>) -> Arc<Core> {
        let core = Arc::new(Core {
            app: app.clone(),
            engine,
            updates: Tracker::new(),
            quitting: AtomicBool::new(false),
        });
        app.manage(Arc::clone(&core));
        core
    }

    pub fn app(&self) -> &AppHandle {
        &self.app
    }

    pub fn paths(&self) -> &Paths {
        &self.engine.paths
    }

    pub fn lang(&self) -> String {
        let language = self.engine.settings().language;
        if known_language(&language) {
            language
        } else {
            system_language().to_owned()
        }
    }

    pub fn info(&self) -> AppInfo {
        AppInfo {
            version: self.app.package_info().version.to_string(),
            data_dir: self.paths().root.display().to_string(),
            portable: self.paths().portable,
            installed: update::installed_copy(),
            platform: std::env::consts::OS,
            system_language: system_language().to_owned(),
            language: self.lang(),
        }
    }

    /// Checks, applies and stores new settings. Returns what was stored.
    pub fn set_settings(&self, mut new: Settings) -> Result<Settings> {
        let old = self.engine.settings();
        let language = new.language.trim().to_owned();
        new.language = if language.is_empty() || known_language(&language) {
            language
        } else {
            old.language.clone()
        };
        if new.autostart != old.autostart {
            let manager = self.app.autolaunch();
            let changed = if new.autostart {
                manager.enable()
            } else {
                manager.disable()
            };
            changed.map_err(|error| Error::new("autostartFailed").detail(error))?;
        }
        let saved = self.engine.set_settings(new)?;
        if saved.language != old.language {
            self.refresh_tray();
        }
        let _ = self.app.emit("settings:changed", &saved);
        Ok(saved)
    }

    /// Shows the menus outside the window in the language of the interface.
    pub fn refresh_tray(&self) {
        tray::set_menu(&self.app, self.lang());
        if cfg!(target_os = "macos") {
            menu::set(&self.app, self.lang());
        }
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// Ends the process. The work goes to another thread: the caller may be a
    /// handler of the main thread, which the exit itself needs.
    pub fn quit(self: &Arc<Self>) {
        if self.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        let core = Arc::clone(self);
        thread::spawn(move || core.app.exit(0));
    }
}

/// Creates the core and the tray icon, and shows the main window unless
/// started by the autostart entry.
pub fn setup(
    app: &AppHandle,
    engine: Arc<Engine>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let core = Core::create(app, engine);
    tracing::info!(version = %app.package_info().version, "ClipIt started");
    tray::create(app, &core.lang(), tray_menu)?;
    if cfg!(target_os = "macos") {
        menu::set(app, core.lang());
    }
    if !std::env::args().any(|argument| argument == AUTOSTART_FLAG)
        && !core.engine.settings().start_minimized
    {
        window::show_main(app);
    }
    update::check_at_startup(&core);
    Ok(())
}

/// A second copy was started: the running one comes to the front.
pub fn second_instance(app: &AppHandle, arguments: &[String]) {
    if arguments.iter().any(|argument| argument == AUTOSTART_FLAG) {
        return;
    }
    window::show_main(app);
}

/// What only macOS sends: a click on the icon in the Dock while the window
/// is closed.
#[cfg(target_os = "macos")]
pub fn mac_event(app: &AppHandle, event: &tauri::RunEvent) {
    if let tauri::RunEvent::Reopen { .. } = event {
        window::show_main(app);
    }
}

/// An item of the tray menu, or of the menu bar of macOS, was chosen. Runs
/// on the main thread.
fn tray_menu(app: &AppHandle, id: &str) {
    with_core(app, |core| {
        if id == tray::OPEN {
            window::show_main(app);
        } else if id == tray::QUIT {
            if let Some(window) = app.get_webview_window(window::MAIN) {
                window::remember(&window, true);
            }
            core.quit();
        }
    });
}

/// Closing the main window lets it go: ClipIt stays in the tray and the web
/// view gives its memory back. With that setting off, closing quits. A resize
/// is remembered for the next time the window opens.
pub fn window_event(closing: &Window, event: &WindowEvent) {
    if closing.label() != window::MAIN {
        return;
    }
    let app = closing.app_handle();
    match event {
        WindowEvent::CloseRequested { .. } => {
            if let Some(window) = app.get_webview_window(window::MAIN) {
                window::remember(&window, true);
            }
            with_core(app, |core| {
                if !core.engine.settings().close_to_tray {
                    core.quit();
                }
            });
        }
        WindowEvent::Resized(_)
        | WindowEvent::Moved(_)
        | WindowEvent::ScaleFactorChanged { .. } => {
            if let Some(window) = app.get_webview_window(window::MAIN) {
                window::remember(&window, false);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_language_is_one_clipit_has_a_dictionary_for() {
        assert!(known_language(system_language()));
        assert_eq!(dictionary("ru"), "ru");
        assert_eq!(dictionary("xx"), "en");
    }
}

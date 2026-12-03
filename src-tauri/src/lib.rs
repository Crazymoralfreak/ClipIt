//! ClipIt: a clipboard manager for Windows and macOS.
//!
//! One program has two faces. Started without a command it lives in the tray
//! and shows its window. Started with a command (`paths`, `version`, ...) it
//! works in the terminal and exits: the same engine without the interface.

pub mod app;
pub mod commands;
pub mod console;
pub mod links;
pub mod protocol;
pub mod shell;
pub mod update;

use std::sync::Arc;

use tauri::RunEvent;
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::ShortcutState;

use clipit_engine::{logging, Engine, Paths};

use crate::commands::{files, general, history, library};

/// Exit code of a start that failed before anything could run.
const EXIT_FAILED: i32 = 1;

/// Runs a command of the command line and returns its exit code.
fn run_console(arguments: &[String]) -> i32 {
    let attached = console::attach();
    let code = match Engine::open(Paths::detect()) {
        Ok(engine) => {
            let _log = logging::init(&engine.paths.logs(), false);
            clipit_cli::run(arguments, &engine)
        }
        Err(error) => {
            eprintln!("error: {error}");
            EXIT_FAILED
        }
    };
    if attached {
        // The terminal has already printed its prompt: leave it a clean line.
        println!();
    }
    code
}

fn run_window() -> i32 {
    let engine = match Engine::open(Paths::detect()) {
        Ok(engine) => Arc::new(engine),
        Err(error) => {
            eprintln!("error: {error}");
            return EXIT_FAILED;
        }
    };
    let _log = logging::init(&engine.paths.logs(), false);
    let built = tauri::Builder::default()
        // Has to be the first plugin: a second copy hands over to the running one and exits.
        .plugin(tauri_plugin_single_instance::init(
            |handle, arguments, _cwd| {
                app::second_instance(handle, &arguments);
            },
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|handle, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        shell::hotkeys::pressed(handle, shortcut);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![app::AUTOSTART_FLAG]),
        ))
        .plugin(tauri_plugin_notification::init())
        // Only the core talks to the updater: the web view gets no permission for it.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol(
            protocol::SCHEME,
            |context, request, responder| {
                protocol::handle(context.app_handle(), &request, responder);
            },
        )
        .setup(move |setup| app::setup(setup.handle(), engine))
        .on_window_event(app::window_event)
        .invoke_handler(tauri::generate_handler![
            general::app_info,
            general::app_quit,
            general::settings_get,
            general::settings_set,
            general::hotkeys_status,
            general::hotkey_check,
            general::paste_permission,
            general::paste_permission_request,
            general::changelog,
            general::update_status,
            general::update_check,
            general::update_install,
            general::reveal_data,
            general::reveal_logs,
            general::overlay_hide,
            general::main_show,
            general::entry_pending,
            history::history_page,
            history::history_count,
            history::history_clear,
            history::clipboard_clear,
            history::entry_get,
            history::entry_highlight,
            history::entry_delete,
            history::entry_pin,
            history::entry_set_tags,
            history::entry_copy,
            history::entry_paste,
            history::entry_transformed,
            history::entry_ocr,
            history::entry_qr_texts,
            history::entry_drag,
            history::steps_try,
            history::text_copy,
            history::windows_list,
            history::tags_list,
            history::tag_rename,
            history::tag_delete,
            history::incognito_set,
            history::batch_toggle,
            history::batch_state,
            history::journal_list,
            history::journal_clear,
            library::snippets_list,
            library::snippet_save,
            library::snippet_delete,
            library::snippet_variables,
            library::snippet_render,
            library::snippet_copy,
            library::snippet_paste,
            library::scripts_list,
            library::script_save,
            library::script_delete,
            library::script_try,
            library::actions_list,
            library::action_save,
            library::action_delete,
            files::history_export,
            files::history_import,
            files::snippets_export,
            files::snippets_import,
        ])
        .build(tauri::generate_context!());
    match built {
        Ok(built) => {
            // Closing the last window is not a reason to quit: ClipIt lives in the tray.
            built.run(|handle, event| {
                #[cfg(target_os = "macos")]
                app::mac_event(handle, &event);
                #[cfg(not(target_os = "macos"))]
                let _ = handle;
                if let RunEvent::ExitRequested {
                    api, code: None, ..
                } = event
                {
                    api.prevent_exit();
                }
            });
            0
        }
        Err(error) => {
            tracing::error!("ClipIt could not start: {error}");
            EXIT_FAILED
        }
    }
}

/// Starts ClipIt in the mode its arguments ask for and returns the exit code.
pub fn run() -> i32 {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments
        .get(1)
        .is_some_and(|first| clipit_cli::is_command(first))
    {
        run_console(&arguments)
    } else {
        run_window()
    }
}

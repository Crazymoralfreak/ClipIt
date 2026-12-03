//! Commands of the interface, mirrored by `src/api/index.ts`. They all run on
//! the worker pool, so the main thread stays free for windows and the tray.
//!
//! - [`general`]: the application, its settings, shortcuts, updates and windows;
//! - [`history`]: the entries and what is done with them;
//! - [`library`]: snippets, scripts and action chains;
//! - [`files`]: export and import through the file dialogs of the system.

pub mod files;
pub mod general;
pub mod history;
pub mod library;

use std::sync::Arc;

use tauri::State;

use crate::app::Core;

pub type CoreState<'a> = State<'a, Arc<Core>>;

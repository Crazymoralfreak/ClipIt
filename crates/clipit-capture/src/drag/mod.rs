//! Dragging an entry out of a window of ClipIt into another program.
//!
//! The drag is the one of the system, so every program that takes a drop
//! takes this one: files arrive as files, a text as text.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as imp;
#[cfg(windows)]
use windows as imp;

use std::path::PathBuf;

use clipit_core::Result;

/// What is dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dragged {
    /// Files and folders, by their full paths. Those that are gone are left out.
    Files(Vec<PathBuf>),
    Text(String),
}

/// Starts a drag out of the window of ClipIt the pointer is over.
///
/// Has to be called on the main thread while the mouse button that began
/// the drag is still held. On Windows the call returns when the drag has
/// ended, on macOS as soon as it has begun.
pub fn start(what: Dragged) -> Result<()> {
    imp::start(what)
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use clipit_core::{Error, Result};

    use super::Dragged;

    pub fn start(_what: Dragged) -> Result<()> {
        Err(Error::new("dragUnsupported"))
    }
}

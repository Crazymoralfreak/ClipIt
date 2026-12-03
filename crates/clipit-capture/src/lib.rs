//! Clipboard watching, reading and writing, and the paste keystroke.
//!
//! Platform backends live behind [`Clipboard`]. Tests and the engine use a
//! mock or the system backend without caring which one it is.

#[cfg(any(target_os = "macos", test))]
mod concealed;
pub mod drag;
pub mod focus;
mod mock;
#[cfg(any(target_os = "macos", test))]
mod poll;
mod raw;
pub mod spotlight;
pub mod vision;

#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
mod macos;

pub use crate::mock::{MockClipboard, Written};
pub use crate::raw::{ImageFormat, RawClip, RawImage, RawKind};

use std::sync::mpsc::{Receiver, SyncSender, TrySendError};

use clipit_core::Result;

/// How many captures may wait for the engine. A program that floods the
/// clipboard faster than that loses the newest ones, not the memory of ClipIt.
pub const QUEUE: usize = 64;

/// Something that can watch the system clipboard and read what is there.
///
/// What ClipIt writes itself is never reported to the watchers: an entry
/// pasted from the history must not come back as a new capture.
pub trait Clipboard: Send + Sync {
    /// Starts watching. New captures are sent on the returned channel, which
    /// holds at most [`QUEUE`] of them.
    fn watch(&self) -> Result<Receiver<RawClip>>;

    /// Reads the current clipboard contents once.
    fn read(&self) -> Result<Option<RawClip>>;

    /// Writes text into the clipboard.
    fn write_text(&self, text: &str) -> Result<()>;

    /// Writes text together with its formatted forms: `html` is the fragment
    /// itself, without the header a system adds; `rtf` is a whole RTF
    /// document. An empty form is left out.
    fn write_rich(&self, text: &str, html: &str, rtf: &str) -> Result<()>;

    /// Writes text that is a secret: other clipboard managers and the
    /// history of the system are asked not to keep it.
    fn write_secret(&self, text: &str) -> Result<()>;

    /// Writes a picture: the PNG file for programs that take it, and the same
    /// picture as a bitmap without a file header for every other program.
    fn write_image(&self, png: &[u8], dib: &[u8]) -> Result<()>;

    /// Writes a list of files, as a file manager does on "Copy".
    fn write_files(&self, files: &[String]) -> Result<()>;

    /// Empties the system clipboard.
    fn clear(&self) -> Result<()>;

    /// Empties the clipboard history the system keeps itself (Win+V on
    /// Windows). Does nothing where the system keeps none.
    fn clear_system_history(&self) -> Result<()>;
}

/// Hands a capture to every watcher. A watcher that is gone is forgotten; a
/// watcher that does not keep up misses this capture and stays.
pub(crate) fn deliver(listeners: &mut Vec<SyncSender<RawClip>>, clip: &RawClip) {
    listeners.retain(|listener| match listener.try_send(clip.clone()) {
        Ok(()) => true,
        Err(TrySendError::Full(_)) => {
            tracing::warn!("a clipboard capture was dropped: the queue is full");
            true
        }
        Err(TrySendError::Disconnected(_)) => false,
    });
}

/// The clipboard of this operating system.
pub fn system() -> Result<Box<dyn Clipboard>> {
    #[cfg(windows)]
    {
        Ok(Box::new(windows::WindowsClipboard::new()?))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::MacClipboard::new()?))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Ok(Box::new(MockClipboard::new()))
    }
}

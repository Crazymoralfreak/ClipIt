//! The clipboard of the system, opened when a command first needs it: most
//! commands work on the history alone and should not touch the clipboard.

use std::sync::mpsc::Receiver;
use std::sync::OnceLock;

use clipit_capture::{Clipboard, RawClip};
use clipit_core::Result;

#[derive(Default)]
pub struct SystemClipboard {
    opened: OnceLock<Result<Box<dyn Clipboard>>>,
}

impl SystemClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    fn system(&self) -> Result<&dyn Clipboard> {
        match self.opened.get_or_init(clipit_capture::system) {
            Ok(clipboard) => Ok(clipboard.as_ref()),
            Err(error) => Err(error.clone()),
        }
    }
}

impl Clipboard for SystemClipboard {
    fn watch(&self) -> Result<Receiver<RawClip>> {
        self.system()?.watch()
    }

    fn read(&self) -> Result<Option<RawClip>> {
        self.system()?.read()
    }

    fn write_text(&self, text: &str) -> Result<()> {
        self.system()?.write_text(text)
    }

    fn write_rich(&self, text: &str, html: &str, rtf: &str) -> Result<()> {
        self.system()?.write_rich(text, html, rtf)
    }

    fn write_secret(&self, text: &str) -> Result<()> {
        self.system()?.write_secret(text)
    }

    fn write_image(&self, png: &[u8], dib: &[u8]) -> Result<()> {
        self.system()?.write_image(png, dib)
    }

    fn write_files(&self, files: &[String]) -> Result<()> {
        self.system()?.write_files(files)
    }

    fn clear(&self) -> Result<()> {
        self.system()?.clear()
    }

    fn clear_system_history(&self) -> Result<()> {
        self.system()?.clear_system_history()
    }
}

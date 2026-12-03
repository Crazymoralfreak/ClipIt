//! In-memory clipboard for tests of the engine pipeline.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Mutex, MutexGuard, PoisonError};

use clipit_core::Result;

use crate::raw::RawClip;
use crate::{Clipboard, QUEUE};

/// What ClipIt itself put on the fake clipboard last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    Text(String),
    Rich {
        text: String,
        html: String,
        rtf: String,
    },
    Secret(String),
    Image {
        png: Vec<u8>,
        dib: Vec<u8>,
    },
    Files(Vec<String>),
}

/// Thread-safe fake clipboard. Pushing with [`MockClipboard::push`] notifies watchers.
pub struct MockClipboard {
    current: Mutex<Option<RawClip>>,
    written: Mutex<Option<Written>>,
    listeners: Mutex<Vec<SyncSender<RawClip>>>,
    sequence: AtomicU64,
    app: Mutex<String>,
    system_history_cleared: AtomicU64,
}

impl MockClipboard {
    pub fn new() -> Self {
        Self {
            current: Mutex::new(None),
            written: Mutex::new(None),
            listeners: Mutex::new(Vec::new()),
            sequence: AtomicU64::new(1),
            app: Mutex::new(String::new()),
            system_history_cleared: AtomicU64::new(0),
        }
    }

    /// How many times the history of the system was asked to be emptied.
    pub fn system_history_cleared(&self) -> u64 {
        self.system_history_cleared.load(Ordering::SeqCst)
    }

    /// The program the next pushed clips come from.
    pub fn set_app(&self, name: impl Into<String>) {
        *lock(&self.app) = name.into();
    }

    /// Puts a clip on the fake clipboard, as another program would, and notifies watchers.
    pub fn push(&self, mut clip: RawClip) {
        clip.sequence = self.sequence.fetch_add(1, Ordering::SeqCst);
        if clip.source_app.is_empty() {
            clip.source_app.clone_from(&lock(&self.app));
        }
        *lock(&self.written) = None;
        *lock(&self.current) = Some(clip.clone());
        crate::deliver(&mut lock(&self.listeners), &clip);
    }

    /// How many watchers are listening.
    pub fn listeners(&self) -> usize {
        lock(&self.listeners).len()
    }

    /// Ends every watch, as the system does when the program is closing.
    pub fn close(&self) {
        lock(&self.listeners).clear();
    }

    /// What ClipIt wrote last, until another program replaced it.
    pub fn written(&self) -> Option<Written> {
        lock(&self.written).clone()
    }

    /// Own writes replace the content and reach no watcher.
    fn write(&self, written: Written) {
        *lock(&self.current) = None;
        *lock(&self.written) = Some(written);
    }
}

impl Default for MockClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Clipboard for MockClipboard {
    fn watch(&self) -> Result<Receiver<RawClip>> {
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        lock(&self.listeners).push(tx);
        Ok(rx)
    }

    fn read(&self) -> Result<Option<RawClip>> {
        Ok(lock(&self.current).clone())
    }

    fn write_text(&self, text: &str) -> Result<()> {
        self.write(Written::Text(text.to_owned()));
        Ok(())
    }

    fn write_rich(&self, text: &str, html: &str, rtf: &str) -> Result<()> {
        self.write(Written::Rich {
            text: text.to_owned(),
            html: html.to_owned(),
            rtf: rtf.to_owned(),
        });
        Ok(())
    }

    fn write_secret(&self, text: &str) -> Result<()> {
        self.write(Written::Secret(text.to_owned()));
        Ok(())
    }

    fn write_image(&self, png: &[u8], dib: &[u8]) -> Result<()> {
        self.write(Written::Image {
            png: png.to_vec(),
            dib: dib.to_vec(),
        });
        Ok(())
    }

    fn write_files(&self, files: &[String]) -> Result<()> {
        self.write(Written::Files(files.to_vec()));
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        *lock(&self.current) = None;
        *lock(&self.written) = None;
        Ok(())
    }

    fn clear_system_history(&self) -> Result<()> {
        self.system_history_cleared.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_writes_reach_no_watcher() {
        let clipboard = MockClipboard::new();
        let captures = clipboard.watch().unwrap();
        clipboard.write_text("pasted from the history").unwrap();
        assert!(captures.try_recv().is_err());
        assert_eq!(
            clipboard.written(),
            Some(Written::Text(String::from("pasted from the history")))
        );
    }

    #[test]
    fn a_clip_of_another_program_reaches_the_watchers_with_its_name() {
        let clipboard = MockClipboard::new();
        clipboard.set_app("notepad.exe");
        let captures = clipboard.watch().unwrap();
        clipboard.push(RawClip::text("copied"));
        let clip = captures.try_recv().unwrap();
        assert_eq!(clip.text, "copied");
        assert_eq!(clip.source_app, "notepad.exe");
        assert_eq!(clipboard.written(), None);
    }
}

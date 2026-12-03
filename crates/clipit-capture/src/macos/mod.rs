//! macOS clipboard backend: the general pasteboard of AppKit.
//!
//! macOS sends no notice when the clipboard changes, so a thread asks for
//! its change counter, more seldom while nothing happens (see
//! [`crate::poll`]). What ClipIt writes itself is told apart by the counter
//! it left behind, and what a program marks as not to be kept comes out
//! with `excluded` set (see [`crate::concealed`]).

pub(crate) mod spotlight;
pub(crate) mod vision;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;

use clipit_core::{Error, Result};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSPasteboardType,
    NSPasteboardTypeFileURL, NSPasteboardTypeHTML, NSPasteboardTypePNG, NSPasteboardTypeRTF,
    NSPasteboardTypeString, NSPasteboardTypeTIFF, NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString, NSURL};

use crate::concealed::{asked_to_ignore, CONCEALED};
use crate::focus::macos::front_app_name;
use crate::poll::Backoff;
use crate::raw::{ImageFormat, RawClip, RawImage, RawKind};
use crate::{deliver, Clipboard, QUEUE};

/// What the watching thread and the writers share.
struct Shared {
    listeners: Mutex<Vec<SyncSender<RawClip>>>,
    /// The change counter the last write of ClipIt left behind. A writer
    /// holds the lock from its first call to the pasteboard to the last,
    /// so the watcher never sees half a write.
    own: Mutex<isize>,
    watching: AtomicBool,
}

pub struct MacClipboard {
    shared: Arc<Shared>,
}

impl MacClipboard {
    // The other systems can fail here, and the caller treats all alike.
    #[allow(clippy::unnecessary_wraps)]
    pub fn new() -> Result<Self> {
        Ok(Self {
            shared: Arc::new(Shared {
                listeners: Mutex::new(Vec::new()),
                // The counter of the pasteboard never goes below zero.
                own: Mutex::new(-1),
                watching: AtomicBool::new(false),
            }),
        })
    }

    /// Replaces what is on the pasteboard with what `fill` puts there.
    fn write(&self, fill: impl FnOnce(&NSPasteboard) -> bool) -> Result<()> {
        autoreleasepool(|_| {
            let mut own = lock(&self.shared.own);
            let pasteboard = NSPasteboard::generalPasteboard();
            pasteboard.clearContents();
            let taken = fill(&pasteboard);
            *own = pasteboard.changeCount();
            if taken {
                Ok(())
            } else {
                Err(Error::new("io").detail("the pasteboard did not take the content"))
            }
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn string_type() -> &'static NSPasteboardType {
    // SAFETY: a constant of AppKit, set when the framework is loaded.
    unsafe { NSPasteboardTypeString }
}

fn html_type() -> &'static NSPasteboardType {
    // SAFETY: a constant of AppKit, set when the framework is loaded.
    unsafe { NSPasteboardTypeHTML }
}

fn rtf_type() -> &'static NSPasteboardType {
    // SAFETY: a constant of AppKit, set when the framework is loaded.
    unsafe { NSPasteboardTypeRTF }
}

fn png_type() -> &'static NSPasteboardType {
    // SAFETY: a constant of AppKit, set when the framework is loaded.
    unsafe { NSPasteboardTypePNG }
}

fn tiff_type() -> &'static NSPasteboardType {
    // SAFETY: a constant of AppKit, set when the framework is loaded.
    unsafe { NSPasteboardTypeTIFF }
}

fn file_url_type() -> &'static NSPasteboardType {
    // SAFETY: a constant of AppKit, set when the framework is loaded.
    unsafe { NSPasteboardTypeFileURL }
}

/// The same picture in another file format, as AppKit writes it.
fn converted(picture: &NSData, format: NSBitmapImageFileType) -> Option<Retained<NSData>> {
    let bitmap = NSBitmapImageRep::imageRepWithData(picture)?;
    // SAFETY: an empty dictionary of properties holds no value of a wrong type.
    unsafe { bitmap.representationUsingType_properties(format, &NSDictionary::new()) }
}

fn text_of(pasteboard: &NSPasteboard, kind: &NSPasteboardType) -> String {
    pasteboard
        .stringForType(kind)
        .map_or_default(|text| text.to_string())
}

/// The files on the pasteboard: every item that is the address of a file.
fn file_paths(pasteboard: &NSPasteboard) -> Vec<String> {
    let Some(items) = pasteboard.pasteboardItems() else {
        return Vec::new();
    };
    items
        .to_vec()
        .iter()
        .filter_map(|item| item.stringForType(file_url_type()))
        .filter_map(|address| NSURL::URLWithString(&address))
        .filter(|address| address.isFileURL())
        .filter_map(|address| address.path())
        .map(|path| path.to_string())
        .collect()
}

/// The picture on the pasteboard as a PNG file. Most programs offer TIFF,
/// which AppKit writes over as PNG.
fn read_image(pasteboard: &NSPasteboard) -> Option<RawImage> {
    let png = if let Some(png) = pasteboard.dataForType(png_type()) {
        png
    } else {
        let tiff = pasteboard.dataForType(tiff_type())?;
        converted(&tiff, NSBitmapImageFileType::PNG)?
    };
    Some(RawImage {
        format: ImageFormat::Png,
        bytes: png.to_vec(),
    })
}

/// What is on the pasteboard now. `None` for nothing ClipIt can keep.
fn read_pasteboard(pasteboard: &NSPasteboard, sequence: isize) -> Option<RawClip> {
    let types: Vec<String> = pasteboard
        .types()
        .map_or_default(|types| types.to_vec().iter().map(ToString::to_string).collect());
    let files = file_paths(pasteboard);
    let text = text_of(pasteboard, string_type());
    let html = text_of(pasteboard, html_type());
    // RTF is written in seven-bit characters: every byte is a character.
    let rtf = pasteboard
        .dataForType(rtf_type())
        .map_or_default(|document| String::from_utf8_lossy(&document.to_vec()).into_owned());

    // A table editor offers a picture of the cells next to their text, and
    // Finder a picture of the file: the text and the files are the content.
    let mut image = None;
    let kind = if !files.is_empty() {
        RawKind::Files
    } else if !text.is_empty() {
        if !html.is_empty() {
            RawKind::Html
        } else if !rtf.is_empty() {
            RawKind::Rtf
        } else {
            RawKind::Text
        }
    } else {
        image = read_image(pasteboard);
        if image.is_some() {
            RawKind::Image
        } else if !html.is_empty() {
            RawKind::Html
        } else if !rtf.is_empty() {
            RawKind::Rtf
        } else {
            return None;
        }
    };

    Some(RawClip {
        kind,
        // Finder puts the name of a copied file there as text; the files say more.
        text: if kind == RawKind::Files {
            String::new()
        } else {
            text
        },
        html,
        rtf,
        files,
        image,
        // The pasteboard does not say who wrote: the program in front is
        // where the user copied.
        source_app: front_app_name(),
        excluded: asked_to_ignore(&types),
        sequence: u64::try_from(sequence).unwrap_or_default(),
    })
}

/// Asks the pasteboard for its change counter until the clipboard is dropped.
fn watch(shared: &Weak<Shared>) {
    let mut seen = autoreleasepool(|_| NSPasteboard::generalPasteboard().changeCount());
    let mut backoff = Backoff::new();
    loop {
        thread::sleep(backoff.pause());
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let changed = autoreleasepool(|_| {
            // A write of ClipIt in progress is waited for.
            let own = *lock(&shared.own);
            let pasteboard = NSPasteboard::generalPasteboard();
            let count = pasteboard.changeCount();
            if count == seen {
                return false;
            }
            seen = count;
            if count != own {
                if let Some(clip) = read_pasteboard(&pasteboard, count) {
                    deliver(&mut lock(&shared.listeners), &clip);
                }
            }
            true
        });
        if changed {
            backoff.changed();
        } else {
            backoff.unchanged();
        }
    }
}

impl Clipboard for MacClipboard {
    fn watch(&self) -> Result<Receiver<RawClip>> {
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        lock(&self.shared.listeners).push(tx);
        if !self.shared.watching.swap(true, Ordering::SeqCst) {
            let shared = Arc::downgrade(&self.shared);
            let started = thread::Builder::new()
                .name(String::from("clipit-pasteboard"))
                .spawn(move || watch(&shared));
            if let Err(error) = started {
                self.shared.watching.store(false, Ordering::SeqCst);
                return Err(Error::new("io").detail(error));
            }
        }
        Ok(rx)
    }

    fn read(&self) -> Result<Option<RawClip>> {
        Ok(autoreleasepool(|_| {
            let pasteboard = NSPasteboard::generalPasteboard();
            read_pasteboard(&pasteboard, pasteboard.changeCount())
        }))
    }

    fn write_text(&self, text: &str) -> Result<()> {
        self.write(|pasteboard| {
            pasteboard.setString_forType(&NSString::from_str(text), string_type())
        })
    }

    fn write_rich(&self, text: &str, html: &str, rtf: &str) -> Result<()> {
        self.write(|pasteboard| {
            let mut taken = pasteboard.setString_forType(&NSString::from_str(text), string_type());
            if !html.is_empty() {
                taken &= pasteboard.setString_forType(&NSString::from_str(html), html_type());
            }
            if !rtf.is_empty() {
                taken &= pasteboard
                    .setData_forType(Some(&NSData::with_bytes(rtf.as_bytes())), rtf_type());
            }
            taken
        })
    }

    fn write_secret(&self, text: &str) -> Result<()> {
        self.write(|pasteboard| {
            // The mark other clipboard managers look for; its value is not read.
            pasteboard.setString_forType(&NSString::from_str(text), string_type())
                && pasteboard
                    .setString_forType(&NSString::from_str(""), &NSString::from_str(CONCEALED))
        })
    }

    fn write_image(&self, png: &[u8], _dib: &[u8]) -> Result<()> {
        self.write(|pasteboard| {
            let picture = NSData::with_bytes(png);
            let taken = pasteboard.setData_forType(Some(&picture), png_type());
            // Older programs take a picture only as TIFF. A picture AppKit
            // cannot write over still goes out as PNG.
            if let Some(tiff) = converted(&picture, NSBitmapImageFileType::TIFF) {
                pasteboard.setData_forType(Some(&tiff), tiff_type());
            }
            taken
        })
    }

    fn write_files(&self, files: &[String]) -> Result<()> {
        self.write(|pasteboard| {
            let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = files
                .iter()
                .filter_map(|path| {
                    NSURL::fileURLWithPath(&NSString::from_str(path)).absoluteString()
                })
                .map(|address| {
                    let item = NSPasteboardItem::new();
                    item.setString_forType(&address, file_url_type());
                    ProtocolObject::from_retained(item)
                })
                .collect();
            !items.is_empty() && pasteboard.writeObjects(&NSArray::from_retained_slice(&items))
        })
    }

    fn clear(&self) -> Result<()> {
        self.write(|_| true)
    }

    fn clear_system_history(&self) -> Result<()> {
        // macOS keeps no history of the clipboard.
        Ok(())
    }
}

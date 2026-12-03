//! macOS: a dragging session of AppKit.

use clipit_core::{Error, Result};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType, NSPasteboardWriting,
};
use objc2_foundation::{NSMutableArray, NSPoint, NSRect, NSSize, NSString, NSURL};

use super::Dragged;

/// The side of the picture that follows the pointer, in points.
const ICON: f64 = 32.0;

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and the class
    // holds no state of its own.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClipItDragSource"]
    struct Source;

    unsafe impl NSObjectProtocol for Source {}

    unsafe impl NSDraggingSource for Source {
        /// An entry is copied into the other program; it stays in the history.
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(
            &self,
            _session: &NSDraggingSession,
            _context: NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy
        }
    }
);

impl Source {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: the initializer of `NSObject` takes no arguments and
        // returns the object it was sent to.
        unsafe { msg_send![super(this), init] }
    }
}

fn failed(reason: &str) -> Error {
    Error::new("dragFailed").detail(reason)
}

/// What the other program reads: the addresses of the files, or the text.
fn writers(what: Dragged) -> Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
    match what {
        Dragged::Files(files) => files
            .iter()
            .filter(|file| file.exists())
            .map(|file| {
                let address = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
                ProtocolObject::from_retained(address)
            })
            .collect(),
        Dragged::Text(text) if text.is_empty() => Vec::new(),
        Dragged::Text(text) => vec![ProtocolObject::from_retained(NSString::from_str(&text))],
    }
}

pub fn start(what: Dragged) -> Result<()> {
    let mtm = MainThreadMarker::new().ok_or_else(|| failed("not on the main thread"))?;
    let app = NSApplication::sharedApplication(mtm);
    // The window the user is dragging in has the keyboard: a press made it so.
    let window = app
        .keyWindow()
        .or_else(|| app.mainWindow())
        .ok_or_else(|| failed("no window"))?;
    let view = window.contentView().ok_or_else(|| failed("no view"))?;
    let writers = writers(what);
    if writers.is_empty() {
        return Err(Error::new("notFound"));
    }

    let pointer = window.mouseLocationOutsideOfEventStream();
    let frame = NSRect::new(
        NSPoint::new(pointer.x - ICON / 2.0, pointer.y - ICON / 2.0),
        NSSize::new(ICON, ICON),
    );
    let icon = app.applicationIconImage();
    let picture: Option<&AnyObject> = icon.as_deref().map(|image| {
        let object: &AnyObject = image;
        object
    });

    let items = NSMutableArray::new();
    for writer in &writers {
        let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
        // SAFETY: the contents are an image, one of the kinds an item shows.
        unsafe { item.setDraggingFrame_contents(frame, picture) };
        items.addObject(&*item);
    }

    // The session wants the event that began the drag. The press itself was
    // handled by the web view, so an event of the same moment and place is
    // made for it.
    let moment = app.currentEvent().map_or(0.0, |event| event.timestamp());
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDragged,
        pointer,
        NSEventModifierFlags::empty(),
        moment,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    )
    .ok_or_else(|| failed("no event"))?;

    let source = Source::new(mtm);
    let source: Retained<ProtocolObject<dyn NSDraggingSource>> =
        ProtocolObject::from_retained(source);
    // The session keeps the source until the drag has ended.
    let _session = view.beginDraggingSessionWithItems_event_source(&items, &event, &source);
    Ok(())
}

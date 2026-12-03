//! Windows clipboard watcher using `AddClipboardFormatListener`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use clipit_core::formats::{cf_html, hdrop};
use clipit_core::{Error, Result};
use windows::core::PCWSTR;
use windows::ApplicationModel::DataTransfer::Clipboard as SystemClipboard;
use windows::Win32::Foundation::{
    GetLastError, GlobalFree, ERROR_CLASS_ALREADY_EXISTS, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT,
    WPARAM,
};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW,
    SetTimer, SetWindowLongPtrW, TranslateMessage, CW_USEDEFAULT, GWLP_USERDATA, MSG,
    WINDOW_EX_STYLE, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};

use crate::focus::windows::process_name;
use crate::raw::{ImageFormat, RawClip, RawImage, RawKind};
use crate::{deliver, Clipboard, QUEUE};

// Standard clipboard format ids from Winuser.h; the windows crate no longer
// re-exports every one of them under DataExchange.
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

const WINDOW_CLASS: &str = "ClipItClipboardListener";

/// Another program may hold the clipboard for a moment right after a copy.
const OPEN_ATTEMPTS: u32 = 8;
const OPEN_PAUSE: Duration = Duration::from_millis(12);

/// How long the clipboard is left alone after it changed, in milliseconds.
///
/// A program often writes in two steps: it names the formats it can give,
/// and then opens the clipboard again to put the data there for good (that
/// is what `OleSetClipboard` followed by `OleFlushClipboard` does, and with
/// them every .NET program and PowerShell's `Set-Clipboard`). A watcher that
/// reads between the steps holds the clipboard open while it waits for data
/// the program can only give once the watcher lets go: the program gives up
/// with "Requested Clipboard operation did not succeed" and nothing is
/// copied at all. Waiting this long lets the program finish, and reads a
/// burst of changes once.
const SETTLE_MS: u32 = 50;
/// The timer of the listener window that counts `SETTLE_MS`.
const SETTLE_TIMER: usize = 1;

/// Size of `BITMAPINFOHEADER`, the smallest header a bitmap can have.
const BITMAP_HEADER_SIZE: usize = 40;

fn register_format(name: &str) -> u32 {
    let wide = wide(name);
    // SAFETY: `wide` is a valid UTF-16 nul-terminated clipboard format name.
    unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) }
}

fn exclude_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| register_format("ExcludeClipboardContentFromMonitorProcessing"))
}

/// A zero under this name keeps the content out of the history of the system.
fn history_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| register_format("CanIncludeInClipboardHistory"))
}

/// A zero under this name keeps the content off the other devices of the user.
fn cloud_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| register_format("CanUploadToCloudClipboard"))
}

/// The older request of password managers to clipboard viewers.
fn viewer_ignore_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| register_format("Clipboard Viewer Ignore"))
}

fn html_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| register_format("HTML Format"))
}

fn rtf_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| register_format("Rich Text Format"))
}

/// Browsers and editors put a picture as a whole PNG file under this name.
fn png_format() -> u32 {
    static FORMAT: OnceLock<u32> = OnceLock::new();
    *FORMAT.get_or_init(|| register_format("PNG"))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Shared {
    listeners: Mutex<Vec<SyncSender<RawClip>>>,
    sequence: AtomicU64,
    /// The system's number of the clipboard content ClipIt wrote itself: the
    /// notification about it is not a capture.
    own_sequence: AtomicU32,
    /// The system's number of the content read last: one copy may notify twice.
    seen_sequence: AtomicU32,
    hwnd: Mutex<Option<isize>>,
    /// The clipboard was dropped: the listener window has to go.
    closed: AtomicBool,
}

pub struct WindowsClipboard {
    shared: Arc<Shared>,
}

impl WindowsClipboard {
    pub fn new() -> Result<Self> {
        let shared = Arc::new(Shared {
            listeners: Mutex::new(Vec::new()),
            sequence: AtomicU64::new(1),
            own_sequence: AtomicU32::new(0),
            seen_sequence: AtomicU32::new(0),
            hwnd: Mutex::new(None),
            closed: AtomicBool::new(false),
        });
        let thread_shared = Arc::clone(&shared);
        thread::Builder::new()
            .name(String::from("clipit-clipboard"))
            .spawn(move || listener_thread(thread_shared))
            .map_err(|error| Error::new("io").detail(error))?;
        Ok(Self { shared })
    }

    /// Replaces the clipboard content and remembers it as ClipIt's own.
    fn write(&self, formats: &[(u32, &[u8])]) -> Result<()> {
        let result = set_clipboard(formats);
        // SAFETY: no preconditions.
        let number = unsafe { GetClipboardSequenceNumber() };
        self.shared.own_sequence.store(number, Ordering::SeqCst);
        result
    }
}

impl Clipboard for WindowsClipboard {
    fn watch(&self) -> Result<Receiver<RawClip>> {
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        self.shared
            .listeners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(tx);
        Ok(rx)
    }

    fn read(&self) -> Result<Option<RawClip>> {
        read_clipboard(&self.shared)
    }

    fn write_text(&self, text: &str) -> Result<()> {
        self.write(&[(CF_UNICODETEXT, &wide_bytes(text))])
    }

    fn write_rich(&self, text: &str, html: &str, rtf: &str) -> Result<()> {
        let text = wide_bytes(text);
        let html = zero_ended(cf_html::wrap(html).as_bytes());
        let rtf = zero_ended(rtf.as_bytes());
        let mut formats: Vec<(u32, &[u8])> = vec![(CF_UNICODETEXT, &text)];
        if html.len() > cf_html::wrap("").len() + 1 {
            formats.push((html_format(), &html));
        }
        if rtf.len() > 1 {
            formats.push((rtf_format(), &rtf));
        }
        self.write(&formats)
    }

    fn write_secret(&self, text: &str) -> Result<()> {
        let no = 0_u32.to_le_bytes();
        self.write(&[
            (CF_UNICODETEXT, &wide_bytes(text)),
            (exclude_format(), &no),
            (history_format(), &no),
            (cloud_format(), &no),
        ])
    }

    fn write_image(&self, png: &[u8], dib: &[u8]) -> Result<()> {
        self.write(&[(png_format(), png), (CF_DIB, dib)])
    }

    fn write_files(&self, files: &[String]) -> Result<()> {
        self.write(&[(CF_HDROP, &hdrop::build(files))])
    }

    fn clear(&self) -> Result<()> {
        self.write(&[])
    }

    fn clear_system_history(&self) -> Result<()> {
        // False means the history is turned off: there is nothing to empty.
        SystemClipboard::ClearHistory()
            .map(|_| ())
            .map_err(|error| Error::new("io").detail(error))
    }
}

impl Drop for WindowsClipboard {
    fn drop(&mut self) {
        // Said first: a listener thread that has no window yet reads it
        // once the window is there.
        self.shared.closed.store(true, Ordering::SeqCst);
        let hwnd = self
            .shared
            .hwnd
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(hwnd) = hwnd {
            // A window can only be destroyed by the thread that made it, so
            // the listener thread is asked to: closing destroys the window,
            // and that ends the thread.
            // SAFETY: hwnd was created by this crate's listener thread; a
            // window that is gone already makes the call fail, nothing more.
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn listener_thread(shared: Arc<Shared>) {
    let class = wide(WINDOW_CLASS);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    // The class stays registered for the life of the process: a second
    // clipboard of the same process finds it there and uses it.
    // SAFETY: WNDCLASSW fields are valid for RegisterClassW; the last error
    // is read right after the call that set it.
    let registered = unsafe {
        RegisterClassW(&raw const wc) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS
    };
    if !registered {
        tracing::error!("clipboard window class was not registered");
        return;
    }
    // SAFETY: class was just registered.
    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            PCWSTR(class.as_ptr()),
            PCWSTR(wide("ClipIt").as_ptr()),
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            None,
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(error) => {
            tracing::error!("clipboard listener window was not created: {error}");
            return;
        }
    };
    *shared
        .hwnd
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(hwnd.0 as isize);

    // The clipboard may have been dropped before the window existed: then
    // nobody is left to close it but this thread.
    let listening = !shared.closed.load(Ordering::SeqCst)
        // SAFETY: hwnd is a real window of this thread.
        && unsafe { AddClipboardFormatListener(hwnd) }
            .inspect_err(|error| tracing::error!("AddClipboardFormatListener failed: {error}"))
            .is_ok();
    if !listening {
        // SAFETY: hwnd is a window of this thread.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }

    let raw = Arc::into_raw(shared);
    // SAFETY: hwnd belongs to this thread; USERDATA holds the Arc for wnd_proc.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
    }

    let mut message = MSG::default();
    // Zero is the end of the loop and a negative number a failure: both stop it.
    // SAFETY: standard GetMessage loop on this thread's queue.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// The clipboard changed: reads it and tells the watchers, unless the content
/// is ClipIt's own or was already read.
fn clipboard_updated(shared: &Shared) {
    // SAFETY: no preconditions.
    let number = unsafe { GetClipboardSequenceNumber() };
    if number != 0 {
        if number == shared.own_sequence.load(Ordering::SeqCst) {
            return;
        }
        if shared.seen_sequence.swap(number, Ordering::SeqCst) == number {
            return;
        }
    }
    match read_clipboard(shared) {
        Ok(Some(clip)) => {
            deliver(
                &mut shared
                    .listeners
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                &clip,
            );
        }
        Ok(None) => {}
        Err(error) => tracing::debug!("clipboard read skipped: {error}"),
    }
}

// SAFETY: called by Windows on the listener thread.
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLIPBOARDUPDATE => {
            // Not read yet: see `SETTLE_MS`. A timer that is set again starts
            // over, so a burst of changes is read once, after the last one.
            // SAFETY: hwnd is this window.
            if unsafe { SetTimer(Some(hwnd), SETTLE_TIMER, SETTLE_MS, None) } == 0 {
                // No timer to wait with: reading at once is better than not reading.
                // SAFETY: USERDATA holds the Arc put there when the window was created.
                if let Some(shared) = unsafe { user_data(hwnd) } {
                    clipboard_updated(shared);
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == SETTLE_TIMER => {
            // SAFETY: hwnd is this window and the timer is the one set above;
            // USERDATA holds the Arc put there when the window was created.
            unsafe {
                let _ = KillTimer(Some(hwnd), SETTLE_TIMER);
                if let Some(shared) = user_data(hwnd) {
                    clipboard_updated(shared);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: hwnd is this window; USERDATA is our Arc or null.
            unsafe {
                let _ = RemoveClipboardFormatListener(hwnd);
                if let Some(shared) = take_user_data(hwnd) {
                    drop(shared);
                }
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        // SAFETY: standard default window procedure.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

unsafe fn user_data<'a>(hwnd: HWND) -> Option<&'a Shared> {
    // SAFETY: caller guarantees hwnd is our listener window.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Shared;
    if ptr.is_null() {
        None
    } else {
        // SAFETY: the Arc owns the Shared; it is only borrowed for the message.
        Some(unsafe { &*ptr })
    }
}

unsafe fn take_user_data(hwnd: HWND) -> Option<Arc<Shared>> {
    // SAFETY: caller guarantees hwnd is our listener window on destroy.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Shared;
    // SAFETY: as above.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
    if ptr.is_null() {
        None
    } else {
        // SAFETY: the pointer came from `Arc::into_raw` and is taken back once.
        Some(unsafe { Arc::from_raw(ptr) })
    }
}

/// Opens the clipboard, waiting a little while another program holds it.
fn open_clipboard() -> Result<()> {
    let mut last = None;
    for attempt in 0..OPEN_ATTEMPTS {
        if attempt > 0 {
            thread::sleep(OPEN_PAUSE);
        }
        // SAFETY: opening without an owner window is the documented way to read and write.
        match unsafe { OpenClipboard(None) } {
            Ok(()) => return Ok(()),
            Err(error) => last = Some(error),
        }
    }
    Err(Error::new("clipboardBusy").detail(last.map_or_default(|error| error.to_string())))
}

fn close_clipboard() {
    // SAFETY: called only after `open_clipboard` succeeded.
    let _ = unsafe { CloseClipboard() };
}

fn read_clipboard(shared: &Shared) -> Result<Option<RawClip>> {
    open_clipboard()?;
    let clip = read_open_clipboard(shared);
    close_clipboard();
    Ok(clip)
}

fn available(format: u32) -> bool {
    // SAFETY: no preconditions.
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

fn read_open_clipboard(shared: &Shared) -> Option<RawClip> {
    let excluded = asked_to_ignore(
        available(exclude_format()),
        available(viewer_ignore_format()),
        format_bytes(history_format()).as_deref(),
    );
    let files = hdrop_files().unwrap_or_default();
    let text = unicode_text().unwrap_or_default();
    let html = format_bytes(html_format()).map_or_default(|bytes| cf_html::fragment(&bytes));
    let rtf = format_text(rtf_format());

    // A table editor offers a picture of the cells next to their text, and a
    // file manager a picture of the file: the text and the files are the content.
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
        image = read_image();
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
        text,
        html,
        rtf,
        files,
        image,
        source_app: source_app(),
        excluded,
        sequence: shared.sequence.fetch_add(1, Ordering::SeqCst),
    })
}

/// File name of the program that owns the clipboard content. A program that
/// names no owner is taken to be the one in front: that is where the user copied.
fn source_app() -> String {
    // SAFETY: no preconditions.
    let owner = unsafe { GetClipboardOwner() }
        .ok()
        .filter(|window| !window.0.is_null())
        .and_then(process_name);
    owner
        .or_else(|| {
            // SAFETY: no preconditions.
            let front = unsafe { GetForegroundWindow() };
            if front.0.is_null() {
                None
            } else {
                process_name(front)
            }
        })
        .unwrap_or_default()
}

/// Whether the program that copied asked clipboard managers to leave the
/// content alone: by one of the two names password managers use, or by a
/// zero under the name that keeps content out of the history of the system.
fn asked_to_ignore(exclude: bool, viewer_ignore: bool, history: Option<&[u8]>) -> bool {
    exclude
        || viewer_ignore
        || history.is_some_and(|value| value.len() >= 4 && value[..4] == [0; 4])
}

fn unicode_text() -> Option<String> {
    let bytes = format_bytes(CF_UNICODETEXT)?;
    let words: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|word| *word != 0)
        .collect();
    Some(String::from_utf16_lossy(&words))
}

/// A format that holds UTF-8 text ending in a zero byte.
fn format_text(format: u32) -> String {
    format_bytes(format).map_or_default(|bytes| {
        let end = bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    })
}

/// A copy of the bytes the clipboard holds in a format.
fn format_bytes(format: u32) -> Option<Vec<u8>> {
    if !available(format) {
        return None;
    }
    // SAFETY: the clipboard is open; the handle stays owned by the clipboard.
    let handle = unsafe { GetClipboardData(format) }.ok()?;
    let memory = HGLOBAL(handle.0);
    // SAFETY: the handle is a global memory block of the clipboard; it is
    // unlocked before the function returns and the slice does not outlive the lock.
    unsafe {
        let ptr = GlobalLock(memory) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let size = GlobalSize(memory);
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }
}

fn read_image() -> Option<RawImage> {
    if let Some(bytes) = format_bytes(png_format()).filter(|bytes| !bytes.is_empty()) {
        return Some(RawImage {
            format: ImageFormat::Png,
            bytes,
        });
    }
    let bytes = format_bytes(CF_DIB)?;
    (bytes.len() > BITMAP_HEADER_SIZE).then_some(RawImage {
        format: ImageFormat::Dib,
        bytes,
    })
}

fn hdrop_files() -> Option<Vec<String>> {
    hdrop::parse(&format_bytes(CF_HDROP)?)
}

/// UTF-16 text with the closing zero, as bytes.
fn wide_bytes(text: &str) -> Vec<u8> {
    wide(text).into_iter().flat_map(u16::to_le_bytes).collect()
}

/// Text of one byte per unit with the closing zero the text formats end in.
fn zero_ended(text: &[u8]) -> Vec<u8> {
    let mut bytes = text.to_vec();
    bytes.push(0);
    bytes
}

/// Replaces the clipboard content with the given formats; with none, empties it.
fn set_clipboard(formats: &[(u32, &[u8])]) -> Result<()> {
    open_clipboard()?;
    // SAFETY: the clipboard is open.
    let emptied = unsafe { EmptyClipboard() };
    let result = emptied
        .map_err(|error| Error::new("io").detail(error))
        .and_then(|()| {
            formats
                .iter()
                .try_for_each(|(format, bytes)| put(*format, bytes))
        });
    close_clipboard();
    result
}

/// Hands one format to the open clipboard.
fn put(format: u32, bytes: &[u8]) -> Result<()> {
    // SAFETY: the block is allocated with the size of `bytes` and filled while
    // locked. The clipboard takes it over on success; on failure it is freed here.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))
            .map_err(|error| Error::new("io").detail(error))?;
        let ptr = GlobalLock(memory).cast::<u8>();
        if ptr.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(Error::new("io").detail("GlobalLock failed"));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(memory);
        if let Err(error) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(Error::new("io").detail(error));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_a_program_asked_to_leave_alone_is_marked() {
        assert!(!asked_to_ignore(false, false, None));
        assert!(asked_to_ignore(true, false, None));
        assert!(asked_to_ignore(false, true, None));
        // A zero keeps the content out of histories; any other value allows it.
        assert!(asked_to_ignore(false, false, Some(&[0, 0, 0, 0])));
        assert!(!asked_to_ignore(false, false, Some(&[1, 0, 0, 0])));
        assert!(!asked_to_ignore(false, false, Some(&[0, 0])));
    }

    #[test]
    fn text_formats_end_in_a_zero() {
        assert_eq!(zero_ended(b"ab"), b"ab\0");
    }

    #[test]
    fn text_is_written_as_utf16_with_a_closing_zero() {
        assert_eq!(wide_bytes("aя"), [0x61, 0x00, 0x4F, 0x04, 0x00, 0x00]);
    }
}

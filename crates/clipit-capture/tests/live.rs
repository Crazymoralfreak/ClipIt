//! The clipboard of the system itself, with another program on the other
//! side: what that program copies has to be captured, and what ClipIt writes
//! that program has to read.
//!
//! These tests take the clipboard of the machine they run on, so they do
//! nothing unless asked:
//!
//! ```text
//! CLIPIT_LIVE_CLIPBOARD=1 cargo test -p clipit-capture --test live
//! ```
//!
//! The other program is the one every system has: PowerShell on Windows,
//! `pbcopy` and `pbpaste` on macOS.

#![cfg(any(windows, target_os = "macos"))]

use std::env;
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clipit_capture::{system, Clipboard, RawClip, RawKind};

/// The variable that turns the tests on.
const SWITCH: &str = "CLIPIT_LIVE_CLIPBOARD";
/// How long a capture may take to arrive: the watcher of macOS asks the
/// clipboard a few times a second, and a busy machine starts a program slowly.
const PATIENCE: Duration = Duration::from_secs(10);

/// A picture of one transparent pixel, as a PNG file.
const PNG: [u8; 67] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// The same pixel as a bitmap without a file header: the header of forty
/// bytes and four bytes of the pixel.
fn dib() -> Vec<u8> {
    let mut bytes = Vec::with_capacity(44);
    bytes.extend_from_slice(&40_u32.to_le_bytes());
    bytes.extend_from_slice(&1_i32.to_le_bytes()); // width
    bytes.extend_from_slice(&1_i32.to_le_bytes()); // height
    bytes.extend_from_slice(&1_u16.to_le_bytes()); // planes
    bytes.extend_from_slice(&32_u16.to_le_bytes()); // bits per pixel
    bytes.extend_from_slice(&0_u32.to_le_bytes()); // no compression
    bytes.extend_from_slice(&4_u32.to_le_bytes()); // size of the pixels
    bytes.extend_from_slice(&[0; 16]);
    bytes.extend_from_slice(&[255, 255, 255, 255]);
    bytes
}

/// The clipboard is one for the whole machine: the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

/// The clipboard of the system and the turn to use it, or `None` when the
/// tests were not asked for.
fn live() -> Option<(MutexGuard<'static, ()>, Box<dyn Clipboard>)> {
    if env::var_os(SWITCH).is_none_or(|value| value.is_empty() || value == "0") {
        eprintln!("skipped: set {SWITCH}=1 to run the tests on the clipboard of this machine");
        return None;
    }
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let clipboard = system().expect("the clipboard of the system");
    Some((turn, clipboard))
}

/// A text nothing else could have put on the clipboard.
fn unique(what: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("ClipIt live test, {what}: {} {nanos}", std::process::id())
}

/// Another program copies `text`.
#[cfg(windows)]
fn other_program_copies(text: &str) {
    let status = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Set-Clipboard -Value $env:CLIPIT_LIVE_TEXT",
        ])
        .env("CLIPIT_LIVE_TEXT", text)
        .stdin(Stdio::null())
        .status()
        .expect("PowerShell starts");
    assert!(status.success(), "PowerShell could not copy: {status}");
}

/// Another program copies `text`.
#[cfg(target_os = "macos")]
fn other_program_copies(text: &str) {
    use std::io::Write;

    let mut child = Command::new("pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .expect("pbcopy starts");
    child
        .stdin
        .take()
        .expect("the input of pbcopy")
        .write_all(text.as_bytes())
        .expect("pbcopy takes the text");
    let status = child.wait().expect("pbcopy ends");
    assert!(status.success(), "pbcopy could not copy: {status}");
}

/// What another program gets when it pastes text.
fn other_program_pastes() -> String {
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("powershell");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Clipboard -Raw",
        ]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = Command::new("pbpaste");

    let output = command
        .stdin(Stdio::null())
        .output()
        .expect("the other program starts");
    assert!(
        output.status.success(),
        "the other program could not paste: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\r', '\n'])
        .to_owned()
}

/// Waits for a capture with this text. Captures of anything else that
/// happened to be copied meanwhile are passed over; when the wait is over
/// they are what is given back, to be shown in the failure.
fn captured(captures: &Receiver<RawClip>, text: &str) -> Result<RawClip, Vec<String>> {
    let until = Instant::now() + PATIENCE;
    let mut others = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let Ok(clip) = captures.recv_timeout(left) else {
            break;
        };
        if clip.text == text {
            return Ok(clip);
        }
        others.push(clip.text);
    }
    Err(others)
}

/// Has another program copy a text until the watcher reports it. The watcher
/// starts on a thread of its own: a copy made before it is ready is not
/// seen, so the copy is made again.
fn captured_copy(captures: &Receiver<RawClip>, what: &str) -> (RawClip, String) {
    let mut others = Vec::new();
    for attempt in 0..3 {
        let text = unique(&format!("{what}, attempt {attempt}"));
        other_program_copies(&text);
        match captured(captures, &text) {
            Ok(clip) => return (clip, text),
            Err(seen) => others.extend(seen),
        }
    }
    panic!("a copy of another program was not captured; captured instead: {others:?}");
}

/// What is on the clipboard now.
fn held(clipboard: &dyn Clipboard) -> RawClip {
    clipboard
        .read()
        .expect("the clipboard is read")
        .expect("the clipboard holds something")
}

#[test]
fn what_another_program_copies_is_captured() {
    let Some((_turn, clipboard)) = live() else {
        return;
    };
    let captures = clipboard.watch().expect("the clipboard is watched");
    let (clip, text) = captured_copy(&captures, "copied by another program, Привет");
    assert_eq!(clip.kind, RawKind::Text);
    assert!(!clip.excluded);
    assert_eq!(held(clipboard.as_ref()).text, text);
}

#[test]
fn what_clipit_writes_is_pasted_by_another_program_and_not_captured() {
    let Some((_turn, clipboard)) = live() else {
        return;
    };
    let captures = clipboard.watch().expect("the clipboard is watched");
    // The watcher is ready once it reported a copy.
    captured_copy(&captures, "before the write");

    let own = unique("written by ClipIt, Привет, 你好");
    clipboard.write_text(&own).expect("text is written");
    assert_eq!(other_program_pastes(), own);
    assert_eq!(held(clipboard.as_ref()).text, own);

    // An entry pasted from the history must not come back as a new copy:
    // the next capture is the copy of the other program, not the write.
    let next = unique("after the write");
    other_program_copies(&next);
    let until = Instant::now() + PATIENCE;
    let mut seen = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let Ok(clip) = captures.recv_timeout(left) else {
            break;
        };
        let last = clip.text == next;
        seen.push(clip.text);
        if last {
            break;
        }
    }
    assert!(
        seen.contains(&next),
        "the copy after the write was not captured"
    );
    assert!(
        !seen.contains(&own),
        "the write of ClipIt came back as a capture"
    );
}

#[test]
fn formatted_text_keeps_its_forms() {
    let Some((_turn, clipboard)) = live() else {
        return;
    };
    let text = unique("formatted");
    let html = format!("<b>{text}</b>");
    let rtf = format!("{{\\rtf1\\ansi {{\\b {text}}}}}");
    clipboard
        .write_rich(&text, &html, &rtf)
        .expect("formatted text is written");

    let clip = held(clipboard.as_ref());
    assert_eq!(clip.kind, RawKind::Html);
    assert_eq!(clip.text, text);
    assert!(clip.html.contains(&html), "{}", clip.html);
    assert!(clip.rtf.contains(&text), "{}", clip.rtf);
    // A program that takes only text gets the text.
    assert_eq!(other_program_pastes(), text);
}

#[test]
fn a_secret_is_marked_for_other_managers() {
    let Some((_turn, clipboard)) = live() else {
        return;
    };
    let text = unique("secret");
    clipboard.write_secret(&text).expect("a secret is written");
    let clip = held(clipboard.as_ref());
    assert_eq!(clip.text, text);
    assert!(
        clip.excluded,
        "the mark that asks managers to ignore it is missing"
    );
    // The program it is pasted into still gets it.
    assert_eq!(other_program_pastes(), text);
}

#[test]
fn a_picture_is_written_and_read() {
    let Some((_turn, clipboard)) = live() else {
        return;
    };
    clipboard
        .write_image(&PNG, &dib())
        .expect("a picture is written");
    let clip = held(clipboard.as_ref());
    assert_eq!(clip.kind, RawKind::Image);
    let image = clip.image.expect("the picture itself");
    assert_ne!(image.bytes.len(), 0, "a picture without bytes");
}

#[test]
fn a_list_of_files_is_written_and_read() {
    let Some((_turn, clipboard)) = live() else {
        return;
    };
    // A file that is sure to exist: this very test.
    let file = env::current_exe().expect("the path of the test");
    let name = file.file_name().expect("the name of the test").to_owned();
    clipboard
        .write_files(&[file.to_string_lossy().into_owned()])
        .expect("a list of files is written");
    let clip = held(clipboard.as_ref());
    assert_eq!(clip.kind, RawKind::Files);
    assert_eq!(clip.files.len(), 1, "{:?}", clip.files);
    assert!(
        std::path::Path::new(&clip.files[0]).file_name() == Some(name.as_os_str()),
        "{:?}",
        clip.files
    );
}

#[test]
fn the_clipboard_is_emptied() {
    let Some((_turn, clipboard)) = live() else {
        return;
    };
    let text = unique("to be removed");
    clipboard.write_text(&text).expect("text is written");
    assert_eq!(held(clipboard.as_ref()).text, text);
    clipboard.clear().expect("the clipboard is emptied");
    // The system needs a moment to let go of what it held.
    thread::sleep(Duration::from_millis(100));
    let left = clipboard.read().expect("the clipboard is read");
    assert!(
        left.is_none_or(|clip| clip.kind == RawKind::Empty),
        "something is still on the clipboard"
    );
    assert_ne!(other_program_pastes(), text);
}

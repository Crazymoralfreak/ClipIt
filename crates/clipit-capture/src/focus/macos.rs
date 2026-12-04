//! The program in front and the keystrokes sent to it, on macOS.
//!
//! On macOS the keyboard is given to a program, not to a window, so a
//! target is the identifier of a process. Pressing keys in another program
//! needs the permission of the user (Accessibility); without it ClipIt puts
//! the entry on the clipboard and the user pastes it by hand.

use clipit_core::{Error, Result};
use objc2::rc::{autoreleasepool, Retained};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication,
    NSWorkspace,
};
use objc2_application_services::{
    kAXTrustedCheckOptionPrompt, AXIsProcessTrusted, AXIsProcessTrustedWithOptions,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGKeyCode,
};

use super::{Target, WindowInfo, MAX_CURSOR_BACK};

/// The key V by its place on the keyboard.
const KEY_V: CGKeyCode = 9;

/// The left arrow.
const KEY_LEFT: CGKeyCode = 123;

fn own_pid() -> i32 {
    std::process::id() as i32
}

fn pid_of(target: Target) -> Option<i32> {
    i32::try_from(target.raw()).ok().filter(|pid| *pid > 0)
}

fn running(target: Target) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid_of(target)?)
        .filter(|app| !app.isTerminated())
}

/// The name of the file a program runs from: `Safari`, `Code Helper`.
fn file_name(app: &NSRunningApplication) -> String {
    app.executableURL()
        .and_then(|address| address.path())
        .map(|path| path.to_string())
        .and_then(|path| path.rsplit('/').next().map(str::to_owned))
        .filter(|name| !name.is_empty())
        .or_else(|| app.localizedName().map(|name| name.to_string()))
        .unwrap_or_default()
}

/// File name of the program in front; empty when the system names none.
pub(crate) fn front_app_name() -> String {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map_or_default(|app| file_name(&app))
    })
}

pub fn current() -> Option<Target> {
    autoreleasepool(|_| {
        let pid = NSWorkspace::sharedWorkspace()
            .frontmostApplication()?
            .processIdentifier();
        (pid > 0 && pid != own_pid()).then(|| Target::from_raw(pid as isize))
    })
}

pub fn activate(target: Target) -> bool {
    autoreleasepool(|_| {
        running(target)
            .is_some_and(|app| app.activateWithOptions(NSApplicationActivationOptions::empty()))
    })
}

/// Presses and releases a key in the program that has the keyboard.
fn press(key: CGKeyCode, flags: CGEventFlags) -> Result<()> {
    if !can_paste() {
        return Err(Error::new("pasteNotAllowed"));
    }
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState);
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(source.as_deref(), key, down)
            .ok_or_else(|| Error::new("pasteFailed"))?;
        // The flags are set and not added: a modifier the user still holds
        // from the shortcut of ClipIt must not turn the key into another one.
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}

pub fn send_paste() -> Result<()> {
    press(KEY_V, CGEventFlags::MaskCommand)
}

pub fn send_cursor_back(count: usize) -> Result<()> {
    for _ in 0..count.min(MAX_CURSOR_BACK) {
        press(KEY_LEFT, CGEventFlags::empty())?;
    }
    Ok(())
}

pub fn modifier_held() -> bool {
    // The keyboard itself is asked: the keys ClipIt presses do not count.
    CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).intersects(
        CGEventFlags::MaskShift
            | CGEventFlags::MaskControl
            | CGEventFlags::MaskAlternate
            | CGEventFlags::MaskCommand,
    )
}

pub fn windows() -> Vec<WindowInfo> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let front = workspace
            .frontmostApplication()
            .map(|app| app.processIdentifier());
        let mut windows: Vec<WindowInfo> = workspace
            .runningApplications()
            .to_vec()
            .iter()
            .filter(|app| {
                app.activationPolicy() == NSApplicationActivationPolicy::Regular
                    && !app.isTerminated()
                    && !app.isHidden()
                    && app.processIdentifier() > 0
                    && app.processIdentifier() != own_pid()
            })
            .map(|app| {
                let name = file_name(app);
                WindowInfo {
                    target: Target::from_raw(app.processIdentifier() as isize),
                    title: app
                        .localizedName()
                        .map_or_else(|| name.clone(), |title| title.to_string()),
                    app: name,
                }
            })
            .collect();
        // The front one first; the others keep the order of the system.
        windows.sort_by_key(|window| Some(window.target.raw()) != front.map(|pid| pid as isize));
        windows
    })
}

pub fn app_name(target: Target) -> String {
    autoreleasepool(|_| running(target).map_or_default(|app| file_name(&app)))
}

pub fn can_paste() -> bool {
    // SAFETY: no preconditions.
    unsafe { AXIsProcessTrusted() }
}

pub fn request_paste_permission() {
    // SAFETY: a constant of the framework, set when it is loaded.
    let prompt: &CFString = unsafe { kAXTrustedCheckOptionPrompt };
    let options = CFDictionary::from_slices(&[prompt], &[CFBoolean::new(true)]);
    // SAFETY: the option takes a boolean, and that is what the dictionary holds.
    // The answer is the same as `can_paste` gives; the call is made for the
    // request the system shows.
    let _ = unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
}

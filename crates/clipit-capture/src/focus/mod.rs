//! The window that had the keyboard before ClipIt showed its own, and the
//! keystrokes sent to it.
//!
//! An entry chosen in the overlay lands where the user was typing: the
//! window is remembered before the overlay opens, gets the keyboard back when
//! an entry is chosen, and receives the paste shortcut as if the user pressed it.

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(windows)]
pub(crate) mod windows;

#[cfg(target_os = "macos")]
use macos as imp;
#[cfg(windows)]
use windows as imp;

use clipit_core::Result;
use serde::{Deserialize, Serialize};

/// A window of another program, remembered so the keyboard can be given back
/// to it. On Windows it is the handle of the window, on macOS the identifier
/// of the program: there the keyboard is given to a program, not to a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Target(isize);

impl Target {
    /// A target from the number the interface was given in [`WindowInfo`].
    pub fn from_raw(raw: isize) -> Self {
        Self(raw)
    }

    pub fn raw(self) -> isize {
        self.0
    }
}

/// A window an entry can be pasted into.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub target: Target,
    pub title: String,
    /// File name of the program: `chrome.exe`, `Safari`.
    pub app: String,
}

/// The window the user is typing in right now.
pub fn current() -> Option<Target> {
    imp::current()
}

/// Gives the keyboard to the window. False when the window is gone or the
/// system did not let it come to the front.
pub fn activate(target: Target) -> bool {
    imp::activate(target)
}

/// Presses the paste shortcut in the window that has the keyboard.
pub fn send_paste() -> Result<()> {
    imp::send_paste()
}

/// Moves the text cursor back by `count` characters in the window that has
/// the keyboard: a snippet may ask for the cursor to be left inside its text.
pub fn send_cursor_back(count: usize) -> Result<()> {
    imp::send_cursor_back(count)
}

/// Whether the user is holding a modifier right now: Ctrl, Shift, Alt or
/// Win; Control, Shift, Option or Command. The user who keeps the modifiers
/// of a shortcut held is about to press the next one.
pub fn modifier_held() -> bool {
    imp::modifier_held()
}

/// The windows of other programs the user can see, the front one first.
pub fn windows() -> Vec<WindowInfo> {
    imp::windows()
}

/// File name of the program a window belongs to; empty when it is gone.
pub fn app_name(target: Target) -> String {
    imp::app_name(target)
}

/// Whether the system lets ClipIt press keys in other programs. On macOS the
/// user has to allow it; without that ClipIt can only copy.
pub fn can_paste() -> bool {
    imp::can_paste()
}

/// Asks the system to show its request for the permission [`can_paste`] needs.
pub fn request_paste_permission() {
    imp::request_paste_permission();
}

/// How many presses of the left arrow are worth sending: a longer way back
/// is a snippet nobody wants to wait for.
pub const MAX_CURSOR_BACK: usize = 2000;

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use clipit_core::{Error, Result};

    use super::{Target, WindowInfo};

    pub fn current() -> Option<Target> {
        None
    }

    pub fn activate(_target: Target) -> bool {
        false
    }

    pub fn send_paste() -> Result<()> {
        Err(Error::new("pasteUnsupported"))
    }

    pub fn send_cursor_back(_count: usize) -> Result<()> {
        Err(Error::new("pasteUnsupported"))
    }

    pub fn modifier_held() -> bool {
        false
    }

    pub fn windows() -> Vec<WindowInfo> {
        Vec::new()
    }

    pub fn app_name(_target: Target) -> String {
        String::new()
    }

    pub fn can_paste() -> bool {
        false
    }

    pub fn request_paste_permission() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_travels_to_the_interface_as_a_number() {
        let target = Target::from_raw(0x1234);
        assert_eq!(serde_json::to_string(&target).unwrap(), "4660");
        assert_eq!(serde_json::from_str::<Target>("4660").unwrap(), target);
        assert_eq!(target.raw(), 0x1234);
    }
}

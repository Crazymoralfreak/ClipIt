//! Windows: the foreground window, the windows on the desktop and `SendInput`.

use std::mem::size_of;
use std::thread;
use std::time::{Duration, Instant};

use clipit_core::{Error, Result};
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LEFT,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow, ShowWindow,
    GWL_EXSTYLE, SW_RESTORE, WS_EX_TOOLWINDOW,
};

use super::{Target, WindowInfo, MAX_CURSOR_BACK};

/// How long a window may take to come to the front.
const ACTIVATE_WAIT: Duration = Duration::from_millis(400);
/// How long the plain request is given before the stronger one is made.
const PLAIN_WAIT: Duration = Duration::from_millis(80);
const STEP: Duration = Duration::from_millis(8);
/// A window that has just got the keyboard needs a moment before it reads keys.
const SETTLE: Duration = Duration::from_millis(30);
/// Arrow presses go out in portions, so a slow program does not lose any.
const ARROW_PORTION: usize = 50;

/// Keys that would turn `Ctrl+V` into another shortcut while held. Each side
/// is named by itself: the system tells which of the two is held and lets go
/// of that one.
const OTHER_MODIFIERS: [VIRTUAL_KEY; 6] =
    [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
/// Every modifier: an arrow moves by one character only with none of them held.
const ALL_MODIFIERS: [VIRTUAL_KEY; 8] = [
    VK_LSHIFT,
    VK_RSHIFT,
    VK_LMENU,
    VK_RMENU,
    VK_LWIN,
    VK_RWIN,
    VK_LCONTROL,
    VK_RCONTROL,
];
/// Alt and Win do something when they are pressed and let go with no key in
/// between: the menu of the window opens, or the Start menu.
const OPEN_A_MENU: [VIRTUAL_KEY; 4] = [VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
/// A key no keyboard has and no program reads. Pressed after Alt or Win, it
/// is the key in between that keeps the menu closed.
const MASK_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// The keys the keyboard itself marks as extended.
const EXTENDED: [VIRTUAL_KEY; 5] = [VK_LEFT, VK_RMENU, VK_RCONTROL, VK_LWIN, VK_RWIN];

fn handle(target: Target) -> HWND {
    HWND(target.raw() as *mut _)
}

fn wait_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    loop {
        if done() {
            return true;
        }
        if started.elapsed() >= limit {
            return false;
        }
        thread::sleep(STEP);
    }
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: GetAsyncKeyState has no preconditions.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

fn key(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    // Without the flag a program with NumLock off may read the arrow as a
    // digit of the numeric pad, and a right-hand modifier as the left one.
    if EXTENDED.contains(&key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<()> {
    // SAFETY: the slice holds fully initialised INPUT structures and the size matches the type.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(Error::new("pasteFailed"))
    }
}

/// The presses, with the keys in `held` let go before them and pressed again
/// after them, the last one let go first.
fn around(held: &[VIRTUAL_KEY], presses: impl IntoIterator<Item = INPUT>) -> Vec<INPUT> {
    let mut inputs: Vec<INPUT> = held.iter().map(|held| key(*held, true)).collect();
    inputs.extend(presses);
    inputs.extend(held.iter().rev().map(|held| key(*held, false)));
    if held.iter().any(|held| OPEN_A_MENU.contains(held)) {
        inputs.extend([key(MASK_KEY, false), key(MASK_KEY, true)]);
    }
    inputs
}

/// Sends the presses to the window that has the keyboard as if none of
/// `modifiers` were held. The user may still be holding the keys of the
/// shortcut that asked for the paste, to press the next one without letting
/// go. Those keys are let go for the program and pressed again in the same
/// call: no key of the user comes in between, and for the system the keys
/// are held when the next shortcut is pressed.
///
/// Which keys are held is read right before the call. The system does not
/// tell a key of the user from one sent by a program, so it cannot be read
/// again after it.
fn send_without(modifiers: &[VIRTUAL_KEY], presses: impl IntoIterator<Item = INPUT>) -> Result<()> {
    let held: Vec<VIRTUAL_KEY> = modifiers
        .iter()
        .copied()
        .filter(|modifier| key_down(*modifier))
        .collect();
    send(&around(&held, presses))
}

pub fn current() -> Option<Target> {
    // SAFETY: no preconditions.
    let window = unsafe { GetForegroundWindow() };
    if window.0.is_null() {
        None
    } else {
        Some(Target::from_raw(window.0 as isize))
    }
}

pub fn activate(target: Target) -> bool {
    let window = handle(target);
    // SAFETY: the calls accept any handle value and fail harmlessly on a stale one.
    unsafe {
        if !IsWindow(Some(window)).as_bool() {
            return false;
        }
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
    // SAFETY: no preconditions.
    let is_front = || unsafe { GetForegroundWindow() } == window;
    if !wait_until(PLAIN_WAIT, is_front) {
        ask_as_front_program(window);
    }
    let front = wait_until(ACTIVATE_WAIT, is_front);
    if front {
        thread::sleep(SETTLE);
    }
    front
}

/// Windows lets only the program in front choose which window comes next.
/// When ClipIt is not in front any more (the second window of a paste into
/// several windows), this thread joins the input of the thread that is, so
/// the request counts as made by the program in front.
fn ask_as_front_program(window: HWND) {
    // SAFETY: the calls accept any handle and thread number and fail
    // harmlessly on stale ones; the threads are detached again at once.
    unsafe {
        let front = GetForegroundWindow();
        let front_thread = GetWindowThreadProcessId(front, None);
        let own_thread = GetCurrentThreadId();
        if front_thread == 0 || front_thread == own_thread {
            return;
        }
        if AttachThreadInput(own_thread, front_thread, true).as_bool() {
            let _ = SetForegroundWindow(window);
            let _ = AttachThreadInput(own_thread, front_thread, false);
        }
    }
}

pub fn send_paste() -> Result<()> {
    // A Ctrl the user holds is the Ctrl of the paste.
    let ctrl_held = key_down(VK_CONTROL);
    let mut presses = Vec::with_capacity(4);
    if !ctrl_held {
        presses.push(key(VK_CONTROL, false));
    }
    presses.push(key(VK_V, false));
    presses.push(key(VK_V, true));
    if !ctrl_held {
        presses.push(key(VK_CONTROL, true));
    }
    send_without(&OTHER_MODIFIERS, presses)
}

pub fn modifier_held() -> bool {
    ALL_MODIFIERS.iter().any(|modifier| key_down(*modifier))
}

pub fn send_cursor_back(count: usize) -> Result<()> {
    let count = count.min(MAX_CURSOR_BACK);
    if count == 0 {
        return Ok(());
    }
    // The program is still putting the pasted text in.
    thread::sleep(SETTLE);
    let mut left = count;
    while left > 0 {
        let portion = left.min(ARROW_PORTION);
        // With Shift held the arrows would select the text, with Ctrl held
        // they would jump over words.
        let arrows = (0..portion).flat_map(|_| [key(VK_LEFT, false), key(VK_LEFT, true)]);
        send_without(&ALL_MODIFIERS, arrows)?;
        left -= portion;
        if left > 0 {
            thread::sleep(STEP);
        }
    }
    Ok(())
}

/// File name of the program a window belongs to, e.g. `chrome.exe`.
pub(crate) fn process_name(window: HWND) -> Option<String> {
    let pid = process_id(window)?;
    // SAFETY: the handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0_u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer is valid for `length` characters; the handle is open.
    let named = unsafe {
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        );
        let _ = CloseHandle(process);
        named
    };
    named.ok()?;
    let path = String::from_utf16_lossy(buffer.get(..length as usize)?);
    file_name(&path)
}

fn process_id(window: HWND) -> Option<u32> {
    let mut pid = 0_u32;
    // SAFETY: `pid` is a valid out pointer for the duration of the call.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
    (pid != 0).then_some(pid)
}

pub(crate) fn file_name(path: &str) -> Option<String> {
    path.rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

pub fn app_name(target: Target) -> String {
    process_name(handle(target)).unwrap_or_default()
}

fn title(window: HWND) -> String {
    // SAFETY: the buffer is as long as the length passed with it.
    unsafe {
        let length = GetWindowTextLengthW(window);
        if length <= 0 {
            return String::new();
        }
        let mut buffer = vec![0_u16; length as usize + 1];
        let copied = GetWindowTextW(window, &mut buffer);
        String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
    }
}

/// A window the user can see and switch to: visible, with a title, not a
/// tool window and not hidden by the system on another virtual desktop.
fn listed(window: HWND) -> bool {
    // SAFETY: the calls accept any handle; `cloaked` is a valid out value of the asked size.
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return false;
        }
        if GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
        let mut cloaked = 0_u32;
        let asked = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        asked.is_err() || cloaked == 0
    }
}

// SAFETY: called by Windows during `EnumWindows` with the pointer passed to it.
unsafe extern "system" fn collect(window: HWND, found: LPARAM) -> BOOL {
    // SAFETY: `found` is the `Vec<HWND>` of `windows` below, alive for the whole enumeration.
    let found = unsafe { &mut *(found.0 as *mut Vec<isize>) };
    found.push(window.0 as isize);
    BOOL(1)
}

pub fn windows() -> Vec<WindowInfo> {
    let mut found: Vec<isize> = Vec::new();
    // SAFETY: the callback only runs during the call and gets a pointer to `found`.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) };
    // SAFETY: no preconditions.
    let own = unsafe { GetCurrentProcessId() };
    found
        .into_iter()
        .map(|raw| HWND(raw as *mut _))
        .filter(|window| listed(*window) && process_id(*window) != Some(own))
        .filter_map(|window| {
            let title = title(window);
            (!title.is_empty()).then(|| WindowInfo {
                target: Target::from_raw(window.0 as isize),
                title,
                app: process_name(window).unwrap_or_default(),
            })
        })
        .collect()
}

pub fn can_paste() -> bool {
    true
}

pub fn request_paste_permission() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_named_by_its_file() {
        assert_eq!(
            file_name(r"C:\Program Files\Google\Chrome\Application\chrome.exe").as_deref(),
            Some("chrome.exe")
        );
        assert_eq!(file_name(""), None);
    }

    #[test]
    fn a_window_that_is_gone_cannot_be_given_the_keyboard() {
        // No window has this handle: the lowest handles are never given out.
        let gone = Target::from_raw(1);
        assert!(!activate(gone));
        assert_eq!(app_name(gone), "");
    }

    #[test]
    fn the_list_of_windows_has_no_window_of_this_program() {
        // SAFETY: no preconditions.
        let own = unsafe { GetCurrentProcessId() };
        for window in windows() {
            assert_ne!(window.title, "");
            assert_ne!(process_id(handle(window.target)), Some(own));
        }
    }

    /// The key and whether it is let go, for each of the inputs.
    fn events(inputs: &[INPUT]) -> Vec<(VIRTUAL_KEY, bool)> {
        inputs
            .iter()
            .map(|input| {
                // SAFETY: every input of this module is made by `key`, as a keyboard input.
                let sent = unsafe { input.Anonymous.ki };
                (sent.wVk, sent.dwFlags.contains(KEYEVENTF_KEYUP))
            })
            .collect()
    }

    fn paste() -> [INPUT; 2] {
        [key(VK_V, false), key(VK_V, true)]
    }

    #[test]
    fn keys_the_user_holds_are_let_go_for_the_paste_and_pressed_again() {
        assert_eq!(
            events(&around(&[VK_LSHIFT], paste())),
            [
                (VK_LSHIFT, true),
                (VK_V, false),
                (VK_V, true),
                (VK_LSHIFT, false),
            ]
        );
        assert_eq!(events(&around(&[], paste())), [(VK_V, false), (VK_V, true)]);
    }

    #[test]
    fn alt_and_win_pressed_again_do_not_open_a_menu() {
        assert_eq!(
            events(&around(&[VK_RSHIFT, VK_LWIN], paste())),
            [
                (VK_RSHIFT, true),
                (VK_LWIN, true),
                (VK_V, false),
                (VK_V, true),
                (VK_LWIN, false),
                (VK_RSHIFT, false),
                (MASK_KEY, false),
                (MASK_KEY, true),
            ]
        );
    }

    /// Presses keys for real, in whatever window has the keyboard, so it
    /// runs only when asked for with `CLIPIT_LIVE_KEYS=1`.
    #[test]
    fn a_key_that_is_held_is_held_again_after_the_presses() {
        if std::env::var_os("CLIPIT_LIVE_KEYS").is_none() {
            eprintln!("skipped: set CLIPIT_LIVE_KEYS=1 to press keys for real");
            return;
        }
        let wait = Duration::from_millis(200);
        for modifier in [VK_LSHIFT, VK_RSHIFT] {
            send(&[key(modifier, false)]).unwrap();
            let held = wait_until(wait, || key_down(modifier));
            // A key no program reads stands for the paste.
            let sent = send_without(
                &OTHER_MODIFIERS,
                [key(MASK_KEY, false), key(MASK_KEY, true)],
            );
            thread::sleep(SETTLE);
            let held_again = key_down(modifier);
            send(&[key(modifier, true)]).unwrap();
            let let_go = wait_until(wait, || !key_down(modifier));
            assert!(held, "{modifier:?} was not pressed");
            assert!(sent.is_ok(), "{modifier:?}: the presses were not sent");
            assert!(held_again, "{modifier:?} is not held after the presses");
            assert!(let_go, "{modifier:?} stayed held");
        }
    }

    #[test]
    fn moving_the_cursor_back_by_nothing_sends_nothing() {
        assert!(send_cursor_back(0).is_ok());
    }
}

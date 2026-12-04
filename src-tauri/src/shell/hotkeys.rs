//! The global shortcuts: every one the settings name is asked from the
//! system, and the interface is told which of them the system gave.
//!
//! The lock of the list is never held while the system is asked: such a
//! request waits for the main thread, and the main thread reads the list
//! when a shortcut is pressed.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::str::FromStr;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

use clipit_core::hotkey::{Hotkey, Refusal};
use clipit_core::{Error, Result};
use clipit_engine::{HotkeyAction, Settings};

use crate::app::{with_core, Core, SERIES_WATCH};

/// A shortcut of the settings and what became of it.
#[derive(Clone, Debug)]
struct Bound {
    action: HotkeyAction,
    keys: String,
    shortcut: Option<Shortcut>,
    registered: bool,
}

/// What the interface is told about one shortcut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingStatus {
    /// The name of the setting the shortcut is kept in.
    pub setting: &'static str,
    /// The digit of a quick paste shortcut.
    pub slot: Option<u8>,
    pub keys: String,
    /// The system gave the shortcut to ClipIt. `false`: another program has it.
    pub registered: bool,
}

/// Whether a shortcut can be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Availability {
    Free,
    /// Another program has it.
    Taken,
    /// An action of ClipIt has it.
    Own,
}

/// The answer about a shortcut the user is choosing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    /// The shortcut in the one way ClipIt writes it.
    pub keys: String,
    pub state: Availability,
    /// The setting of the action that has it, for [`Availability::Own`].
    pub setting: Option<&'static str>,
}

#[derive(Default)]
pub struct Registry {
    bound: Mutex<Vec<Bound>>,
    /// One change of the whole set at a time.
    changing: Mutex<()>,
    /// What the pressed shortcuts ask for, in the order they were pressed,
    /// on its way to the thread that does it.
    pressed: OnceLock<Sender<HotkeyAction>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn slot_of(action: HotkeyAction) -> Option<u8> {
    match action {
        HotkeyAction::QuickPaste(slot) => Some(slot),
        HotkeyAction::Overlay
        | HotkeyAction::ClearClipboard
        | HotkeyAction::PastePlain
        | HotkeyAction::Incognito
        | HotkeyAction::Batch
        | HotkeyAction::OpenMain => None,
    }
}

/// Turns `Ctrl+Shift+KeyV` into a shortcut of the system.
pub fn shortcut_of(keys: &str) -> Option<Shortcut> {
    let hotkey = Hotkey::parse(keys).ok()?;
    let code = Code::from_str(&hotkey.code).ok()?;
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CONTROL, hotkey.ctrl);
    modifiers.set(Modifiers::ALT, hotkey.alt);
    modifiers.set(Modifiers::SHIFT, hotkey.shift);
    modifiers.set(Modifiers::SUPER, hotkey.meta);
    Some(Shortcut::new(Some(modifiers), code))
}

fn refusal(refusal: Refusal, keys: &str) -> Error {
    let code = match refusal {
        Refusal::Malformed => "hotkeyMalformed",
        Refusal::NeedsModifier => "hotkeyNeedsModifier",
    };
    Error::new(code).with("keys", keys)
}

impl Registry {
    /// Gives back every shortcut ClipIt has and asks for the ones of
    /// `settings`. Returns what became of each.
    pub fn apply(&self, app: &AppHandle, settings: &Settings) -> Vec<BindingStatus> {
        let _one = lock(&self.changing);
        self.replace(app, settings)
    }

    fn replace(&self, app: &AppHandle, settings: &Settings) -> Vec<BindingStatus> {
        let previous = std::mem::take(&mut *lock(&self.bound));
        let system = app.global_shortcut();
        for bound in previous.iter().filter(|bound| bound.registered) {
            if let Some(shortcut) = bound.shortcut {
                let _ = system.unregister(shortcut);
            }
        }
        let bound: Vec<Bound> = settings
            .bindings()
            .into_iter()
            .map(|(action, keys)| {
                let shortcut = shortcut_of(&keys);
                let registered = shortcut.is_some_and(|shortcut| {
                    system
                        .register(shortcut)
                        .inspect_err(|error| {
                            tracing::info!("the shortcut {keys} was not given: {error}");
                        })
                        .is_ok()
                });
                Bound {
                    action,
                    keys,
                    shortcut,
                    registered,
                }
            })
            .collect();
        *lock(&self.bound) = bound;
        self.status()
    }

    /// Moves from the shortcuts of `old` to the ones of `new`. A shortcut
    /// that is new or changed and that the system does not give refuses the
    /// whole change: the ones of `old` are put back.
    pub fn change(&self, app: &AppHandle, old: &Settings, new: &Settings) -> Result<()> {
        let before = old.bindings();
        let after = new.bindings();
        if before == after {
            return Ok(());
        }
        let _one = lock(&self.changing);
        let refused = self
            .replace(app, new)
            .into_iter()
            .zip(&after)
            .find(|(status, binding)| !status.registered && !before.contains(binding))
            .map(|(status, _)| status);
        match refused {
            Some(status) => {
                self.replace(app, old);
                Err(Error::new("hotkeyTaken")
                    .with("keys", status.keys)
                    .with("setting", status.setting))
            }
            None => Ok(()),
        }
    }

    pub fn status(&self) -> Vec<BindingStatus> {
        lock(&self.bound)
            .iter()
            .map(|bound| BindingStatus {
                setting: bound.action.setting(),
                slot: slot_of(bound.action),
                keys: bound.keys.clone(),
                registered: bound.registered,
            })
            .collect()
    }

    /// Tells whether the user can take this shortcut: asks the system for
    /// it and gives it back at once.
    pub fn check(&self, app: &AppHandle, keys: &str) -> Result<Checked> {
        let hotkey = Hotkey::parse(keys).map_err(|reason| refusal(reason, keys))?;
        let keys = hotkey.to_string();
        let shortcut = shortcut_of(&keys).ok_or_else(|| refusal(Refusal::Malformed, &keys))?;
        let _one = lock(&self.changing);
        let own = lock(&self.bound)
            .iter()
            .find(|bound| bound.keys == keys)
            .map(|bound| (bound.action.setting(), bound.registered));
        let (state, setting) = match own {
            Some((setting, true)) => (Availability::Own, Some(setting)),
            // ClipIt asked for it already and did not get it.
            Some((_, false)) => (Availability::Taken, None),
            None => {
                let system = app.global_shortcut();
                if system.register(shortcut).is_ok() {
                    let _ = system.unregister(shortcut);
                    (Availability::Free, None)
                } else {
                    (Availability::Taken, None)
                }
            }
        };
        Ok(Checked {
            keys,
            state,
            setting,
        })
    }

    fn action_of(&self, shortcut: &Shortcut) -> Option<HotkeyAction> {
        lock(&self.bound)
            .iter()
            .find(|bound| bound.registered && bound.shortcut.as_ref() == Some(shortcut))
            .map(|bound| bound.action)
    }
}

/// What the digits of quick paste stand for while the user keeps the
/// modifiers held and presses one digit after another. An entry that was
/// pasted moves to the top of the history, so without this a digit would
/// stand for another entry after every paste. A series begins with a quick
/// paste and ends when the modifiers are let go or something new is copied.
#[derive(Debug, Default)]
pub struct QuickSeries {
    /// The entries of the first rows of the list when the series began.
    rows: Option<Vec<i64>>,
}

impl QuickSeries {
    /// The entry a digit stands for, counted from one. `latest` reads the
    /// first rows of the list; it is asked when a series begins.
    pub fn entry(
        &mut self,
        slot: u8,
        latest: impl FnOnce() -> Result<Vec<i64>>,
    ) -> Result<Option<i64>> {
        if self.rows.is_none() {
            self.rows = Some(latest()?);
        }
        let rows = self.rows.as_deref().unwrap_or_default();
        Ok(usize::from(slot)
            .checked_sub(1)
            .and_then(|row| rows.get(row))
            .copied())
    }

    /// Ends the series once no modifier is held; `modifier_held` is asked
    /// only during a series. Tells whether a series goes on.
    pub fn follow(&mut self, modifier_held: impl FnOnce() -> bool) -> bool {
        if self.rows.is_some() && !modifier_held() {
            self.rows = None;
        }
        self.rows.is_some()
    }

    pub fn end(&mut self) {
        self.rows = None;
    }
}

/// A registered shortcut was pressed. The work goes to another thread: a
/// paste takes time, and this is the thread the keys are handled on. It is
/// one thread for all the shortcuts, so several of them pressed quickly one
/// after another are done in the order they were pressed, each paste with
/// its own entry on the clipboard.
pub fn pressed(app: &AppHandle, shortcut: &Shortcut) {
    with_core(app, |core| {
        let Some(action) = core.hotkeys.action_of(shortcut) else {
            return;
        };
        let queue = core.hotkeys.pressed.get_or_init(|| worker(core));
        if queue.send(action).is_err() {
            tracing::warn!("the shortcut was not handled: no thread to do it");
        }
    });
}

/// Starts the thread that does what the shortcuts ask for. Between the
/// shortcuts of a series of quick pastes it looks whether the modifiers are
/// still held; with no series it sleeps until a shortcut is pressed.
fn worker(core: &Arc<Core>) -> Sender<HotkeyAction> {
    let (sender, receiver) = mpsc::channel::<HotkeyAction>();
    let core = Arc::downgrade(core);
    let spawned = thread::Builder::new()
        .name(String::from("clipit-hotkey"))
        .spawn(move || {
            let mut series = false;
            loop {
                let action = if series {
                    match receiver.recv_timeout(SERIES_WATCH) {
                        Ok(action) => Some(action),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                } else {
                    match receiver.recv() {
                        Ok(action) => Some(action),
                        Err(_) => break,
                    }
                };
                let Some(core) = core.upgrade() else {
                    break;
                };
                if let Some(action) = action {
                    // A failure of one action must not leave the shortcuts dead.
                    if catch_unwind(AssertUnwindSafe(|| core.run(action))).is_err() {
                        tracing::warn!("the shortcut was not handled: {action:?} failed");
                    }
                }
                series = core.quick_series_goes_on();
            }
        });
    if let Err(error) = spawned {
        tracing::warn!("the shortcuts are not handled: {error}");
    }
    sender
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_of_the_settings_becomes_one_of_the_system() {
        let shortcut = shortcut_of("Ctrl+Shift+KeyV").unwrap();
        assert_eq!(shortcut.key, Code::KeyV);
        assert_eq!(shortcut.mods, Modifiers::CONTROL | Modifiers::SHIFT);
        let function = shortcut_of("F9").unwrap();
        assert_eq!(
            (function.key, function.mods),
            (Code::F9, Modifiers::empty())
        );
        assert_eq!(
            shortcut_of("Win+Alt+Digit3").unwrap().mods,
            Modifiers::SUPER | Modifiers::ALT
        );
        for refused in ["", "KeyV", "Shift+KeyV", "Ctrl+Shift", "Ctrl+Nothing"] {
            assert_eq!(shortcut_of(refused), None, "{refused}");
        }
    }

    #[test]
    fn every_shortcut_of_the_default_settings_can_be_asked_for() {
        let settings = Settings {
            hotkey_overlay: String::from("Ctrl+Shift+KeyV"),
            hotkey_open_main: String::from("Ctrl+Alt+Backquote"),
            ..Settings::default()
        };
        let bindings = settings.bindings();
        assert_eq!(bindings.len(), 2 + 9);
        for (action, keys) in bindings {
            assert!(shortcut_of(&keys).is_some(), "{action:?} {keys}");
        }
    }

    #[test]
    fn every_key_a_shortcut_may_have_is_known_to_the_system() {
        let mut codes: Vec<String> = [
            "Space",
            "Enter",
            "Tab",
            "Backspace",
            "Delete",
            "Insert",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "ArrowUp",
            "ArrowDown",
            "ArrowLeft",
            "ArrowRight",
            "Minus",
            "Equal",
            "BracketLeft",
            "BracketRight",
            "Backslash",
            "Semicolon",
            "Quote",
            "Backquote",
            "Comma",
            "Period",
            "Slash",
            "Escape",
            "PrintScreen",
            "ScrollLock",
            "Pause",
            "CapsLock",
            "IntlBackslash",
            "NumpadAdd",
            "NumpadSubtract",
            "NumpadMultiply",
            "NumpadDivide",
            "NumpadDecimal",
            "NumpadEnter",
        ]
        .map(String::from)
        .to_vec();
        codes.extend((b'A'..=b'Z').map(|letter| format!("Key{}", char::from(letter))));
        codes.extend((0..=9).map(|digit| format!("Digit{digit}")));
        codes.extend((0..=9).map(|digit| format!("Numpad{digit}")));
        codes.extend((1..=24).map(|number| format!("F{number}")));
        for code in codes {
            assert!(shortcut_of(&format!("Ctrl+Alt+{code}")).is_some(), "{code}");
        }
    }

    #[test]
    fn the_digits_stand_for_the_same_entries_while_the_modifiers_are_held() {
        fn moved() -> Result<Vec<i64>> {
            panic!("the list is not read again during a series")
        }
        let mut series = QuickSeries::default();
        assert!(!series.follow(|| panic!("no series: the keys are not asked")));
        // The list when the first digit is pressed.
        assert_eq!(series.entry(3, || Ok(vec![10, 20, 30])).unwrap(), Some(30));
        assert!(series.follow(|| true));
        // The pasted entry went to the top; the digits do not follow it.
        assert_eq!(series.entry(2, moved).unwrap(), Some(20));
        assert_eq!(series.entry(1, moved).unwrap(), Some(10));
        assert_eq!(series.entry(4, moved).unwrap(), None);
        assert_eq!(series.entry(0, moved).unwrap(), None);
        // The modifiers were let go: the next digit is counted anew.
        assert!(!series.follow(|| false));
        assert_eq!(series.entry(1, || Ok(vec![30, 10, 20])).unwrap(), Some(30));
        // Something was copied: it is the first row now.
        series.end();
        assert_eq!(series.entry(1, || Ok(vec![40, 30])).unwrap(), Some(40));
    }

    #[test]
    fn a_list_that_was_not_read_begins_no_series() {
        let mut series = QuickSeries::default();
        assert!(series.entry(1, || Err(Error::new("storage"))).is_err());
        assert!(!series.follow(|| true));
        assert_eq!(series.entry(1, || Ok(vec![7])).unwrap(), Some(7));
    }

    #[test]
    fn the_interface_learns_the_setting_and_the_digit_of_a_shortcut() {
        assert_eq!(slot_of(HotkeyAction::QuickPaste(4)), Some(4));
        assert_eq!(slot_of(HotkeyAction::Overlay), None);
        let error = refusal(Refusal::NeedsModifier, "KeyV");
        assert_eq!(error.code, "hotkeyNeedsModifier");
        assert_eq!(error.params["keys"], "KeyV");
    }
}

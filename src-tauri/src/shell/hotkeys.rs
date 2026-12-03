//! The global shortcuts: every one the settings name is asked from the
//! system, and the interface is told which of them the system gave.
//!
//! The lock of the list is never held while the system is asked: such a
//! request waits for the main thread, and the main thread reads the list
//! when a shortcut is pressed.

use std::str::FromStr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

use clipit_core::hotkey::{Hotkey, Refusal};
use clipit_core::{Error, Result};
use clipit_engine::{HotkeyAction, Settings};

use crate::app::with_core;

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

/// A registered shortcut was pressed. The work goes to a thread of its own:
/// a paste waits for the keys of the shortcut to be released, and this is
/// the thread the keys are handled on.
pub fn pressed(app: &AppHandle, shortcut: &Shortcut) {
    with_core(app, |core| {
        let Some(action) = core.hotkeys.action_of(shortcut) else {
            return;
        };
        let core = Arc::clone(core);
        let spawned = thread::Builder::new()
            .name(String::from("clipit-hotkey"))
            .spawn(move || core.run(action));
        if let Err(error) = spawned {
            tracing::warn!("the shortcut was not handled: {error}");
        }
    });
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
    fn the_interface_learns_the_setting_and_the_digit_of_a_shortcut() {
        assert_eq!(slot_of(HotkeyAction::QuickPaste(4)), Some(4));
        assert_eq!(slot_of(HotkeyAction::Overlay), None);
        let error = refusal(Refusal::NeedsModifier, "KeyV");
        assert_eq!(error.code, "hotkeyNeedsModifier");
        assert_eq!(error.params["keys"], "KeyV");
    }
}

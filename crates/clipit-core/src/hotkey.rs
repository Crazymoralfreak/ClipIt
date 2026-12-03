//! Keyboard shortcuts as the settings keep them: `Ctrl+Shift+KeyV`.
//!
//! The key is named by its place on the keyboard (the `code` of a browser
//! key event), so a shortcut does not change with the input language.

use std::fmt;

/// The modifiers in the order they are written.
const CTRL: &str = "Ctrl";
const ALT: &str = "Alt";
const SHIFT: &str = "Shift";
const WIN: &str = "Win";

/// Keys that have a name of their own. Letters, digits, the function keys
/// and the numeric pad are recognised by their pattern.
const NAMED: [&str; 31] = [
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
];

const NUMPAD: [&str; 6] = ["Add", "Subtract", "Multiply", "Divide", "Decimal", "Enter"];

/// How many entries the row of quick-paste shortcuts reaches: the digits 1 to 9.
pub const QUICK_SLOTS: u8 = 9;

/// A shortcut: modifiers and one key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows key, or Command on a Mac.
    pub meta: bool,
    /// The key by its place on the keyboard: `KeyV`, `Digit1`, `F5`.
    pub code: String,
}

/// Why a shortcut cannot be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The text is not a shortcut.
    Malformed,
    /// A plain key, or a key with Shift only, would be taken away from typing.
    NeedsModifier,
}

fn is_code(code: &str) -> bool {
    if let Some(letter) = code.strip_prefix("Key") {
        return letter.len() == 1 && letter.bytes().all(|byte| byte.is_ascii_uppercase());
    }
    if let Some(digit) = code.strip_prefix("Digit") {
        return digit.len() == 1 && digit.bytes().all(|byte| byte.is_ascii_digit());
    }
    if let Some(pad) = code.strip_prefix("Numpad") {
        return (pad.len() == 1 && pad.bytes().all(|byte| byte.is_ascii_digit()))
            || NUMPAD.contains(&pad);
    }
    if is_function_key(code) {
        return true;
    }
    NAMED.contains(&code)
}

fn is_function_key(code: &str) -> bool {
    code.strip_prefix('F')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
}

impl Hotkey {
    /// Reads `Ctrl+Shift+KeyV`. The modifiers may come in any order and under
    /// the names other systems use for them.
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        let mut hotkey = Self {
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
            code: String::new(),
        };
        for part in text.split('+').map(str::trim) {
            match part {
                "Ctrl" | "Control" => hotkey.ctrl = true,
                "Alt" | "Option" => hotkey.alt = true,
                "Shift" => hotkey.shift = true,
                "Win" | "Meta" | "Cmd" | "Command" | "Super" => hotkey.meta = true,
                code if is_code(code) && hotkey.code.is_empty() => {
                    code.clone_into(&mut hotkey.code);
                }
                _ => return Err(Refusal::Malformed),
            }
        }
        if hotkey.code.is_empty() {
            return Err(Refusal::Malformed);
        }
        if !(hotkey.ctrl || hotkey.alt || hotkey.meta || is_function_key(&hotkey.code)) {
            return Err(Refusal::NeedsModifier);
        }
        Ok(hotkey)
    }

    /// The modifiers alone, as the quick-paste row keeps them: `Ctrl+Shift`.
    pub fn modifiers(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push(CTRL);
        }
        if self.alt {
            parts.push(ALT);
        }
        if self.shift {
            parts.push(SHIFT);
        }
        if self.meta {
            parts.push(WIN);
        }
        parts.join("+")
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let modifiers = self.modifiers();
        if modifiers.is_empty() {
            f.write_str(&self.code)
        } else {
            write!(f, "{modifiers}+{}", self.code)
        }
    }
}

/// The shortcut in the one way ClipIt writes it, or an empty string for "none".
pub fn normalize(text: &str) -> Result<String, Refusal> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    Hotkey::parse(text).map(|hotkey| hotkey.to_string())
}

/// The shortcut of one entry of the quick-paste row: the modifiers of the
/// row with the digit `slot` (1 to 9). `None` when the row is off or the
/// modifiers are not modifiers.
pub fn quick_slot(modifiers: &str, slot: u8) -> Option<String> {
    if modifiers.trim().is_empty() || !(1..=QUICK_SLOTS).contains(&slot) {
        return None;
    }
    normalize(&format!("{modifiers}+Digit{slot}"))
        .ok()
        .filter(|hotkey| !hotkey.is_empty())
}

/// The modifiers of the quick-paste row in the one way ClipIt writes them.
/// Shift alone is refused: it would take the digits away from typing.
pub fn normalize_modifiers(text: &str) -> Result<String, Refusal> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    Hotkey::parse(&format!("{text}+Digit1")).map(|hotkey| hotkey.modifiers())
}

/// Finds two actions with the same shortcut. Takes `(action, shortcut)` pairs
/// and returns the names of the first pair that collides. Empty shortcuts
/// never collide: they mean "none".
pub fn duplicate<'a>(bindings: &[(&'a str, String)]) -> Option<(&'a str, &'a str)> {
    for (index, (name, hotkey)) in bindings.iter().enumerate() {
        if hotkey.is_empty() {
            continue;
        }
        if let Some((other, _)) = bindings[..index].iter().find(|(_, taken)| taken == hotkey) {
            return Some((other, name));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_read_and_written_in_one_way() {
        assert_eq!(normalize("Shift+Ctrl+KeyV").unwrap(), "Ctrl+Shift+KeyV");
        assert_eq!(
            normalize("Control + Alt + Delete").unwrap(),
            "Ctrl+Alt+Delete"
        );
        assert_eq!(normalize("Cmd+Shift+Digit1").unwrap(), "Shift+Win+Digit1");
        assert_eq!(normalize("F5").unwrap(), "F5");
        assert_eq!(normalize("Alt+NumpadAdd").unwrap(), "Alt+NumpadAdd");
        assert_eq!(normalize("  ").unwrap(), "");
    }

    #[test]
    fn what_is_not_a_shortcut_is_refused() {
        for text in [
            "Ctrl",
            "Ctrl+",
            "Ctrl+V",
            "Ctrl+KeyV+KeyC",
            "Ctrl+Keyv",
            "F25",
            "Ctrl+Foo",
            "+",
        ] {
            assert_eq!(Hotkey::parse(text), Err(Refusal::Malformed), "{text}");
        }
    }

    #[test]
    fn a_key_people_type_with_needs_a_modifier() {
        assert_eq!(Hotkey::parse("KeyV"), Err(Refusal::NeedsModifier));
        assert_eq!(Hotkey::parse("Shift+KeyV"), Err(Refusal::NeedsModifier));
        assert!(Hotkey::parse("Alt+KeyV").is_ok());
        assert!(Hotkey::parse("Shift+F3").is_ok());
    }

    #[test]
    fn the_quick_row_is_its_modifiers_with_a_digit() {
        assert_eq!(
            quick_slot("Ctrl+Shift", 1).as_deref(),
            Some("Ctrl+Shift+Digit1")
        );
        assert_eq!(
            quick_slot("Shift+Ctrl", 9).as_deref(),
            Some("Ctrl+Shift+Digit9")
        );
        assert_eq!(quick_slot("", 1), None);
        assert_eq!(quick_slot("Ctrl", 0), None);
        assert_eq!(quick_slot("Ctrl", 10), None);
        assert_eq!(quick_slot("Shift", 1), None);
        assert_eq!(normalize_modifiers("Alt + Ctrl").unwrap(), "Ctrl+Alt");
        assert_eq!(normalize_modifiers("").unwrap(), "");
        assert_eq!(normalize_modifiers("Shift"), Err(Refusal::NeedsModifier));
        assert_eq!(normalize_modifiers("KeyV"), Err(Refusal::Malformed));
    }

    #[test]
    fn two_actions_cannot_share_a_shortcut() {
        let taken = [
            ("overlay", String::from("Ctrl+Shift+KeyV")),
            ("clear", String::new()),
            ("incognito", String::new()),
            ("quick3", String::from("Ctrl+Shift+Digit3")),
            ("batch", String::from("Ctrl+Shift+Digit3")),
        ];
        assert_eq!(duplicate(&taken), Some(("quick3", "batch")));
        assert_eq!(duplicate(&taken[..4]), None);
    }
}

//! Text recognition on macOS: the Vision framework of the system.
//!
//! The calls into the framework live in the capture crate, the one place of
//! ClipIt where `unsafe` is allowed. Here the answers get the error codes
//! the other systems use.

use clipit_capture::vision;
use clipit_core::{Error, Result};

pub(super) fn languages() -> Vec<String> {
    vision::languages()
}

pub(super) fn recognize(png: &[u8], language: Option<&str>) -> Result<String> {
    if let Some(tag) = language {
        // Vision takes any tag and silently reads with another language;
        // a language it does not have is refused here, as on Windows.
        let known = languages().iter().any(|known| same_language(known, tag));
        if !known {
            return Err(Error::new("ocrUnavailable").with("language", tag));
        }
    }
    vision::recognize(png, language)
}

/// Whether two tags name one language: `en` stands for `en-US`.
fn same_language(known: &str, asked: &str) -> bool {
    let known = known.to_ascii_lowercase();
    let asked = asked.to_ascii_lowercase();
    !asked.is_empty()
        && (known == asked
            || known
                .strip_prefix(&asked)
                .is_some_and(|rest| rest.starts_with('-')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_without_a_region_stands_for_the_language() {
        assert!(same_language("en-US", "en"));
        assert!(same_language("en-US", "EN-us"));
        assert!(!same_language("en-US", "e"));
        assert!(!same_language("en-US", ""));
        assert!(!same_language("ru-RU", "en"));
    }
}

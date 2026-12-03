//! Content kind and secret detection for a clipboard payload.
//!
//! Pure functions over text: no files, no clipboard. The capture crate feeds
//! text in; the engine decides what to keep based on the result.

#![forbid(unsafe_code)]

mod kind;
mod secret;

use clipit_core::{ContentKind, SecretKind};

pub use crate::kind::detect_kind;
pub use crate::secret::{detect_secret, detect_secret_with, Options};

/// What ClipIt made of a piece of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classification {
    pub kind: ContentKind,
    pub language: String,
    pub secret: SecretKind,
    pub masked: bool,
}

/// Classifies plain text from the clipboard with the signs that are always
/// looked for.
pub fn classify_text(text: &str) -> Classification {
    classify_text_with(text, Options::default())
}

/// Classifies plain text from the clipboard.
pub fn classify_text_with(text: &str, options: Options) -> Classification {
    let trimmed = text.trim();
    let (kind, language) = detect_kind(trimmed);
    let secret = detect_secret_with(trimmed, options);
    Classification {
        kind,
        language,
        secret,
        masked: secret.is_secret(),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn classifies_common_shapes() {
        assert_eq!(
            classify_text("https://example.com/a").kind,
            ContentKind::Link
        );
        assert_eq!(classify_text("a@b.co").kind, ContentKind::Email);
        assert_eq!(classify_text("#0f8a6c").kind, ContentKind::Color);
        assert_eq!(
            classify_text(r"C:\Users\me\file.txt").kind,
            ContentKind::Path
        );
        let code = classify_text("fn main() {\n    println!(\"hi\");\n}");
        assert_eq!(code.kind, ContentKind::Code);
        assert_eq!(code.language, "rust");
    }

    #[test]
    fn marks_reliable_secrets() {
        let jwt = classify_text(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signature",
        );
        assert_eq!(jwt.secret, SecretKind::Token);
        assert!(jwt.masked);

        let card = classify_text("4111111111111111");
        assert_eq!(card.secret, SecretKind::CreditCard);
    }

    /// Text made of the pieces the signs are told apart by.
    fn copy_like() -> impl Strategy<Value = String> {
        let piece = prop_oneof![
            Just("https://"),
            Just("http://"),
            Just("@"),
            Just("."),
            Just("#"),
            Just("rgb("),
            Just(")"),
            Just("C:\\"),
            Just("\\\\"),
            Just("/"),
            Just("{"),
            Just("}"),
            Just("["),
            Just("]"),
            Just("\""),
            Just("\\"),
            Just(":"),
            Just(";"),
            Just("\n"),
            Just(" "),
            Just("-"),
            Just("fn "),
            Just("let "),
            Just("SELECT "),
            Just("#!"),
            Just("eyJ"),
            Just("sk-"),
            Just("ghp_"),
            Just("AKIA"),
            Just("-----BEGIN "),
            Just("4111"),
            Just("0000"),
            Just("7707083893"),
            Just("112-233-445 95"),
            Just("a"),
            Just("Z9"),
            Just("я"),
            Just("😀"),
        ];
        prop::collection::vec(piece, 0..32).prop_map(|pieces| pieces.concat())
    }

    proptest! {
        /// Whatever is copied, it is told what it is without a failure, the
        /// same way every time, and a secret is always masked.
        #[test]
        fn any_copy_is_classified(
            text in prop_oneof![copy_like(), any::<String>(), "[0-9 -]{0,24}"],
            passport in any::<bool>(),
        ) {
            let options = Options { passport };
            let found = classify_text_with(&text, options);
            prop_assert_eq!(found.masked, found.secret.is_secret());
            prop_assert_eq!(found.kind == ContentKind::Code || found.language.is_empty(), true);
            prop_assert_eq!(&classify_text_with(&text, options), &found);
            // White space around a copy changes nothing.
            prop_assert_eq!(classify_text_with(&format!("  {text}\n"), options), found);
        }

        /// A passport is only looked for when asked, and asking for it does
        /// not hide what was found without it.
        #[test]
        fn the_passport_is_an_addition(text in prop_oneof![copy_like(), "[0-9 ]{0,14}"]) {
            let usual = classify_text(&text);
            let asked = classify_text_with(&text, Options { passport: true });
            prop_assert_ne!(usual.secret, SecretKind::Passport);
            prop_assert_eq!(usual.kind, asked.kind);
            if asked.secret != SecretKind::Passport {
                prop_assert_eq!(usual.secret, asked.secret);
            }
        }
    }
}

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
}

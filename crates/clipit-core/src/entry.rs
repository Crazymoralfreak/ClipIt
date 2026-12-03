//! Clipboard history models shared by every crate.
//!
//! Timestamps are Unix milliseconds. Hashes are BLAKE3 hex of the canonical
//! payload so the same copy can be recognised again without keeping a second
//! copy of the bytes.

use serde::{Deserialize, Serialize};

/// What the entry is, as far as ClipIt could tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContentKind {
    Text,
    Html,
    Rtf,
    Image,
    Files,
    Color,
    Link,
    Code,
    Email,
    Path,
}

impl ContentKind {
    pub const ALL: [ContentKind; 10] = [
        ContentKind::Text,
        ContentKind::Html,
        ContentKind::Rtf,
        ContentKind::Image,
        ContentKind::Files,
        ContentKind::Color,
        ContentKind::Link,
        ContentKind::Code,
        ContentKind::Email,
        ContentKind::Path,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Html => "html",
            Self::Rtf => "rtf",
            Self::Image => "image",
            Self::Files => "files",
            Self::Color => "color",
            Self::Link => "link",
            Self::Code => "code",
            Self::Email => "email",
            Self::Path => "path",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "text" => Self::Text,
            "html" => Self::Html,
            "rtf" => Self::Rtf,
            "image" => Self::Image,
            "files" => Self::Files,
            "color" => Self::Color,
            "link" => Self::Link,
            "code" => Self::Code,
            "email" => Self::Email,
            "path" => Self::Path,
            _ => return None,
        })
    }
}

/// Sensitive content ClipIt recognised in the payload.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretKind {
    #[default]
    None,
    /// Heuristic: looks like a password. Weak signal.
    Password,
    /// JWT, Bearer token, known API key shape.
    Token,
    CreditCard,
    /// Russian taxpayer number.
    Inn,
    /// Russian insurance number.
    Snils,
    /// Series and number of a Russian passport. Looked for only when the
    /// user asked for it: ten digits are too often something else.
    Passport,
}

impl SecretKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Password => "password",
            Self::Token => "token",
            Self::CreditCard => "creditCard",
            Self::Inn => "inn",
            Self::Snils => "snils",
            Self::Passport => "passport",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "none" => Self::None,
            "password" => Self::Password,
            "token" => Self::Token,
            "creditCard" => Self::CreditCard,
            "inn" => Self::Inn,
            "snils" => Self::Snils,
            "passport" => Self::Passport,
            _ => return None,
        })
    }

    /// Tokens, cards and ID numbers are reliable; a "password" is only a guess.
    pub fn is_reliable(self) -> bool {
        matches!(
            self,
            Self::Token | Self::CreditCard | Self::Inn | Self::Snils | Self::Passport
        )
    }

    pub fn is_secret(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// One row of the history as the interface and the CLI see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub kind: ContentKind,
    pub text: String,
    pub preview: String,
    pub hash: String,
    pub source_app: String,
    pub language: String,
    pub pinned: bool,
    pub secret: SecretKind,
    pub masked: bool,
    pub uses: u32,
    pub size_bytes: u64,
    /// Unix milliseconds when the entry was first stored (or last duplicated).
    pub created_at: i64,
    /// Unix milliseconds of the last copy or paste.
    pub used_at: i64,
    /// Relative path under the blobs folder, when the entry is an image.
    pub image_path: Option<String>,
    /// The entry was copied with formatting and can be pasted with it.
    #[serde(default)]
    pub rich: bool,
    /// Names of the tags the user gave the entry.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// What the capture pipeline hands to storage to create or bump an entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewEntry {
    pub kind: ContentKind,
    pub text: String,
    pub preview: String,
    pub hash: String,
    pub source_app: String,
    pub language: String,
    pub secret: SecretKind,
    pub masked: bool,
    pub size_bytes: u64,
    /// The copied fragment as HTML, when the program offered one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub html: String,
    /// The copied fragment as RTF, when the program offered one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rtf: String,
    /// Image bytes to write under the blobs folder; ignored when empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_bytes: Option<Vec<u8>>,
    /// Extension without a dot: `png` or `jpg`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_ext: Option<String>,
}

impl NewEntry {
    /// A plain text entry with nothing known about it yet.
    pub fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            kind: ContentKind::Text,
            preview: preview_of(&text, PREVIEW_CHARS),
            hash: hash_text(&text),
            size_bytes: text.len() as u64,
            text,
            source_app: String::new(),
            language: String::new(),
            secret: SecretKind::None,
            masked: false,
            html: String::new(),
            rtf: String::new(),
            image_bytes: None,
            image_ext: None,
        }
    }
}

/// How many characters of an entry a list shows.
pub const PREVIEW_CHARS: usize = 160;

/// Short text for the list. Newlines become spaces; the rest is cut cleanly.
pub fn preview_of(text: &str, max_chars: usize) -> String {
    let flat: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if flat.chars().count() <= max_chars {
        return flat;
    }
    let mut out = String::new();
    for ch in flat.chars().take(max_chars.saturating_sub(1)) {
        out.push(ch);
    }
    out.push('…');
    out
}

/// BLAKE3 hex of arbitrary bytes. Used as the deduplication key.
pub fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Canonical hash of a text entry: UTF-8 bytes of the text itself.
pub fn hash_text(text: &str) -> String {
    hash_bytes(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_flattens_and_cuts() {
        assert_eq!(preview_of("  a\n\tb  ", 20), "a b");
        assert_eq!(preview_of("abcdefghij", 5), "abcd…");
        assert_eq!(ContentKind::Code.as_str(), "code");
        assert_eq!(ContentKind::parse("link"), Some(ContentKind::Link));
        assert!(SecretKind::Token.is_reliable());
        assert!(!SecretKind::Password.is_reliable());
        assert_eq!(hash_text("same"), hash_text("same"));
        assert_ne!(hash_text("a"), hash_text("b"));
    }

    #[test]
    fn kind_and_secret_round_trip_through_names() {
        for kind in [
            ContentKind::Text,
            ContentKind::Html,
            ContentKind::Rtf,
            ContentKind::Image,
            ContentKind::Files,
            ContentKind::Color,
            ContentKind::Link,
            ContentKind::Code,
            ContentKind::Email,
            ContentKind::Path,
        ] {
            assert_eq!(ContentKind::parse(kind.as_str()), Some(kind));
        }
        for secret in [
            SecretKind::None,
            SecretKind::Password,
            SecretKind::Token,
            SecretKind::CreditCard,
            SecretKind::Inn,
            SecretKind::Snils,
            SecretKind::Passport,
        ] {
            assert_eq!(SecretKind::parse(secret.as_str()), Some(secret));
        }
        assert_eq!(ContentKind::parse("nope"), None);
        assert_eq!(SecretKind::parse("nope"), None);
    }
}

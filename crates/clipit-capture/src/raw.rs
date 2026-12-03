//! Raw clipboard payload as the watcher saw it, before classification.

use serde::{Deserialize, Serialize};

/// What was on the clipboard, still close to the system formats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawClip {
    pub kind: RawKind,
    pub text: String,
    /// The copied fragment as HTML, without the header a system wraps it in.
    pub html: String,
    /// The copied fragment as an RTF document.
    pub rtf: String,
    pub files: Vec<String>,
    pub image: Option<RawImage>,
    /// File name of the program that put the content there, when the system can tell.
    pub source_app: String,
    /// The system asked clipboard managers to ignore this content.
    pub excluded: bool,
    /// Sequence number from the watcher; used to coalesce bursts.
    pub sequence: u64,
}

/// A picture as the clipboard held it. The engine turns it into PNG.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawImage {
    pub format: ImageFormat,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImageFormat {
    /// A complete PNG file.
    Png,
    /// A Windows bitmap without the file header: `BITMAPINFO` and the pixels.
    Dib,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RawKind {
    Text,
    Html,
    Rtf,
    Image,
    Files,
    Empty,
}

impl RawClip {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            kind: RawKind::Text,
            text: text.into(),
            html: String::new(),
            rtf: String::new(),
            files: Vec::new(),
            image: None,
            source_app: String::new(),
            excluded: false,
            sequence: 0,
        }
    }

    /// Text copied with formatting, as a browser or a word processor offers it.
    pub fn rich(text: impl Into<String>, html: impl Into<String>, rtf: impl Into<String>) -> Self {
        let html = html.into();
        let rtf = rtf.into();
        Self {
            kind: if html.is_empty() {
                RawKind::Rtf
            } else {
                RawKind::Html
            },
            html,
            rtf,
            ..Self::text(text)
        }
    }

    pub fn image(format: ImageFormat, bytes: Vec<u8>) -> Self {
        Self {
            kind: RawKind::Image,
            image: Some(RawImage { format, bytes }),
            ..Self::text("")
        }
    }

    pub fn files(files: Vec<String>) -> Self {
        Self {
            kind: RawKind::Files,
            files,
            ..Self::text("")
        }
    }
}

//! Text recognition of macOS (the Vision framework).
//!
//! The calls into the system need `unsafe`, and this crate is the one place
//! of ClipIt where it is allowed; the engine decides when to recognize and
//! what to do with the text. On other systems [`available`] says no and the
//! engine uses what that system offers.

use clipit_core::Result;

/// Whether this system recognizes text through this module.
pub fn available() -> bool {
    cfg!(target_os = "macos")
}

/// Languages the system can recognize, as BCP 47 tags: `en-US`, `ru-RU`.
pub fn languages() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::vision::languages()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

/// The text of a picture given as a PNG file, line by line. Without a
/// language the system picks from the languages of the user.
pub fn recognize(png: &[u8], language: Option<&str>) -> Result<String> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::vision::recognize(png, language)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (png, language);
        Err(clipit_core::Error::new("ocrUnsupported"))
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn a_system_without_vision_says_so() {
        assert!(!available());
        assert_eq!(languages(), [] as [String; 0]);
        assert_eq!(recognize(&[], None).unwrap_err().code, "ocrUnsupported");
    }
}

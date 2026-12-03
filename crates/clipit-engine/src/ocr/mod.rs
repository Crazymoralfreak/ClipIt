//! Text recognition with the engine built into the operating system.

#[cfg(not(any(windows, target_os = "macos")))]
use clipit_core::Error;
use clipit_core::Result;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// Whether this system can recognise text at all (an engine and at least one
/// language are present).
pub fn available() -> bool {
    !languages().is_empty()
}

/// BCP-47 tags of the languages the system engine can read, e.g.
/// `["en-US", "ru"]`.
pub fn languages() -> Vec<String> {
    #[cfg(windows)]
    {
        windows::languages()
    }
    #[cfg(target_os = "macos")]
    {
        macos::languages()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Reads the text in a picture given as a PNG file. `language` is a BCP-47
/// tag from [`languages`]; `None` uses the languages of the user profile.
///
/// Lines are separated with "\n". A picture with no text gives an empty
/// string, not an error.
pub fn recognize(png: &[u8], language: Option<&str>) -> Result<String> {
    #[cfg(windows)]
    {
        windows::recognize(png, language)
    }
    #[cfg(target_os = "macos")]
    {
        macos::recognize(png, language)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (png, language);
        Err(Error::new("ocrUnsupported"))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::thread;

    use image::{GrayImage, ImageFormat, Luma};

    use super::*;

    /// Whether this build has an engine to call at all.
    const SUPPORTED: bool = cfg!(any(windows, target_os = "macos"));

    pub(super) const TEXT: &str = "HELLO 12345";

    /// The crate ships no fonts, so the tests draw their text with a 5x7
    /// font of the few characters they need. A row is five bits, the left
    /// pixel in the highest one.
    const GLYPHS: [(char, [u8; 7]); 9] = [
        ('H', [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11]),
        ('E', [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f]),
        ('L', [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f]),
        ('O', [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e]),
        ('1', [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e]),
        ('2', [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f]),
        ('3', [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e]),
        ('4', [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02]),
        ('5', [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e]),
    ];

    /// Font pixels left empty around the text.
    const MARGIN: u32 = 6;

    /// Black `text` on a white picture `width` pixels wide or wider, each
    /// font pixel `dot` pixels on a side. Characters without a glyph are
    /// spaces.
    pub(super) fn text_picture(text: &str, dot: u32, width: u32) -> GrayImage {
        let columns = text.chars().count() as u32 * 6 + 2 * MARGIN;
        let rows = 7 + 2 * MARGIN;
        let mut picture =
            GrayImage::from_pixel((columns * dot).max(width), rows * dot, Luma([255]));
        for (index, character) in text.chars().enumerate() {
            let Some((_, glyph)) = GLYPHS.iter().find(|(known, _)| *known == character) else {
                continue;
            };
            for (row, bits) in glyph.iter().enumerate() {
                for column in (0..5).filter(|column| bits & (0x10 >> column) != 0) {
                    let left = (MARGIN + index as u32 * 6 + column) * dot;
                    let top = (MARGIN + row as u32) * dot;
                    for y in top..top + dot {
                        for x in left..left + dot {
                            picture.put_pixel(x, y, Luma([0]));
                        }
                    }
                }
            }
        }
        picture
    }

    pub(super) fn png(picture: &GrayImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        picture.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// The tag of an English language of the engine. The tests that read
    /// text need one, and say so when the system has none.
    pub(super) fn english() -> Option<String> {
        let found = languages()
            .into_iter()
            .find(|tag| tag.to_ascii_lowercase().starts_with("en"));
        if found.is_none() {
            eprintln!("skipped: the system has no text recognition for English");
        }
        found
    }

    /// Whether the engine read the test text. Engines differ in letter case
    /// and in the spaces they put between characters.
    pub(super) fn assert_reads_the_text(read: &str) {
        let compact: String = read
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect::<String>()
            .to_uppercase();
        assert!(compact.contains("HELLO"), "read: {read:?}");
        assert!(compact.contains("12345"), "read: {read:?}");
    }

    #[test]
    fn availability_agrees_with_languages() {
        let languages = languages();
        assert_eq!(available(), !languages.is_empty());
        assert!(languages.iter().all(|tag| !tag.is_empty()));
        if !SUPPORTED {
            assert!(!available());
        }
    }

    #[test]
    fn broken_png_is_a_bad_image() {
        let error = recognize(b"not a picture", None).unwrap_err();
        if SUPPORTED {
            assert_eq!(error.code, "badImage");
            assert!(error.params.contains_key("detail"));
        } else {
            assert_eq!(error.code, "ocrUnsupported");
        }
    }

    #[test]
    fn blank_picture_has_no_text() {
        if !available() {
            eprintln!("skipped: the system has no text recognition");
            return;
        }
        let blank = png(&GrayImage::from_pixel(320, 200, Luma([255])));
        assert_eq!(recognize(&blank, None).unwrap(), "");
        for language in languages() {
            assert_eq!(recognize(&blank, Some(&language)).unwrap(), "");
        }
    }

    #[test]
    fn unknown_language_is_unavailable() {
        let blank = png(&GrayImage::from_pixel(320, 200, Luma([255])));
        for tag in ["tlh-QQ", "not a language", ""] {
            let error = recognize(&blank, Some(tag)).unwrap_err();
            if SUPPORTED {
                assert_eq!(error.code, "ocrUnavailable", "tag {tag:?}");
                assert_eq!(error.params["language"], tag);
            } else {
                assert_eq!(error.code, "ocrUnsupported");
            }
        }
    }

    #[test]
    fn text_is_read() {
        let Some(english) = english() else { return };
        let picture = png(&text_picture(TEXT, 6, 0));
        let read = recognize(&picture, Some(&english)).unwrap();
        println!("the engine read {read:?} with {english}");
        assert_reads_the_text(&read);
    }

    #[test]
    fn text_is_read_from_another_thread() {
        let Some(english) = english() else { return };
        let picture = png(&text_picture(TEXT, 6, 0));
        // A thread nobody prepared for the system libraries, as the workers
        // of the program are.
        let read = thread::spawn(move || recognize(&picture, Some(&english)))
            .join()
            .unwrap()
            .unwrap();
        assert_reads_the_text(&read);
    }
}

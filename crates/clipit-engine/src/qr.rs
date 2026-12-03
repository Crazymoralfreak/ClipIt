//! QR codes: a text drawn as a code, and the texts of the codes in a picture.
//!
//! Both directions work on pictures in memory, so the history can show the
//! code of an entry and read the codes of a copied picture without any file
//! or network access.

use clipit_core::{Error, Result};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ExtendedColorType, GrayImage, ImageEncoder, ImageFormat, Luma};
use qrcode::bits::Bits;
use qrcode::optimize::{total_encoded_len, Optimizer, Parser, Segment};
use qrcode::types::{Mode, QrError};
use qrcode::{Color, EcLevel, QrCode, Version};
use rqrr::PreparedImage;

/// Width of the empty border around a code, in modules. The standard asks for
/// four, and readers lose the code when a dark surrounding touches it.
const QUIET_ZONE: usize = 4;

/// The largest side of one module in pixels. The largest code is 177 modules
/// wide, so this keeps the picture under 6000 pixels.
const MAX_SCALE: u32 = 32;

/// The largest version (size) of a QR code.
const LAST_VERSION: i16 = 40;

const BLACK: u8 = 0;
const WHITE: u8 = 255;

/// A QR code of `text` as a PNG file: black on white with the quiet zone, each
/// module `scale` pixels wide (clamped to 1..=32).
pub fn encode(text: &str, scale: u32) -> Result<Vec<u8>> {
    if text.is_empty() {
        return Err(Error::new("qrEmpty"));
    }
    let code = build(text.as_bytes())?;
    render(&code, scale.clamp(1, MAX_SCALE) as usize)
}

/// The texts of every QR code found in a picture, in the order found. Empty
/// when there is none.
pub fn decode(image: &DynamicImage) -> Vec<String> {
    let mut grey = on_white(image);
    let found = scan(grey.clone());
    if !found.is_empty() {
        return found;
    }
    // The reader only knows dark codes on a light ground. Codes shown in a
    // dark theme are the other way round, so a picture without a code gets a
    // second look with the colours swapped.
    image::imageops::invert(&mut grey);
    scan(grey)
}

/// Same, from the bytes of a PNG file.
pub fn decode_png(png: &[u8]) -> Result<Vec<String>> {
    let image = image::load_from_memory_with_format(png, ImageFormat::Png)
        .map_err(|error| Error::new("badImage").detail(error))?;
    Ok(decode(&image))
}

/// The smallest code that holds `data`.
///
/// The medium level of error correction is tried first, as most generators
/// do. A text that only fits with the low level gets the low level: a code
/// that is harder to read is still better than no code.
fn build(data: &[u8]) -> Result<QrCode> {
    let segments = byte_safe_segments(data);
    for level in [EcLevel::M, EcLevel::L] {
        for number in 1..=LAST_VERSION {
            let version = Version::Normal(number);
            // How many bits a segment header takes depends on the version, so
            // the best split of the text is found again for each one.
            let packed: Vec<Segment> = Optimizer::new(segments.iter().copied(), version).collect();
            let mut bits = Bits::new(version);
            if total_encoded_len(&packed, version) > bits.max_len(level).map_err(failed)? {
                continue;
            }
            bits.push_segments(data, packed.into_iter())
                .map_err(failed)?;
            bits.push_terminator(level).map_err(failed)?;
            return QrCode::with_bits(bits, level).map_err(failed);
        }
    }
    Err(Error::new("qrTooLong"))
}

/// Splits the text into runs of digits, of capital letters and of everything
/// else, which a code stores with a different number of bits each.
///
/// The encoder also offers the Kanji mode for bytes that look like Shift JIS
/// pairs, and UTF-8 text often does look like that: every other reader would
/// then show Japanese text as garbage. Such runs are stored as plain bytes.
fn byte_safe_segments(data: &[u8]) -> Vec<Segment> {
    Parser::new(data)
        .map(|segment| Segment {
            mode: match segment.mode {
                Mode::Kanji => Mode::Byte,
                other => other,
            },
            ..segment
        })
        .collect()
}

fn failed(error: QrError) -> Error {
    match error {
        QrError::DataTooLong => Error::new("qrTooLong"),
        other => Error::new("qrFailed").detail(other),
    }
}

fn render(code: &QrCode, scale: usize) -> Result<Vec<u8>> {
    let modules = code.width();
    let side = (modules + 2 * QUIET_ZONE) * scale;
    let mut pixels = vec![WHITE; side * side];
    for (index, color) in code.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            let left = (QUIET_ZONE + index % modules) * scale;
            let top = (QUIET_ZONE + index / modules) * scale;
            for row in top..top + scale {
                let start = row * side + left;
                pixels[start..start + scale].fill(BLACK);
            }
        }
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, side as u32, side as u32, ExtendedColorType::L8)
        .map_err(|error| Error::new("badImage").detail(error))?;
    Ok(png)
}

/// The picture in shades of grey, with transparent places shown as white.
/// Dropping the transparency alone would turn them black, and a code on a
/// transparent ground would vanish.
fn on_white(image: &DynamicImage) -> GrayImage {
    if !image.color().has_alpha() {
        return image.to_luma8();
    }
    let source = image.to_luma_alpha8();
    GrayImage::from_fn(source.width(), source.height(), |x, y| {
        let [grey, alpha] = source.get_pixel(x, y).0.map(u32::from);
        Luma([((grey * alpha + u32::from(WHITE) * (255 - alpha)) / 255) as u8])
    })
}

fn scan(grey: GrayImage) -> Vec<String> {
    let mut prepared = PreparedImage::prepare(grey);
    prepared
        .detect_grids()
        .iter()
        .filter_map(|grid| {
            let mut bytes = Vec::new();
            // A pattern that only looks like a code fails here and is skipped.
            grid.decode_to(&mut bytes).ok()?;
            Some(text_of(bytes))
        })
        .filter(|text| !text.is_empty())
        .collect()
}

/// The text of a code. Codes hold bytes: nearly all hold UTF-8, and the
/// standard says Latin-1 for the rest, where every byte is one character.
fn text_of(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| error.as_bytes().iter().copied().map(char::from).collect())
}

#[cfg(test)]
mod tests {
    use image::{GenericImage, Rgba, RgbaImage};

    use super::*;

    /// Modules on a side of the smallest code.
    const SMALLEST: u32 = 21;

    fn round_trip(text: &str) {
        let png = encode(text, 4).unwrap();
        assert_eq!(decode_png(&png).unwrap(), [text], "text: {text}");
    }

    fn picture(text: &str, scale: u32) -> DynamicImage {
        let png = encode(text, scale).unwrap();
        image::load_from_memory_with_format(&png, ImageFormat::Png).unwrap()
    }

    #[test]
    fn ascii_survives_a_round_trip() {
        round_trip("Hello, ClipIt!");
        round_trip("0123456789");
        round_trip("HELLO WORLD 42");
        round_trip("a");
    }

    #[test]
    fn other_scripts_survive_a_round_trip() {
        round_trip("Привет, буфер обмена");
        round_trip("剪贴板管理器");
        round_trip("クリップボードの履歴");
        round_trip("한국어 텍스트");
        round_trip("🦀 clip 📋 it ✂️");
        round_trip("mixed: Ёж 東京 🙂 ok");
    }

    #[test]
    fn url_survives_a_round_trip() {
        round_trip("https://example.com/path/to?query=1&lang=ru#part");
    }

    #[test]
    fn long_text_survives_a_round_trip() {
        let text: String = "The quick brown fox, 0123456789. "
            .chars()
            .cycle()
            .take(1000)
            .collect();
        round_trip(&text);
    }

    #[test]
    fn text_that_needs_the_low_correction_level_still_fits() {
        // 2500 bytes are more than the medium level holds (2331).
        round_trip(&"z".repeat(2500));
    }

    #[test]
    fn too_long_text_is_an_error() {
        assert_eq!(encode(&"z".repeat(3000), 4).unwrap_err().code, "qrTooLong");
        assert_eq!(encode(&"я".repeat(2000), 4).unwrap_err().code, "qrTooLong");
        assert_eq!(encode(&"7".repeat(8000), 4).unwrap_err().code, "qrTooLong");
    }

    #[test]
    fn empty_text_is_an_error() {
        assert_eq!(encode("", 4).unwrap_err().code, "qrEmpty");
    }

    #[test]
    fn broken_png_is_a_bad_image() {
        let error = decode_png(b"not a picture").unwrap_err();
        assert_eq!(error.code, "badImage");
        assert!(error.params.contains_key("detail"));
    }

    #[test]
    fn picture_without_a_code_gives_nothing() {
        let blank = DynamicImage::ImageRgba8(RgbaImage::from_pixel(300, 200, Rgba([255; 4])));
        assert_eq!(decode(&blank), [] as [&str; 0]);
        let stripes = DynamicImage::ImageLuma8(GrayImage::from_fn(240, 240, |x, _| {
            Luma([if x / 8 % 2 == 0 { BLACK } else { WHITE }])
        }));
        assert_eq!(decode(&stripes), [] as [&str; 0]);
        assert_eq!(decode(&DynamicImage::new_luma8(0, 0)), [] as [&str; 0]);
        assert_eq!(decode(&DynamicImage::new_rgba8(1, 1)), [] as [&str; 0]);
    }

    #[test]
    fn every_scale_decodes() {
        for scale in [1, 2, 3, 8, 32] {
            assert_eq!(decode(&picture("scale", scale)), ["scale"], "scale {scale}");
        }
    }

    #[test]
    fn scale_is_clamped() {
        let smallest = picture("A", 0);
        assert_eq!(smallest.width(), SMALLEST + 2 * QUIET_ZONE as u32);
        let largest = picture("A", 1000);
        assert_eq!(
            largest.width(),
            (SMALLEST + 2 * QUIET_ZONE as u32) * MAX_SCALE
        );
    }

    #[test]
    fn png_has_the_expected_size() {
        // A short text takes the smallest code, a longer one a larger code:
        // 60 bytes need version 4, which is 33 modules wide.
        for (text, modules, scale) in [("HELLO", SMALLEST, 5), (&*"x".repeat(60), 33, 3)] {
            let image = picture(text, scale);
            let side = (modules + 2 * QUIET_ZONE as u32) * scale;
            assert_eq!((image.width(), image.height()), (side, side));
            // The quiet zone is white and the corner of the code is dark.
            let grey = image.to_luma8();
            let border = QUIET_ZONE as u32 * scale;
            assert_eq!(grey.get_pixel(0, 0).0, [WHITE]);
            assert_eq!(grey.get_pixel(border - 1, border - 1).0, [WHITE]);
            assert_eq!(grey.get_pixel(border, border).0, [BLACK]);
            assert_eq!(grey.get_pixel(side - 1, side - 1).0, [WHITE]);
        }
    }

    #[test]
    fn code_inside_a_larger_picture_is_found() {
        let code = picture("pasted with an offset", 3).to_rgba8();
        let mut canvas = RgbaImage::from_pixel(640, 480, Rgba([255; 4]));
        canvas.copy_from(&code, 211, 97).unwrap();
        let found = decode(&DynamicImage::ImageRgba8(canvas));
        assert_eq!(found, ["pasted with an offset"]);
    }

    #[test]
    fn two_codes_in_one_picture_are_both_found() {
        let mut canvas = RgbaImage::from_pixel(700, 300, Rgba([255; 4]));
        canvas
            .copy_from(&picture("first", 4).to_rgba8(), 20, 30)
            .unwrap();
        canvas
            .copy_from(&picture("second", 4).to_rgba8(), 400, 60)
            .unwrap();
        let mut found = decode(&DynamicImage::ImageRgba8(canvas));
        found.sort();
        assert_eq!(found, ["first", "second"]);
    }

    #[test]
    fn light_code_on_a_dark_ground_is_found() {
        let mut image = picture("dark theme", 4);
        image.invert();
        assert_eq!(decode(&image), ["dark theme"]);
    }

    #[test]
    fn code_on_a_transparent_ground_is_found() {
        let mut image = picture("see through", 4).to_rgba8();
        for pixel in image.pixels_mut() {
            if pixel.0[0] == WHITE {
                *pixel = Rgba([0, 0, 0, 0]);
            }
        }
        assert_eq!(decode(&DynamicImage::ImageRgba8(image)), ["see through"]);
    }

    #[test]
    fn utf8_is_never_stored_as_kanji() {
        // The bytes of hiragana in UTF-8 are valid Shift JIS pairs. Stored as
        // such they would take fewer bits, so the code would be smaller than
        // the code of as many bytes that are not pairs.
        let hiragana = "あいうえお".repeat(20);
        let cyrillic = "я".repeat(hiragana.len() / 2);
        assert_eq!(hiragana.len(), cyrillic.len());
        assert_eq!(picture(&hiragana, 1).width(), picture(&cyrillic, 1).width());
        round_trip(&hiragana);
    }

    #[test]
    fn bytes_that_are_not_utf8_are_read_as_latin1() {
        assert_eq!(text_of(b"caf\xe9".to_vec()), "café");
        assert_eq!(text_of("café".as_bytes().to_vec()), "café");
    }
}

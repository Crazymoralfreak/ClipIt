//! Text recognition on Windows: the `Windows.Media.Ocr` engine of the system.
//!
//! The engine reads the languages whose recognition is installed in Windows,
//! which usually come with the language packs of the user.
//!
//! The calls need no preparation of the calling thread: the bindings join the
//! shared COM apartment of the process when a thread has none, and waiting
//! for the recognition blocks on an event, without a message loop.

use clipit_core::{Error, Result};
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageFormat, RgbImage};
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

/// Pictures up to this size on the longer side are enlarged before reading.
///
/// The engine misreads letters under about 10 pixels high, and the interface
/// text of Windows at 100% scale is that small. Twice the size, measured on
/// pages of 12 pixel Segoe UI text, brings the wrong characters from one in
/// 250 down to one in 5000 and costs about a tenth more time. Displays wider
/// than this are used with a larger scale, so their text is already large
/// enough, and twice a picture of that size would take too much memory.
const ENLARGE_UP_TO: u32 = 2560;

const ENLARGE_BY: u32 = 2;

pub(super) fn languages() -> Vec<String> {
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|language| language.LanguageTag().ok())
        .map(|tag| tag.to_string_lossy())
        .collect()
}

pub(super) fn recognize(png: &[u8], language: Option<&str>) -> Result<String> {
    let picture = image::load_from_memory_with_format(png, ImageFormat::Png)
        .map_err(|error| Error::new("badImage").detail(error))?;
    let engine = engine(language)?;
    let limit = OcrEngine::MaxImageDimension().map_err(failed)?;
    let bitmap = bitmap(fit(on_white(picture), limit))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .and_then(|operation| operation.join())
        .map_err(failed)?;
    let mut lines = Vec::new();
    for line in result.Lines().map_err(failed)? {
        lines.push(line.Text().map_err(failed)?.to_string_lossy());
    }
    Ok(lines.join("\n"))
}

fn engine(language: Option<&str>) -> Result<OcrEngine> {
    let Some(tag) = language else {
        return profile_engine();
    };
    let unavailable = || Error::new("ocrUnavailable").with("language", tag);
    // A text that is not a language tag at all is refused here.
    let language = Language::CreateLanguage(&HSTRING::from(tag)).map_err(|_| unavailable())?;
    OcrEngine::TryCreateFromLanguage(&language).map_err(|error| {
        if is_absent(&error) {
            unavailable()
        } else {
            failed(error)
        }
    })
}

/// The engine for the languages of the user profile. When none of them can
/// be read, any language the system can read is better than a refusal: the
/// digits and the Latin letters of a picture still come out.
fn profile_engine() -> Result<OcrEngine> {
    match OcrEngine::TryCreateFromUserProfileLanguages() {
        Ok(engine) => Ok(engine),
        Err(error) if is_absent(&error) => OcrEngine::AvailableRecognizerLanguages()
            .map_err(failed)?
            .into_iter()
            .find_map(|language| OcrEngine::TryCreateFromLanguage(&language).ok())
            .ok_or_else(|| Error::new("ocrUnavailable")),
        Err(error) => Err(failed(error)),
    }
}

/// Whether a call "failed" only because it had nothing to return. The system
/// answers a request for an engine it does not have with success and no
/// engine, which the bindings report as an error without a failure code.
fn is_absent(error: &windows::core::Error) -> bool {
    error.code() == windows::core::Error::empty().code()
}

fn failed(error: windows::core::Error) -> Error {
    Error::new("ocrFailed").detail(error)
}

/// The picture without transparency, as it looks on a white page. The engine
/// ignores transparency, and transparent places are usually stored black, so
/// dark text on a transparent ground would be lost.
fn on_white(picture: DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.into_rgb8();
    }
    let source = picture.into_rgba8();
    RgbImage::from_fn(source.width(), source.height(), |x, y| {
        let [red, green, blue, alpha] = source.get_pixel(x, y).0.map(u32::from);
        let blend = |channel: u32| ((channel * alpha + 255 * (255 - alpha)) / 255) as u8;
        image::Rgb([blend(red), blend(green), blend(blue)])
    })
}

/// Brings the picture to the size the engine reads best: small ones are
/// enlarged, and the ones over the `limit` of the engine are reduced to it.
fn fit(picture: RgbImage, limit: u32) -> RgbImage {
    let (width, height) = fitted_size(picture.width(), picture.height(), limit);
    if (width, height) == picture.dimensions() {
        return picture;
    }
    // The cubic filter keeps the edges of enlarged letters sharp; with a
    // plain repeat of the pixels the engine reads worse than without any
    // enlargement.
    imageops::resize(&picture, width, height, FilterType::CatmullRom)
}

/// The size a picture is read at. The proportions are kept.
fn fitted_size(width: u32, height: u32, limit: u32) -> (u32, u32) {
    let longer = width.max(height);
    if longer > limit {
        let reduce = |side: u32| ((u64::from(side) * u64::from(limit)) / u64::from(longer)) as u32;
        (reduce(width).max(1), reduce(height).max(1))
    } else if longer <= ENLARGE_UP_TO && longer * ENLARGE_BY <= limit {
        (width * ENLARGE_BY, height * ENLARGE_BY)
    } else {
        (width, height)
    }
}

/// Copies the picture into a bitmap of the system, in the pixel layout the
/// engine takes: blue, green, red and an unused fourth byte.
fn bitmap(picture: RgbImage) -> Result<SoftwareBitmap> {
    let (width, height) = picture.dimensions();
    let buffer = {
        let mut pixels = Vec::with_capacity(picture.as_raw().len() / 3 * 4);
        for image::Rgb([red, green, blue]) in picture.pixels() {
            pixels.extend_from_slice(&[*blue, *green, *red, 255]);
        }
        // The pictures are large, so the earlier copy is let go before the
        // system makes the next one.
        drop(picture);
        CryptographicBuffer::CreateFromByteArray(&pixels).map_err(failed)?
    };
    SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
    )
    .map_err(failed)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::thread;

    use image::{GenericImage, GrayImage, ImageBuffer, Luma, Rgba};

    use super::super::tests::{assert_reads_the_text, english, png, text_picture, TEXT};
    use super::*;

    #[test]
    fn small_pictures_are_enlarged() {
        assert_eq!(fitted_size(300, 80, 10_000), (600, 160));
        assert_eq!(fitted_size(1, 1, 10_000), (2, 2));
        assert_eq!(fitted_size(2560, 1440, 10_000), (5120, 2880));
        assert_eq!(fitted_size(1440, 2560, 10_000), (2880, 5120));
    }

    #[test]
    fn larger_pictures_keep_their_size() {
        assert_eq!(fitted_size(2561, 1440, 10_000), (2561, 1440));
        assert_eq!(fitted_size(3840, 2160, 10_000), (3840, 2160));
        assert_eq!(fitted_size(10_000, 10_000, 10_000), (10_000, 10_000));
        // Twice the size would not fit an engine with a small limit.
        assert_eq!(fitted_size(1500, 900, 2600), (1500, 900));
    }

    #[test]
    fn pictures_over_the_limit_are_reduced_in_proportion() {
        assert_eq!(fitted_size(20_000, 5000, 10_000), (10_000, 2500));
        assert_eq!(fitted_size(5000, 20_000, 10_000), (2500, 10_000));
        assert_eq!(fitted_size(10_001, 10_001, 10_000), (10_000, 10_000));
        // A side never becomes empty.
        assert_eq!(fitted_size(50_000, 2, 10_000), (10_000, 1));
    }

    #[test]
    fn transparent_places_become_white() {
        let source: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(3, 1, |x, _| match x {
            0 => Rgba([0, 0, 0, 0]),
            1 => Rgba([10, 20, 30, 255]),
            _ => Rgba([0, 0, 0, 51]),
        });
        let flat = on_white(DynamicImage::ImageRgba8(source));
        assert_eq!(flat.get_pixel(0, 0).0, [255, 255, 255]);
        assert_eq!(flat.get_pixel(1, 0).0, [10, 20, 30]);
        assert_eq!(flat.get_pixel(2, 0).0, [204, 204, 204]);
    }

    #[test]
    fn picture_over_the_limit_of_the_engine_is_read() {
        let Some(english) = english() else { return };
        let limit = OcrEngine::MaxImageDimension().unwrap();
        // Taller than the engine takes, as a screenshot of a long page is.
        // The engine refuses such a picture outright; reduced, it is read.
        let line = text_picture(TEXT, 10, 0);
        let mut tall = GrayImage::from_pixel(line.width(), limit + limit / 4, Luma([255]));
        tall.copy_from(&line, 0, limit / 2).unwrap();
        assert!(tall.height() > limit);
        let read = recognize(&png(&tall), Some(&english)).unwrap();
        // The reduction blurs the coarse letters of the test font, so a
        // letter or two may come out wrong; the digits do not.
        assert!(read.contains("1234"), "read: {read:?}");
    }

    #[test]
    fn text_on_a_transparent_ground_is_read() {
        let Some(english) = english() else { return };
        let mut picture = DynamicImage::ImageLuma8(text_picture(TEXT, 6, 0)).into_rgba8();
        for pixel in picture.pixels_mut() {
            if pixel.0[0] == 255 {
                *pixel = Rgba([0, 0, 0, 0]);
            }
        }
        let mut file = Cursor::new(Vec::new());
        picture.write_to(&mut file, ImageFormat::Png).unwrap();
        let read = recognize(&file.into_inner(), Some(&english)).unwrap();
        assert_reads_the_text(&read);
    }

    #[test]
    fn language_tags_are_matched_loosely() {
        let Some(english) = english() else { return };
        let blank = png(&text_picture("", 1, 64));
        // The system finds the installed language for a tag without a region.
        let short = english.split('-').next().unwrap();
        assert_eq!(recognize(&blank, Some(short)).unwrap(), "");
    }

    #[test]
    fn engines_work_side_by_side() {
        let Some(english) = english() else { return };
        let picture = png(&text_picture(TEXT, 6, 0));
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let (picture, english) = (picture.clone(), english.clone());
                thread::spawn(move || recognize(&picture, Some(&english)))
            })
            .collect();
        for worker in workers {
            assert_reads_the_text(&worker.join().unwrap().unwrap());
        }
    }
}

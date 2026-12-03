//! Pictures of the history: one format on disk, small copies for the lists,
//! and the two formats a picture goes back to the clipboard in.
//!
//! Whatever the clipboard held, the history keeps a PNG file. The lists show
//! small copies made once and kept beside the pictures.

use std::fs;
use std::io::Cursor;
use std::path::Path;

use clipit_capture::{ImageFormat as RawFormat, RawImage};
use clipit_core::{Error, Result};
use image::codecs::bmp::BmpDecoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

/// Sides of the small copies. A request gets the smallest one that is not
/// smaller than asked, so a few files serve every list.
pub const THUMB_SIDES: [u32; 3] = [96, 192, 384];

/// Size of `BITMAPINFOHEADER`.
const BITMAP_HEADER: u32 = 40;

/// The most memory the pixels of one picture may take: 512 MB, which is
/// more than a screen of 8K at four bytes a pixel.
const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;

/// A picture ready for the history.
pub struct Picture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn bad_image(error: impl std::fmt::Display) -> Error {
    Error::new("badImage").detail(error)
}

/// The side of the small copy that serves a request for `asked` pixels.
pub fn thumb_side(asked: u32) -> u32 {
    THUMB_SIDES
        .into_iter()
        .find(|side| *side >= asked)
        .unwrap_or(THUMB_SIDES[THUMB_SIDES.len() - 1])
}

/// Turns what the clipboard held into a PNG file.
pub fn normalize(raw: &RawImage) -> Result<Picture> {
    match raw.format {
        RawFormat::Png => {
            let (width, height) =
                ImageReader::with_format(Cursor::new(&raw.bytes), ImageFormat::Png)
                    .into_dimensions()
                    .map_err(bad_image)?;
            Ok(Picture {
                png: raw.bytes.clone(),
                width,
                height,
            })
        }
        RawFormat::Dib => {
            let image = decode_dib(&raw.bytes)?;
            Ok(Picture {
                png: encode_png(&image)?,
                width: image.width(),
                height: image.height(),
            })
        }
    }
}

/// Reads a bitmap without the file header, as the clipboard holds it.
///
/// The header names the size of the picture, and the memory for it is taken
/// before a pixel is read. A header that asks for more than a picture can
/// be is refused, so that forty bytes on the clipboard cannot take
/// gigabytes: the limit is the one the PNG reader has.
pub fn decode_dib(bytes: &[u8]) -> Result<DynamicImage> {
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(bytes)).map_err(bad_image)?;
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        let (width, height) = decoder.dimensions();
        return Err(bad_image(format_args!("{width}x{height} is too large")));
    }
    DynamicImage::from_decoder(decoder).map_err(bad_image)
}

pub fn decode_png(bytes: &[u8]) -> Result<DynamicImage> {
    image::load_from_memory_with_format(bytes, ImageFormat::Png).map_err(bad_image)
}

pub fn encode_png(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(bad_image)?;
    Ok(out.into_inner())
}

/// Reads a picture file of the history. Pictures stored before ClipIt kept
/// PNG files are bitmaps without a file header, named `.dib`.
pub fn load(path: &Path) -> Result<DynamicImage> {
    let bytes = fs::read(path)?;
    if is_dib(path) {
        decode_dib(&bytes)
    } else {
        decode_png(&bytes)
    }
}

fn is_dib(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("dib"))
}

/// The bytes of a picture file as PNG: the file itself, or a bitmap re-encoded.
pub fn load_png(path: &Path) -> Result<Vec<u8>> {
    if is_dib(path) {
        encode_png(&load(path)?)
    } else {
        Ok(fs::read(path)?)
    }
}

/// A copy that fits a square of `side` pixels, as PNG. A smaller picture stays as it is.
pub fn thumbnail(image: &DynamicImage, side: u32) -> Result<Vec<u8>> {
    if image.width() <= side && image.height() <= side {
        return encode_png(image);
    }
    encode_png(&image.thumbnail(side, side))
}

/// The picture as a bitmap without a file header, for programs that do not
/// take PNG from the clipboard. Such programs ignore transparency, so the
/// picture is laid on white.
pub fn to_dib(image: &DynamicImage) -> Vec<u8> {
    let pixels = image.to_rgba8();
    let (width, height) = pixels.dimensions();
    let size = width as usize * height as usize * 4;
    let mut out = Vec::with_capacity(BITMAP_HEADER as usize + size);
    out.extend_from_slice(&BITMAP_HEADER.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    // A positive height: the rows go from the bottom up.
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes()); // planes
    out.extend_from_slice(&32_u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&0_u32.to_le_bytes()); // BI_RGB: no compression
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]); // resolution and palette: not used
    for row in pixels.rows().rev() {
        for pixel in row {
            let [red, green, blue, alpha] = pixel.0;
            out.extend_from_slice(&[
                on_white(blue, alpha),
                on_white(green, alpha),
                on_white(red, alpha),
                u8::MAX,
            ]);
        }
    }
    out
}

/// One colour channel of a pixel laid on white.
fn on_white(channel: u8, alpha: u8) -> u8 {
    let alpha = u32::from(alpha);
    ((u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    /// Two rows of three pixels, every one of its own colour.
    fn sample() -> DynamicImage {
        let mut pixels = RgbaImage::new(3, 2);
        for (x, y, pixel) in pixels.enumerate_pixels_mut() {
            *pixel = Rgba([(x * 80) as u8, (y * 200) as u8, 40, 255]);
        }
        DynamicImage::ImageRgba8(pixels)
    }

    #[test]
    fn a_clipboard_bitmap_becomes_a_png_of_the_same_pixels() {
        let image = sample();
        let picture = normalize(&RawImage {
            format: RawFormat::Dib,
            bytes: to_dib(&image),
        })
        .unwrap();
        assert_eq!((picture.width, picture.height), (3, 2));
        assert!(picture.png.starts_with(b"\x89PNG"));
        let back = decode_png(&picture.png).unwrap();
        assert_eq!(back.to_rgb8(), image.to_rgb8());
    }

    #[test]
    fn a_png_from_the_clipboard_is_kept_as_it_is() {
        let png = encode_png(&sample()).unwrap();
        let picture = normalize(&RawImage {
            format: RawFormat::Png,
            bytes: png.clone(),
        })
        .unwrap();
        assert_eq!(picture.png, png);
        assert_eq!((picture.width, picture.height), (3, 2));
    }

    #[test]
    fn bytes_that_are_no_picture_are_refused() {
        for format in [RawFormat::Png, RawFormat::Dib] {
            let error = normalize(&RawImage {
                format,
                bytes: b"not a picture at all, just some text".to_vec(),
            })
            .err()
            .unwrap();
            assert_eq!(error.code, "badImage");
        }
    }

    #[test]
    fn a_header_that_asks_for_gigabytes_is_refused_before_memory_is_taken() {
        // A header alone: sixty thousand pixels each way, no pixels behind it.
        let mut dib = to_dib(&sample());
        dib.truncate(BITMAP_HEADER as usize);
        dib[4..8].copy_from_slice(&60_000_i32.to_le_bytes());
        dib[8..12].copy_from_slice(&60_000_i32.to_le_bytes());
        let error = decode_dib(&dib).err().unwrap();
        assert_eq!(error.code, "badImage");
        assert!(format!("{error}").contains("60000x60000"), "{error}");
    }

    #[test]
    fn a_small_copy_fits_the_square_and_keeps_the_proportions() {
        let image = DynamicImage::ImageRgba8(RgbaImage::new(400, 100));
        let small = decode_png(&thumbnail(&image, 96).unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (96, 24));
        // A picture that already fits is not enlarged.
        let tiny = decode_png(&thumbnail(&sample(), 96).unwrap()).unwrap();
        assert_eq!((tiny.width(), tiny.height()), (3, 2));
    }

    #[test]
    fn a_request_gets_the_nearest_size_that_is_not_smaller() {
        assert_eq!(thumb_side(1), 96);
        assert_eq!(thumb_side(96), 96);
        assert_eq!(thumb_side(97), 192);
        assert_eq!(thumb_side(10_000), 384);
    }

    #[test]
    fn transparency_is_laid_on_white_for_programs_that_ignore_it() {
        assert_eq!(on_white(0, 0), 255);
        assert_eq!(on_white(10, 255), 10);
        assert_eq!(on_white(0, 128), 127);
        let clear = DynamicImage::ImageRgba8(RgbaImage::new(1, 1));
        let dib = to_dib(&clear);
        assert_eq!(dib.len(), 44);
        assert_eq!(&dib[40..], [255, 255, 255, 255]);
    }

    #[test]
    fn a_picture_file_is_read_by_its_kind() {
        let folder = tempfile::tempdir().unwrap();
        let image = sample();
        let old = folder.path().join("old.dib");
        let new = folder.path().join("new.png");
        fs::write(&old, to_dib(&image)).unwrap();
        fs::write(&new, encode_png(&image).unwrap()).unwrap();
        assert_eq!(load(&old).unwrap().to_rgb8(), image.to_rgb8());
        assert_eq!(load(&new).unwrap().to_rgb8(), image.to_rgb8());
        assert!(load_png(&old).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(load_png(&new).unwrap(), fs::read(&new).unwrap());
    }
}

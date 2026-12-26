//! A large PNG sent to the server is kept as WebP.
//!
//! Agents send screenshots by the hundred, and each is stored twice: beside its document, and in
//! the history the backup keeps. As WebP they take about a fifth of the room and look the same.

use base64::{engine::general_purpose::STANDARD, Engine as _};

/// A PNG under this is kept as it was sent: an icon or pixel art, which gains nothing by it.
const PNG_LEAST_BYTES: usize = 50 * 1024;

/// The quality small text in a screenshot stays sharp at.
const QUALITY: f32 = 90.0;

/// The most pixels worth decoding: a small file can claim a picture that fills the memory.
const PIXELS_MOST: u64 = 40_000_000;

/// The longest side a WebP can have.
const SIDE_MOST: u32 = 16_383;

/// The WebP of a base64 PNG, in base64 - or nothing, when it is to be kept as it was sent: not a
/// PNG, a small, animated or unreadable one, or one WebP does not make smaller.
pub fn of(mime: &str, data: &str) -> Option<String> {
    if !mime.trim().eq_ignore_ascii_case("image/png") || data.len() as u64 > crate::app_api::IMAGE_MOST_BYTES * 3 / 2 {
        return None;
    }
    let png = STANDARD.decode(data.trim()).ok()?;
    if png.len() < PNG_LEAST_BYTES {
        return None;
    }
    let webp = webp_of(&png)?;
    (webp.len() < png.len()).then(|| STANDARD.encode(webp))
}

fn webp_of(png: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = (reader.info().width, reader.info().height);
    let too_large = width.max(height) > SIDE_MOST || u64::from(width) * u64::from(height) > PIXELS_MOST;
    if too_large || reader.info().is_animated() {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(frame.buffer_size());
    let (pixels, alpha) = match frame.color_type {
        png::ColorType::Rgb => (pixels, false),
        png::ColorType::Rgba => (pixels, true),
        png::ColorType::Grayscale => (pixels.iter().flat_map(|&g| [g, g, g]).collect(), false),
        png::ColorType::GrayscaleAlpha => (pixels.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(), true),
        png::ColorType::Indexed => return None,
    };
    let encoder = if alpha {
        webp::Encoder::from_rgba(&pixels, width, height)
    } else {
        webp::Encoder::from_rgb(&pixels, width, height)
    };
    encoder.encode_simple(false, QUALITY).ok().map(|kept| kept.to_vec())
}

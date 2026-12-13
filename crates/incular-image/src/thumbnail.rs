//! Reduced inverse DCT for small JPEG variants. Never put a reduced frame
//! in a cache keyed only by the encoded source.

use jpeg_decoder::{Decoder, PixelFormat};

use crate::{
    ImageConfiguration, ImageError, ImageHandle, ImageResizeOptions, ImageSource,
    MAX_DECODE_OUTPUT_BYTES,
};

impl ImageHandle {
    pub(super) fn decode_variant(
        bytes: &[u8],
        source: ImageSource,
        resize: Option<ImageResizeOptions>,
    ) -> Result<Self, ImageError> {
        let Some(options) = resize else {
            return Self::decode(bytes, source);
        };
        if let Some(result) = thumbnail(bytes, &source, options) {
            return result;
        }
        options.resize(Self::decode(bytes, source)?, &ImageConfiguration::empty())
    }
}

// Keep the normal decoder authoritative for unsupported formats, malformed
// data, ambiguous metadata (including orientation and profiles) and limit errors.
pub(super) fn thumbnail(
    bytes: &[u8],
    source: &ImageSource,
    options: ImageResizeOptions,
) -> Option<Result<ImageHandle, ImageError>> {
    let original = baseline_size(bytes)?;
    // The full RGBA gate also bounds the smaller native RGB allocation.
    ImageHandle::check_decode_policy(original.0, original.1).ok()?;
    let target = options
        .target_size(original, &ImageConfiguration::empty())
        .ok()?;
    let divisor = [8, 4, 2]
        .into_iter()
        .find(|&d| original.0.div_ceil(d) >= target.0 && original.1.div_ceil(d) >= target.1)?;
    let mut decoder = Decoder::new(bytes);
    decoder.set_max_decoding_buffer_size(MAX_DECODE_OUTPUT_BYTES as usize);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    if info.pixel_format != PixelFormat::RGB24
        || (u32::from(info.width), u32::from(info.height)) != original
    {
        return None;
    }
    // Decoder::scale satisfies *either* axis. Request exactly one discrete
    // IDCT level, not the user's potentially non-proportional rectangle.
    let level = (
        info.width.div_ceil(divisor as u16),
        info.height.div_ceil(divisor as u16),
    );
    if decoder.scale(level.0, level.1).ok()? != level {
        return None;
    }
    let rgb = decoder.decode().ok()?;
    let (width, height) = (u32::from(level.0), u32::from(level.1));
    if rgb.len() != (width * height * 3) as usize {
        return None;
    }
    // Odd dimensions round up in the codec. Don't resolve Fit or infer
    // the other dimension a second time from that rounded aspect ratio.
    Some(
        ImageHandle::from_rgb(source.clone(), width, height, rgb)
            .and_then(|image| ImageResizeOptions::resize_to(image, target)),
    )
}

/// Only ordinary interleaved 8-bit YCbCr (4:4:4, 4:2:2 or 4:2:0).
/// Inspect marker boundaries, not byte signatures inside payloads. The
/// decoder still validates the frame and entropy stream itself.
fn baseline_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut rest = bytes.strip_prefix(&[0xff, 0xd8])?;
    let mut size = None;
    let mut saw_exif = false;
    loop {
        let [0xff, marker, hi, lo, ..] = rest else {
            return None;
        };
        let length = usize::from(u16::from_be_bytes([*hi, *lo]));
        let (segment, next) = rest.get(2..)?.split_at_checked(length)?;
        let payload = segment.get(2..)?;
        match marker {
            0xe0 if payload.starts_with(b"JFIF\0") => {}
            0xe1 if !saw_exif => {
                use image::metadata::Orientation;
                let exif = payload.strip_prefix(b"Exif\0\0")?;
                if Orientation::from_exif_chunk(exif)? != Orientation::NoTransforms {
                    return None;
                }
                saw_exif = true;
            }
            0xdb | 0xc4 | 0xdd | 0xfe => {} // Quantization, Huffman, restart, comment.
            0xc0 if size.is_none() => {
                let [8, h1, h2, w1, w2, 3, components @ ..] = payload else {
                    return None;
                };
                if !matches!(
                    components,
                    [1, 0x11 | 0x21 | 0x22, _, 2, 0x11, _, 3, 0x11, _]
                ) {
                    return None;
                }
                size = Some((
                    u32::from(u16::from_be_bytes([*w1, *w2])),
                    u32::from(u16::from_be_bytes([*h1, *h2])),
                ));
            }
            0xda if matches!(payload, [3, 1, _, 2, _, 3, _, 0, 63, 0]) => return size,
            _ => return None,
        }
        rest = next;
    }
}

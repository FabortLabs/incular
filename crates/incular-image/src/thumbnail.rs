//! Decode-time sizing for static provider variants. Never put a reduced frame
//! in a cache keyed only by the encoded source.

#[cfg(feature = "jpeg")]
use jpeg_decoder::{Decoder, PixelFormat};

use image::metadata::Orientation;

use crate::{
    DecodedImage, ImageConfiguration, ImageError, ImageHandle, ImageResizeOptions, ImageSource,
    MAX_DECODE_OUTPUT_BYTES, encoded_reader::EncodedReader, resize,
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
        let variant = match image::guess_format(bytes) {
            Ok(image::ImageFormat::Png) => png_rows(bytes, options),
            #[cfg(feature = "gif")]
            Ok(image::ImageFormat::Gif) => gif_rows(bytes, options),
            Ok(image::ImageFormat::Jpeg) => {
                return jpeg(bytes, &source, options)
                    .unwrap_or_else(|| Self::decode_native(bytes, source, resize));
            }
            _ => None,
        };
        if let Some(result) = variant {
            return Self::ready(source, result?);
        }
        Self::decode_native(bytes, source, resize)
    }
}

// Keep the normal decoder authoritative for unsupported formats, malformed
// data, ambiguous metadata (including orientation and profiles) and limit errors.
#[cfg(feature = "jpeg")]
pub(super) fn jpeg(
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
    if (width, height) == target {
        return Some(ImageHandle::from_rgb(source.clone(), width, height, rgb));
    }
    Some(
        sample_native(&rgb, (width, height), target, 3)
            .and_then(|image| ImageHandle::ready(source.clone(), image)),
    )
}

/// Without the `jpeg` feature the normal decoder reports JPEG as unsupported.
#[cfg(not(feature = "jpeg"))]
pub(super) fn jpeg(
    _: &[u8],
    _: &ImageSource,
    _: ImageResizeOptions,
) -> Option<Result<ImageHandle, ImageError>> {
    None
}

/// Only ordinary interleaved 8-bit YCbCr (4:4:4, 4:2:2 or 4:2:0).
#[cfg(feature = "jpeg")]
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

type Size = (u32, u32);

pub(super) fn reduced_target(original: Size, options: ImageResizeOptions) -> Option<Size> {
    ImageHandle::check_decode_policy(original.0, original.1).ok()?;
    let target = options
        .target_size(original, &ImageConfiguration::empty())
        .ok()?;
    (target != original && target.0 <= original.0 && target.1 <= original.1).then_some(target)
}

fn rgba(samples: &[u8]) -> [u8; 4] {
    match *samples {
        [l] => [l, l, l, 255],
        [l, a] => [l, l, l, a],
        [r, g, b] => [r, g, b, 255],
        [r, g, b, a] => [r, g, b, a],
        _ => unreachable!("expanded raster has 1 to 4 channels"),
    }
}

pub(super) fn sample_native(
    input: &[u8],
    original: Size,
    target: Size,
    channels: usize,
) -> Result<DecodedImage, ImageError> {
    let mut output: std::sync::Arc<[u8]> =
        std::iter::repeat_n(0, target.0 as usize * target.1 as usize * 4).collect();
    resize::resample(
        input,
        original,
        std::sync::Arc::get_mut(&mut output).expect("unique resize buffer"),
        target,
        channels,
        |row, i| rgba(&row[i * channels..][..channels]),
    );
    DecodedImage::from_rgba8(target.0, target.1, output)
}

// Match image's PNG decoder settings and native-byte gate. None means
// fallback before pixel decode. Once rows start, errors are terminal.
fn png_rows(bytes: &[u8], options: ImageResizeOptions) -> Option<Result<DecodedImage, ImageError>> {
    let mut decoder = png::Decoder::new_with_limits(
        EncodedReader::new(bytes),
        png::Limits {
            bytes: MAX_DECODE_OUTPUT_BYTES as usize,
        },
    );
    decoder.set_ignore_text_chunk(false);
    let info = decoder.read_header_info().ok()?;
    let original = (info.width, info.height);
    let target = reduced_target(original, options)?;
    if info.interlaced {
        return None;
    }
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let exif = reader.info().exif_metadata.as_deref();
    let orientation = exif.and_then(Orientation::from_exif_chunk);
    if orientation.is_some_and(|orientation| orientation != Orientation::NoTransforms) {
        // The normal decoder turns it.
        return None;
    }
    if reader.info().animation_control.is_some() || reader.info().frame_control.is_some() {
        return None;
    }
    let (color, depth) = reader.output_color_type();
    let channels = color.samples();
    let stride = reader.output_line_size(original.0)?;
    if reader.output_buffer_size()? as u64 > MAX_DECODE_OUTPUT_BYTES
        || stride
            != original.0 as usize
                * channels
                * match depth {
                    png::BitDepth::Eight => 1,
                    png::BitDepth::Sixteen => 2,
                    _ => return None,
                }
    {
        return None;
    }
    let error = |err| match err {
        png::DecodingError::LimitsExceeded => ImageError::DecodeTooLarge {
            width: original.0,
            height: original.1,
        },
        png::DecodingError::IoError(e) => ImageError::Decode(e.to_string()),
        other => ImageError::Decode(
            image::error::DecodingError::new(image::ImageFormat::Png.into(), other).to_string(),
        ),
    };
    let image = resize::from_rows(
        original,
        target,
        stride,
        |_, row| {
            reader
                .read_row(row)
                .map_err(error)?
                .ok_or_else(|| ImageError::Decode("PNG: missing scanline".into()))?;
            Ok(())
        },
        |row, i| {
            if depth == png::BitDepth::Eight {
                return rgba(&row[i * channels..][..channels]);
            }
            // PNG is big-endian; image's u16 -> u8 conversion rounds to
            // nearest. STRIP_16 would truncate and shift half the samples.
            let mut pixel = [0; 4];
            for (out, bytes) in pixel
                .iter_mut()
                .zip(row[i * channels * 2..].as_chunks::<2>().0)
                .take(channels)
            {
                *out = ((u32::from(u16::from_be_bytes(*bytes)) + 128) / 257) as u8;
            }
            rgba(&pixel[..channels])
        },
    );
    // Like next_frame, finish the IDAT sequence (including its checksum)
    // without validating unrelated trailing chunks beyond that boundary.
    Some(image.and_then(|image| reader.next_row().map_err(error).map(|_| image)))
}

// The still-image API returns the first canvas, not a playback codec.
#[cfg(feature = "gif")]
// Respect frame offsets and transparent margins. Interlaced and clipped
// frames retain image's deinterlacing and out-of-canvas handling.
fn gif_rows(bytes: &[u8], options: ImageResizeOptions) -> Option<Result<DecodedImage, ImageError>> {
    let mut decoder = gif::DecodeOptions::new();
    decoder.set_color_output(gif::ColorOutput::RGBA);
    let mut reader = decoder.read_info(EncodedReader::new(bytes)).ok()?;
    let original = (u32::from(reader.width()), u32::from(reader.height()));
    let target = reduced_target(original, options)?;
    let frame = reader.next_frame_info().ok()??;
    let left = usize::from(frame.left);
    let top = usize::from(frame.top);
    let right = left + usize::from(frame.width);
    let bottom = top + usize::from(frame.height);
    if frame.interlaced
        || left == right
        || top == bottom
        || right > original.0 as usize
        || bottom > original.1 as usize
    {
        return None;
    }
    Some(resize::from_rows(
        original,
        target,
        original.0 as usize * 4,
        |y, row| {
            row.fill(0);
            if (top..bottom).contains(&y)
                && !reader
                    .fill_buffer(&mut row[left * 4..right * 4])
                    .map_err(|e| match e {
                        gif::DecodingError::Io(e) => ImageError::Decode(e.to_string()),
                        other => ImageError::Decode(
                            image::error::DecodingError::new(image::ImageFormat::Gif.into(), other)
                                .to_string(),
                        ),
                    })?
            {
                return Err(ImageError::Decode(
                    "Format error decoding Gif: image truncated".into(),
                ));
            }
            Ok(())
        },
        |row, i| row.as_chunks::<4>().0[i],
    ))
}

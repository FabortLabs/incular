//! Builds without a format's feature report it as unsupported, for still
//! images and for playback. Run with `--no-default-features`, or with only
//! some of the format features, to exercise the stand-ins.
#![cfg(not(all(feature = "jpeg", feature = "webp", feature = "gif")))]

use incular_image::{ImageError, decode_image_from_list};

fn decode_error(bytes: &[u8]) -> String {
    match decode_image_from_list(bytes) {
        Err(ImageError::Decode(message)) => message,
        other => panic!("expected an unsupported-format error, got {other:?}"),
    }
}

#[cfg(not(feature = "jpeg"))]
#[test]
fn jpeg_is_reported_unsupported() {
    let message = decode_error(b"\xff\xd8\xff\xe0\x00\x10JFIF\x00");
    assert!(message.contains("Jpeg"), "{message}");
}

#[cfg(not(feature = "webp"))]
#[test]
fn webp_is_reported_unsupported() {
    let mut bytes = b"RIFF\x38\x00\x00\x00WEBPVP8X".to_vec();
    bytes.resize(64, 0);
    let bytes: std::sync::Arc<[u8]> = bytes.into();
    let message = decode_error(&bytes);
    assert!(message.contains("WebP"), "{message}");
    let error = incular_image::AnimatedWebpDecoder::from_bytes(bytes)
        .err()
        .expect("playback without its decoder");
    assert!(error.to_string().contains("`webp` feature"), "{error}");
}

#[cfg(not(feature = "gif"))]
#[test]
fn gif_is_reported_unsupported() {
    let bytes: std::sync::Arc<[u8]> =
        std::sync::Arc::from(&b"GIF89a\x01\x00\x01\x00\x00\x00\x00;"[..]);
    assert!(incular_image::has_gif_signature(&bytes));
    assert!(decode_error(&bytes).contains("Gif"));
    let error = incular_image::AnimatedGifDecoder::from_bytes(bytes)
        .err()
        .expect("playback without its decoder");
    assert!(error.to_string().contains("`gif` feature"), "{error}");
}

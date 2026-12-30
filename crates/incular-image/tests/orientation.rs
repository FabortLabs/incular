//! Photos of phones, which are stored as the sensor lies.

use incular_image::ImageHandle;

/// A JPEG of `width` by `height` whose left half is black and right half
/// white, with an EXIF note that says how it is turned.
fn photo(width: u32, height: u32, orientation: u8) -> Vec<u8> {
    let half = |x| if x < width / 2 { 0 } else { 255 };
    let pixels = image::RgbImage::from_fn(width, height, |x, _| image::Rgb([half(x); 3]));
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
        .encode_image(&pixels)
        .unwrap();
    // One entry: tag 0x0112, one 16-bit number.
    let mut exif =
        b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\0\0\0\0\0\0\0".to_vec();
    exif[25] = orientation;
    let length = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
    let note = [&[0xff, 0xe1], &length[..], &exif].concat();
    jpeg.splice(2..2, note);
    jpeg
}

fn size(image: &ImageHandle) -> (u32, u32) {
    (image.decoded().width(), image.decoded().height())
}

fn is_white(image: &ImageHandle, x: u32, y: u32) -> bool {
    let image = image.decoded();
    image.pixels()[((y * image.width() + x) * 4) as usize] > 127
}

#[test]
fn photos_are_shown_upright() {
    let stored = ImageHandle::from_bytes(&photo(32, 16, 1)).unwrap();
    assert_eq!(size(&stored), (32, 16));
    assert!(!is_white(&stored, 2, 8) && is_white(&stored, 30, 8));

    // To be turned a quarter clockwise: what was right is now below.
    let upright = ImageHandle::from_bytes(&photo(32, 16, 6)).unwrap();
    assert_eq!(size(&upright), (16, 32));
    assert!(!is_white(&upright, 8, 2) && is_white(&upright, 8, 30));

    // The other way round.
    let upright = ImageHandle::from_bytes(&photo(32, 16, 8)).unwrap();
    assert!(is_white(&upright, 8, 2) && !is_white(&upright, 8, 30));
}

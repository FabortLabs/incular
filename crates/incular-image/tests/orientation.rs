//! Photos of phones, which are stored as the sensor lies.

use incular_image::{ImageHandle, ImageProvider as _, MemoryImage, ResizeImage};

/// One entry: tag 0x0112, one 16-bit number.
fn exif(orientation: u8) -> Vec<u8> {
    let mut exif = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\0\0\0\0\0\0\0".to_vec();
    exif[19] = orientation;
    exif
}

/// A JPEG of `width` by `height` whose left half is black and right half
/// white, with an EXIF note that says how it is turned.
fn photo(width: u32, height: u32, orientation: u8) -> Vec<u8> {
    let half = |x| if x < width / 2 { 0 } else { 255 };
    let pixels = image::RgbImage::from_fn(width, height, |x, _| image::Rgb([half(x); 3]));
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
        .encode_image(&pixels)
        .unwrap();
    let exif = [&b"Exif\0\0"[..], &exif(orientation)].concat();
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

#[test]
fn pngs_are_upright_at_any_size() {
    use image::ImageEncoder as _;
    // To be turned a quarter clockwise: black is above.
    let pixels =
        image::RgbImage::from_fn(64, 32, |x, _| image::Rgb([if x < 32 { 0 } else { 255 }; 3]));
    let mut png = Vec::new();
    let mut encoder = image::codecs::png::PngEncoder::new(&mut png);
    encoder.set_exif_metadata(exif(6)).unwrap();
    encoder
        .write_image(pixels.as_raw(), 64, 32, image::ExtendedColorType::Rgb8)
        .unwrap();

    let whole = ImageHandle::from_bytes(&png).unwrap();
    assert_eq!(size(&whole), (32, 64));
    let small = ResizeImage::new(MemoryImage::new(png), Some(16), None)
        .load()
        .unwrap();
    assert_eq!(size(&small), (16, 32));
    assert!(!is_white(&small, 8, 2) && is_white(&small, 8, 30));
}
